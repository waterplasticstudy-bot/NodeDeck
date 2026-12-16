//! NodeDeckCore 统一异步服务门面（零 Tauri 依赖，替代 2,301 行 commands.rs IPC 胶水）

use crate::accounts::{
    clear_isolated_session, fetch_subscription_snapshot, open_isolated_browser, tcp_ping,
    validate_http_url,
};
use crate::alpine::{
    close_alpine_conn, configure_alpine_audit, fetch_alpine_audit, fetch_alpine_clash_info,
    fetch_alpine_config, fetch_alpine_config_fast, fetch_alpine_logs, fetch_alpine_overview,
    fetch_nat_exit_latency, fetch_nat_exit_status, manage_alpine_ledger, mutate_alpine_inbound,
    probe_node_capabilities_ssh, probe_vps_capabilities_ssh, restore_alpine_backup,
    run_alpine_service_action, run_nat_exit_diagnostics, switch_nat_exit, InboundMutateInput,
};
use crate::config_store::{
    clear_primary_binding, exports_root_dir, load_config_async, preserve_inherited_ssh_keys,
    promote_primary_binding, try_update_config_async, update_config_async,
};
use crate::dns_check::{self, DnsVerifyReport};
use crate::mihomo::MihomoClient;
use crate::provision::{self, InstallReport, InstallSingboxRequest, PreflightReport};
use crate::ssh_client::{
    launch_ssh_key_wizard, probe_ssh_target_quick_fill, PersistentSshClient, SshTarget,
};
use crate::terminal::{PtyEvent, PtySessionInfo, PtyTarget, TerminalManager};
use crate::tunnel::{TunnelInfo, TunnelManager, TunnelTarget};
use nodedeck_domain::constants::{
    DEFAULT_MIHOMO_MIXED_PORT, DEFAULT_SERVICE_PORT, DEFAULT_VPS_SINGBOX_CONFIG,
    HOP_PROBE_SAMPLE_COUNT, HOP_PROBE_TIMEOUT_MS, INBOUND_APPLY_TIMEOUT_MS, MAIN_VPS_NODE_ID,
    MEMBER_NAME_PATTERN, SSH_DEFAULT_CALL_TIMEOUT_MS, SSH_MUTATE_CALL_TIMEOUT_MS,
};
use nodedeck_domain::model::{
    AppConfig, CoreError, ExportPresetConfig, NatNodeConfig, ProviderAccountConfig,
    TerminalSnippet, TrafficSnapshot,
};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use tokio::sync::{mpsc, Mutex};
use uuid::Uuid;

static MEMBER_NAME_RE: OnceLock<Regex> = OnceLock::new();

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

#[derive(Debug, Clone, Default)]
pub struct NetDeltaMetrics {
    pub rx_bps: u64,
    pub tx_bps: u64,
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
    if curr.rx_bytes >= p.rx_bytes {
        out.rx_bps = ((curr.rx_bytes - p.rx_bytes) as f64 / dt).round() as u64;
    }
    if curr.tx_bytes >= p.tx_bytes {
        out.tx_bps = ((curr.tx_bytes - p.tx_bytes) as f64 / dt).round() as u64;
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
    prev_net: Mutex<HashMap<String, NetSample>>,
}

impl Default for NodeDeckCore {
    fn default() -> Self {
        Self::new()
    }
}

impl NodeDeckCore {
    pub fn new() -> Self {
        Self {
            ssh: Arc::new(PersistentSshClient::new()),
            mihomo: MihomoClient::new(),
            tunnels: TunnelManager::new(),
            terminal: TerminalManager::new(),
            prev_net: Mutex::new(HashMap::new()),
        }
    }

    pub async fn shutdown(&self) {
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

    pub async fn save_config(&self, next: AppConfig) -> Result<AppConfig, CoreError> {
        let old = load_config_async().await;
        let saved = update_config_async(move |cfg| {
            let old_key = cfg.key_path.clone();
            let new_key = next.key_path.clone();
            // 保留磁盘最新集合与未知扩展字段，避免与后台订阅同步/节点编辑并发覆盖
            let keep_nat_nodes = std::mem::take(&mut cfg.nat_nodes);
            let keep_accounts = std::mem::take(&mut cfg.provider_accounts);
            let keep_presets = std::mem::take(&mut cfg.export_presets);
            let keep_quotas = std::mem::take(&mut cfg.member_quotas_gb);
            let keep_snippets = std::mem::take(&mut cfg.terminal_snippets);
            let keep_extra = std::mem::take(&mut cfg.extra);
            *cfg = next;
            cfg.nat_nodes = keep_nat_nodes;
            cfg.provider_accounts = keep_accounts;
            cfg.export_presets = keep_presets;
            cfg.member_quotas_gb = keep_quotas;
            cfg.terminal_snippets = keep_snippets;
            cfg.extra = keep_extra;
            preserve_inherited_ssh_keys(cfg, &old_key, &new_key, None);
        })
        .await
        .map_err(|e| CoreError::new("CONFIG_ERR", e, None))?;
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

    // ---------- 总览、体检、搭建向导 ----------
    pub async fn get_overview(&self, node_id: &str) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        let is_nat = node_id != MAIN_VPS_NODE_ID
            && cfg.nat_nodes.iter().any(|n| n.id == node_id && n.node_role != "vps");
        if is_nat {
            let n = Self::find_nat_node(&cfg, node_id)?;
            return fetch_alpine_overview(n, &cfg.key_path).await;
        }

        let (target, server_name, quota_gb, billing_mode, bw_mbps, _) = Self::resolve_vps_target(&cfg, node_id)?;
        match self.ssh.call_target(&target, "overview", json!({}), SSH_DEFAULT_CALL_TIMEOUT_MS).await {
            Ok((mut data, rtt_ms)) => {
                if let Some(net) = data.get_mut("network").and_then(Value::as_object_mut) {
                    let wg_rx = net.get("wireguard").and_then(|w| w.get("rxBytes")).and_then(Value::as_u64);
                    let wg_tx = net.get("wireguard").and_then(|w| w.get("txBytes")).and_then(Value::as_u64);
                    let curr = NetSample {
                        iface: net.get("iface").and_then(Value::as_str).unwrap_or("").into(),
                        rx_bytes: net.get("rxBytes").and_then(Value::as_u64).unwrap_or(0),
                        tx_bytes: net.get("txBytes").and_then(Value::as_u64).unwrap_or(0),
                        rx_packets: net.get("rxPackets").and_then(Value::as_u64).unwrap_or(0),
                        tx_packets: net.get("txPackets").and_then(Value::as_u64).unwrap_or(0),
                        rx_drops: net.get("rxDrops").and_then(Value::as_u64).unwrap_or(0),
                        tx_drops: net.get("txDrops").and_then(Value::as_u64).unwrap_or(0),
                        rx_errs: net.get("rxErrs").and_then(Value::as_u64).unwrap_or(0),
                        tx_errs: net.get("txErrs").and_then(Value::as_u64).unwrap_or(0),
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
                    net.insert("rxBps".into(), json!(delta.rx_bps));
                    net.insert("txBps".into(), json!(delta.tx_bps));
                    if let Some(v) = delta.rx_drop_delta { net.insert("rxDropDelta".into(), json!(v)); }
                    if let Some(v) = delta.tx_drop_delta { net.insert("txDropDelta".into(), json!(v)); }
                    if let Some(v) = delta.rx_drop_pct { net.insert("rxDropPct".into(), json!(v)); }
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
                    obj.insert("rttMs".into(), json!(rtt_ms));
                    obj.insert("serverName".into(), json!(server_name));
                    obj.insert("monthlyQuotaGB".into(), json!(quota_gb));
                    obj.insert("trafficBillingMode".into(), json!(billing_mode));
                    obj.insert("portBandwidthMbps".into(), json!(bw_mbps));
                }
                Ok(data)
            }
            Err(e) if e.code == "NO_PYTHON3" => {
                let n = Self::vps_as_nat_view(&cfg, node_id)?;
                fetch_alpine_overview(&n, &cfg.key_path).await
            }
            Err(e) => Err(e),
        }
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
        if node_id != MAIN_VPS_NODE_ID && cfg.nat_nodes.iter().any(|n| n.id == node_id && n.node_role != "vps") {
            let n = Self::find_nat_node(&cfg, node_id)?;
            return fetch_alpine_config(n, &cfg.key_path).await;
        }
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        match self.ssh.call_target(&target, "sb_config", json!({}), SSH_DEFAULT_CALL_TIMEOUT_MS).await {
            Ok((v, _)) => Ok(v),
            Err(e) if e.code == "NO_PYTHON3" => {
                let n = Self::vps_as_nat_view(&cfg, node_id)?;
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
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        let (v, _) = self.ssh.call_target(&target, "mutate", json!({ "action": "toggle_antichina", "enable": enable }), SSH_MUTATE_CALL_TIMEOUT_MS).await?;
        Ok(v)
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
        if !re.is_match(name) {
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

    pub async fn get_all_nodes_users(&self) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        let mut nodes_out = Vec::new();
        if !cfg.host.trim().is_empty() {
            let res = self.get_singbox_config(MAIN_VPS_NODE_ID).await;
            nodes_out.push(json!({
                "nodeId": MAIN_VPS_NODE_ID,
                "nodeName": cfg.name,
                "nodeRole": "vps",
                "nodeKind": "primary",
                "topologyRole": cfg.topology_role,
                "host": cfg.host,
                "publicKey": cfg.reality_public_key,
                "ok": res.is_ok(),
                "error": res.as_ref().err().map(|e| e.error.clone()),
                "inbounds": res.as_ref().ok().and_then(|v| v.get("inbounds")).cloned().unwrap_or_else(|| json!([])),
            }));
        }
        for n in &cfg.nat_nodes {
            let res = if n.node_role == "vps" {
                self.get_singbox_config(&n.id).await
            } else {
                fetch_alpine_config_fast(n, &cfg.key_path).await
            };
            nodes_out.push(json!({
                "nodeId": n.id,
                "nodeName": n.name,
                "nodeRole": n.node_role,
                "nodeKind": n.node_role,
                "topologyRole": n.topology_role,
                "host": n.public_ip,
                "publicKey": n.reality_public_key,
                "ok": res.is_ok(),
                "error": res.as_ref().err().map(|e| e.error.clone()),
                "inbounds": res.as_ref().ok().and_then(|v| v.get("inbounds")).cloned().unwrap_or_else(|| json!([])),
            }));
        }
        Ok(json!({ "nodes": nodes_out }))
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
        let cfg = load_config_async().await;
        if node_id != MAIN_VPS_NODE_ID && cfg.nat_nodes.iter().any(|n| n.id == node_id && n.node_role != "vps") {
            let n = Self::find_nat_node(&cfg, node_id)?;
            return close_alpine_conn(n, &cfg.key_path, conn_id).await;
        }
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        let (v, _) = self.ssh.call_target(&target, "close_conn", json!({ "id": conn_id }), SSH_DEFAULT_CALL_TIMEOUT_MS).await?;
        Ok(v)
    }

    pub async fn manage_node_ledger(&self, node_id: &str, action: &str, username: Option<&str>, scope: Option<&str>) -> Result<Value, CoreError> {
        let cfg = load_config_async().await;
        if node_id != MAIN_VPS_NODE_ID && cfg.nat_nodes.iter().any(|n| n.id == node_id && n.node_role != "vps") {
            let n = Self::find_nat_node(&cfg, node_id)?;
            return manage_alpine_ledger(n, &cfg.key_path, action, username, scope).await;
        }
        let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
        let (v, _) = self.ssh.call_target(&target, "ledger_manage", json!({ "action": action, "username": username, "scope": scope }), SSH_MUTATE_CALL_TIMEOUT_MS).await?;
        Ok(v)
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
}
