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
use crate::provision::{self, InstallReport, InstallSingboxRequest, PreflightReport};
use crate::ssh_client::{
    launch_ssh_key_wizard, probe_ssh_target_quick_fill, PersistentSshClient, SshTarget,
};
use crate::telemetry_store::{
    clear_telemetry_cache_async, downsample_samples, load_telemetry_cache_async, merge_samples,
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
    REMOTE_HISTORY_ALLOWED_RETENTION_DAYS, SSH_DEFAULT_CALL_TIMEOUT_MS, SSH_MUTATE_CALL_TIMEOUT_MS,
    TELEMETRY_LOCAL_MAX_SAMPLES, TELEMETRY_MAX_RATE_DELTA_SEC,
};
use nodedeck_domain::model::{
    AppConfig, CoreError, ExportPresetConfig, MemberPolicy, NatNodeConfig, ProviderAccountConfig,
    TerminalSnippet, TrafficSnapshot, TrustedCidrEntry,
};
use nodedeck_domain::telemetry_agg::{
    DeployInput, DeployJob, DeployPlan, FleetPill, ProbeFrame, SaveTargetsInput, SaveTargetsResult,
    TargetSnapshot, TelemetryFrame, TelemetryQuery, TrialInput, TrialResult,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use tokio::sync::{mpsc, Mutex};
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeUsersScanResult {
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
        ok: false, error: None, inbounds: Vec::new(),
    }];
    nodes.extend(cfg.nat_nodes.iter().map(|node| NodeUsersScanResult {
        node_id: node.id.clone(), node_name: node.name.clone(),
        node_role: node.node_role.clone(), host: node.public_ip.clone(), is_primary: false,
        ok: false, error: None, inbounds: Vec::new(),
    }));
    nodes
}

pub fn finish_node_scan(mut node: NodeUsersScanResult, result: Result<Value, CoreError>) -> NodeUsersScanResult {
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
    pub timestamp: f64,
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

pub fn compute_net_deltas(prev: Option<&NetSample>, curr: &NetSample) -> NetDeltaMetrics {
    let mut out = NetDeltaMetrics::default();
    let Some(p) = prev else {
        return out;
    };
    if p.iface != curr.iface || curr.timestamp <= p.timestamp {
        return out;
    }
    let dt = curr.timestamp - p.timestamp;
    if dt > TELEMETRY_MAX_RATE_DELTA_SEC {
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

pub struct NodeDeckCore {
    pub ssh: Arc<PersistentSshClient>,
    pub mihomo: MihomoClient,
    pub tunnels: TunnelManager,
    pub terminal: TerminalManager,
    pub probe: Arc<ProbeService>,
    prev_net: Mutex<HashMap<String, NetSample>>,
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
            prev_net: Mutex::new(HashMap::new()),
        }
    }

    pub async fn shutdown(&self) {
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
                node_role: "vps".into(),
                public_ip: cfg.host.clone(),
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
        load_config_async().await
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

    async fn apply_net_deltas_and_record(&self, cfg: &AppConfig, node_id: &str, mut data: Value) -> Value {
        if let Some(net) = data.get_mut("network").and_then(Value::as_object_mut) {
            let wg_rx = net.get("wireguard").and_then(|w| w.get("rxBytes")).and_then(Value::as_u64);
            let wg_tx = net.get("wireguard").and_then(|w| w.get("txBytes")).and_then(Value::as_u64);
            let nic_drops = net.get("nicDrops").and_then(Value::as_object);
            let read_nic = |key: &str| {
                net.get(key)
                    .and_then(Value::as_u64)
                    .or_else(|| nic_drops.and_then(|d| d.get(key)).and_then(Value::as_u64))
                    .unwrap_or(0)
            };
            let curr = NetSample {
                iface: net.get("iface").and_then(Value::as_str).unwrap_or("").into(),
                rx_bytes: net.get("rxBytes").and_then(Value::as_u64).unwrap_or(0),
                tx_bytes: net.get("txBytes").and_then(Value::as_u64).unwrap_or(0),
                rx_packets: read_nic("rxPackets"),
                tx_packets: read_nic("txPackets"),
                rx_drops: read_nic("rxDrops"),
                tx_drops: read_nic("txDrops"),
                rx_errs: read_nic("rxErrs"),
                tx_errs: read_nic("txErrs"),
                wg_rx_bytes: wg_rx,
                wg_tx_bytes: wg_tx,
                timestamp: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(0.0),
            };
            let mut map = self.prev_net.lock().await;
            let delta = compute_net_deltas(map.get(node_id), &curr);
            map.insert(node_id.to_string(), curr);
            if let Some(v) = delta.rx_bps {
                net.insert("rxBps".into(), json!(v));
            } else {
                net.remove("rxBps");
            }
            if let Some(v) = delta.tx_bps {
                net.insert("txBps".into(), json!(v));
            } else {
                net.remove("txBps");
            }
            if let Some(v) = delta.rx_drop_delta { net.insert("rxDropDelta".into(), json!(v)); }
            if let Some(v) = delta.tx_drop_delta { net.insert("txDropDelta".into(), json!(v)); }
            if let Some(v) = delta.rx_drop_pct { net.insert("rxDropPct".into(), json!(v)); }
            if let Some(v) = delta.tx_drop_pct { net.insert("txDropPct".into(), json!(v)); }
            if let Some(v) = delta.wg_rx_bps {
                if let Some(wg) = net.get_mut("wireguard").and_then(Value::as_object_mut) {
                    wg.insert("rxBps".into(), json!(v));
                }
            }
            if let Some(v) = delta.wg_tx_bps {
                if let Some(wg) = net.get_mut("wireguard").and_then(Value::as_object_mut) {
                    wg.insert("txBps".into(), json!(v));
                }
            }
        }
        if let Some(obj) = data.as_object_mut() {
            obj.insert("nodeId".into(), json!(node_id));
        }
        let sharing = Self::assess_overview_sharing(cfg, node_id, &data);
        if let (Some(obj), Some(summary)) = (data.as_object_mut(), sharing.as_ref()) {
            obj.insert("sharingSummary".into(), json!(summary));
        }
        let nid = node_id.to_string();
        let data_clone = data.clone();
        let _ = tokio::task::spawn_blocking(move || {
            record_overview_snapshot(&nid, &data_clone, sharing);
        })
        .await;
        data
    }

    // ---------- 总览、体检、搭建向导 ----------
    pub async fn get_overview(&self, node_id: &str) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        let is_nat = node_id != MAIN_VPS_NODE_ID
            && cfg.nat_nodes.iter().any(|n| n.id == node_id && n.node_role != "vps");
        if is_nat {
            let n = Self::find_nat_node(&cfg, node_id)?;
            match fetch_alpine_overview(n, &cfg.key_path).await {
                Ok(mut data) => {
                    if let Some(obj) = data.as_object_mut() {
                        obj.insert("serverName".into(), json!(n.name));
                        obj.insert("monthlyQuotaGB".into(), json!(n.monthly_quota_gb));
                        obj.insert("trafficBillingMode".into(), json!(n.traffic_billing_mode));
                        obj.insert("portBandwidthMbps".into(), json!(n.port_bandwidth_mbps));
                    }
                    return Ok(self.apply_net_deltas_and_record(&cfg, node_id, data).await);
                }
                Err(e) => {
                    let nid = node_id.to_string();
                    let msg = e.error.clone();
                    let _ = tokio::task::spawn_blocking(move || record_overview_error(&nid, &msg)).await;
                    return Err(e);
                }
            }
        }

        let (target, server_name, quota_gb, billing_mode, bw_mbps, _) = Self::resolve_vps_target(&cfg, node_id)?;
        match self.ssh.call_target(&target, "overview", json!({}), SSH_DEFAULT_CALL_TIMEOUT_MS).await {
            Ok((mut data, rtt_ms)) => {
                if let Some(obj) = data.as_object_mut() {
                    obj.insert("rttMs".into(), json!(rtt_ms));
                    obj.insert("serverName".into(), json!(server_name));
                    obj.insert("monthlyQuotaGB".into(), json!(quota_gb));
                    obj.insert("trafficBillingMode".into(), json!(billing_mode));
                    obj.insert("portBandwidthMbps".into(), json!(bw_mbps));
                }
                Ok(self.apply_net_deltas_and_record(&cfg, node_id, data).await)
            }
            Err(e) if e.code == "NO_PYTHON3" => {
                let n = Self::vps_as_nat_view(&cfg, node_id)?;
                match fetch_alpine_overview(&n, &cfg.key_path).await {
                    Ok(mut data) => {
                        if let Some(obj) = data.as_object_mut() {
                            obj.insert("serverName".into(), json!(server_name));
                            obj.insert("monthlyQuotaGB".into(), json!(quota_gb));
                            obj.insert("trafficBillingMode".into(), json!(billing_mode));
                            obj.insert("portBandwidthMbps".into(), json!(bw_mbps));
                        }
                        Ok(self.apply_net_deltas_and_record(&cfg, node_id, data).await)
                    }
                    Err(err) => {
                        let nid = node_id.to_string();
                        let msg = err.error.clone();
                        let _ = tokio::task::spawn_blocking(move || record_overview_error(&nid, &msg)).await;
                        Err(err)
                    }
                }
            }
            Err(e) => {
                let nid = node_id.to_string();
                let msg = e.error.clone();
                let _ = tokio::task::spawn_blocking(move || record_overview_error(&nid, &msg)).await;
                Err(e)
            }
        }
    }

    pub async fn load_telemetry_cache(&self) -> TelemetryCacheSnapshot {
        load_telemetry_cache_async().await
    }

    pub async fn clear_telemetry_cache(&self, node_id: Option<String>) -> Result<TelemetryCacheSnapshot, CoreError> {
        clear_telemetry_cache_async(node_id)
            .await
            .map_err(|e| CoreError::new("CACHE_ERR", e, None))
    }

    pub async fn scan_all_nodes_overview(&self) -> Result<Vec<NodeOverviewScanResult>, CoreError> {
        let cfg = Arc::new(load_config_async().await);
        let nodes = scan_nodes(&cfg);
        let mut results: Vec<Option<NodeOverviewScanResult>> = vec![None; nodes.len()];
        let mut pending = nodes.into_iter().enumerate();
        let mut tasks: JoinSet<(usize, NodeOverviewScanResult)> = JoinSet::new();

        loop {
            while tasks.len() < NODE_SCAN_CONCURRENCY {
                let Some((index, base)) = pending.next() else { break };
                if base.host.trim().is_empty() {
                    results[index] = Some(NodeOverviewScanResult {
                        node_id: base.node_id,
                        node_name: base.node_name,
                        node_role: base.node_role,
                        host: base.host,
                        is_primary: base.is_primary,
                        ok: false,
                        error: Some("节点尚未配置主机地址".into()),
                        checked_at_ms: now_ms(),
                        overview: None,
                        sharing: None,
                        storage_health: None,
                    });
                    continue;
                }
                let ssh = self.ssh.clone();
                let cfg_clone = Arc::clone(&cfg);
                let is_nat = base.node_id != MAIN_VPS_NODE_ID
                    && cfg_clone
                        .nat_nodes
                        .iter()
                        .any(|n| n.id == base.node_id && n.node_role != "vps");
                tasks.spawn(async move {
                    let fetched: Result<Value, CoreError> = if is_nat {
                        match Self::find_nat_node(&cfg_clone, &base.node_id) {
                            Ok(n) => fetch_alpine_overview(n, &cfg_clone.key_path).await.map(|mut data| {
                                if let Some(obj) = data.as_object_mut() {
                                    obj.insert("nodeId".into(), json!(base.node_id));
                                    obj.insert("serverName".into(), json!(n.name));
                                    obj.insert("monthlyQuotaGB".into(), json!(n.monthly_quota_gb));
                                    obj.insert("trafficBillingMode".into(), json!(n.traffic_billing_mode));
                                    obj.insert("portBandwidthMbps".into(), json!(n.port_bandwidth_mbps));
                                }
                                data
                            }),
                            Err(e) => Err(e),
                        }
                    } else {
                        match Self::resolve_vps_target(&cfg_clone, &base.node_id) {
                            Ok((target, server_name, quota_gb, billing_mode, bw_mbps, _)) => {
                                match ssh.call_target(&target, "overview", json!({}), SSH_DEFAULT_CALL_TIMEOUT_MS).await {
                                    Ok((mut data, rtt_ms)) => {
                                        if let Some(obj) = data.as_object_mut() {
                                            obj.insert("nodeId".into(), json!(base.node_id));
                                            obj.insert("rttMs".into(), json!(rtt_ms));
                                            obj.insert("serverName".into(), json!(server_name));
                                            obj.insert("monthlyQuotaGB".into(), json!(quota_gb));
                                            obj.insert("trafficBillingMode".into(), json!(billing_mode));
                                            obj.insert("portBandwidthMbps".into(), json!(bw_mbps));
                                        }
                                        Ok(data)
                                    }
                                    Err(e) if e.code == "NO_PYTHON3" => {
                                        match Self::vps_as_nat_view(&cfg_clone, &base.node_id) {
                                            Ok(n) => fetch_alpine_overview(&n, &cfg_clone.key_path).await.map(|mut data| {
                                                if let Some(obj) = data.as_object_mut() {
                                                    obj.insert("nodeId".into(), json!(base.node_id));
                                                    obj.insert("serverName".into(), json!(server_name));
                                                    obj.insert("monthlyQuotaGB".into(), json!(quota_gb));
                                                    obj.insert("trafficBillingMode".into(), json!(billing_mode));
                                                    obj.insert("portBandwidthMbps".into(), json!(bw_mbps));
                                                }
                                                data
                                            }),
                                            Err(err) => Err(err),
                                        }
                                    }
                                    Err(e) => Err(e),
                                }
                            }
                            Err(e) => Err(e),
                        }
                    };
                    let ts = now_ms();
                    let row = match fetched {
                        Ok(mut overview) => {
                            let sharing = Self::assess_overview_sharing(&cfg_clone, &base.node_id, &overview);
                            if let (Some(obj), Some(summary)) = (overview.as_object_mut(), sharing.as_ref()) {
                                obj.insert("sharingSummary".into(), json!(summary));
                            }
                            let storage_health = overview.get("storageHealth").cloned();
                            let nid = base.node_id.clone();
                            let ov_clone = overview.clone();
                            let sh_clone = sharing.clone();
                            let _ = tokio::task::spawn_blocking(move || {
                                record_overview_snapshot(&nid, &ov_clone, sh_clone);
                            })
                            .await;
                            NodeOverviewScanResult {
                                node_id: base.node_id,
                                node_name: base.node_name,
                                node_role: base.node_role,
                                host: base.host,
                                is_primary: base.is_primary,
                                ok: true,
                                error: None,
                                checked_at_ms: ts,
                                overview: Some(overview),
                                sharing,
                                storage_health,
                            }
                        }
                        Err(err) => {
                            let nid = base.node_id.clone();
                            let msg = err.error.clone();
                            let _ = tokio::task::spawn_blocking(move || record_overview_error(&nid, &msg)).await;
                            NodeOverviewScanResult {
                                node_id: base.node_id,
                                node_name: base.node_name,
                                node_role: base.node_role,
                                host: base.host,
                                is_primary: base.is_primary,
                                ok: false,
                                error: Some(err.error),
                                checked_at_ms: ts,
                                overview: None,
                                sharing: None,
                                storage_health: None,
                            }
                        }
                    };
                    (index, row)
                });
            }
            let Some(joined) = tasks.join_next().await else { break };
            if let Ok((index, row)) = joined {
                results[index] = Some(row);
            }
        }
        self.ssh.reap_idle_sessions(MAIN_VPS_NODE_ID).await;
        Ok(results.into_iter().flatten().collect())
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
                    ("local".to_string(), downsample_samples(local_samples, TELEMETRY_LOCAL_MAX_SAMPLES))
                } else if local_samples.is_empty() {
                    ("remote".to_string(), downsample_samples(remote_samples, TELEMETRY_LOCAL_MAX_SAMPLES))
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
        let cfg = load_config_async().await;
        Self::fetch_node_config(&self.ssh, &cfg, node_id).await
    }

    async fn fetch_node_config(ssh: &PersistentSshClient, cfg: &AppConfig, node_id: &str) -> Result<Value, CoreError> {
        if node_id != MAIN_VPS_NODE_ID && cfg.nat_nodes.iter().any(|n| n.id == node_id && n.node_role != "vps") {
            let n = Self::find_nat_node(cfg, node_id)?;
            return fetch_alpine_config(n, &cfg.key_path).await;
        }
        let (target, ..) = Self::resolve_vps_target(cfg, node_id)?;
        match ssh.call_target(&target, "sb_config", json!({}), SSH_DEFAULT_CALL_TIMEOUT_MS).await {
            Ok((v, _)) => Ok(v),
            Err(e) if e.code == "NO_PYTHON3" => {
                let n = Self::vps_as_nat_view(cfg, node_id)?;
                fetch_alpine_config(&n, &cfg.key_path).await
            }
            Err(e) => Err(e),
        }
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
        Ok(scan_nodes_with(nodes, move |node_id| {
            let cfg = cfg.clone();
            let ssh = ssh.clone();
            async move { Self::fetch_node_config(&ssh, &cfg, &node_id).await }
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

    pub async fn manage_node_ledger(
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
        let safe_name: String = filename
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
            .collect();
        if safe_name.is_empty() || safe_name.contains("..") {
            return Err(CoreError::validation("导出文件名无效"));
        }
        let dir = exports_root_dir();
        std::fs::create_dir_all(&dir)
            .map_err(|e| CoreError::new("IO_ERR", format!("创建导出目录失败: {e}"), None))?;
        let path = dir.join(safe_name);
        std::fs::write(&path, content.as_bytes())
            .map_err(|e| CoreError::new("IO_ERR", format!("写入导出文件失败: {e}"), None))?;
        Ok(path)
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
        self.probe
            .set_telemetry_subscription(node_id, page, generation)
            .await
    }
}

#[cfg(test)]
mod node_scan_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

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
    fn net_deltas_suppresses_first_sample_and_long_gap_distortion() {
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
            timestamp: 100.0,
        };
        let first = compute_net_deltas(None, &s1);
        assert_eq!(first.rx_bps, None);
        assert_eq!(first.tx_bps, None);

        let mut s2 = s1.clone();
        s2.rx_bytes = 11_000;
        s2.tx_bytes = 7_000;
        s2.timestamp = 110.0;
        let normal = compute_net_deltas(Some(&s1), &s2);
        assert_eq!(normal.rx_bps, Some(1_000));
        assert_eq!(normal.tx_bps, Some(500));

        let mut s_gap = s1.clone();
        s_gap.rx_bytes = 500_000;
        s_gap.tx_bytes = 500_000;
        s_gap.timestamp = 100.0 + TELEMETRY_MAX_RATE_DELTA_SEC + 60.0;
        let gapped = compute_net_deltas(Some(&s1), &s_gap);
        assert_eq!(gapped.rx_bps, None);
        assert_eq!(gapped.tx_bps, None);
    }
}
