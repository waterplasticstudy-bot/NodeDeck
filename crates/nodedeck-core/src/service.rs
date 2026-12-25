//! NodeDeckCore 统一异步服务门面（零 Tauri 依赖，替代 2,301 行 commands.rs IPC 胶水）

use crate::accounts::{
    clear_isolated_session, fetch_subscription_snapshot, open_isolated_browser, tcp_ping,
    validate_http_url,
};
use crate::alpine::{
    close_alpine_conn, close_alpine_member_conns, configure_alpine_audit, fetch_alpine_audit,
    fetch_alpine_clash_info, fetch_alpine_config, fetch_alpine_logs, fetch_alpine_metrics_history,
    fetch_alpine_overview, fetch_nat_exit_latency, fetch_nat_exit_status, manage_alpine_ledger,
    mutate_alpine_inbound, probe_node_capabilities_ssh, probe_vps_capabilities_ssh,
    restore_alpine_backup, run_alpine_service_action, run_nat_exit_diagnostics, switch_nat_exit,
    InboundMutateInput,
};
use crate::config_store::{
    clear_primary_binding, exports_root_dir, load_config_async, preserve_inherited_ssh_keys,
    promote_primary_binding, try_update_config_async, update_config_async,
};
use crate::dns_check::{self, DnsVerifyReport};
use crate::mihomo::MihomoClient;
use crate::probe_service::{DeployProgressCallback, ProbeService};
use crate::provision::{
    self, InstallReport, InstallSingboxRequest, PreflightReport, ServerTuningApplyRequest,
    ServerTuningApplyResult, ServerTuningInspection,
};
use crate::ssh_client::{
    launch_ssh_key_wizard, probe_ssh_target_quick_fill, PersistentSshClient, SshTarget,
};
use crate::telemetry_store::{
    cache_generation, load_telemetry_cache_async, merge_samples,
    prune_orphan_nodes, update_storage_health,
    now_ms, record_overview_error, record_overview_snapshot, TelemetryCacheSnapshot,
    TelemetrySample,
};
use crate::terminal::{PtyEvent, PtySessionInfo, PtyTarget, TerminalManager};
use crate::tunnel::{TunnelInfo, TunnelManager, TunnelTarget};
use nodedeck_domain::audit_engine::{
    assess_all_members_sharing_with_context, extract_relay_ips, normalize_cidr,
    summarize_node_sharing, NodeSharingSummary,
};
use nodedeck_domain::constants::{
    AUDIT_GLOBAL_SENTINEL, DEFAULT_MIHOMO_MIXED_PORT, DEFAULT_SERVICE_PORT,
    DEFAULT_VPS_SINGBOX_CONFIG, HOP_PROBE_SAMPLE_COUNT, HOP_PROBE_TIMEOUT_MS,
    INBOUND_APPLY_TIMEOUT_MS, MAIN_VPS_NODE_ID, MEMBER_NAME_PATTERN,
    MEMBER_SHARING_MAX_TRUSTED_CIDRS, NODE_SCAN_CONCURRENCY, REMOTE_HISTORY_ALLOWED_HOURS,
    REMOTE_HISTORY_ALLOWED_RETENTION_DAYS, SERVER_TUNING_ROLES, SERVER_TUNING_RPC_TIMEOUT_MS,
    SSH_DEFAULT_CALL_TIMEOUT_MS, SSH_MUTATE_CALL_TIMEOUT_MS, MONITOR_CONCURRENCY,
    ORPHAN_RECHECK_SECS, TELEMETRY_LOCAL_MAX_SAMPLES, TELEMETRY_MAX_RATE_DELTA_SEC,
    TELEMETRY_MIN_RATE_DELTA_SEC,
};
use nodedeck_domain::model::{
    AppConfig, Carrier, CoreError, CycleTrafficSyncInput, CycleTrafficSyncResult, ExportPresetConfig,
    MemberPolicy, MonitoringConfig, NatNodeConfig, ProviderAccountConfig, TerminalSnippet,
    TrafficSnapshot, TrustedCidrEntry,
};
use nodedeck_domain::packet_loss::FleetPacketLossReport;
use nodedeck_domain::telemetry_agg::{
    DeployInput, DeployJob, DeployPlan, FleetPill, ProbeFrame, SaveTargetsInput, SaveTargetsResult,
    TargetSnapshot, TelemetryFrame, TelemetryQuery, TrialInput, TrialResult,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch, Semaphore};
use tokio::task::JoinSet;
use uuid::Uuid;

static MEMBER_NAME_RE: OnceLock<Regex> = OnceLock::new();

fn antichina_unsupported_error() -> CoreError {
    CoreError::new("UNSUPPORTED_OPERATION", "当前节点使用 Alpine/无 Python 适配器，暂不支持切换防定位规则；请在 sing-box 配置中管理该规则", None)
}

fn ensure_antichina_supported(cfg: &AppConfig, node_id: &str) -> Result<(), CoreError> {
    if node_id != MAIN_VPS_NODE_ID
        && cfg.nat_nodes.iter().any(|node| node.id == node_id && node.node_role != "vps") {
        return Err(antichina_unsupported_error());
    }
    Ok(())
}

fn server_tuning_unsupported_error() -> CoreError {
    CoreError::new(
        "UNSUPPORTED_OPERATION",
        "仅支持独立 systemd Python VPS 节点应用服务端性能基线；纯网关、只监测及 Alpine 节点保持零侵入",
        None,
    )
}

pub(crate) fn resolve_server_tuning_role(
    cfg: &AppConfig,
    node_id: &str,
    override_role: Option<&str>,
) -> Result<String, CoreError> {
    let pool = nodedeck_domain::node_pool::normalize_node_pool(cfg);
    let node = pool
        .iter()
        .find(|n| n.id == node_id)
        .ok_or_else(|| CoreError::validation("未找到目标节点"))?;
    if node.node_role != "vps" || nodedeck_domain::node_pool::is_monitor_only(node) {
        return Err(server_tuning_unsupported_error());
    }
    if let Some(raw) = override_role.map(str::trim).filter(|s| !s.is_empty()) {
        let lower = raw.to_ascii_lowercase();
        if !SERVER_TUNING_ROLES.contains(&lower.as_str()) {
            return Err(CoreError::validation("不支持的服务端基线角色类型"));
        }
        return Ok(lower);
    }
    Ok(match node.topology_role.as_str() {
        "front" => "front".into(),
        "landing" => "landing".into(),
        _ => "standalone".into(),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeUsersScanResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed: Option<bool>,
    pub node_id: String,
    pub node_name: String,
    pub node_role: String,
    pub host: String,
    pub is_primary: bool,
    pub ok: bool,
    pub error: Option<String>,
    pub inbounds: Vec<Value>,
}

pub fn scan_nodes(cfg: &AppConfig) -> Vec<NodeUsersScanResult> {
    let mut nodes = vec![NodeUsersScanResult {
        node_id: MAIN_VPS_NODE_ID.into(), node_name: cfg.name.clone(),
        node_role: "vps".into(), host: cfg.host.clone(), is_primary: true,
        installed: None, ok: false, error: None, inbounds: Vec::new(),
    }];
    nodes.extend(cfg.nat_nodes.iter().map(|node| NodeUsersScanResult {
        node_id: node.id.clone(), node_name: node.name.clone(),
        node_role: node.node_role.clone(), host: node.public_ip.clone(), is_primary: false,
        installed: None, ok: false, error: None, inbounds: Vec::new(),
    }));
    nodes
}

pub fn finish_node_scan(mut node: NodeUsersScanResult, result: Result<Value, CoreError>) -> NodeUsersScanResult {
    node.installed = result.as_ref().ok().and_then(|value| value["installed"].as_bool());
    match result {
        Ok(value) if value.get("installed").and_then(Value::as_bool) == Some(false) => {
            node.error = Some("节点尚未安装 sing-box 或配置文件不存在".into());
        }
        Ok(value) => match value.get("inbounds").and_then(Value::as_array) {
            Some(inbounds) if !inbounds.is_empty() => {
                node.ok = true;
                node.inbounds = inbounds.clone();
            }
            _ => node.error = Some("节点配置中没有可用入站".into()),
        },
        Err(error) => node.error = Some(error.error),
    }
    node
}

async fn scan_nodes_with<F, Fut>(nodes: Vec<NodeUsersScanResult>, fetch: F) -> Vec<NodeUsersScanResult>
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = Result<Value, CoreError>> + Send + 'static,
{
    let mut pending = nodes.into_iter().enumerate();
    let mut tasks = JoinSet::new();
    let mut task_nodes = HashMap::new();
    let mut completed = Vec::new();
    loop {
        while tasks.len() < NODE_SCAN_CONCURRENCY {
            let Some((index, node)) = pending.next() else { break };
            if node.host.trim().is_empty() {
                let error = CoreError::validation("节点尚未配置主机地址");
                completed.push((index, finish_node_scan(node, Err(error))));
                continue;
            }
            let future = fetch(node.node_id.clone());
            let original = node.clone();
            let task = tasks.spawn(async move { (index, finish_node_scan(node, future.await)) });
            task_nodes.insert(task.id(), (index, original));
        }
        let Some(result) = tasks.join_next_with_id().await else { break };
        match result {
            Ok((id, value)) => {
                task_nodes.remove(&id);
                completed.push(value);
            }
            Err(error) => {
                if let Some((index, node)) = task_nodes.remove(&error.id()) {
                    let failure = CoreError::new("SCAN_TASK_FAILED", format!("节点扫描任务失败：{error}"), None);
                    completed.push((index, finish_node_scan(node, Err(failure))));
                }
            }
        }
    }
    completed.sort_by_key(|(index, _)| *index);
    completed.into_iter().map(|(_, node)| node).collect()
}

#[derive(Debug, Clone)]
pub struct NetSample {
    pub iface: String,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_packets: u64,
    pub tx_packets: u64,
    pub rx_drops: u64,
    pub tx_drops: u64,
    pub rx_errs: u64,
    pub tx_errs: u64,
    pub wg_rx_bytes: Option<u64>,
    pub wg_tx_bytes: Option<u64>,
    pub monotonic_sec: Option<f64>,
    pub agent_epoch: Option<String>,
    pub local_instant: Instant,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeOverviewScanResult {
    pub node_id: String,
    pub node_name: String,
    pub node_role: String,
    pub host: String,
    pub is_primary: bool,
    pub ok: bool,
    pub error: Option<String>,
    pub checked_at_ms: u64,
    pub overview: Option<Value>,
    pub sharing: Option<NodeSharingSummary>,
    pub storage_health: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeHistoryResult {
    pub node_id: String,
    pub hours: u32,
    pub source: String,
    pub samples: Vec<TelemetrySample>,
    pub storage_health: Option<Value>,
    pub local_cache_bytes: u64,
}

#[derive(Debug, Clone, Default)]
pub struct NetDeltaMetrics {
    pub rx_bps: Option<u64>,
    pub tx_bps: Option<u64>,
    pub rx_drop_delta: Option<u64>,
    pub tx_drop_delta: Option<u64>,
    pub rx_err_delta: Option<u64>,
    pub tx_err_delta: Option<u64>,
    pub rx_drop_pct: Option<f64>,
    pub tx_drop_pct: Option<f64>,
    pub wg_rx_bps: Option<u64>,
    pub wg_tx_bps: Option<u64>,
}

/// C2: never divide across interface changes or a remote restart. Legacy
/// agents without an epoch use the local monotonic clock for both samples.
fn sample_interval(prev: &NetSample, curr: &NetSample) -> Option<f64> {
    if curr.iface.is_empty() || prev.iface != curr.iface || prev.agent_epoch != curr.agent_epoch {
        return None;
    }
    if let (Some(_), Some(a), Some(b)) = (&curr.agent_epoch, prev.monotonic_sec, curr.monotonic_sec) {
        if b > a {
            return Some(b - a);
        }
    }
    Some(curr.local_instant.saturating_duration_since(prev.local_instant).as_secs_f64())
}

fn advance_baseline(map: &mut HashMap<String, NetSample>, node_id: &str, curr: NetSample) -> NetDeltaMetrics {
    let prev = map.get(node_id);
    let delta = compute_net_deltas(prev, &curr);
    let too_soon = prev.and_then(|p| sample_interval(p, &curr)).is_some_and(|dt| dt < TELEMETRY_MIN_RATE_DELTA_SEC);
    if !too_soon {
        map.insert(node_id.to_owned(), curr);
    }
    delta
}

pub fn compute_net_deltas(prev: Option<&NetSample>, curr: &NetSample) -> NetDeltaMetrics {
    let mut out = NetDeltaMetrics::default();
    let Some(p) = prev else {
        return out;
    };
    let Some(dt) = sample_interval(p, curr) else { return out };
    if !(TELEMETRY_MIN_RATE_DELTA_SEC..=TELEMETRY_MAX_RATE_DELTA_SEC).contains(&dt) {
        return out;
    }
    if curr.rx_bytes >= p.rx_bytes {
        out.rx_bps = Some(((curr.rx_bytes - p.rx_bytes) as f64 / dt).round() as u64);
    }
    if curr.tx_bytes >= p.tx_bytes {
        out.tx_bps = Some(((curr.tx_bytes - p.tx_bytes) as f64 / dt).round() as u64);
    }
    if curr.rx_packets >= p.rx_packets && curr.rx_drops >= p.rx_drops && curr.rx_errs >= p.rx_errs {
        let drop_d = curr.rx_drops - p.rx_drops;
        let pkt_d = curr.rx_packets - p.rx_packets;
        out.rx_drop_delta = Some(drop_d);
        out.rx_err_delta = Some(curr.rx_errs - p.rx_errs);
        let denom = pkt_d.saturating_add(drop_d);
        if denom > 0 {
            out.rx_drop_pct = Some(((drop_d as f64 * 100.0 / denom as f64) * 100.0).round() / 100.0);
        }
    }
    if curr.tx_packets >= p.tx_packets && curr.tx_drops >= p.tx_drops && curr.tx_errs >= p.tx_errs {
        let drop_d = curr.tx_drops - p.tx_drops;
        let pkt_d = curr.tx_packets - p.tx_packets;
        out.tx_drop_delta = Some(drop_d);
        out.tx_err_delta = Some(curr.tx_errs - p.tx_errs);
        let denom = pkt_d.saturating_add(drop_d);
        if denom > 0 {
            out.tx_drop_pct = Some(((drop_d as f64 * 100.0 / denom as f64) * 100.0).round() / 100.0);
        }
    }
    if let (Some(prx), Some(crx)) = (p.wg_rx_bytes, curr.wg_rx_bytes) {
        if crx >= prx {
            out.wg_rx_bps = Some(((crx - prx) as f64 / dt).round() as u64);
        }
    }
    if let (Some(ptx), Some(ctx)) = (p.wg_tx_bytes, curr.wg_tx_bytes) {
        if ctx >= ptx {
            out.wg_tx_bps = Some(((ctx - ptx) as f64 / dt).round() as u64);
        }
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalLinkLatency {
    pub node_id: String,
    pub ssh_rtt_ms: Option<f64>,
    pub tcp_handshake_ms: Option<f64>,
    pub direct_bypass_verified: bool,
    pub direct_note: Option<String>,
    pub measured_at_sec: Option<u64>,
    #[serde(default)]
    pub ssh_samples: u8,
    #[serde(default)]
    pub tcp_samples: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PruneRemoteResult {
    pub applied: bool,
    pub bytes_freed: Option<u64>,
    pub reason: Option<String>,
    pub storage_health: Option<Value>,
}

mod diagnostics;
mod overview;
/// Read-only, role-checked health checks for direct SS-2022 relay pairs.
pub mod relay_health;
use overview::OverviewPipeline;

pub struct NodeDeckCore {
    pub ssh: Arc<PersistentSshClient>,
    pub mihomo: MihomoClient,
    pub tunnels: TunnelManager,
    pub terminal: TerminalManager,
    pub probe: Arc<ProbeService>,
    overview: Arc<OverviewPipeline>,
    maintenance: OnceLock<tokio::task::AbortHandle>,
    diagnostics: Arc<diagnostics::DiagnosticsState>,
}

impl Default for NodeDeckCore {
    fn default() -> Self {
        Self::new()
    }
}

impl NodeDeckCore {
    pub fn new() -> Self {
        let ssh = Arc::new(PersistentSshClient::new());
        let probe = Arc::new(ProbeService::new(Arc::clone(&ssh)));
        Self {
            ssh,
            mihomo: MihomoClient::new(),
            tunnels: TunnelManager::new(),
            terminal: TerminalManager::new(),
            probe,
            overview: Arc::new(OverviewPipeline::default()),
            maintenance: OnceLock::new(),
            diagnostics: Arc::new(diagnostics::DiagnosticsState::default()),
        }
    }

    pub async fn shutdown(&self) {
        if let Some(task) = self.maintenance.get() {
            task.abort();
        }
        self.probe.shutdown().await;
        self.terminal.close_all();
        self.tunnels.close_all().await;
        self.ssh.reset().await;
    }

    fn find_nat_node<'a>(cfg: &'a AppConfig, node_id: &str) -> Result<&'a NatNodeConfig, CoreError> {
        cfg.nat_nodes
            .iter()
            .find(|n| n.id == node_id)
            .ok_or_else(|| CoreError::validation(format!("未找到节点: {node_id}")))
    }

    fn resolve_vps_target(cfg: &AppConfig, node_id: &str) -> Result<(SshTarget, String, u64, String, u64, String), CoreError> {
        if node_id == MAIN_VPS_NODE_ID || node_id.is_empty() {
            if cfg.host.trim().is_empty() {
                return Err(CoreError::validation("尚未绑定主 VPS"));
            }
            return Ok((
                SshTarget {
                    node_id: MAIN_VPS_NODE_ID.into(),
                    host: cfg.host.clone(),
                    ssh_port: cfg.ssh_port,
                    user: cfg.user.clone(),
                    key_path: cfg.key_path.clone(),
                },
                cfg.name.clone(),
                cfg.monthly_quota_gb,
                cfg.traffic_billing_mode.clone(),
                cfg.port_bandwidth_mbps,
                cfg.reality_public_key.clone(),
            ));
        }
        let n = Self::find_nat_node(cfg, node_id)?;
        if n.node_role != "vps" {
            return Err(CoreError::validation("当前节点不是独立 VPS"));
        }
        let key_path = if n.ssh_key_path.trim().is_empty() {
            cfg.key_path.clone()
        } else {
            n.ssh_key_path.clone()
        };
        Ok((
            SshTarget {
                node_id: n.id.clone(),
                host: n.public_ip.clone(),
                ssh_port: n.ssh_port,
                user: n.ssh_user.clone(),
                key_path,
            },
            n.name.clone(),
            n.monthly_quota_gb,
            n.traffic_billing_mode.clone(),
            n.port_bandwidth_mbps,
            n.reality_public_key.clone(),
        ))
    }

    fn vps_as_nat_view(cfg: &AppConfig, node_id: &str) -> Result<NatNodeConfig, CoreError> {
        if node_id == MAIN_VPS_NODE_ID || node_id.is_empty() {
            return Ok(NatNodeConfig {
                id: MAIN_VPS_NODE_ID.into(),
                name: cfg.name.clone(),
                monthly_quota_gb: cfg.monthly_quota_gb,
                traffic_billing_mode: cfg.traffic_billing_mode.clone(),
                port_bandwidth_mbps: cfg.port_bandwidth_mbps,
                node_role: "vps".into(),
                public_ip: cfg.host.clone(),
                service_port: cfg.service_port,
                ssh_port: cfg.ssh_port,
                ssh_user: cfg.user.clone(),
                ssh_key_path: cfg.key_path.clone(),
                singbox_config_path: if cfg.engine_profile.config_path.is_empty() {
                    DEFAULT_VPS_SINGBOX_CONFIG.into()
                } else {
                    cfg.engine_profile.config_path.clone()
                },
                reality_public_key: cfg.reality_public_key.clone(),
                engine_profile: cfg.engine_profile.clone(),
                ..Default::default()
            });
        }
        let mut n = Self::find_nat_node(cfg, node_id)?.clone();
        if n.ssh_key_path.trim().is_empty() {
            n.ssh_key_path = cfg.key_path.clone();
        }
        Ok(n)
    }

    // ---------- 配置与资产事务 ----------
    pub async fn get_config(&self) -> AppConfig {
        let cfg = load_config_async().await;
        if self.maintenance.get().is_some() {
            return cfg;
        }
        Self::prune_telemetry(&cfg, &self.probe).await;
        self.maintenance.get_or_init(|| {
            let weak = Arc::downgrade(&self.probe);
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(ORPHAN_RECHECK_SECS)).await;
                    let Some(probe) = weak.upgrade() else { break };
                    Self::prune_telemetry(&load_config_async().await, &probe).await;
                }
            }).abort_handle()
        });
        cfg
    }

    async fn prune_telemetry(cfg: &AppConfig, probe: &ProbeService) {
        let valid = scan_nodes(cfg).into_iter().map(|node| node.node_id).collect();
        let active = probe.cached_node_ids().await;
        let _ = tokio::task::spawn_blocking(move || prune_orphan_nodes(&valid, &active)).await;
    }

    pub async fn set_monitoring_config(&self, mut monitoring: MonitoringConfig) -> Result<AppConfig, CoreError> {
        monitoring.normalize();
        update_config_async(move |cfg| cfg.monitoring = monitoring).await
            .map_err(|error| CoreError::new("CONFIG_ERR", error, None))
    }

    /// Settings edits from older clients never replace independently managed collections.
    pub async fn save_config(&self, next: AppConfig) -> Result<AppConfig, CoreError> {
        self.persist_config(next, false).await
    }

    /// Desktop clients submit the complete snapshot returned by load_config.
    pub async fn save_full_config(&self, next: AppConfig) -> Result<AppConfig, CoreError> {
        next.validate_node_ids()?;
        self.persist_config(next, true).await
    }

    async fn persist_config(&self, mut next: AppConfig, full: bool) -> Result<AppConfig, CoreError> {
        let old = load_config_async().await;
        let saved = update_config_async(move |cfg| {
            let old_key = cfg.key_path.clone();
            let new_key = next.key_path.clone();
            if !full {
                next.nat_nodes = std::mem::take(&mut cfg.nat_nodes);
                next.provider_accounts = std::mem::take(&mut cfg.provider_accounts);
                next.export_presets = std::mem::take(&mut cfg.export_presets);
                next.member_quotas_gb = std::mem::take(&mut cfg.member_quotas_gb);
                next.member_quota_unlimited = std::mem::take(&mut cfg.member_quota_unlimited);
                next.member_policy_version = cfg.member_policy_version;
                next.member_policies = std::mem::take(&mut cfg.member_policies);
                next.terminal_snippets = std::mem::take(&mut cfg.terminal_snippets);
                next.monitoring = std::mem::take(&mut cfg.monitoring);
                next.probe_policy = std::mem::take(&mut cfg.probe_policy);
            } else {
                // 防止普通偏好保存的旧全量快照覆盖更新过的探针策略
                if next.probe_policy.revision == "rev-0" && cfg.probe_policy.revision != "rev-0" {
                    next.probe_policy = std::mem::take(&mut cfg.probe_policy);
                }
                cfg.extra.append(&mut next.extra);
            }
            next.extra = std::mem::take(&mut cfg.extra);
            *cfg = next;
            preserve_inherited_ssh_keys(cfg, &old_key, &new_key, None);
        })
        .await
        .map_err(|e| CoreError::new("CONFIG_ERR", e, None))?;
        if full {
            // 仅对 SSH 凭据或地址实际变化的节点重置会话，避免修改 UI 偏好或配额时误断全部长连接
            let old_map: HashMap<&str, (&str, u16, &str, &str)> = old
                .nat_nodes
                .iter()
                .map(|n| {
                    (
                        n.id.as_str(),
                        (n.public_ip.as_str(), n.ssh_port, n.ssh_user.as_str(), n.ssh_key_path.as_str()),
                    )
                })
                .collect();
            let new_map: HashMap<&str, (&str, u16, &str, &str)> = saved
                .nat_nodes
                .iter()
                .map(|n| {
                    (
                        n.id.as_str(),
                        (n.public_ip.as_str(), n.ssh_port, n.ssh_user.as_str(), n.ssh_key_path.as_str()),
                    )
                })
                .collect();
            for (id, old_tuple) in &old_map {
                if new_map.get(id) != Some(old_tuple) {
                    self.ssh.reset_node(id).await;
                }
            }
        }
        if old.host != saved.host || old.ssh_port != saved.ssh_port || old.user != saved.user || old.key_path != saved.key_path {
            self.ssh.reset_node(MAIN_VPS_NODE_ID).await;
        }
        Ok(saved)
    }

    pub async fn save_ui_theme(&self, theme: String) -> Result<AppConfig, CoreError> {
        update_config_async(move |cfg| cfg.ui_theme = theme)
            .await
            .map_err(|e| CoreError::new("CONFIG_ERR", e, None))
    }

    pub async fn save_nat_nodes(&self, nodes: Vec<NatNodeConfig>) -> Result<AppConfig, CoreError> {
        let saved = update_config_async(move |cfg| cfg.nat_nodes = nodes)
            .await
            .map_err(|e| CoreError::new("CONFIG_ERR", e, None))?;
        self.ssh.reset_non_main().await;
        Ok(saved)
    }

    pub async fn save_provider_accounts(&self, accounts: Vec<ProviderAccountConfig>) -> Result<AppConfig, CoreError> {
        update_config_async(move |cfg| cfg.provider_accounts = accounts)
            .await
            .map_err(|e| CoreError::new("CONFIG_ERR", e, None))
    }

    pub async fn save_export_presets(&self, presets: Vec<ExportPresetConfig>) -> Result<AppConfig, CoreError> {
        update_config_async(move |cfg| cfg.export_presets = presets)
            .await
            .map_err(|e| CoreError::new("CONFIG_ERR", e, None))
    }

    pub async fn save_terminal_snippets(&self, snippets: Vec<TerminalSnippet>) -> Result<AppConfig, CoreError> {
        update_config_async(move |cfg| cfg.terminal_snippets = snippets)
            .await
            .map_err(|e| CoreError::new("CONFIG_ERR", e, None))
    }

    pub async fn save_member_quota(&self, key: String, quota_gb: f64) -> Result<AppConfig, CoreError> {
        update_config_async(move |cfg| {
            if quota_gb <= 0.0 {
                cfg.member_quotas_gb.remove(&key);
            } else {
                cfg.member_quotas_gb.insert(key, quota_gb);
            }
        })
        .await
        .map_err(|e| CoreError::new("CONFIG_ERR", e, None))
    }

    /// 受检更新单节点单成员月度配额提醒（显式支持「不限额度」覆盖，不重置 SSH 连接）
    pub async fn save_member_quota_setting(
        &self,
        node_id: &str,
        member: &str,
        quota_gb: Option<f64>,
        unlimited: bool,
    ) -> Result<AppConfig, CoreError> {
        let nid = node_id.trim();
        let uname = member.trim();
        if nid.is_empty() || uname.is_empty() || uname == AUDIT_GLOBAL_SENTINEL {
            return Err(CoreError::validation("必须提供有效的节点 ID 与成员名"));
        }
        let val = if unlimited {
            None
        } else {
            let gb = quota_gb.unwrap_or(0.0);
            if !gb.is_finite() || gb <= 0.0 || gb > 1_000_000.0 {
                return Err(CoreError::validation("月度配额必须为 0.1–1,000,000 GB 之间的有效数字"));
            }
            Some((gb * 100.0).round() / 100.0)
        };
        let scoped_key = format!("{nid}:{uname}");
        update_config_async(move |cfg| {
            if let Some(gb) = val {
                cfg.member_quotas_gb.insert(scoped_key.clone(), gb);
                cfg.member_quota_unlimited.remove(&scoped_key);
            } else {
                cfg.member_quotas_gb.remove(&scoped_key);
                cfg.member_quota_unlimited.insert(scoped_key, true);
            }
        })
        .await
        .map_err(|e| CoreError::new("CONFIG_ERR", e, None))
    }

    /// 受检保存成员级防共用信任策略（归一化并校验 CIDR 白名单与多出口信任开关，不重置 SSH 连接）
    pub async fn save_member_policy(
        &self,
        node_id: &str,
        member: &str,
        trust_multi_exit: bool,
        trusted_cidrs: Vec<TrustedCidrEntry>,
    ) -> Result<AppConfig, CoreError> {
        let nid = node_id.trim().to_string();
        let uname = member.trim().to_string();
        if nid.is_empty() || uname.is_empty() || uname == AUDIT_GLOBAL_SENTINEL {
            return Err(CoreError::validation("必须提供有效的节点 ID 与成员名"));
        }
        if trusted_cidrs.len() > MEMBER_SHARING_MAX_TRUSTED_CIDRS {
            return Err(CoreError::validation(format!(
                "单成员最多配置 {MEMBER_SHARING_MAX_TRUSTED_CIDRS} 条信任网段"
            )));
        }
        let mut normalized: Vec<TrustedCidrEntry> = Vec::with_capacity(trusted_cidrs.len());
        let mut seen = std::collections::BTreeSet::new();
        for entry in trusted_cidrs {
            if entry.network.trim().is_empty() {
                continue;
            }
            let net = normalize_cidr(&entry.network).map_err(CoreError::validation)?;
            if seen.insert(net.clone()) {
                normalized.push(TrustedCidrEntry {
                    network: net,
                    note: entry.note.trim().chars().take(64).collect(),
                });
            }
        }
        let now_sec = now_ms() / 1000;
        update_config_async(move |cfg| {
            cfg.member_policy_version = cfg.member_policy_version.max(1);
            cfg.member_policies
                .retain(|p| !(p.node_id == nid && p.name == uname));
            if trust_multi_exit || !normalized.is_empty() {
                cfg.member_policies.push(MemberPolicy {
                    node_id: nid,
                    name: uname,
                    trust_multi_exit,
                    trusted_cidrs: normalized,
                    updated_at: now_sec,
                });
            }
        })
        .await
        .map_err(|e| CoreError::new("CONFIG_ERR", e, None))
    }

    pub async fn unbind_primary_vps(&self) -> Result<AppConfig, CoreError> {
        let saved = update_config_async(clear_primary_binding)
            .await
            .map_err(|e| CoreError::new("CONFIG_ERR", e, None))?;
        self.ssh.reset_node(MAIN_VPS_NODE_ID).await;
        Ok(saved)
    }

    pub async fn promote_node_to_primary(&self, node_id: String) -> Result<AppConfig, CoreError> {
        let saved = try_update_config_async(move |cfg| {
            promote_primary_binding(cfg, &node_id).map(|_| ())
        })
        .await
        .map_err(|e| CoreError::new("CONFIG_ERR", e, None))?;
        self.ssh.reset().await;
        Ok(saved)
    }

    fn assess_overview_sharing(
        cfg: &AppConfig,
        node_id: &str,
        overview: &Value,
    ) -> Option<NodeSharingSummary> {
        let members = overview.get("memberLive").and_then(|ml| ml.get("members"))?;
        let now_sec = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let relays = extract_relay_ips(cfg, node_id);
        let assessed = assess_all_members_sharing_with_context(
            node_id,
            &[],
            &[],
            Some(members),
            None,
            now_sec,
            &relays,
            &cfg.member_policies,
            None,
        );
        Some(summarize_node_sharing(&assessed))
    }

    pub async fn fetch_node_history(&self, node_id: &str, hours: u32) -> Result<NodeHistoryResult, CoreError> {
        let hours = if REMOTE_HISTORY_ALLOWED_HOURS.contains(&hours) {
            hours
        } else {
            hours.clamp(1, 168)
        };
        let cfg = load_config_async().await;
        let cache = load_telemetry_cache_async().await;
        let cutoff_ms = now_ms().saturating_sub(u64::from(hours) * 3_600_000);
        let local_samples: Vec<TelemetrySample> = cache
            .nodes
            .get(node_id)
            .map(|n| {
                n.samples
                    .iter()
                    .filter(|s| s.time >= cutoff_ms)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let mut storage_health = cache
            .nodes
            .get(node_id)
            .and_then(|n| n.storage_health.clone());

        let is_nat = node_id != MAIN_VPS_NODE_ID
            && cfg.nat_nodes.iter().any(|n| n.id == node_id && n.node_role != "vps");
        let remote_fetch: Result<(Vec<TelemetrySample>, Option<Value>), CoreError> = if is_nat {
            let n = Self::find_nat_node(&cfg, node_id)?;
            fetch_alpine_metrics_history(n, &cfg.key_path, hours)
                .await
                .map(|vals| {
                    let parsed = vals
                        .into_iter()
                        .filter_map(|v| serde_json::from_value::<TelemetrySample>(v).ok())
                        .collect();
                    (parsed, None)
                })
        } else {
            let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
            match self
                .ssh
                .call_target(&target, "history", json!({ "hours": hours }), SSH_DEFAULT_CALL_TIMEOUT_MS)
                .await
            {
                Ok((val, _)) => {
                    let parsed = val
                        .get("samples")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| serde_json::from_value::<TelemetrySample>(v.clone()).ok())
                                .collect()
                        })
                        .unwrap_or_default();
                    let sh = val.get("storageHealth").cloned();
                    Ok((parsed, sh))
                }
                Err(e) if e.code == "NO_PYTHON3" => {
                    let n = Self::vps_as_nat_view(&cfg, node_id)?;
                    fetch_alpine_metrics_history(&n, &cfg.key_path, hours)
                        .await
                        .map(|vals| {
                            let parsed = vals
                                .into_iter()
                                .filter_map(|v| serde_json::from_value::<TelemetrySample>(v).ok())
                                .collect();
                            (parsed, None)
                        })
                }
                Err(e) => Err(e),
            }
        };

        let (source, samples) = match remote_fetch {
            Ok((remote_samples, remote_sh)) => {
                if remote_sh.is_some() {
                    storage_health = remote_sh;
                }
                if remote_samples.is_empty() {
                    ("local".to_string(), merge_samples(&[], &local_samples, TELEMETRY_LOCAL_MAX_SAMPLES))
                } else if local_samples.is_empty() {
                    ("remote".to_string(), merge_samples(&[], &remote_samples, TELEMETRY_LOCAL_MAX_SAMPLES))
                } else {
                    (
                        "merged".to_string(),
                        merge_samples(&remote_samples, &local_samples, TELEMETRY_LOCAL_MAX_SAMPLES),
                    )
                }
            }
            Err(_) => ("local".to_string(), local_samples),
        };

        Ok(NodeHistoryResult {
            node_id: node_id.to_string(),
            hours,
            source,
            samples,
            storage_health,
            local_cache_bytes: cache.cache_bytes,
        })
    }

    pub async fn probe_node_capabilities(&self, node_id: &str) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        if node_id == MAIN_VPS_NODE_ID {
            return probe_vps_capabilities_ssh(&cfg).await;
        }
        let n = Self::find_nat_node(&cfg, node_id)?;
        probe_node_capabilities_ssh(n, &cfg.key_path).await
    }

    pub async fn preflight_setup_node(&self, node_id: &str) -> Result<PreflightReport, CoreError> {
        let cfg = load_config_async().await;
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        provision::preflight_machine(&target).await
    }

    pub async fn install_singbox_node(&self, node_id: &str, req: InstallSingboxRequest) -> Result<InstallReport, CoreError> {
        let cfg = load_config_async().await;
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        provision::install_singbox_official(&target, &req).await
    }

    pub async fn verify_domain_dns(
        &self,
        domain: &str,
        expected_ip: &str,
        require_gray_cloud: bool,
        check_ports: &[u16],
    ) -> Result<DnsVerifyReport, CoreError> {
        dns_check::verify_domain_dns(domain, expected_ip, require_gray_cloud, check_ports).await
    }

    pub async fn probe_ssh_quick_fill(&self, target: &SshTarget) -> Result<Value, CoreError> {
        probe_ssh_target_quick_fill(target).await
    }

    pub fn launch_ssh_wizard(&self, target: &SshTarget) -> Result<Value, CoreError> {
        launch_ssh_key_wizard(target)
    }

    pub async fn check_vps_ip(&self, node_id: &str) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        let (res, _) = self.ssh.call_target(&target, "ipcheck", json!({}), SSH_DEFAULT_CALL_TIMEOUT_MS).await?;
        Ok(res)
    }

    pub async fn tcp_ping_host(&self, host: &str, port: u16) -> Result<Value, CoreError> {
        tcp_ping(host, port).await
    }

    // ---------- sing-box 引擎、协议与用户 ----------
    pub async fn get_singbox_config(&self, node_id: &str) -> Result<Value, CoreError> {
        self.get_singbox_config_with_options(node_id, true).await
    }

    pub async fn get_singbox_config_with_options(&self, node_id: &str, include_raw: bool) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        Self::fetch_node_config(&self.ssh, &self.diagnostics, &cfg, node_id, include_raw).await
    }

    async fn fetch_node_config(
        ssh: &PersistentSshClient,
        diagnostics: &diagnostics::DiagnosticsState,
        cfg: &AppConfig,
        node_id: &str,
        include_raw: bool,
    ) -> Result<Value, CoreError> {
        let mut value = if node_id != MAIN_VPS_NODE_ID && cfg.nat_nodes.iter().any(|node| node.id == node_id && node.node_role != "vps") {
            let node = Self::find_nat_node(cfg, node_id)?;
            fetch_alpine_config(node, &cfg.key_path).await?
        } else {
            let (target, ..) = Self::resolve_vps_target(cfg, node_id)?;
            match ssh.call_target(&target, "sb_config", json!({"includeRaw":include_raw}), SSH_DEFAULT_CALL_TIMEOUT_MS).await {
                Ok((value, _)) => value,
                Err(error) if error.code == "NO_PYTHON3" => {
                    let node = Self::vps_as_nat_view(cfg, node_id)?;
                    fetch_alpine_config(&node, &cfg.key_path).await?
                }
                Err(error) => return Err(error),
            }
        };
        if !include_raw {
            value["rawJson"] = json!("");
        }
        if let Ok((target, ..)) = Self::resolve_vps_target(cfg, node_id) {
            let binding = diagnostics::binding_key(&target, cfg, node_id);
            diagnostics.bind(node_id, &binding).await;
            diagnostics.remember_port(&binding, &value).await;
        }
        Ok(value)
    }

    pub async fn mutate_node_inbound(&self, node_id: &str, req: InboundMutateInput) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        let is_nat = node_id != MAIN_VPS_NODE_ID && cfg.nat_nodes.iter().any(|n| n.id == node_id && n.node_role != "vps");
        let (res, pub_key_opt) = if is_nat {
            let n = Self::find_nat_node(&cfg, node_id)?;
            mutate_alpine_inbound(n, &cfg.key_path, &req).await?
        } else {
            let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
            let params = serde_json::to_value(&req).unwrap_or_else(|_| json!({}));
            match self.ssh.call_target(&target, "sb_inbound", params, INBOUND_APPLY_TIMEOUT_MS).await {
                Ok((v, _)) => {
                    let pk = v.get("publicKey").and_then(Value::as_str).map(String::from);
                    (v, pk)
                }
                Err(e) if e.code == "NO_PYTHON3" => {
                    let n = Self::vps_as_nat_view(&cfg, node_id)?;
                    mutate_alpine_inbound(&n, &cfg.key_path, &req).await?
                }
                Err(e) => return Err(e),
            }
        };

        // 若新建入站产生了 Reality 公钥或设置向导端口，同步回写本机节点元数据
        if req.setup || pub_key_opt.as_deref().is_some_and(|s| !s.is_empty()) {
            let nid = node_id.to_string();
            let port = req.port.unwrap_or(0);
            let pbk = pub_key_opt.unwrap_or_default();
            let _ = update_config_async(move |c| {
                if nid == MAIN_VPS_NODE_ID {
                    if port > 0 { c.service_port = port; }
                    if !pbk.is_empty() { c.reality_public_key = pbk; }
                } else if let Some(n) = c.nat_nodes.iter_mut().find(|x| x.id == nid) {
                    if port > 0 { n.service_port = port; }
                    if !pbk.is_empty() { n.reality_public_key = pbk; }
                }
            })
            .await;
        }
        Ok(res)
    }

    pub async fn restore_singbox_backup(&self, node_id: &str, backup: &str) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        if node_id != MAIN_VPS_NODE_ID && cfg.nat_nodes.iter().any(|n| n.id == node_id && n.node_role != "vps") {
            let n = Self::find_nat_node(&cfg, node_id)?;
            return restore_alpine_backup(n, &cfg.key_path, backup).await;
        }
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        let (v, _) = self.ssh.call_target(&target, "sb_inbound", json!({ "op": "restore", "backup": backup }), SSH_MUTATE_CALL_TIMEOUT_MS).await?;
        Ok(v)
    }

    pub async fn toggle_antichina(&self, node_id: &str, enable: bool) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        ensure_antichina_supported(&cfg, node_id)?;
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        match self.ssh.call_target(&target, "mutate", json!({ "action": "toggle_antichina", "enable": enable }), SSH_MUTATE_CALL_TIMEOUT_MS).await {
            Ok((value, _)) => Ok(value),
            Err(error) if error.code == "NO_PYTHON3" => Err(antichina_unsupported_error()),
            Err(error) => Err(error),
        }
    }

    pub async fn inspect_server_tuning_node(
        &self,
        node_id: &str,
        role: Option<String>,
    ) -> Result<ServerTuningInspection, CoreError> {
        let cfg = load_config_async().await;
        let resolved_role = resolve_server_tuning_role(&cfg, node_id, role.as_deref())?;
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        let value = match self
            .ssh
            .call_target(
                &target,
                "server_tuning_inspect",
                json!({ "role": resolved_role }),
                SERVER_TUNING_RPC_TIMEOUT_MS,
            )
            .await
        {
            Ok((value, _)) => value,
            Err(error) if error.code == "NO_PYTHON3" => return Err(server_tuning_unsupported_error()),
            Err(error) => return Err(error),
        };
        serde_json::from_value(value)
            .map_err(|e| CoreError::validation(format!("服务端基线体检响应无效：{e}")))
    }

    pub async fn apply_server_tuning_node(
        &self,
        node_id: &str,
        req: ServerTuningApplyRequest,
    ) -> Result<ServerTuningApplyResult, CoreError> {
        let cfg = load_config_async().await;
        let resolved_role = resolve_server_tuning_role(&cfg, node_id, req.role.as_deref())?;
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        let value = match self
            .ssh
            .call_target(
                &target,
                "server_tuning_apply",
                json!({
                    "role": resolved_role,
                    "enableIpv6PrivacyToken": req.enable_ipv6_privacy_token,
                    "disableLinkLocalIpv6": req.disable_link_local_ipv6,
                }),
                SERVER_TUNING_RPC_TIMEOUT_MS,
            )
            .await
        {
            Ok((value, _)) => value,
            Err(error) if error.code == "NO_PYTHON3" => return Err(server_tuning_unsupported_error()),
            Err(error) => return Err(error),
        };
        serde_json::from_value(value)
            .map_err(|e| CoreError::validation(format!("服务端基线应用响应无效：{e}")))
    }

    pub async fn run_service_action(&self, node_id: &str, action: &str) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        if node_id != MAIN_VPS_NODE_ID && cfg.nat_nodes.iter().any(|n| n.id == node_id && n.node_role != "vps") {
            let n = Self::find_nat_node(&cfg, node_id)?;
            return run_alpine_service_action(n, &cfg.key_path, action).await;
        }
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        let (v, _) = self.ssh.call_target(&target, "service", json!({ "action": action }), SSH_MUTATE_CALL_TIMEOUT_MS).await?;
        Ok(v)
    }

    pub async fn mutate_vps_user(&self, node_id: &str, op: &str, name: &str, uuid_opt: Option<&str>, flow: Option<&str>, new_name: Option<&str>) -> Result<Value, CoreError> {
        let re = MEMBER_NAME_RE.get_or_init(|| Regex::new(MEMBER_NAME_PATTERN).expect("member re"));
        if !re.is_match(name) || new_name.is_some_and(|candidate| !re.is_match(candidate)) {
            return Err(CoreError::validation("成员名仅允许 1–24 位中英文、数字、下划线或短横线"));
        }
        let cfg = load_config_async().await;
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        let action = match op {
            "add" => "add_user",
            "pause" => "pause_user",
            "resume" => "resume_user",
            "delete" => "delete_user",
            "edit" => "edit_user",
            _ => return Err(CoreError::validation("不支持的成员操作")),
        };
        let mut params = json!({ "action": action, "name": name });
        if let Some(u) = uuid_opt { params["uuid"] = json!(u); }
        if op == "add" && uuid_opt.is_none() { params["uuid"] = json!(Uuid::new_v4().to_string()); }
        if let Some(f) = flow { params["flow"] = json!(f); }
        if let Some(nn) = new_name { params["newName"] = json!(nn); }
        let (v, _) = self.ssh.call_target(&target, "mutate", params, SSH_MUTATE_CALL_TIMEOUT_MS).await?;
        Ok(v)
    }

    pub async fn scan_all_nodes_users(&self) -> Result<Vec<NodeUsersScanResult>, CoreError> {
        let cfg = Arc::new(load_config_async().await);
        let nodes = scan_nodes(&cfg);
        let ssh = self.ssh.clone();
        let diagnostics = self.diagnostics.clone();
        Ok(scan_nodes_with(nodes, move |node_id| {
            let cfg = cfg.clone();
            let ssh = ssh.clone();
            let diagnostics = diagnostics.clone();
            async move {
                Self::fetch_node_config(&ssh, &diagnostics, &cfg, &node_id, false).await
            }
        }).await)
    }

    // ---------- 审计、日志、双跳诊断 ----------
    pub async fn get_audit(&self, node_id: &str) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        if node_id != MAIN_VPS_NODE_ID && cfg.nat_nodes.iter().any(|n| n.id == node_id && n.node_role != "vps") {
            let n = Self::find_nat_node(&cfg, node_id)?;
            return fetch_alpine_audit(n, &cfg.key_path).await;
        }
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        match self.ssh.call_target(&target, "audit", json!({}), SSH_DEFAULT_CALL_TIMEOUT_MS).await {
            Ok((v, _)) => Ok(v),
            Err(e) if e.code == "NO_PYTHON3" => {
                let n = Self::vps_as_nat_view(&cfg, node_id)?;
                fetch_alpine_audit(&n, &cfg.key_path).await
            }
            Err(e) => Err(e),
        }
    }

    pub async fn configure_audit(&self, node_id: &str, enable: bool) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        if node_id != MAIN_VPS_NODE_ID && cfg.nat_nodes.iter().any(|n| n.id == node_id && n.node_role != "vps") {
            let n = Self::find_nat_node(&cfg, node_id)?;
            return configure_alpine_audit(n, &cfg.key_path, enable).await;
        }
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        let (v, _) = self.ssh.call_target(&target, "mutate", json!({ "action": "configure_audit", "enable": enable }), SSH_MUTATE_CALL_TIMEOUT_MS).await?;
        Ok(v)
    }

    pub async fn close_vps_conn(&self, node_id: &str, conn_id: &str) -> Result<Value, CoreError> {
        let cid = conn_id.trim();
        if cid.is_empty()
            || cid == AUDIT_GLOBAL_SENTINEL
            || cid.contains(['/', '\\', '?', '#', ' '])
        {
            return Err(CoreError::validation("连接 ID 无效或不允许通配断开"));
        }
        let cfg = load_config_async().await;
        if node_id != MAIN_VPS_NODE_ID && cfg.nat_nodes.iter().any(|n| n.id == node_id && n.node_role != "vps") {
            let n = Self::find_nat_node(&cfg, node_id)?;
            return close_alpine_conn(n, &cfg.key_path, cid).await;
        }
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        match self.ssh.call_target(&target, "close_conn", json!({ "id": cid }), SSH_DEFAULT_CALL_TIMEOUT_MS).await {
            Ok((v, _)) => Ok(v),
            Err(e) if e.code == "NO_PYTHON3" => {
                let n = Self::vps_as_nat_view(&cfg, node_id)?;
                close_alpine_conn(&n, &cfg.key_path, cid).await
            }
            Err(e) => Err(e),
        }
    }

    /// 服务端全量筛选并逐 ID 精准断开单个成员的全部活动连接（消除 200/150 截断漏踢，绝不触碰整机通配）
    pub async fn kill_member_connections(
        &self,
        node_id: &str,
        member: &str,
        conn_ids: Option<Vec<String>>,
    ) -> Result<Value, CoreError> {
        let uname = member.trim();
        if uname.is_empty() || uname == AUDIT_GLOBAL_SENTINEL {
            return Err(CoreError::validation("必须指定单个有效成员名"));
        }
        let cfg = load_config_async().await;
        if node_id != MAIN_VPS_NODE_ID && cfg.nat_nodes.iter().any(|n| n.id == node_id && n.node_role != "vps") {
            let n = Self::find_nat_node(&cfg, node_id)?;
            return close_alpine_member_conns(n, &cfg.key_path, uname).await;
        }
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        let params = json!({
            "username": uname,
            "connIds": conn_ids
        });
        match self
            .ssh
            .call_target(&target, "kill_member_connections", params, SSH_MUTATE_CALL_TIMEOUT_MS)
            .await
        {
            Ok((v, _)) => Ok(v),
            Err(e) if e.code == "NO_PYTHON3" => {
                let n = Self::vps_as_nat_view(&cfg, node_id)?;
                close_alpine_member_conns(&n, &cfg.key_path, uname).await
            }
            Err(e) => Err(e),
        }
    }

    pub async fn get_local_link_latency(
        &self, node_id: &str, include_tcp: Option<bool>,
    ) -> Result<LocalLinkLatency, CoreError> {
        self.get_local_link_latency_with_options(node_id, include_tcp, false).await
    }

    pub async fn get_local_link_latency_with_options(
        &self, node_id: &str, include_tcp: Option<bool>, force_refresh: bool,
    ) -> Result<LocalLinkLatency, CoreError> {
        let cfg = load_config_async().await;
        let node = Self::vps_as_nat_view(&cfg, node_id)?;
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        let binding = diagnostics::binding_key(&target, &cfg, node_id);
        self.diagnostics.bind(node_id, &binding).await;
        if force_refresh { self.diagnostics.invalidate().await; }
        let ssh = async {
            let target = &target;
            let sample = |index| async move {
                tokio::time::sleep(Duration::from_millis(nodedeck_domain::constants::LINK_SAMPLE_STAGGER_MS * index)).await;
                self.ssh.ping_active(target, SSH_DEFAULT_CALL_TIMEOUT_MS).await.map(|value| value as f64)
            };
            let (first, second, third) = tokio::join!(sample(0), sample(1), sample(2));
            diagnostics::successful_median([first, second, third])
        };
        let generation = cache_generation();
        let tcp = async {
            if !include_tcp.unwrap_or(cfg.monitoring.tcp_handshake_probe) {
                return (None, None, 0);
            }
            let port = self.diagnostics.service_port(&binding, node.service_port).await;
            match diagnostics::direct_latency(&self.diagnostics, &node.public_ip, port).await {
                Ok((ms, samples)) => {
                    let id = node_id.to_owned();
                    let _ = tokio::task::spawn_blocking(move || {
                        crate::telemetry_store::record_direct_latency(&id, ms, generation);
                    }).await;
                    (Some(ms), None, samples)
                }
                Err(note) => (None, Some(note.to_owned()), 0),
            }
        };
        let ((ssh_rtt_ms, ssh_samples), (tcp_handshake_ms, direct_note, tcp_samples)) = tokio::join!(ssh, tcp);
        Ok(LocalLinkLatency {
            node_id: node_id.into(), ssh_rtt_ms, tcp_handshake_ms, ssh_samples, tcp_samples,
            direct_bypass_verified: tcp_handshake_ms.is_some(), direct_note,
            measured_at_sec: Some(now_ms() / 1000),
        })
    }

    pub async fn prune_remote_history(&self, node_id: &str, scope: &str) -> Result<PruneRemoteResult, CoreError> {
        let action = match scope {
            "metrics" => "prune_metrics",
            "probes" => "prune_probes",
            "all" => "purge_history",
            _ => return Err(CoreError::validation("无效的历史清理范围")),
        };
        let result = self.manage_node_ledger(node_id, action, None, None, None).await?;
        serde_json::from_value(result).map_err(|e| CoreError::new("PRUNE_RESPONSE", e.to_string(), None))
    }

    pub async fn sync_node_cycle_traffic(
        &self,
        input: CycleTrafficSyncInput,
    ) -> Result<CycleTrafficSyncResult, CoreError> {
        let tz_offset = input.validate()?;
        let cfg = load_config_async().await;
        if input.node_id != MAIN_VPS_NODE_ID
            && cfg
                .nat_nodes
                .iter()
                .any(|n| n.id == input.node_id && n.node_role != "vps")
        {
            return Err(CoreError::new(
                "UNSUPPORTED_OPERATION",
                "当前节点使用 Alpine/无 Python 适配器，暂不支持远端 v3 账期流量校准",
                None,
            ));
        }
        let (target, ..) = Self::resolve_vps_target(&cfg, &input.node_id)?;
        let params = json!({
            "resetDay": input.reset_day,
            "tzOffsetMin": tz_offset,
            "rxBytes": input.rx_bytes,
            "txBytes": input.tx_bytes,
        });
        let (value, _) = match self
            .ssh
            .call_target(&target, "cycle_traffic_apply", params, SSH_MUTATE_CALL_TIMEOUT_MS)
            .await
        {
            Ok(pair) => pair,
            Err(e) if e.code == "NO_PYTHON3" => {
                return Err(CoreError::new(
                    "UNSUPPORTED_OPERATION",
                    "当前节点未安装 Python 3，暂不支持远端 v3 账期流量校准",
                    Some(e.error),
                ));
            }
            Err(e) => return Err(e),
        };
        serde_json::from_value(value).map_err(|e| CoreError::new("CYCLE_RESPONSE", e.to_string(), None))
    }

    pub async fn manage_node_ledger(
        &self,
        node_id: &str,
        action: &str,
        username: Option<&str>,
        scope: Option<&str>,
        retention_days: Option<u32>,
    ) -> Result<Value, CoreError> {
        let generation = cache_generation();
        let value = self.send_ledger_action(node_id, action, username, scope, retention_days).await?;
        if matches!(action, "prune_metrics" | "prune_probes" | "purge_history" | "clear_ip_history" | "set_policy") {
            self.probe.clear_node_caches(Some(node_id)).await;
        }
        if let Some(health) = value.get("storageHealth").cloned() {
            let id = node_id.to_owned();
            tokio::task::spawn_blocking(move || update_storage_health(&id, &health, generation)).await
                .map_err(|e| CoreError::new("CACHE_ERR", e.to_string(), None))?;
        }
        Ok(value)
    }

    async fn send_ledger_action(
        &self,
        node_id: &str,
        action: &str,
        username: Option<&str>,
        scope: Option<&str>,
        retention_days: Option<u32>,
    ) -> Result<Value, CoreError> {
        if action == "set_policy" {
            let days = retention_days.unwrap_or(0);
            if !REMOTE_HISTORY_ALLOWED_RETENTION_DAYS.contains(&days) {
                return Err(CoreError::validation("保留天数仅支持 1/3/7/14/30 天"));
            }
        }
        let cfg = load_config_async().await;
        if node_id != MAIN_VPS_NODE_ID && cfg.nat_nodes.iter().any(|n| n.id == node_id && n.node_role != "vps") {
            let n = Self::find_nat_node(&cfg, node_id)?;
            return manage_alpine_ledger(n, &cfg.key_path, action, username, scope, retention_days).await;
        }
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        let params = json!({
            "action": action,
            "username": username,
            "scope": scope,
            "retentionDays": retention_days
        });
        match self.ssh.call_target(&target, "ledger_manage", params, SSH_MUTATE_CALL_TIMEOUT_MS).await {
            Ok((v, _)) => Ok(v),
            Err(e) if e.code == "NO_PYTHON3" => {
                let n = Self::vps_as_nat_view(&cfg, node_id)?;
                manage_alpine_ledger(&n, &cfg.key_path, action, username, scope, retention_days).await
            }
            Err(e) => Err(e),
        }
    }

    pub async fn probe_hop_latency(&self, from_node_id: &str, to_node_id: &str) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        let (from_target, ..) = Self::resolve_vps_target(&cfg, from_node_id)?;
        let (dst_host, dst_port) = if to_node_id == MAIN_VPS_NODE_ID {
            (cfg.host.clone(), if cfg.service_port > 0 { cfg.service_port } else { DEFAULT_SERVICE_PORT })
        } else {
            let n = Self::find_nat_node(&cfg, to_node_id)?;
            (n.public_ip.clone(), if n.service_port > 0 { n.service_port } else { DEFAULT_SERVICE_PORT })
        };
        let (v, _) = self
            .ssh
            .call_target(
                &from_target,
                "probe_tcp_hop",
                json!({ "host": dst_host, "port": dst_port, "count": HOP_PROBE_SAMPLE_COUNT }),
                HOP_PROBE_TIMEOUT_MS,
            )
            .await?;
        Ok(v)
    }

    pub async fn get_logs(&self, node_id: &str, lines: u64) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        if node_id != MAIN_VPS_NODE_ID && cfg.nat_nodes.iter().any(|n| n.id == node_id && n.node_role != "vps") {
            let n = Self::find_nat_node(&cfg, node_id)?;
            return fetch_alpine_logs(n, &cfg.key_path, lines).await;
        }
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        match self.ssh.call_target(&target, "logs", json!({ "lines": lines.clamp(20, 400) }), SSH_DEFAULT_CALL_TIMEOUT_MS).await {
            Ok((v, _)) => Ok(v),
            Err(e) if e.code == "NO_PYTHON3" => {
                let n = Self::vps_as_nat_view(&cfg, node_id)?;
                fetch_alpine_logs(&n, &cfg.key_path, lines).await
            }
            Err(e) => Err(e),
        }
    }

    // ---------- NAT 多出口 ----------
    pub async fn get_nat_exit_status(&self, node_id: &str) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        let n = Self::find_nat_node(&cfg, node_id)?;
        let (val, snap) = fetch_nat_exit_status(n, &cfg.key_path).await?;
        if let Some(s) = snap {
            let nid = node_id.to_string();
            let _ = update_config_async(move |c| {
                if let Some(node) = c.nat_nodes.iter_mut().find(|x| x.id == nid) {
                    node.traffic_snapshot = Some(s);
                }
            })
            .await;
        }
        Ok(val)
    }

    pub async fn get_nat_exit_latency(&self, node_id: &str) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        let n = Self::find_nat_node(&cfg, node_id)?;
        fetch_nat_exit_latency(n, &cfg.key_path).await
    }

    pub async fn switch_nat_exit(&self, node_id: &str, code: &str) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        let n = Self::find_nat_node(&cfg, node_id)?;
        let (val, snap) = switch_nat_exit(n, &cfg.key_path, code).await?;
        if let Some(s) = snap {
            let nid = node_id.to_string();
            let _ = update_config_async(move |c| {
                if let Some(node) = c.nat_nodes.iter_mut().find(|x| x.id == nid) {
                    node.traffic_snapshot = Some(s);
                }
            })
            .await;
        }
        Ok(val)
    }

    pub async fn run_nat_exit_diag(&self, node_id: &str) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        let n = Self::find_nat_node(&cfg, node_id)?;
        run_nat_exit_diagnostics(n, &cfg.key_path).await
    }

    // ---------- 本机 Mihomo ----------
    pub async fn get_mihomo_status(&self) -> Value {
        let cfg = load_config_async().await;
        self.mihomo.get_status(&cfg).await
    }

    pub async fn probe_connectivity(&self) -> Value {
        self.mihomo.probe_connectivity().await
    }

    pub async fn set_mihomo_mode(&self, mode: &str) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        self.mihomo.set_mode(&cfg, mode).await.map_err(|e| CoreError::new("MIHOMO_ERR", e, None))
    }

    pub async fn select_mihomo_node(&self, group: &str, node: &str) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        self.mihomo.select_node(&cfg, group, node).await.map_err(|e| CoreError::new("MIHOMO_ERR", e, None))
    }

    pub async fn test_mihomo_delay(&self, node: &str, test_url: Option<&str>, timeout_ms: Option<u64>) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        self.mihomo.test_delay(&cfg, node, test_url, timeout_ms).await.map_err(|e| CoreError::new("MIHOMO_ERR", e, None))
    }

    pub async fn test_mihomo_group_delay(&self, group: &str, test_url: Option<&str>, timeout_ms: Option<u64>) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        self.mihomo.test_group_delays(&cfg, group, test_url, timeout_ms).await.map_err(|e| CoreError::new("MIHOMO_ERR", e, None))
    }

    pub async fn get_mihomo_rules(&self) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        self.mihomo.get_rules(&cfg).await.map_err(|e| CoreError::new("MIHOMO_ERR", e, None))
    }

    pub async fn close_mihomo_conn(&self, conn_id: &str) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        self.mihomo.close_connection(&cfg, conn_id).await.map_err(|e| CoreError::new("MIHOMO_ERR", e, None))
    }

    // ---------- 账号、订阅与外部链接 ----------
    pub fn open_account_browser(&self, profile_id: &str, url: &str) -> Result<Value, CoreError> {
        open_isolated_browser(profile_id, url)
    }

    pub fn clear_account_session(&self, profile_id: &str) -> Result<Value, CoreError> {
        clear_isolated_session(profile_id)
    }

    pub async fn sync_subscription_traffic(&self, sub_url: &str, use_proxy: bool) -> Result<(TrafficSnapshot, bool), CoreError> {
        let proxy = if use_proxy {
            Some(format!("http://127.0.0.1:{DEFAULT_MIHOMO_MIXED_PORT}"))
        } else {
            None
        };
        fetch_subscription_snapshot(sub_url, proxy.as_deref()).await
    }

    pub fn open_external_url(&self, url: &str) -> Result<(), CoreError> {
        let parsed = validate_http_url(url)?;
        open::that(parsed.as_str()).map_err(|e| CoreError::new("OPEN_ERR", format!("打开系统浏览器失败: {e}"), None))
    }

    // ---------- 远端 sing-box 加密隧道 ----------
    pub async fn open_remote_panel(&self, node_id: &str) -> Result<TunnelInfo, CoreError> {
        let cfg = load_config_async().await;
        let (ssh_host, ssh_port, ssh_user, ssh_key_path, node_name, info) = if node_id == MAIN_VPS_NODE_ID {
            let (target, name, ..) = Self::resolve_vps_target(&cfg, node_id)?;
            let (info, _) = self.ssh.call_target(&target, "clash_info", json!({}), SSH_DEFAULT_CALL_TIMEOUT_MS).await?;
            (target.host, target.ssh_port, target.user, target.key_path, name, info)
        } else {
            let n = Self::find_nat_node(&cfg, node_id)?;
            let key = if n.ssh_key_path.trim().is_empty() { cfg.key_path.clone() } else { n.ssh_key_path.clone() };
            let info = if n.node_role == "vps" {
                let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
                self.ssh.call_target(&target, "clash_info", json!({}), SSH_DEFAULT_CALL_TIMEOUT_MS).await.map(|(v, _)| v)?
            } else {
                let (ctrl, sec) = fetch_alpine_clash_info(n, &cfg.key_path).await?;
                json!({ "controller": ctrl, "secret": sec })
            };
            (n.public_ip.clone(), n.ssh_port, n.ssh_user.clone(), key, n.name.clone(), info)
        };
        let controller = info.get("controller").and_then(Value::as_str).unwrap_or("").to_string();
        let secret = info.get("secret").and_then(Value::as_str).unwrap_or("").to_string();
        if controller.is_empty() {
            return Err(CoreError::validation("远端节点尚未开启 clash_api，请先在审计页一键开启"));
        }
        self.tunnels
            .ensure_tunnel(TunnelTarget {
                node_id: node_id.into(),
                node_name,
                ssh_host,
                ssh_port,
                ssh_user,
                ssh_key_path,
                remote_controller: controller,
                secret,
            })
            .await
    }

    pub async fn poll_remote_panel(&self, node_id: &str, include_rules: bool) -> Result<Value, CoreError> {
        self.tunnels.poll_panel(node_id, include_rules).await
    }

    pub async fn close_remote_panel(&self, node_id: &str) {
        self.tunnels.close_node(node_id).await;
    }

    pub async fn close_remote_panel_conn(&self, node_id: &str, conn_id: &str) -> Result<Value, CoreError> {
        self.tunnels.close_panel_conn(node_id, conn_id).await
    }

    // ---------- 交互式 SSH 终端 ----------
    pub async fn open_pty(&self, node_id: &str, cols: u16, rows: u16) -> Result<(PtySessionInfo, mpsc::Receiver<PtyEvent>), CoreError> {
        let cfg = load_config_async().await;
        let target = if node_id == MAIN_VPS_NODE_ID {
            PtyTarget {
                node_id: MAIN_VPS_NODE_ID.into(),
                node_name: cfg.name.clone(),
                host: cfg.host.clone(),
                port: cfg.ssh_port,
                user: cfg.user.clone(),
                key_path: cfg.key_path.clone(),
            }
        } else {
            let n = Self::find_nat_node(&cfg, node_id)?;
            PtyTarget {
                node_id: n.id.clone(),
                node_name: n.name.clone(),
                host: n.public_ip.clone(),
                port: n.ssh_port,
                user: n.ssh_user.clone(),
                key_path: if n.ssh_key_path.trim().is_empty() { cfg.key_path.clone() } else { n.ssh_key_path.clone() },
            }
        };
        self.terminal.open_session(target, cols, rows)
    }

    // ---------- 导出文件落盘 ----------
    pub fn save_export_file(&self, filename: &str, content: &str) -> Result<PathBuf, CoreError> {
        save_export_in(&exports_root_dir(), filename, content)
    }

    pub fn save_export_batch(
        &self,
        items: Vec<nodedeck_domain::client_export::ExportBatchItem>,
    ) -> Result<Vec<nodedeck_domain::client_export::ExportBatchResult>, CoreError> {
        Ok(nodedeck_domain::client_export::save_export_batch(items, |name, content| {
            self.save_export_file(name, content)
        }))
    }

    pub fn open_export_folder(&self) -> Result<(), CoreError> {
        let dir = exports_root_dir();
        let _ = std::fs::create_dir_all(&dir);
        open::that(&dir).map_err(|e| CoreError::new("OPEN_ERR", format!("打开导出目录失败: {e}"), None))
    }

    // ---------- v3 遥测缝合、三网探针、3 秒试测与嵌入式批量部署 ----------
    pub async fn fetch_stitched_history(&self, query: TelemetryQuery) -> Result<TelemetryFrame, CoreError> {
        self.probe.fetch_stitched_history(query).await
    }

    pub async fn fetch_probe_history(&self, query: TelemetryQuery) -> Result<ProbeFrame, CoreError> {
        self.probe.fetch_probe_history(query).await
    }

    pub async fn fetch_fleet_probe_summary(&self, node_ids: Vec<String>, mode: &str) -> Result<Vec<FleetPill>, CoreError> {
        self.probe.fetch_fleet_probe_summary(node_ids, mode).await
    }

    pub async fn get_probe_targets(&self, node_id: &str, refresh: bool) -> Result<TargetSnapshot, CoreError> {
        self.probe.get_probe_targets(node_id, refresh).await
    }

    pub async fn save_probe_targets(&self, req: SaveTargetsInput) -> Result<SaveTargetsResult, CoreError> {
        self.probe.save_probe_targets(req).await
    }

    pub async fn run_probe_trial_fleet(&self, req: TrialInput) -> Result<Vec<TrialResult>, CoreError> {
        self.probe.run_probe_trial_fleet(req).await
    }

    pub async fn run_fleet_packet_loss_test(
        &self,
        carrier: Carrier,
        count: u8,
    ) -> Result<FleetPacketLossReport, CoreError> {
        diagnostics::run_fleet_packet_loss_test(self, carrier, count).await
    }

    pub async fn run_probe_now(&self, req: TrialInput) -> Result<TrialResult, CoreError> {
        self.probe.run_probe_now(req).await
    }

    pub async fn cancel_probe_trial(&self, client_request_id: &str) -> bool {
        self.probe.cancel_probe_trial(client_request_id).await
    }

    pub async fn plan_agent_deploy(&self, node_ids: Vec<String>, telemetry_only: bool) -> Result<DeployPlan, CoreError> {
        self.probe.plan_agent_deploy(node_ids, telemetry_only).await
    }

    pub async fn deploy_agents_v3(
        &self,
        req: DeployInput,
        on_progress: Option<DeployProgressCallback>,
    ) -> Result<DeployJob, CoreError> {
        self.probe.deploy_agents_v3(req, on_progress).await
    }

    pub async fn get_agent_deploy_job(&self, job_id: &str) -> Result<DeployJob, CoreError> {
        self.probe.get_agent_deploy_job(job_id).await
    }

    pub async fn cancel_agent_deploy(&self, job_id: &str) -> Result<DeployJob, CoreError> {
        self.probe.cancel_agent_deploy(job_id).await
    }

    pub async fn retry_agent_deploy(
        &self,
        job_id: &str,
        node_ids: Vec<String>,
        client_request_id: &str,
        on_progress: Option<DeployProgressCallback>,
    ) -> Result<DeployJob, CoreError> {
        self.probe
            .retry_agent_deploy(job_id, node_ids, client_request_id, on_progress)
            .await
    }

    pub async fn set_telemetry_subscription(
        &self,
        node_id: Option<String>,
        page: String,
        generation: u64,
    ) -> u64 {
        let applied = self.probe.set_telemetry_subscription(node_id.clone(), page.clone(), generation).await;
        if applied == generation {
            self.overview.set_active(node_id, page);
        }
        applied
    }
}

fn prune_export_backups(backup: &std::path::Path, latest: &std::path::Path) -> std::io::Result<()> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(backup)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() || entry.path() == latest {
            continue;
        }
        let name = entry.file_name();
        let Some((when, rest)) = name.to_str().and_then(|name| name.split_once('-')) else { continue };
        let (Ok(when), Some(id)) = (when.parse::<u64>(), rest.get(..36)) else { continue };
        if rest.as_bytes().get(36) == Some(&b'-') && uuid::Uuid::parse_str(id).is_ok() {
            files.push((when, entry.path()));
        }
    }
    files.sort_unstable();
    let remove = (files.len() + 1).saturating_sub(nodedeck_domain::constants::EXPORT_BACKUP_MAX_FILES);
    for (_, path) in files.into_iter().take(remove) {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

fn save_export_in(dir: &std::path::Path, filename: &str, content: &str) -> Result<PathBuf, CoreError> {
    nodedeck_domain::client_export::validate_export_filename(filename)?;
    static EXPORT_WRITE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = EXPORT_WRITE_LOCK.lock()
        .map_err(|_| CoreError::new("IO_ERR", "导出写入锁不可用", None))?;
    let io_error = |error: std::io::Error| CoreError::new("IO_ERR", format!("写入导出文件失败: {error}"), None);
    std::fs::create_dir_all(dir).map_err(io_error)?;
    let path = dir.join(filename);
    let backup = dir.join("_backup_auto");
    let previous = if path.try_exists().map_err(io_error)? {
        std::fs::create_dir_all(&backup).map_err(io_error)?;
        let copy = backup.join(format!("{}-{}-{filename}", now_ms(), uuid::Uuid::new_v4()));
        std::fs::copy(&path, &copy).map_err(io_error)?;
        Some(copy)
    } else {
        None
    };
    let temporary = dir.join(format!(".export-{}.tmp", uuid::Uuid::new_v4()));
    let result = std::fs::write(&temporary, content).and_then(|_| std::fs::rename(&temporary, &path));
    if let Err(error) = result {
        let _ = std::fs::remove_file(&temporary);
        return Err(io_error(error));
    }
    if let Some(latest) = previous {
        prune_export_backups(&backup, &latest)
            .map_err(|error| CoreError::new("IO_ERR", format!("文件已保存，清理旧备份失败: {error}"), None))?;
    }
    Ok(path)
}

#[cfg(test)]
mod node_scan_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn automatic_backups_preserve_unrelated_files_and_cap_owned_history() {
        let root = std::env::temp_dir().join(format!("nd-batch-{}", uuid::Uuid::new_v4()));
        let backups = root.join("_backup_auto");
        std::fs::create_dir_all(&backups).unwrap();
        let note = backups.join("keep.txt");
        std::fs::write(&note, "fixture").unwrap();
        let limit = nodedeck_domain::constants::EXPORT_BACKUP_MAX_FILES;
        for sequence in 0..=limit + 2 {
            save_export_in(&root, "手机 (测试).yaml", &sequence.to_string()).unwrap();
        }
        let copies: Vec<_> = std::fs::read_dir(&backups).unwrap()
            .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap()).collect();
        assert_eq!(copies.len(), limit + 1);
        assert!(copies.contains(&"fixture".to_owned()));
        assert!(copies.contains(&(limit + 1).to_string()));
        assert_eq!(std::fs::read_to_string(root.join("手机 (测试).yaml")).unwrap(), (limit + 2).to_string());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn node_scan_reports_missing_install_empty_config_and_failure() {
        let cfg = AppConfig::default();
        let node = scan_nodes(&cfg).remove(0);
        assert!(node.is_primary);
        for result in [
            Ok(json!({ "installed": false, "inbounds": [] })),
            Ok(json!({ "installed": true, "inbounds": [] })),
            Ok(json!({ "installed": true })),
            Err(CoreError::new("SSH_ERROR", "node unreachable", None)),
        ] {
            let row = finish_node_scan(node.clone(), result);
            assert!(!row.ok);
            assert!(row.error.is_some_and(|error| !error.is_empty()));
            assert!(row.inbounds.is_empty());
        }
        let row = finish_node_scan(node, Ok(json!({ "inbounds": [{ "tag": "demo" }] })));
        assert!(row.ok);
        assert!(row.error.is_none());
        assert_eq!(row.inbounds.len(), 1);
    }

    #[tokio::test]
    async fn node_scan_is_bounded_concurrent_ordered_and_retains_errors() {
        let cfg = AppConfig {
            nat_nodes: (0..NODE_SCAN_CONCURRENCY * 2).map(|index| NatNodeConfig {
                id: format!("node-{index}"), name: format!("Node {index}"),
                public_ip: "192.0.2.1".into(), ..Default::default()
            }).collect(),
            ..Default::default()
        };
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let rows = scan_nodes_with(scan_nodes(&cfg), {
            let active = active.clone();
            let peak = peak.clone();
            move |id| {
                let active = active.clone();
                let peak = peak.clone();
                async move {
                    let count = active.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(count, Ordering::SeqCst);
                    tokio::task::yield_now().await;
                    active.fetch_sub(1, Ordering::SeqCst);
                    if id == "node-0" { return Err(CoreError::validation("unreachable")); }
                    Ok(json!({ "installed": true, "inbounds": [{ "tag": id }] }))
                }
            }
        }).await;
        assert_eq!(rows.len(), cfg.nat_nodes.len() + 1);
        assert!(!rows[0].ok);
        assert!(rows[0].error.as_deref().unwrap().contains("主机地址"));
        assert_eq!(rows[1].error.as_deref(), Some("unreachable"));
        for (row, node) in rows[1..].iter().zip(&cfg.nat_nodes) {
            assert_eq!(row.node_id, node.id);
        }
        assert!(peak.load(Ordering::SeqCst) > 1);
        assert!(peak.load(Ordering::SeqCst) <= NODE_SCAN_CONCURRENCY);
    }

    #[tokio::test]
    async fn node_scan_retains_panicked_node_as_error() {
        let cfg = AppConfig { host: "192.0.2.1".into(), ..Default::default() };
        let rows = scan_nodes_with(scan_nodes(&cfg), |_| async { panic!("test task failure") }).await;
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].ok);
        assert!(rows[0].error.as_deref().unwrap().contains("节点扫描任务失败"));
    }

    #[test]
    fn alpine_antichina_returns_clear_unsupported_error() {
        let mut cfg = AppConfig::default();
        cfg.nat_nodes.push(NatNodeConfig { id: "nat-demo".into(), node_role: "nat".into(), ..Default::default() });
        let error = ensure_antichina_supported(&cfg, "nat-demo").unwrap_err();
        assert_eq!(error.code, "UNSUPPORTED_OPERATION");
        assert!(error.error.contains("Alpine/无 Python"));
        assert!(ensure_antichina_supported(&cfg, MAIN_VPS_NODE_ID).is_ok());
        cfg.nat_nodes[0].node_role = "vps".into();
        assert!(ensure_antichina_supported(&cfg, "nat-demo").is_ok());
    }

    #[test]
    fn server_tuning_role_guard_blocks_nat_and_monitor_only_nodes() {
        let mut cfg = AppConfig {
            host: "192.0.2.1".into(),
            topology_role: "front".into(),
            ..Default::default()
        };
        assert_eq!(resolve_server_tuning_role(&cfg, MAIN_VPS_NODE_ID, None).unwrap(), "front");
        assert_eq!(
            resolve_server_tuning_role(&cfg, MAIN_VPS_NODE_ID, Some("landing")).unwrap(),
            "landing"
        );
        assert!(resolve_server_tuning_role(&cfg, MAIN_VPS_NODE_ID, Some("invalid")).is_err());

        let mut nat = NatNodeConfig {
            id: "nat-1".into(),
            node_role: "nat".into(),
            topology_role: "landing".into(),
            ..Default::default()
        };
        let mut monitor = NatNodeConfig {
            id: "wg-only".into(),
            node_role: "vps".into(),
            topology_role: "front".into(),
            ..Default::default()
        };
        monitor.engine_profile.engine_hint = "monitor_only".into();
        cfg.nat_nodes.push(nat.clone());
        cfg.nat_nodes.push(monitor);
        assert_eq!(
            resolve_server_tuning_role(&cfg, "nat-1", None).unwrap_err().code,
            "UNSUPPORTED_OPERATION"
        );
        assert_eq!(
            resolve_server_tuning_role(&cfg, "wg-only", None).unwrap_err().code,
            "UNSUPPORTED_OPERATION"
        );
        nat.id = "exit-vps".into();
        nat.node_role = "vps".into();
        cfg.nat_nodes.push(nat);
        assert_eq!(resolve_server_tuning_role(&cfg, "exit-vps", None).unwrap(), "landing");
    }

    #[test]
    fn t2_t3_rate_branches_and_per_node_baselines() {
        let s1 = NetSample {
            iface: "eth0".into(),
            rx_bytes: 1_000,
            tx_bytes: 2_000,
            rx_packets: 10,
            tx_packets: 10,
            rx_drops: 0,
            tx_drops: 0,
            rx_errs: 0,
            tx_errs: 0,
            wg_rx_bytes: None,
            wg_tx_bytes: None,
            monotonic_sec: Some(100.0),
            agent_epoch: Some("session".into()),
            local_instant: Instant::now(),
        };
        let first = compute_net_deltas(None, &s1);
        assert_eq!(first.rx_bps, None);
        assert_eq!(first.tx_bps, None);

        let mut s2 = s1.clone();
        s2.rx_bytes = 11_000;
        s2.tx_bytes = 7_000;
        s2.monotonic_sec = Some(110.0);
        let normal = compute_net_deltas(Some(&s1), &s2);
        assert_eq!(normal.rx_bps, Some(1_000));
        assert_eq!(normal.tx_bps, Some(500));

        let mut s_gap = s1.clone();
        s_gap.rx_bytes = 500_000;
        s_gap.tx_bytes = 500_000;
        s_gap.monotonic_sec = Some(100.0 + TELEMETRY_MAX_RATE_DELTA_SEC + 60.0);
        let gapped = compute_net_deltas(Some(&s1), &s_gap);
        assert_eq!(gapped.rx_bps, None);
        assert_eq!(gapped.tx_bps, None);

        let mut map = HashMap::new();
        advance_baseline(&mut map, "a", s1.clone());
        let mut close = s1.clone();
        close.rx_bytes += 20 * 1024;
        close.monotonic_sec = Some(100.005);
        close.local_instant += Duration::from_secs(1);
        assert_eq!(advance_baseline(&mut map, "a", close).rx_bps, None);
        assert_eq!(map["a"].rx_bytes, 1_000);
        assert_eq!(advance_baseline(&mut map, "b", s2.clone()).tx_bps, None);
        assert_eq!(advance_baseline(&mut map, "a", s2.clone()).rx_bps, Some(1_000));
        s_gap.monotonic_sec = Some(710.0);
        assert_eq!(advance_baseline(&mut map, "a", s_gap.clone()).rx_bps, None);
        assert_eq!(map["a"].rx_bytes, 500_000);
        s_gap.monotonic_sec = Some(711.0);
        s_gap.rx_bytes += 10;
        assert_eq!(advance_baseline(&mut map, "a", s_gap).rx_bps, Some(10));
        s2.agent_epoch = Some("reboot".into());
        assert_eq!(compute_net_deltas(Some(&s1), &s2).rx_bps, None);
        s2.agent_epoch = s1.agent_epoch.clone();
        s2.iface = "eth1".into();
        assert_eq!(compute_net_deltas(Some(&s1), &s2).tx_bps, None);
        s2.iface = s1.iface.clone();
        s2.monotonic_sec = None;
        s2.local_instant += Duration::from_secs(10);
        assert_eq!(compute_net_deltas(Some(&s1), &s2).rx_bps, Some(1_000));
    }
}
