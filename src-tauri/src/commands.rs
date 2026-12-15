//! NodeDeck Tauri IPC 命令层：三端统一协议增删改、跨节点用户归属矩阵、双模按需流量同步与通用 Mihomo 联动

use crate::accounts::{
    clear_isolated_session, fetch_subscription_snapshot, has_isolated_session,
    open_isolated_window, scrape_window_traffic, tcp_ping, ScrapeOutcome,
};
use crate::alpine::{
    close_alpine_conn, configure_alpine_audit, fetch_alpine_audit, fetch_alpine_clash_info,
    fetch_alpine_config, fetch_alpine_config_fast, fetch_alpine_logs, fetch_alpine_overview,
    fetch_nat_exit_latency, fetch_nat_exit_status, manage_alpine_ledger, mutate_alpine_inbound,
    probe_node_capabilities_ssh, probe_vps_capabilities_ssh, restore_alpine_backup,
    run_alpine_service_action, run_nat_exit_diagnostics, switch_nat_exit, InboundMutateInput,
};
use crate::config::{
    apply_primary_engine_profile, build_vless_link, clear_primary_binding, load_config,
    preserve_inherited_ssh_keys, promote_primary_binding, resolve_key_path, resolve_panel_dir,
    try_update_config, update_config, AppConfig, EngineProfileConfig, ExportPresetConfig,
    NatNodeConfig, ProviderAccountConfig, TerminalSnippet,
};
use crate::constants::{
    DEFAULT_MIHOMO_MIXED_PORT, DEFAULT_SERVICE_PORT, DEFAULT_SNI, DEFAULT_VPS_SINGBOX_CONFIG,
    HOP_PROBE_SAMPLE_COUNT, INBOUND_APPLY_TIMEOUT_MS,
    HOP_PROBE_TIMEOUT_MS, INBOUND_TAG_PATTERN, MAIN_WINDOW_LABEL, MEMBER_NAME_PATTERN,
    SSH_DEFAULT_CALL_TIMEOUT_MS, SSH_MUTATE_CALL_TIMEOUT_MS, TOPOLOGY_ROLES, TRAFFIC_BILLING_MODES,
};
use crate::dns_check::{self, DnsVerifyReport};
use crate::provision::{self, InstallReport, InstallSingboxRequest, PreflightReport};
use crate::mihomo::MihomoClient;
use crate::ssh_client::{
    launch_ssh_key_wizard, probe_ssh_target_quick_fill, validate_ssh_target, PersistentSshClient,
    SshError, SshTarget,
};
use crate::terminal::{PtyTarget, TerminalManager};
use crate::tunnel::{panel_window_label, TunnelManager, TunnelTarget};
use regex::Regex;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use tauri::{AppHandle, Manager, State, Theme};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::Mutex;
use uuid::Uuid;

static MEMBER_NAME_RE: OnceLock<Regex> = OnceLock::new();
static INBOUND_TAG_RE: OnceLock<Regex> = OnceLock::new();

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

struct NetDeltaMetrics {
    rx_bps: u64,
    tx_bps: u64,
    rx_drop_delta: Option<u64>,
    tx_drop_delta: Option<u64>,
    rx_err_delta: Option<u64>,
    tx_err_delta: Option<u64>,
    rx_drop_pct: Option<f64>,
    tx_drop_pct: Option<f64>,
    wg_rx_bps: Option<u64>,
    wg_tx_bps: Option<u64>,
}

fn compute_net_deltas(prev: Option<&NetSample>, curr: &NetSample) -> NetDeltaMetrics {
    let mut out = NetDeltaMetrics {
        rx_bps: 0,
        tx_bps: 0,
        rx_drop_delta: None,
        tx_drop_delta: None,
        rx_err_delta: None,
        tx_err_delta: None,
        rx_drop_pct: None,
        tx_drop_pct: None,
        wg_rx_bps: None,
        wg_tx_bps: None,
    };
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

pub struct AppState {
    pub ssh: Arc<PersistentSshClient>,
    pub mihomo: MihomoClient,
    pub tunnels: TunnelManager,
    pub terminal: TerminalManager,
    pub prev_net: Mutex<HashMap<String, NetSample>>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            ssh: Arc::new(PersistentSshClient::new()),
            mihomo: MihomoClient::new(),
            tunnels: TunnelManager::new(),
            terminal: TerminalManager::new(),
            prev_net: Mutex::new(HashMap::new()),
        }
    }
}

struct ResolvedVpsMeta {
    target: SshTarget,
    server_name: String,
    monthly_quota_gb: u64,
    traffic_billing_mode: String,
    port_bandwidth_mbps: u64,
    service_port: u16,
    provider_name: String,
    reality_public_key: String,
}

fn resolve_vps_target(cfg: &AppConfig, node_id: Option<&str>) -> Result<ResolvedVpsMeta, SshError> {
    let id = match node_id {
        Some(id) if id.trim().is_empty() => return Err(bad_request("独立 VPS 节点 ID 不能为空")),
        Some(id) => id.trim(),
        None => "vps_main",
    };
    if id == "vps_main" {
        if cfg.host.trim().is_empty() {
            return Err(bad_request("尚未绑定主 VPS"));
        }
        return Ok(ResolvedVpsMeta {
            target: SshTarget {
                node_id: "vps_main".to_string(),
                host: cfg.host.clone(),
                ssh_port: cfg.ssh_port,
                user: cfg.user.clone(),
                key_path: cfg.key_path.clone(),
            },
            server_name: cfg.name.clone(),
            monthly_quota_gb: cfg.monthly_quota_gb,
            traffic_billing_mode: cfg.traffic_billing_mode.clone(),
            port_bandwidth_mbps: cfg.port_bandwidth_mbps,
            service_port: cfg.service_port,
            provider_name: cfg.provider_name.clone(),
            reality_public_key: cfg.reality_public_key.clone(),
        });
    }
    let node = find_nat_node(cfg, id)?;
    if node.node_role != "vps" {
        return Err(bad_request("当前节点不是独立 VPS"));
    }
    let key_path = if node.ssh_key_path.trim().is_empty() {
        cfg.key_path.clone()
    } else {
        node.ssh_key_path.clone()
    };
    Ok(ResolvedVpsMeta {
        target: SshTarget {
            node_id: node.id.clone(),
            host: node.public_ip.clone(),
            ssh_port: node.ssh_port,
            user: node.ssh_user.clone(),
            key_path,
        },
        server_name: node.name.clone(),
        monthly_quota_gb: node.monthly_quota_gb,
        traffic_billing_mode: node.traffic_billing_mode.clone(),
        port_bandwidth_mbps: node.port_bandwidth_mbps,
        service_port: node.service_port,
        provider_name: node.provider_name.clone(),
        reality_public_key: node.reality_public_key.clone(),
    })
}

fn bad_request(msg: impl Into<String>) -> SshError {
    SshError::new("VALIDATION_ERROR", msg, None)
}

#[tauri::command]
pub async fn preflight_setup_node(node_id: String) -> Result<PreflightReport, SshError> {
    let target = resolve_vps_target(&load_config(), Some(&node_id))?.target;
    provision::preflight_machine(&target).await
}

#[tauri::command]
pub async fn install_singbox_node(
    node_id: String,
    req: InstallSingboxRequest,
) -> Result<InstallReport, SshError> {
    let target = resolve_vps_target(&load_config(), Some(&node_id))?.target;
    provision::install_singbox_official(&target, &req).await
}

#[tauri::command]
pub async fn verify_domain_dns(
    domain: String,
    expected_ip: String,
    require_gray_cloud: bool,
    check_ports: Vec<u16>,
) -> Result<DnsVerifyReport, SshError> {
    dns_check::verify_domain_dns(&domain, &expected_ip, require_gray_cloud, &check_ports).await
}

/// 诊断只连接另一台受管独立 VPS 已配置的服务端口。
fn resolve_hop_probe(
    cfg: &AppConfig,
    from_node_id: &str,
    target_host: &str,
    target_port: u16,
) -> Result<SshTarget, SshError> {
    let source = resolve_vps_target(cfg, Some(from_node_id))?.target;
    validate_ssh_target(&source)?;
    let destination = SshTarget {
        host: target_host.to_string(),
        ssh_port: target_port,
        ..source.clone()
    };
    validate_ssh_target(&destination)?;
    let same_host = |host: &str| host.eq_ignore_ascii_case(target_host);
    let primary_matches = from_node_id != "vps_main"
        && !cfg.host.trim().is_empty()
        && same_host(&cfg.host)
        && target_port == if cfg.service_port == 0 { DEFAULT_SERVICE_PORT } else { cfg.service_port };
    let secondary_matches = cfg.nat_nodes.iter().any(|node| {
        node.id != from_node_id && node.node_role == "vps" && same_host(&node.public_ip)
            && target_port == if node.service_port == 0 { DEFAULT_SERVICE_PORT } else { node.service_port }
    });
    if same_host(&source.host) || !(primary_matches || secondary_matches) {
        return Err(bad_request("仅可诊断另一台受管独立 VPS 的已配置服务端口"));
    }
    Ok(source)
}

#[tauri::command]
pub async fn probe_hop_latency(
    from_node_id: String,
    target_host: String,
    target_port: u16,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let cfg = load_config();
    let source = resolve_hop_probe(&cfg, &from_node_id, &target_host, target_port)?;
    let response = state.ssh.call_target(
        &source,
        "probe_tcp_hop",
        json!({ "host": target_host, "port": target_port, "count": HOP_PROBE_SAMPLE_COUNT }),
        HOP_PROBE_TIMEOUT_MS,
    ).await;
    match response {
        Ok((data, _)) => Ok(data),
        Err(error) if error.code == "NO_PYTHON3" => Err(SshError::new(
            "NO_PYTHON3", "来源 VPS 缺少 Python3，无法执行双跳 TCP 延迟诊断", None,
        )),
        Err(error) => Err(error),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartialConfigInput {
    pub name: Option<String>,
    pub provider_name: Option<String>,
    pub group_name: Option<String>,
    pub topology_role: Option<String>,
    pub provider_profile_id: Option<String>,
    pub billing_included_in_account: Option<bool>,
    pub price_cny: Option<f64>,
    pub expires_at: Option<String>,
    pub auto_renew: Option<bool>,
    pub portal_url: Option<String>,
    pub plan: Option<String>,
    pub notes: Option<String>,
    pub service_port: Option<u16>,
    pub billing_cycle: Option<String>,
    pub region: Option<String>,
    pub host: Option<String>,
    pub ssh_port: Option<u16>,
    pub user: Option<String>,
    pub key_path: Option<String>,
    pub reality_public_key: Option<String>,
    pub engine_profile: Option<EngineProfileConfig>,
    #[serde(rename = "monthlyQuotaGB")]
    pub monthly_quota_gb: Option<u64>,
    pub traffic_billing_mode: Option<String>,
    pub port_bandwidth_mbps: Option<u64>,
    pub clash_api_port: Option<u16>,
    pub mihomo_api_url: Option<String>,
    pub mihomo_secret: Option<String>,
    pub dialer_proxy: Option<String>,
    pub close_to_tray: Option<bool>,
}

#[tauri::command]
pub fn get_config() -> Value {
    let cfg = load_config();
    let resolved_key = resolve_key_path(&cfg.key_path);
    json!({
        "ok": true,
        "config": cfg,
        "keyExists": resolved_key.exists(),
        "resolvedKeyPath": resolved_key.to_string_lossy(),
        "panelDir": resolve_panel_dir().to_string_lossy()
    })
}

#[tauri::command]
pub async fn save_config_cmd(
    input: PartialConfigInput,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    if input
        .topology_role
        .as_ref()
        .is_some_and(|role| !TOPOLOGY_ROLES.contains(&role.as_str()))
    {
        return Err(bad_request("未知拓扑定位"));
    }
    if input
        .traffic_billing_mode
        .as_ref()
        .is_some_and(|mode| !TRAFFIC_BILLING_MODES.contains(&mode.as_str()))
    {
        return Err(bad_request("未知流量计费口径"));
    }
    let mut ssh_changed = false;
    let saved = update_config(|current| {
        ssh_changed = input
            .host
            .as_ref()
            .is_some_and(|h| h.trim() != current.host)
            || input.ssh_port.is_some_and(|p| p != current.ssh_port)
            || input
                .user
                .as_ref()
                .is_some_and(|u| u.trim() != current.user)
            || input
                .key_path
                .as_ref()
                .is_some_and(|k| k.trim() != current.key_path);

        if let Some(value) = input.topology_role {
            current.topology_role = value;
        }
        if let Some(value) = input.provider_profile_id {
            current.provider_profile_id = value;
        }
        if let Some(value) = input.billing_included_in_account {
            current.billing_included_in_account = value;
        }
        if let Some(value) = input.price_cny {
            current.price_cny = value;
        }
        if let Some(value) = input.expires_at {
            current.expires_at = value;
        }
        if let Some(value) = input.auto_renew {
            current.auto_renew = value;
        }
        if let Some(value) = input.portal_url {
            current.portal_url = value;
        }
        if let Some(value) = input.plan {
            current.plan = value;
        }
        if let Some(value) = input.notes {
            current.notes = value;
        }
        if let Some(value) = input.service_port {
            current.service_port = value;
        }
        if let Some(value) = input.billing_cycle {
            current.billing_cycle = value;
        }
        if let Some(v) = input.name.filter(|s| !s.trim().is_empty()) {
            current.name = v.trim().to_string();
        }
        if let Some(v) = input.provider_name {
            current.provider_name = v.trim().to_string();
        }
        if let Some(v) = input.group_name {
            current.group_name = v.trim().to_string();
        }
        if let Some(v) = input.region.filter(|s| !s.trim().is_empty()) {
            current.region = v.trim().to_ascii_uppercase();
        }
        if let Some(v) = input.host {
            current.host = v.trim().to_string();
        }
        if let Some(p) = input.ssh_port.filter(|&p| p > 0) {
            current.ssh_port = p;
        }
        if let Some(v) = input.user.filter(|s| !s.trim().is_empty()) {
            current.user = v.trim().to_string();
        }
        if let Some(v) = input.key_path.filter(|s| !s.trim().is_empty()) {
            let trimmed = v.trim().to_string();
            if !current.host.trim().is_empty() {
                let prev_key = current.key_path.clone();
                preserve_inherited_ssh_keys(current, &prev_key, &trimmed, None);
            }
            current.key_path = trimmed;
        }
        if let Some(v) = input.reality_public_key {
            current.reality_public_key = v.trim().to_string();
        }
        if let Some(ep) = input.engine_profile {
            apply_primary_engine_profile(current, ep);
        }
        if let Some(q) = input.monthly_quota_gb.filter(|&q| q > 0) {
            current.monthly_quota_gb = q;
        }
        if let Some(mode) = input.traffic_billing_mode {
            current.traffic_billing_mode = mode;
        }
        if let Some(bw) = input.port_bandwidth_mbps {
            current.port_bandwidth_mbps = bw;
        }
        if let Some(p) = input.clash_api_port.filter(|&p| p >= 1024) {
            current.clash_api_port = p;
        }
        if let Some(v) = input.mihomo_api_url.filter(|s| !s.trim().is_empty()) {
            current.mihomo_api_url = v.trim().to_string();
        }
        if let Some(v) = input.mihomo_secret {
            current.mihomo_secret = v.trim().to_string();
        }
        if let Some(v) = input.dialer_proxy.filter(|s| !s.trim().is_empty()) {
            current.dialer_proxy = v.trim().to_string();
        }
        if let Some(v) = input.close_to_tray {
            current.close_to_tray = v;
        }
    })
    .map_err(|e| SshError::new("CONFIG_SAVE_ERR", e, None))?;

    if ssh_changed {
        state.prev_net.lock().await.remove("vps_main");
        state.ssh.reset_node("vps_main").await;
        state.tunnels.close_node("vps_main").await;
    }
    Ok(json!({ "ok": true, "config": saved }))
}

#[tauri::command]
pub async fn save_nat_nodes(
    nodes: Vec<NatNodeConfig>,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    if nodes
        .iter()
        .any(|node| !TOPOLOGY_ROLES.contains(&node.topology_role.as_str()))
    {
        return Err(bad_request("未知拓扑定位"));
    }
    if nodes
        .iter()
        .any(|node| !TRAFFIC_BILLING_MODES.contains(&node.traffic_billing_mode.as_str()))
    {
        return Err(bad_request("未知流量计费口径"));
    }
    let saved = update_config(|cfg| cfg.nat_nodes = nodes)
        .map_err(|e| SshError::new("CONFIG_SAVE_ERR", e, None))?;
    state.prev_net.lock().await.retain(|k, _| k == "vps_main");
    state.ssh.reset_non_main().await;
    state.tunnels.close_non_main().await;
    Ok(json!({ "ok": true, "natNodes": saved.nat_nodes }))
}

#[tauri::command]
pub fn save_provider_accounts(accounts: Vec<ProviderAccountConfig>) -> Result<Value, SshError> {
    let saved = update_config(|cfg| cfg.provider_accounts = accounts)
        .map_err(|e| SshError::new("CONFIG_SAVE_ERR", e, None))?;
    Ok(json!({ "ok": true, "providerAccounts": saved.provider_accounts }))
}

#[tauri::command]
pub fn save_export_presets(presets: Vec<ExportPresetConfig>) -> Result<Value, SshError> {
    let saved = update_config(|cfg| cfg.export_presets = presets)
        .map_err(|e| SshError::new("CONFIG_SAVE_ERR", e, None))?;
    Ok(json!({ "ok": true, "exportPresets": saved.export_presets }))
}

#[tauri::command]
pub fn save_terminal_snippets(snippets: Vec<TerminalSnippet>) -> Result<Value, SshError> {
    let saved = update_config(|cfg| cfg.terminal_snippets = snippets)
        .map_err(|e| SshError::new("CONFIG_SAVE_ERR", e, None))?;
    Ok(json!({ "ok": true, "terminalSnippets": saved.terminal_snippets }))
}

#[tauri::command]
pub fn pty_open(
    node_id: String,
    cols: Option<u16>,
    rows: Option<u16>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let cfg = load_config();
    let target = if node_id == "vps_main" {
        PtyTarget {
            node_id: "vps_main".to_string(),
            node_name: if cfg.name.trim().is_empty() {
                "主 VPS".to_string()
            } else {
                cfg.name.clone()
            },
            host: cfg.host.clone(),
            port: cfg.ssh_port,
            user: cfg.user.clone(),
            key_path: cfg.key_path.clone(),
        }
    } else {
        let node = find_nat_node(&cfg, &node_id)?;
        let key_path = if node.ssh_key_path.trim().is_empty() {
            cfg.key_path.clone()
        } else {
            node.ssh_key_path.clone()
        };
        PtyTarget {
            node_id: node.id.clone(),
            node_name: node.name.clone(),
            host: node.public_ip.clone(),
            port: node.ssh_port,
            user: node.ssh_user.clone(),
            key_path,
        }
    };
    state
        .terminal
        .open_session(&app, target, cols.unwrap_or(110), rows.unwrap_or(30))
}

#[tauri::command]
pub fn pty_write(
    session_id: String,
    data: String,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    state.terminal.write(&session_id, &data)?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub fn pty_resize(
    session_id: String,
    cols: u16,
    rows: u16,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    state.terminal.resize(&session_id, cols, rows)?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub fn pty_close(session_id: String, state: State<'_, AppState>) -> Result<Value, SshError> {
    state.terminal.close(&session_id);
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub fn launch_ssh_wizard(
    node_id: Option<String>,
    host: Option<String>,
    ssh_port: Option<u16>,
    user: Option<String>,
    key_path: Option<String>,
) -> Result<Value, SshError> {
    let cfg = load_config();
    // 表单可逐项覆盖选中机器，缺省机器为主 VPS；允许尚未绑定的主位。
    let mut target =
        if node_id.is_none() || node_id.as_deref() == Some("vps_main") {
            SshTarget {
                node_id: "vps_main".to_string(),
                host: cfg.host.clone(),
                ssh_port: cfg.ssh_port,
                user: cfg.user.clone(),
                key_path: cfg.key_path.clone(),
            }
        } else {
            let id = node_id.as_deref().unwrap_or_default();
            if id.trim().is_empty() {
                return Err(bad_request("SSH 目标节点 ID 不能为空"));
            }
            let node = find_nat_node(&cfg, id)?;
            SshTarget {
                node_id: id.to_string(),
                host: node.public_ip,
                ssh_port: node.ssh_port,
                user: node.ssh_user,
                key_path: if node.ssh_key_path.is_empty() {
                    cfg.key_path.clone()
                } else {
                    node.ssh_key_path
                },
            }
        };
    if let Some(value) = host {
        target.host = value;
    }
    if let Some(value) = ssh_port {
        target.ssh_port = value;
    }
    if let Some(value) = user.filter(|value| !value.trim().is_empty()) {
        target.user = value;
    }
    if let Some(value) = key_path.filter(|value| !value.trim().is_empty()) {
        target.key_path = value;
    }
    let msg = launch_ssh_key_wizard(target)?;
    Ok(json!({ "ok": true, "message": msg }))
}

#[tauri::command]
pub async fn probe_ssh_quick_fill(
    host: String,
    ssh_port: u16,
    user: Option<String>,
    key_path: Option<String>,
) -> Result<Value, SshError> {
    let cfg = load_config();
    let target = SshTarget {
        node_id: "quick_fill".to_string(),
        host,
        ssh_port,
        user: user
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "root".to_string()),
        key_path: key_path
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(cfg.key_path),
    };
    let data = probe_ssh_target_quick_fill(&target).await?;
    Ok(json!({"ok": true, "data": data}))
}

#[tauri::command]
pub async fn unbind_primary_vps(state: State<'_, AppState>) -> Result<Value, SshError> {
    let cfg = update_config(clear_primary_binding)
        .map_err(|error| SshError::new("CONFIG_SAVE_ERR", error, None))?;
    state.prev_net.lock().await.remove("vps_main");
    state.ssh.reset_node("vps_main").await;
    state.tunnels.close_node("vps_main").await;
    Ok(json!({"ok": true, "config": cfg}))
}

#[tauri::command]
pub async fn promote_node_to_primary(
    node_id: String,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let mut demoted_node_id = None;
    let cfg = try_update_config(|cfg| {
        demoted_node_id = promote_primary_binding(cfg, &node_id)?;
        Ok(())
    })
    .map_err(|error| SshError::new("CONFIG_SAVE_ERR", error, None))?;
    state.prev_net.lock().await.clear();
    state.ssh.reset().await;
    state.tunnels.close_all().await;
    Ok(json!({"ok": true, "config": cfg, "demotedNodeId": demoted_node_id}))
}

// ---------- 主 VPS (Ubuntu / Debian systemd) 管理命令 ----------

#[tauri::command]
pub async fn get_overview(
    force_security: bool,
    node_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let cfg = load_config();
    let meta = resolve_vps_target(&cfg, node_id.as_deref())?;
    let (mut data, elapsed_ms) = state
        .ssh
        .call_target(
            &meta.target,
            "overview",
            json!({ "forceSecurity": force_security }),
            SSH_DEFAULT_CALL_TIMEOUT_MS,
        )
        .await?;

    let iface = data["network"]["iface"].as_str().unwrap_or("").to_string();
    let rx_bytes = data["network"]["rxBytes"].as_u64().unwrap_or(0);
    let tx_bytes = data["network"]["txBytes"].as_u64().unwrap_or(0);
    let ts = data["network"]["timestamp"].as_f64().unwrap_or(0.0);
    let drops_val = &data["network"]["nicDrops"];
    let wg_active = data["wgTunnel"]["active"].as_bool().unwrap_or(false);
    let curr_sample = NetSample {
        iface,
        rx_bytes,
        tx_bytes,
        rx_packets: drops_val["rxPackets"].as_u64().unwrap_or(0),
        tx_packets: drops_val["txPackets"].as_u64().unwrap_or(0),
        rx_drops: drops_val["rxDrops"].as_u64().unwrap_or(0),
        tx_drops: drops_val["txDrops"].as_u64().unwrap_or(0),
        rx_errs: drops_val["rxErrs"].as_u64().unwrap_or(0),
        tx_errs: drops_val["txErrs"].as_u64().unwrap_or(0),
        wg_rx_bytes: if wg_active {
            data["wgTunnel"]["rxBytes"].as_u64()
        } else {
            None
        },
        wg_tx_bytes: if wg_active {
            data["wgTunnel"]["txBytes"].as_u64()
        } else {
            None
        },
        timestamp: ts,
    };

    let mut prev_guard = state.prev_net.lock().await;
    let delta = compute_net_deltas(prev_guard.get(&meta.target.node_id), &curr_sample);
    prev_guard.insert(meta.target.node_id.clone(), curr_sample);
    drop(prev_guard);

    if let Some(net_obj) = data.get_mut("network").and_then(Value::as_object_mut) {
        net_obj.insert("rxBps".to_string(), json!(delta.rx_bps));
        net_obj.insert("txBps".to_string(), json!(delta.tx_bps));
        if let Some(drop_obj) = net_obj.get_mut("nicDrops").and_then(Value::as_object_mut) {
            drop_obj.insert("rxDropDelta".to_string(), json!(delta.rx_drop_delta));
            drop_obj.insert("txDropDelta".to_string(), json!(delta.tx_drop_delta));
            drop_obj.insert("rxErrDelta".to_string(), json!(delta.rx_err_delta));
            drop_obj.insert("txErrDelta".to_string(), json!(delta.tx_err_delta));
            drop_obj.insert("rxDropPct".to_string(), json!(delta.rx_drop_pct));
            drop_obj.insert("txDropPct".to_string(), json!(delta.tx_drop_pct));
        }
    }
    if wg_active {
        if let Some(wg_obj) = data.get_mut("wgTunnel").and_then(Value::as_object_mut) {
            wg_obj.insert("rxBps".to_string(), json!(delta.wg_rx_bps));
            wg_obj.insert("txBps".to_string(), json!(delta.wg_tx_bps));
        }
    }
    if let Some(root) = data.as_object_mut() {
        root.insert("nodeId".to_string(), json!(meta.target.node_id));
        root.insert("sshLatencyMs".to_string(), json!(elapsed_ms));
        root.insert("sshPort".to_string(), json!(meta.target.ssh_port));
        root.insert("servicePort".to_string(), json!(meta.service_port));
        root.insert("monthlyQuotaGB".to_string(), json!(meta.monthly_quota_gb));
        root.insert(
            "trafficBillingMode".to_string(),
            json!(meta.traffic_billing_mode),
        );
        root.insert(
            "portBandwidthMbps".to_string(),
            json!(meta.port_bandwidth_mbps),
        );
        root.insert("serverName".to_string(), json!(meta.server_name));
        root.insert("providerName".to_string(), json!(meta.provider_name));
        root.insert("host".to_string(), json!(meta.target.host));
    }
    Ok(json!({ "ok": true, "data": data }))
}

#[tauri::command]
pub async fn get_users(state: State<'_, AppState>) -> Result<Value, SshError> {
    let cfg = load_config();
    let (data, _) = state
        .ssh
        .call("users", json!({}), SSH_DEFAULT_CALL_TIMEOUT_MS)
        .await?;

    let port = data["listenPort"].as_u64().unwrap_or(8443);
    let sni = data["sni"].as_str().unwrap_or(DEFAULT_SNI);
    let short_id = data["shortId"].as_str().unwrap_or("");

    let enrich = |arr: Option<&Vec<Value>>| -> Vec<Value> {
        arr.cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|mut u| {
                let name = u["name"].as_str().unwrap_or("").to_string();
                let uid = u["uuid"].as_str().unwrap_or("").to_string();
                let flow = u["flow"].as_str().unwrap_or("").to_string();
                let link = build_vless_link(&cfg, &name, &uid, &flow, port, sni, short_id);
                if let Some(obj) = u.as_object_mut() {
                    obj.insert("vlessLink".to_string(), json!(link));
                }
                u
            })
            .collect()
    };

    Ok(json!({
        "ok": true,
        "listenPort": port,
        "sni": sni,
        "shortId": short_id,
        "publicKeySet": !cfg.reality_public_key.is_empty(),
        "antiChinaEnabled": data["antiChinaEnabled"].as_bool().unwrap_or(false),
        "activeUsers": enrich(data["activeUsers"].as_array()),
        "disabledUsers": enrich(data["disabledUsers"].as_array())
    }))
}

#[tauri::command]
pub async fn add_user(
    name: String,
    uuid: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let trimmed = name.trim();
    let name_re =
        MEMBER_NAME_RE.get_or_init(|| Regex::new(MEMBER_NAME_PATTERN).expect("valid member regex"));
    if !name_re.is_match(trimmed) {
        return Err(bad_request(
            "成员名称仅支持 1-24 位中英文、数字、下划线或短横线",
        ));
    }
    let uid = match uuid.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            Uuid::parse_str(raw).map_err(|_| bad_request("UUID 格式无效"))?;
            raw.to_string()
        }
        None => Uuid::new_v4().to_string(),
    };

    let (res, _) = state
        .ssh
        .call(
            "mutate",
            json!({ "action": "add_user", "name": trimmed, "uuid": uid }),
            SSH_MUTATE_CALL_TIMEOUT_MS,
        )
        .await?;
    Ok(res)
}

#[tauri::command]
pub async fn edit_vps_user(
    uuid: String,
    name: String,
    new_uuid: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let trimmed = name.trim();
    let name_re =
        MEMBER_NAME_RE.get_or_init(|| Regex::new(MEMBER_NAME_PATTERN).expect("valid member regex"));
    if !name_re.is_match(trimmed) {
        return Err(bad_request(
            "成员名称仅支持 1-24 位中英文、数字、下划线或短横线",
        ));
    }
    let validated_new_uid = match new_uuid.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            Uuid::parse_str(raw).map_err(|_| bad_request("新 UUID 格式无效"))?;
            Some(raw.to_string())
        }
        None => None,
    };
    let (res, _) = state
        .ssh
        .call(
            "mutate",
            json!({
                "action": "edit_user",
                "uuid": uuid,
                "name": trimmed,
                "newUuid": validated_new_uid
            }),
            SSH_MUTATE_CALL_TIMEOUT_MS,
        )
        .await?;
    Ok(res)
}

#[tauri::command]
pub async fn toggle_user(
    uuid: String,
    enable: bool,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let action = if enable { "resume_user" } else { "pause_user" };
    let (res, _) = state
        .ssh
        .call(
            "mutate",
            json!({ "action": action, "uuid": uuid }),
            SSH_MUTATE_CALL_TIMEOUT_MS,
        )
        .await?;
    Ok(res)
}

#[tauri::command]
pub async fn delete_user(uuid: String, state: State<'_, AppState>) -> Result<Value, SshError> {
    let (res, _) = state
        .ssh
        .call(
            "mutate",
            json!({ "action": "delete_user", "uuid": uuid }),
            SSH_MUTATE_CALL_TIMEOUT_MS,
        )
        .await?;
    Ok(res)
}

#[tauri::command]
pub async fn toggle_antichina(
    enable: bool,
    node_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let cfg = load_config();
    let meta = resolve_vps_target(&cfg, node_id.as_deref())?;
    let (res, _) = state
        .ssh
        .call_target(
            &meta.target,
            "mutate",
            json!({ "action": "toggle_antichina", "enable": enable }),
            SSH_MUTATE_CALL_TIMEOUT_MS,
        )
        .await?;
    Ok(res)
}

#[tauri::command]
pub async fn get_audit(
    node_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let cfg = load_config();
    let meta = resolve_vps_target(&cfg, node_id.as_deref())?;
    let (data, _) = state
        .ssh
        .call_target(
            &meta.target,
            "audit",
            json!({}),
            SSH_DEFAULT_CALL_TIMEOUT_MS,
        )
        .await?;
    Ok(json!({ "ok": true, "data": data }))
}

#[tauri::command]
pub async fn configure_audit(
    enable: bool,
    log_level: Option<String>,
    node_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let cfg = load_config();
    let meta = resolve_vps_target(&cfg, node_id.as_deref())?;
    let (res, _) = state
        .ssh
        .call_target(
            &meta.target,
            "mutate",
            json!({
                "action": "configure_audit",
                "enable": enable,
                "port": cfg.clash_api_port,
                "logLevel": log_level
            }),
            SSH_MUTATE_CALL_TIMEOUT_MS,
        )
        .await?;
    Ok(res)
}

#[tauri::command]
pub async fn close_vps_conn(
    id: String,
    node_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let cfg = load_config();
    let meta = resolve_vps_target(&cfg, node_id.as_deref())?;
    if id.trim().is_empty() {
        return Err(bad_request("缺少连接 ID"));
    }
    let (res, _) = state
        .ssh
        .call_target(
            &meta.target,
            "close_conn",
            json!({ "id": id }),
            SSH_DEFAULT_CALL_TIMEOUT_MS,
        )
        .await?;
    Ok(res)
}

#[tauri::command]
pub async fn get_logs(
    lines: u64,
    node_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let cfg = load_config();
    let meta = resolve_vps_target(&cfg, node_id.as_deref())?;
    let clamped = lines.clamp(20, 400);
    let (res, _) = state
        .ssh
        .call_target(
            &meta.target,
            "logs",
            json!({ "lines": clamped }),
            SSH_DEFAULT_CALL_TIMEOUT_MS,
        )
        .await?;
    Ok(json!({
        "ok": true,
        "logs": res["logs"],
        "source": res.get("source").cloned().unwrap_or_else(|| json!("sing-box")),
        "installed": res.get("installed").cloned().unwrap_or(Value::Bool(true))
    }))
}

#[tauri::command]
pub async fn run_service_action(
    action: String,
    node_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let cfg = load_config();
    let meta = resolve_vps_target(&cfg, node_id.as_deref())?;
    let (res, _) = state
        .ssh
        .call_target(
            &meta.target,
            "service",
            json!({ "action": action }),
            SSH_MUTATE_CALL_TIMEOUT_MS,
        )
        .await?;
    Ok(json!({ "ok": true, "output": res["output"] }))
}

#[tauri::command]
pub async fn check_vps_ip(
    node_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let cfg = load_config();
    let meta = resolve_vps_target(&cfg, node_id.as_deref())?;
    let (data, _) = state
        .ssh
        .call_target(
            &meta.target,
            "ipcheck",
            json!({}),
            SSH_DEFAULT_CALL_TIMEOUT_MS,
        )
        .await?;
    Ok(json!({ "ok": true, "data": data }))
}

#[tauri::command]
pub async fn get_singbox_config(
    node_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let cfg = load_config();
    let meta = resolve_vps_target(&cfg, node_id.as_deref())?;
    let mut data = read_vps_inbounds(&state.ssh, &cfg, &meta.target, false).await?;
    if let Some(obj) = data.as_object_mut() {
        obj.insert("host".to_string(), json!(meta.target.host));
        obj.insert("publicKey".to_string(), json!(meta.reality_public_key));
    }
    Ok(json!({ "ok": true, "data": data }))
}

#[tauri::command]
pub async fn restore_singbox_backup(
    backup: String,
    node_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let cfg = load_config();
    let meta = resolve_vps_target(&cfg, node_id.as_deref())?;
    let node = posix_node(&cfg, &meta.target.node_id)?;
    if node.singbox_config_path != crate::constants::DEFAULT_NAT_SINGBOX_CONFIG {
        match state.ssh.call_target(
            &meta.target,
            "sb_inbound",
            json!({ "op": "restore", "backup": backup }),
            INBOUND_APPLY_TIMEOUT_MS,
        ).await {
            Ok((value, _)) => return Ok(value),
            Err(err) if err.code == "NO_PYTHON3" => {}
            Err(err) => return Err(err),
        }
    }
    restore_alpine_backup(&node, &cfg.key_path, &backup).await
}

// ---------- 三端统一入站协议增删改 & 跨节点用户归属矩阵 ----------

fn find_nat_node(cfg: &AppConfig, node_id: &str) -> Result<NatNodeConfig, SshError> {
    cfg.nat_nodes
        .iter()
        .find(|n| n.id == node_id)
        .cloned()
        .ok_or_else(|| bad_request("未找到指定的 NAT 节点"))
}

/// 将主 VPS 投影到既有轻量适配器，确保无 Python 时读写和导出使用同一份配置。
fn posix_node(cfg: &AppConfig, id: &str) -> Result<NatNodeConfig, SshError> {
    if id != "vps_main" {
        return find_nat_node(cfg, id);
    }
    let path = &cfg.engine_profile.config_path;
    Ok(NatNodeConfig {
        id: id.into(),
        name: cfg.name.clone(),
        node_role: "vps".into(),
        public_ip: cfg.host.clone(),
        ssh_port: cfg.ssh_port,
        ssh_user: cfg.user.clone(),
        ssh_key_path: cfg.key_path.clone(),
        reality_public_key: cfg.reality_public_key.clone(),
        singbox_config_path: if path.is_empty() {
            DEFAULT_VPS_SINGBOX_CONFIG.into()
        } else {
            path.clone()
        },
        ..Default::default()
    })
}

async fn read_vps_inbounds(
    ssh: &PersistentSshClient,
    cfg: &AppConfig,
    target: &SshTarget,
    fast: bool,
) -> Result<Value, SshError> {
    let node = posix_node(cfg, &target.node_id)?;
    if node.singbox_config_path != crate::constants::DEFAULT_NAT_SINGBOX_CONFIG {
        match ssh
            .call_target(target, "sb_config", json!({}), SSH_DEFAULT_CALL_TIMEOUT_MS)
            .await
        {
            Ok((data, _)) => return Ok(data),
            Err(err) if err.code == "NO_PYTHON3" => {}
            Err(err) => return Err(err),
        }
    }
    if fast {
        fetch_alpine_config_fast(&node, &cfg.key_path).await
    } else {
        fetch_alpine_config(&node, &cfg.key_path).await
    }
}

fn record_inbound(
    cfg: &mut AppConfig,
    node: &NatNodeConfig,
    key: Option<&str>,
    port: Option<u16>,
) -> Result<(), String> {
    let current = posix_node(cfg, &node.id).map_err(|err| err.error)?;
    if current.public_ip != node.public_ip
        || current.ssh_port != node.ssh_port
        || current.ssh_user != node.ssh_user
    {
        return Err("操作期间机器绑定已更改，请重新读取节点".into());
    }
    if node.id == "vps_main" {
        if let Some(key) = key {
            cfg.reality_public_key = key.into();
        }
        if let Some(port) = port {
            cfg.service_port = port;
        }
    } else if let Some(target) = cfg.nat_nodes.iter_mut().find(|n| n.id == node.id) {
        if let Some(key) = key {
            target.reality_public_key = key.into();
        }
        if let Some(port) = port {
            target.service_port = port;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn mutate_node_inbound(
    node_id: String,
    payload: InboundMutateInput,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    crate::alpine::config::validate_inbound_tls(&payload)?;
    let cfg = load_config();
    let node = posix_node(&cfg, &node_id)?;
    if payload.setup && payload.op == "sync_setup" {
        let target = resolve_vps_target(&cfg, Some(&node_id))?.target;
        let data = read_vps_inbounds(&state.ssh, &cfg, &target, true).await?;
        let port = payload
            .port
            .filter(|port| *port != 0)
            .ok_or_else(|| bad_request("请提供已创建的服务端口"))?;
        let matches = data["inbounds"].as_array().is_some_and(|items| {
            items.iter().any(|item| {
                item["tag"].as_str() == payload.tag.as_deref()
                    && item["type"].as_str() == payload.proto.as_deref()
                    && item["listenPort"].as_u64() == Some(u64::from(port))
            })
        });
        if !matches {
            return Err(bad_request("未找到对应的远端入站，请重新体检"));
        }
        let key = payload.public_key.as_deref().filter(|key| !key.is_empty());
        if let Some(key) = key {
            if payload.proto.as_deref() != Some("vless")
                || key.len() != 43
                || !key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            {
                return Err(bad_request("Reality 公钥格式不正确"));
            }
        }
        try_update_config(|cfg| record_inbound(cfg, &node, key, Some(port)))
            .map_err(|err| SshError::new("CONFIG_SAVE_ERR", err, None))?;
        return Ok(json!({"ok": true}));
    }
    if matches!(payload.op.as_str(), "add" | "edit") {
        let tag_re = INBOUND_TAG_RE
            .get_or_init(|| Regex::new(INBOUND_TAG_PATTERN).expect("valid inbound tag regex"));
        if payload
            .tag
            .as_deref()
            .is_some_and(|tag| !tag_re.is_match(tag))
        {
            return Err(bad_request(
                "节点标识仅支持 2-32 位英文字母、数字、下划线或短横线",
            ));
        }
    }
    let use_rpc = node.node_role == "vps"
        && node.ssh_port > 0
        && node.singbox_config_path != crate::constants::DEFAULT_NAT_SINGBOX_CONFIG;
    let mut response = None;
    if use_rpc {
        let meta = resolve_vps_target(&cfg, Some(&node_id))?;
        let mut params = json!(&payload);
        if let Some(fields) = params.as_object_mut() {
            fields.retain(|_, value| !value.is_null());
        }
        match state
            .ssh
            .call_target(&meta.target, "sb_inbound", params, INBOUND_APPLY_TIMEOUT_MS)
            .await
        {
            Ok((value, _)) => response = Some(value),
            Err(err) if err.code == "NO_PYTHON3" => {}
            Err(err) => return Err(err),
        }
    }
    let result = match response {
        Some(value) => value,
        None => {
            mutate_alpine_inbound(&node, &cfg.key_path, &payload)
                .await?
                .0
        }
    };
    let key = result["publicKey"].as_str().filter(|key| !key.is_empty());
    let port = payload
        .port
        .filter(|_| payload.setup && payload.op == "add");
    if key.is_some() || port.is_some() {
        try_update_config(|cfg| record_inbound(cfg, &node, key, port)).map_err(|error| {
            SshError::new(
                "CONFIG_SAVE_ERR",
                format!("远端已生效，本机节点信息保存失败：{error}"),
                key.map(str::to_owned),
            )
        })?;
    }
    Ok(result)
}

#[tauri::command]
pub async fn get_all_nodes_users(state: State<'_, AppState>) -> Result<Value, SshError> {
    let cfg = load_config();
    let vps_region = if cfg.region.trim().is_empty() {
        "US".to_string()
    } else {
        cfg.region.trim().to_string()
    };

    // 主 VPS 与全部 NAT 节点完全并发拉取，且 NAT 使用轻量单次 SSH (跳过备份清单)
    let vps_fut = async {
        if cfg.host.trim().is_empty() {
            return None;
        }
        let target = resolve_vps_target(&cfg, None).ok()?.target;
        let item = match read_vps_inbounds(&state.ssh, &cfg, &target, true).await {
            Ok(data) => json!({
                "nodeId": "vps_main",
                "nodeKind": "vps", "nodeRole": "vps", "topologyRole": cfg.topology_role,
                "name": cfg.name,
                "region": vps_region,
                "host": cfg.host,
                "publicKey": cfg.reality_public_key,
                "installed": data.get("installed").and_then(Value::as_bool).unwrap_or(true),
                "ok": true,
                "inbounds": data.get("inbounds").cloned().unwrap_or_else(|| json!([]))
            }),
            Err(err) => json!({
                "nodeId": "vps_main",
                "nodeKind": "vps", "nodeRole": "vps", "topologyRole": cfg.topology_role,
                "name": cfg.name,
                "region": vps_region,
                "host": cfg.host,
                "ok": false,
                "error": err.error,
                "inbounds": []
            }),
        };
        Some(item)
    };

    let nats_fut = async {
        let mut nat_handles = Vec::with_capacity(cfg.nat_nodes.len());
        for nat in cfg.nat_nodes.clone() {
            let fallback_key = cfg.key_path.clone();
            let ssh = Arc::clone(&state.ssh);
            nat_handles.push(tokio::spawn(async move {
                if nat.ssh_port == 0 || nat.public_ip.trim().is_empty() {
                    return json!({
                        "nodeId": nat.id,
                        "nodeKind": "nat", "nodeRole": if nat.node_role == "vps" { "vps" } else { "nat" }, "topologyRole": nat.topology_role,
                        "name": nat.name,
                        "region": nat.region,
                        "host": nat.public_ip,
                        "publicKey": nat.reality_public_key,
                        "ok": false,
                        "error": "未配置 SSH 映射端口",
                        "inbounds": []
                    });
                }
                let result = if nat.node_role == "vps" && nat.singbox_config_path != crate::constants::DEFAULT_NAT_SINGBOX_CONFIG {
                    let target = SshTarget { node_id: nat.id.clone(), host: nat.public_ip.clone(), ssh_port: nat.ssh_port,
                        user: nat.ssh_user.clone(), key_path: if nat.ssh_key_path.is_empty() { fallback_key.clone() } else { nat.ssh_key_path.clone() } };
                    match ssh.call_target(&target, "sb_config", json!({}), SSH_DEFAULT_CALL_TIMEOUT_MS).await {
                        Ok((data, _)) => Ok(data),
                        Err(error) if error.code == "NO_PYTHON3" => fetch_alpine_config_fast(&nat, &fallback_key).await,
                        Err(error) => Err(error),
                    }
                } else { fetch_alpine_config_fast(&nat, &fallback_key).await };
                match result {
                    Ok(data) => json!({
                        "nodeId": nat.id,
                        "nodeKind": if nat.node_role == "vps" { "vps" } else { "nat" }, "nodeRole": if nat.node_role == "vps" { "vps" } else { "nat" }, "topologyRole": nat.topology_role,
                        "name": nat.name,
                        "region": nat.region,
                        "host": nat.public_ip,
                        "publicKey": nat.reality_public_key,
                        "installed": data.get("installed").and_then(Value::as_bool).unwrap_or(true),
                        "ok": true,
                        "inbounds": data.get("inbounds").cloned().unwrap_or_else(|| json!([]))
                    }),
                    Err(err) => json!({
                        "nodeId": nat.id,
                        "nodeKind": "nat", "nodeRole": if nat.node_role == "vps" { "vps" } else { "nat" }, "topologyRole": nat.topology_role,
                        "name": nat.name,
                        "region": nat.region,
                        "host": nat.public_ip,
                        "ok": false,
                        "error": err.error,
                        "inbounds": []
                    }),
                }
            }));
        }
        let mut list = Vec::with_capacity(nat_handles.len());
        for h in nat_handles {
            if let Ok(item) = h.await {
                list.push(item);
            }
        }
        list
    };

    let (vps_opt, nat_items) = tokio::join!(vps_fut, nats_fut);
    let mut nodes = Vec::with_capacity(nat_items.len() + 1);
    if let Some(v) = vps_opt {
        nodes.push(v);
    }
    nodes.extend(nat_items);

    Ok(json!({ "ok": true, "nodes": nodes }))
}

// ---------- Alpine NAT 深度托管、备份、实时审计与宿主机多出口控制命令 ----------

#[tauri::command]
pub async fn probe_node_capabilities(node_id: String) -> Result<Value, SshError> {
    let cfg = load_config();
    if node_id == "vps_main" {
        return probe_vps_capabilities_ssh(&cfg).await;
    }
    let node = find_nat_node(&cfg, &node_id)?;
    probe_node_capabilities_ssh(&node, &cfg.key_path).await
}

#[tauri::command]
pub async fn get_nat_alpine_overview(node_id: String) -> Result<Value, SshError> {
    let cfg = load_config();
    let node = find_nat_node(&cfg, &node_id)?;
    fetch_alpine_overview(&node, &cfg.key_path).await
}

#[tauri::command]
pub async fn get_nat_alpine_config(node_id: String) -> Result<Value, SshError> {
    let cfg = load_config();
    let node = find_nat_node(&cfg, &node_id)?;
    fetch_alpine_config(&node, &cfg.key_path).await
}

#[tauri::command]
pub async fn get_nat_alpine_logs(node_id: String, lines: u64) -> Result<Value, SshError> {
    let cfg = load_config();
    let node = find_nat_node(&cfg, &node_id)?;
    fetch_alpine_logs(&node, &cfg.key_path, lines).await
}

#[tauri::command]
pub async fn run_nat_alpine_action(node_id: String, action: String) -> Result<Value, SshError> {
    let cfg = load_config();
    let node = find_nat_node(&cfg, &node_id)?;
    run_alpine_service_action(&node, &cfg.key_path, &action).await
}

#[tauri::command]
pub async fn restore_nat_alpine_backup(node_id: String, backup: String) -> Result<Value, SshError> {
    let cfg = load_config();
    let node = find_nat_node(&cfg, &node_id)?;
    restore_alpine_backup(&node, &cfg.key_path, &backup).await
}

#[tauri::command]
pub async fn get_nat_alpine_audit(node_id: String) -> Result<Value, SshError> {
    let cfg = load_config();
    let node = find_nat_node(&cfg, &node_id)?;
    fetch_alpine_audit(&node, &cfg.key_path).await
}

#[tauri::command]
pub async fn configure_nat_alpine_audit(node_id: String, enable: bool) -> Result<Value, SshError> {
    let cfg = load_config();
    let node = find_nat_node(&cfg, &node_id)?;
    configure_alpine_audit(&node, &cfg.key_path, enable).await
}

#[tauri::command]
pub async fn close_nat_alpine_conn(node_id: String, id: String) -> Result<Value, SshError> {
    let cfg = load_config();
    let node = find_nat_node(&cfg, &node_id)?;
    close_alpine_conn(&node, &cfg.key_path, &id).await
}

// ---------- 持久化成员流量账本、本地配额与零暴露远端 sing-box 面板隧道 ----------

#[tauri::command]
pub async fn manage_node_ledger(
    node_id: String,
    action: String,
    username: Option<String>,
    scope: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let cfg = load_config();
    let is_vps = node_id == "vps_main" || find_nat_node(&cfg, &node_id)?.node_role == "vps";
    if is_vps {
        let meta = resolve_vps_target(&cfg, Some(&node_id))?;
        match state
            .ssh
            .call_target(
                &meta.target,
                "ledger_manage",
                json!({"action": action, "username": username, "scope": scope}),
                SSH_MUTATE_CALL_TIMEOUT_MS,
            )
            .await
        {
            Ok((result, _)) => return Ok(result),
            Err(error) if error.code == "NO_PYTHON3" && node_id != "vps_main" => {}
            Err(error) => return Err(error),
        }
    }
    let node = find_nat_node(&cfg, &node_id)?;
    manage_alpine_ledger(
        &node,
        &cfg.key_path,
        &action,
        username.as_deref(),
        scope.as_deref(),
    )
    .await
}

#[tauri::command]
pub fn save_member_quota(
    node_id: String,
    username: String,
    quota_gb: f64,
) -> Result<Value, SshError> {
    let nid = node_id.trim();
    let uname = username.trim();
    if nid.is_empty() || uname.is_empty() {
        return Err(bad_request("缺少节点或成员标识"));
    }
    if !quota_gb.is_finite() || quota_gb < 0.0 || quota_gb > 1_000_000.0 {
        return Err(bad_request("配额数值无效"));
    }
    let key = format!("{nid}::{uname}");
    let saved = update_config(|cfg| {
        if quota_gb <= 0.0 {
            cfg.member_quotas_gb.remove(&key);
        } else {
            cfg.member_quotas_gb
                .insert(key, (quota_gb * 100.0).round() / 100.0);
        }
    })
    .map_err(|e| SshError::new("CONFIG_SAVE_ERR", e, None))?;
    Ok(json!({
        "ok": true,
        "memberQuotasGb": saved.member_quotas_gb
    }))
}

#[tauri::command]
pub async fn open_remote_singbox_panel(
    node_id: String,
    theme: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let cfg = load_config();
    let target = if node_id == "vps_main" {
        let (info, _) = state
            .ssh
            .call("clash_info", json!({}), SSH_DEFAULT_CALL_TIMEOUT_MS)
            .await?;
        let ctrl = info
            .get("controller")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let secret = info
            .get("secret")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if ctrl.is_empty() {
            return Err(SshError::new(
                "CLASH_API_OFF",
                "主 VPS 尚未开启 127.0.0.1 本地统计接口，请先在「成员流量与在线监控」中点击一键开启",
                None,
            ));
        }
        TunnelTarget {
            node_id: "vps_main".to_string(),
            node_name: if cfg.name.trim().is_empty() {
                "主 VPS".to_string()
            } else {
                cfg.name.clone()
            },
            ssh_host: cfg.host.clone(),
            ssh_port: cfg.ssh_port,
            ssh_user: cfg.user.clone(),
            ssh_key_path: cfg.key_path.clone(),
            remote_controller: ctrl,
            secret,
        }
    } else {
        let node = find_nat_node(&cfg, &node_id)?;
        let (ctrl, secret) = fetch_alpine_clash_info(&node, &cfg.key_path).await?;
        if ctrl.is_empty() {
            return Err(SshError::new(
                "CLASH_API_OFF",
                format!(
                    "「{}」尚未开启 127.0.0.1 本地统计接口，请先在「成员流量与在线监控」中点击一键开启",
                    node.name
                ),
                None,
            ));
        }
        let key_path = if node.ssh_key_path.trim().is_empty() {
            cfg.key_path.clone()
        } else {
            node.ssh_key_path.clone()
        };
        TunnelTarget {
            node_id: node.id.clone(),
            node_name: node.name.clone(),
            ssh_host: node.public_ip.clone(),
            ssh_port: node.ssh_port,
            ssh_user: node.ssh_user.clone(),
            ssh_key_path: key_path,
            remote_controller: ctrl,
            secret,
        }
    };

    state
        .tunnels
        .open_panel(&app, target, theme.as_deref().unwrap_or("light"))
        .await
}

#[tauri::command]
pub async fn poll_remote_singbox_panel(
    node_id: String,
    include_rules: Option<bool>,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    state
        .tunnels
        .poll_panel(&node_id, include_rules.unwrap_or(false))
        .await
}

#[tauri::command]
pub async fn close_remote_singbox_panel(
    node_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    state.tunnels.close_node(&node_id).await;
    let label = panel_window_label(&node_id);
    if let Some(win) = app.get_webview_window(&label) {
        let _ = win.close();
    }
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn close_remote_singbox_panel_conn(
    node_id: String,
    id: String,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    if id.trim().is_empty() {
        return Err(bad_request("缺少连接 ID"));
    }
    state.tunnels.close_panel_conn(&node_id, &id).await
}

#[tauri::command]
pub async fn get_nat_exit_status(node_id: String) -> Result<Value, SshError> {
    let cfg = load_config();
    let node = find_nat_node(&cfg, &node_id)?;
    let (data, snapshot) = fetch_nat_exit_status(&node, &cfg.key_path).await?;
    if let Some(snap) = snapshot {
        let _ = update_config(|c| {
            if let Some(target) = c.nat_nodes.iter_mut().find(|n| n.id == node_id) {
                target.traffic_snapshot = Some(snap);
            }
        });
    }
    Ok(data)
}

#[tauri::command]
pub async fn get_nat_exit_latency(node_id: String) -> Result<Value, SshError> {
    let cfg = load_config();
    let node = find_nat_node(&cfg, &node_id)?;
    fetch_nat_exit_latency(&node, &cfg.key_path).await
}

#[tauri::command]
pub async fn switch_nat_exit_cmd(node_id: String, exit_code: String) -> Result<Value, SshError> {
    let cfg = load_config();
    let node = find_nat_node(&cfg, &node_id)?;
    let (data, snapshot) = switch_nat_exit(&node, &cfg.key_path, &exit_code).await?;
    if let Some(snap) = snapshot {
        let _ = update_config(|c| {
            if let Some(target) = c.nat_nodes.iter_mut().find(|n| n.id == node_id) {
                target.traffic_snapshot = Some(snap);
            }
        });
    }
    Ok(data)
}

#[tauri::command]
pub async fn run_nat_exit_diag(node_id: String) -> Result<Value, SshError> {
    let cfg = load_config();
    let node = find_nat_node(&cfg, &node_id)?;
    run_nat_exit_diagnostics(&node, &cfg.key_path).await
}

// ---------- 多账号独立沙箱窗口、双模按需流量同步与 TCP 测速命令 ----------

#[tauri::command]
pub async fn open_account_window(
    profile_id: String,
    title: String,
    url: String,
    app: AppHandle,
) -> Result<Value, SshError> {
    open_isolated_window(&app, &profile_id, &title, &url).await
}

#[tauri::command]
pub async fn clear_account_session(profile_id: String, app: AppHandle) -> Result<Value, SshError> {
    clear_isolated_session(&app, &profile_id).await
}

#[tauri::command]
pub fn get_account_sessions_status(profile_ids: Vec<String>, app: AppHandle) -> Value {
    let mut map = HashMap::new();
    for pid in profile_ids {
        map.insert(pid.clone(), has_isolated_session(&app, &pid));
    }
    json!({ "ok": true, "sessions": map })
}

#[tauri::command]
pub async fn sync_dashboard_traffic(
    target_kind: String,
    target_id: String,
    silent_only: Option<bool>,
    app: AppHandle,
) -> Result<Value, SshError> {
    let cfg = load_config();
    let (profile_id, title, url) = match target_kind.as_str() {
        "account" => {
            let acc = cfg
                .provider_accounts
                .iter()
                .find(|a| a.id == target_id)
                .ok_or_else(|| bad_request("未找到指定服务商账号"))?;
            (
                acc.profile_id.clone(),
                format!("{} · 独立隔离窗口", acc.name),
                acc.portal_url.clone(),
            )
        }
        "nat" => {
            let nat = find_nat_node(&cfg, &target_id)?;
            (
                nat.provider_profile_id.clone(),
                format!("{} · NAT 控制台", nat.name),
                nat.portal_url.clone(),
            )
        }
        _ => return Err(bad_request("无效的识别目标类型")),
    };

    match scrape_window_traffic(
        &app,
        &profile_id,
        &title,
        &url,
        silent_only.unwrap_or(false),
    )
    .await?
    {
        ScrapeOutcome::NeedsWindowReady(msg) => Ok(json!({
            "ok": true,
            "needsWindowReady": true,
            "message": msg
        })),
        ScrapeOutcome::Captured(snap) => {
            let snap_clone = snap.clone();
            let saved = update_config(|c| {
                if target_kind == "account" {
                    if let Some(acc) = c.provider_accounts.iter_mut().find(|a| a.id == target_id) {
                        if !snap_clone.expires_at.is_empty() && acc.expires_at.is_empty() {
                            acc.expires_at = snap_clone.expires_at.clone();
                        }
                        acc.traffic_snapshot = Some(snap_clone);
                    }
                } else if let Some(nat) = c.nat_nodes.iter_mut().find(|n| n.id == target_id) {
                    if !snap_clone.expires_at.is_empty() && nat.expires_at.is_empty() {
                        nat.expires_at = snap_clone.expires_at.clone();
                    }
                    nat.traffic_snapshot = Some(snap_clone);
                }
            })
            .map_err(|e| SshError::new("CONFIG_SAVE_ERR", e, None))?;
            Ok(json!({
                "ok": true,
                "needsWindowReady": false,
                "snapshot": snap,
                "config": saved
            }))
        }
    }
}

#[tauri::command]
pub async fn sync_subscription_traffic(
    account_id: String,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let cfg = load_config();
    let sub_url = cfg
        .provider_accounts
        .iter()
        .find(|a| a.id == account_id)
        .map(|a| a.subscription_url.trim().to_string())
        .ok_or_else(|| bad_request("未找到指定服务商账号"))?;
    if sub_url.is_empty() {
        return Err(bad_request(
            "该卡片尚未填写订阅链接，请点「编辑」填写或改用「识别流量」",
        ));
    }

    let (snap, via_proxy) = match fetch_subscription_snapshot(&sub_url, None).await {
        Ok(res) => res,
        Err(direct_err) if direct_err.code == "SUB_ERR" => {
            let port = state
                .mihomo
                .detect_mixed_port(&cfg)
                .await
                .unwrap_or(DEFAULT_MIHOMO_MIXED_PORT);
            let proxy_url = format!("http://127.0.0.1:{port}");
            fetch_subscription_snapshot(&sub_url, Some(&proxy_url))
                .await
                .map_err(|_| {
                    SshError::new(
                        "SUB_ERR",
                        format!("直连与本机代理(:{port})均未拉通：{}", direct_err.error),
                        None,
                    )
                })?
        }
        Err(err) => return Err(err),
    };

    let snap_clone = snap.clone();
    let saved = update_config(|c| {
        if let Some(acc) = c.provider_accounts.iter_mut().find(|a| a.id == account_id) {
            if !snap_clone.expires_at.is_empty() && acc.expires_at.is_empty() {
                acc.expires_at = snap_clone.expires_at.clone();
            }
            acc.traffic_snapshot = Some(snap_clone);
        }
    })
    .map_err(|e| SshError::new("CONFIG_SAVE_ERR", e, None))?;
    Ok(json!({
        "ok": true,
        "viaProxy": via_proxy,
        "snapshot": snap,
        "config": saved
    }))
}

#[tauri::command]
pub async fn tcp_ping_host(host: String, port: u16) -> Result<Value, SshError> {
    tcp_ping(&host, port).await
}

// ---------- 本机 Mihomo / Clash API 联动命令 ----------

#[tauri::command]
pub async fn get_mihomo_status(state: State<'_, AppState>) -> Result<Value, SshError> {
    let cfg = load_config();
    Ok(state.mihomo.get_status(&cfg).await)
}

#[tauri::command]
pub async fn probe_connectivity(state: State<'_, AppState>) -> Result<Value, SshError> {
    Ok(state.mihomo.probe_connectivity().await)
}

#[tauri::command]
pub async fn set_mihomo_mode(mode: String, state: State<'_, AppState>) -> Result<Value, SshError> {
    let cfg = load_config();
    state
        .mihomo
        .set_mode(&cfg, &mode)
        .await
        .map_err(|e| SshError::new("MIHOMO_ERR", e, None))
}

#[tauri::command]
pub async fn select_mihomo_node(
    group: String,
    name: String,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let cfg = load_config();
    state
        .mihomo
        .select_node(&cfg, &group, &name)
        .await
        .map_err(|e| SshError::new("MIHOMO_ERR", e, None))
}

#[tauri::command]
pub async fn test_mihomo_delay(
    name: String,
    test_url: Option<String>,
    timeout_ms: Option<u64>,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let cfg = load_config();
    state
        .mihomo
        .test_delay(&cfg, &name, test_url.as_deref(), timeout_ms)
        .await
        .map_err(|e| SshError::new("MIHOMO_ERR", e, None))
}

#[tauri::command]
pub async fn test_mihomo_group_delay(
    group: String,
    test_url: Option<String>,
    timeout_ms: Option<u64>,
    state: State<'_, AppState>,
) -> Result<Value, SshError> {
    let cfg = load_config();
    state
        .mihomo
        .test_group_delays(&cfg, &group, test_url.as_deref(), timeout_ms)
        .await
        .map_err(|e| SshError::new("MIHOMO_ERR", e, None))
}

#[tauri::command]
pub async fn get_mihomo_rules(state: State<'_, AppState>) -> Result<Value, SshError> {
    let cfg = load_config();
    state
        .mihomo
        .get_rules(&cfg)
        .await
        .map_err(|e| SshError::new("MIHOMO_ERR", e, None))
}

#[tauri::command]
pub async fn close_mihomo_conn(id: String, state: State<'_, AppState>) -> Result<Value, SshError> {
    let cfg = load_config();
    state
        .mihomo
        .close_connection(&cfg, &id)
        .await
        .map_err(|e| SshError::new("MIHOMO_ERR", e, None))
}

// ---------- 原生桌面体验命令 ----------

#[tauri::command]
pub fn set_window_theme(theme: String, app: AppHandle) -> Result<(), SshError> {
    let win = app
        .get_webview_window(MAIN_WINDOW_LABEL)
        .ok_or_else(|| SshError::new("WINDOW_ERR", "主窗口不可用", None))?;
    let target = if theme == "dark" {
        Theme::Dark
    } else {
        Theme::Light
    };
    win.set_theme(Some(target))
        .map_err(|e| SshError::new("THEME_ERR", format!("同步标题栏主题失败: {e}"), None))
}

#[tauri::command]
pub fn open_external_url(url: String, app: AppHandle) -> Result<(), SshError> {
    let trimmed = url.trim();
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err(bad_request("仅允许打开 http:// 或 https:// 外部链接"));
    }
    app.opener()
        .open_url(trimmed, None::<&str>)
        .map_err(|e| SshError::new("OPENER_ERR", format!("打开系统浏览器失败: {e}"), None))
}

fn sanitize_export_filename(raw: &str) -> Result<String, SshError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
    {
        return Err(bad_request("导出文件名非法，不允许包含路径分隔符或 .."));
    }
    let cleaned: String = trimmed
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let lower = cleaned.to_ascii_lowercase();
    if !(lower.ends_with(".yaml")
        || lower.ends_with(".yml")
        || lower.ends_with(".js")
        || lower.ends_with(".txt"))
    {
        return Err(bad_request("仅允许导出 .yaml / .yml / .js / .txt 配置文件"));
    }
    Ok(cleaned)
}

fn strip_win_verbatim(p: &std::path::Path) -> String {
    let s = p.to_string_lossy();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

#[tauri::command]
pub fn save_export_file(filename: String, content: String) -> Result<Value, SshError> {
    if content.len() > 2 * 1024 * 1024 {
        return Err(bad_request("配置文件体积超过 2 MB 上限"));
    }
    let safe_name = sanitize_export_filename(&filename)?;
    let exports_dir = resolve_panel_dir().join("exports");
    std::fs::create_dir_all(&exports_dir).map_err(|e| {
        SshError::new(
            "EXPORT_DIR_ERR",
            format!("创建 exports 目录失败: {e}"),
            None,
        )
    })?;
    let target = exports_dir.join(&safe_name);
    std::fs::write(&target, content.as_bytes())
        .map_err(|e| SshError::new("EXPORT_WRITE_ERR", format!("写入配置文件失败: {e}"), None))?;
    Ok(json!({
        "ok": true,
        "fileName": safe_name,
        "filePath": strip_win_verbatim(&target),
        "dirPath": strip_win_verbatim(&exports_dir),
        "size": content.len()
    }))
}

#[tauri::command]
pub fn open_export_folder(file_path: Option<String>, app: AppHandle) -> Result<(), SshError> {
    let exports_dir = resolve_panel_dir().join("exports");
    std::fs::create_dir_all(&exports_dir).map_err(|e| {
        SshError::new(
            "EXPORT_DIR_ERR",
            format!("创建 exports 目录失败: {e}"),
            None,
        )
    })?;
    let canon_dir = std::fs::canonicalize(&exports_dir).unwrap_or_else(|_| exports_dir.clone());
    let clean_dir = strip_win_verbatim(&canon_dir);

    if let Some(raw_file) = file_path {
        let trimmed = raw_file.trim();
        if !trimmed.is_empty() {
            if let Ok(canon_file) = std::fs::canonicalize(trimmed) {
                if canon_file.starts_with(&canon_dir) && canon_file.is_file() {
                    let clean_file = strip_win_verbatim(&canon_file);
                    #[cfg(target_os = "windows")]
                    {
                        std::process::Command::new("explorer.exe")
                            .arg("/select,")
                            .arg(&clean_file)
                            .spawn()
                            .map_err(|e| {
                                SshError::new(
                                    "OPENER_ERR",
                                    format!("打开资源管理器失败: {e}"),
                                    None,
                                )
                            })?;
                        return Ok(());
                    }
                    #[cfg(target_os = "macos")]
                    {
                        std::process::Command::new("open")
                            .arg("-R")
                            .arg(&clean_file)
                            .spawn()
                            .map_err(|e| {
                                SshError::new(
                                    "OPENER_ERR",
                                    format!("在访达 (Finder) 中显示文件失败: {e}"),
                                    None,
                                )
                            })?;
                        return Ok(());
                    }
                    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
                    {
                        let _ = clean_file;
                    }
                }
            }
        }
    }

    app.opener()
        .open_path(&clean_dir, None::<&str>)
        .map_err(|e| SshError::new("OPENER_ERR", format!("打开导出目录失败: {e}"), None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_records_generated_key_and_port_only_on_the_original_machine() {
        let mut cfg = AppConfig {
            host: "192.0.2.11".into(),
            nat_nodes: vec![NatNodeConfig {
                id: "landing".into(),
                public_ip: "198.51.100.11".into(),
                node_role: "vps".into(),
                ssh_port: 2222,
                ..Default::default()
            }],
            ..Default::default()
        };
        let primary = posix_node(&cfg, "vps_main").unwrap();
        let landing = posix_node(&cfg, "landing").unwrap();
        record_inbound(&mut cfg, &primary, Some("demo-main"), Some(443)).unwrap();
        record_inbound(&mut cfg, &landing, Some("demo-landing"), Some(8443)).unwrap();
        assert_eq!(cfg.reality_public_key, "demo-main");
        assert_eq!(cfg.service_port, 443);
        assert_eq!(cfg.nat_nodes[0].reality_public_key, "demo-landing");
        assert_eq!(cfg.nat_nodes[0].service_port, 8443);
        cfg.host = "203.0.113.11".into();
        assert!(record_inbound(&mut cfg, &primary, Some("stale"), None).is_err());
        assert_eq!(cfg.reality_public_key, "demo-main");
    }

    #[test]
    fn vps_resolution_rejects_empty_unbound_and_nat_targets() {
        let mut cfg = AppConfig {
            host: "192.0.2.10".to_string(),
            nat_nodes: vec![
                NatNodeConfig {
                    id: "nat".to_string(),
                    node_role: "nat".to_string(),
                    public_ip: "198.51.100.20".to_string(),
                    ..Default::default()
                },
                NatNodeConfig {
                    id: "vps".to_string(),
                    node_role: "vps".to_string(),
                    public_ip: "203.0.113.20".to_string(),
                    ssh_port: 22,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert!(resolve_vps_target(&cfg, Some("")).is_err());
        assert!(resolve_vps_target(&cfg, Some(" ")).is_err());
        assert!(resolve_vps_target(&cfg, Some("nat")).is_err());
        assert_eq!(
            resolve_vps_target(&cfg, Some("vps")).unwrap().target.host,
            "203.0.113.20"
        );
        assert_eq!(
            resolve_vps_target(&cfg, None).unwrap().target.host,
            "192.0.2.10"
        );
        cfg.host.clear();
        assert!(resolve_vps_target(&cfg, None).is_err());
    }

    #[test]
    fn sanitize_export_filename_blocks_traversal_and_bad_ext() {
        assert!(sanitize_export_filename("../evil.yaml").is_err());
        assert!(sanitize_export_filename("sub/file.yaml").is_err());
        assert!(sanitize_export_filename("script.exe").is_err());
        assert_eq!(
            sanitize_export_filename("my:node*cfg.yaml").unwrap(),
            "my_node_cfg.yaml"
        );
        assert_eq!(sanitize_export_filename("logs.txt").unwrap(), "logs.txt");
    }

    #[test]
    fn hop_probe_accepts_only_another_managed_vps_service_endpoint() {
        let cfg = AppConfig {
            host: "192.0.2.10".to_string(),
            nat_nodes: vec![NatNodeConfig {
                id: "landing".to_string(), node_role: "vps".to_string(),
                public_ip: "203.0.113.20".to_string(), service_port: 8443, ssh_port: 22,
                ..Default::default()
            }], ..Default::default()
        };
        assert!(resolve_hop_probe(&cfg, "vps_main", "203.0.113.20", 8443).is_ok());
        assert!(resolve_hop_probe(&cfg, "landing", "192.0.2.10", 8443).is_ok());
        for host in ["example.com;echo", "-oProxyCommand=example", "203.0.113.20\n", "999.0.0.1", "198.51.100.9", "192.0.2.10"] {
            assert!(resolve_hop_probe(&cfg, "vps_main", host, 8443).is_err());
        }
        assert!(resolve_hop_probe(&cfg, "vps_main", "203.0.113.20", 0).is_err());
        assert!(resolve_hop_probe(&cfg, "vps_main", "203.0.113.20", 443).is_err());
        assert!(resolve_hop_probe(&cfg, "", "203.0.113.20", 8443).is_err());
        let mut nat = cfg.clone();
        nat.nat_nodes[0].node_role = "nat".to_string();
        assert!(resolve_hop_probe(&nat, "vps_main", "203.0.113.20", 8443).is_err());
    }

    #[test]
    fn net_delta_computes_bps_drops_wg_and_guards_counter_rollback() {
        let prev = NetSample {
            iface: "eth0".to_string(),
            rx_bytes: 1_000,
            tx_bytes: 2_000,
            rx_packets: 1_000,
            tx_packets: 1_000,
            rx_drops: 10,
            tx_drops: 0,
            rx_errs: 1,
            tx_errs: 0,
            wg_rx_bytes: Some(500),
            wg_tx_bytes: Some(800),
            timestamp: 100.0,
        };
        let curr = NetSample {
            iface: "eth0".to_string(),
            rx_bytes: 11_000,
            tx_bytes: 7_000,
            rx_packets: 1_990,
            tx_packets: 1_500,
            rx_drops: 20,
            tx_drops: 0,
            rx_errs: 2,
            tx_errs: 0,
            wg_rx_bytes: Some(2_500),
            wg_tx_bytes: Some(4_800),
            timestamp: 110.0,
        };
        let d = compute_net_deltas(Some(&prev), &curr);
        assert_eq!(d.rx_bps, 1_000);
        assert_eq!(d.tx_bps, 500);
        assert_eq!(d.rx_drop_delta, Some(10));
        assert_eq!(d.rx_err_delta, Some(1));
        assert_eq!(d.rx_drop_pct, Some(1.0));
        assert_eq!(d.tx_drop_delta, Some(0));
        assert_eq!(d.wg_rx_bps, Some(200));
        assert_eq!(d.wg_tx_bps, Some(400));

        // 模拟重启导致计数回退时，窗口丢包与速率全部清零/置空而不下溢
        let rebooted = NetSample {
            rx_bytes: 500,
            tx_bytes: 500,
            rx_packets: 100,
            tx_packets: 100,
            rx_drops: 0,
            tx_drops: 0,
            rx_errs: 0,
            tx_errs: 0,
            wg_rx_bytes: Some(100),
            wg_tx_bytes: Some(100),
            timestamp: 120.0,
            ..curr
        };
        let r = compute_net_deltas(Some(&prev), &rebooted);
        assert_eq!(r.rx_bps, 0);
        assert_eq!(r.tx_bps, 0);
        assert_eq!(r.rx_drop_delta, None);
        assert_eq!(r.wg_rx_bps, None);
    }
}
