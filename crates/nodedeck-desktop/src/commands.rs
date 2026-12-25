//! IPC signatures are the public desktop API. Long-running live operations share
//! a read lease, while demo operations borrow only the in-memory implementation.
use crate::{
    state::{AppMeta, Backend, DesktopState, IpcResult},
    wire::*,
};
use nodedeck_core::{
    alpine::InboundMutateInput,
    dns_check::DnsVerifyReport,
    provision::{
        InstallReport, InstallSingboxRequest, PreflightReport, ServerTuningApplyRequest,
        ServerTuningApplyResult, ServerTuningInspection,
    },
    service::{
        relay_health::{relay_groups, RelayHealth},
        LocalLinkLatency, NodeHistoryResult, NodeOverviewScanResult, NodeUsersScanResult,
        PruneRemoteResult,
    },
    ssh_client::SshTarget,
    telemetry_store::{record_audit_snapshot, HealthEvent, TelemetryCacheSnapshot},
    terminal::{PtyEvent, PtySessionInfo},
    tunnel::TunnelInfo,
};
use nodedeck_domain::{
    client_export::{
        build_export_preview, render_export_item, ExportNodeCtx, ExportOptions,
        EXPORT_SCENARIO_TEMPLATES,
    },
    constants::*,
    format::{
        build_standard_node_link, describe_singbox_rule, calc_monthly_cost, get_expiry_meta, parse_traffic_text,
        NodeLinkInput,
    },
    model::{
        AppConfig, Carrier, CoreError, CycleTrafficSyncInput, CycleTrafficSyncResult,
        MonitoringConfig, TrafficSnapshot, TrustedCidrEntry,
    },
    node_pool::{cost_for_pool, infer_exit_flag, normalize_node_pool, parse_quick_import_text, QuickImportParsed},
    packet_loss::FleetPacketLossReport,
    qr::encode_qr,
    route_classify::{BidirectionalRouteTrace, MeshNode},
    telemetry_agg::{
        DeployInput, DeployJob, DeployPlan, FleetPill, ProbeFrame, SaveTargetsInput,
        SaveTargetsResult, TargetSnapshot, TelemetryFrame, TelemetryQuery, TrialInput, TrialResult,
    },
};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};
use tauri_plugin_dialog::DialogExt;

type Desktop<'a> = State<'a, DesktopState>;

#[tauri::command]
async fn get_app_meta(state: Desktop<'_>) -> IpcResult<AppMeta> {
    let session = state.session.read().await;
    Ok(state.meta(&session))
}

#[tauri::command]
async fn set_demo_mode<R: Runtime>(
    app: AppHandle<R>,
    state: Desktop<'_>,
    enabled: bool,
) -> IpcResult<AppMeta> {
    let meta = state.set_demo(enabled).await?;
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        window
            .set_title(&crate::window_title(meta.demo_mode))
            .map_err(shell_error)?;
    }
    Ok(meta)
}

#[tauri::command]
fn domain_get_constants() -> DomainConstants {
    DomainConstants {
        main_vps_node_id: MAIN_VPS_NODE_ID,
        protocols: PROTOCOL_SPECS,
        anti_location_domains: EXPORT_ANTI_LOCATION_DOMAINS,
        ai_rule_providers: EXPORT_AI_RULE_PROVIDERS,
        mrs_mirrors: MRS_MIRRORS,
        terminal_snippets: DEFAULT_TERMINAL_SNIPPETS,
        export_templates: EXPORT_SCENARIO_TEMPLATES,
        default_config: AppConfig::default(),
        default_export_options: ExportOptions::default(),
        audit_recent_ttl_ms: AUDIT_RECENT_TTL_MS,
        audit_recent_limit: AUDIT_RECENT_LIMIT,
        nat_min_poll_ms: NAT_ALPINE_MIN_POLL_MS,
        pty_scrollback_lines: PTY_SCROLLBACK_LINES,
        pty_frame_bytes: PTY_COALESCE_MAX_BYTES,
        mihomo_delay_ms: DEFAULT_MIHOMO_DELAY_MS,
        mihomo_delay_url: MIHOMO_DELAY_TEST_URL,
        telemetry_gap_break_ms: TELEMETRY_GAP_BREAK_MS,
        remote_history_allowed_days: REMOTE_HISTORY_ALLOWED_RETENTION_DAYS,
        remote_history_allowed_hours: REMOTE_HISTORY_ALLOWED_HOURS,
        remote_ledger_schema_version: REMOTE_LEDGER_SCHEMA_VERSION,
        member_sharing_subnet_threshold: MEMBER_SHARING_CONCURRENT_SUBNET_THRESHOLD,
        member_sharing_carrier_prefix_v4: MEMBER_SHARING_CARRIER_PREFIX_V4,
        member_sharing_sustain_min_secs: MEMBER_SHARING_SUSTAIN_MIN_SECS,
        window_visibility_event: WINDOW_VISIBILITY_EVENT,
        remote_telemetry_schema_version: REMOTE_TELEMETRY_SCHEMA_VERSION,
        remote_v3_max_bytes: REMOTE_V3_MAX_BYTES,
        probe_monthly_budget_bytes: PROBE_MONTHLY_BUDGET_BYTES,
        probe_default_baseline_rtt_ms: PROBE_DEFAULT_BASELINE_RTT_MS,
        probe_deploy_max_concurrency: PROBE_DEPLOY_MAX_CONCURRENCY,
        probe_trial_deadline_ms: PROBE_TRIAL_DEADLINE_MS,
        telemetry_windows: TELEMETRY_WINDOWS,
        agent_deploy_event: AGENT_DEPLOY_EVENT,
        probe_trial_event: PROBE_TRIAL_EVENT,
        telemetry_ready_event: TELEMETRY_READY_EVENT,
    }
}

#[tauri::command]
fn domain_normalize_pool(config: AppConfig) -> NodePool {
    let pool = normalize_node_pool(&config);
    let relay_groups = relay_groups(&pool);
    let cost = cost_for_pool(&config, &pool);
    let nodes = pool
        .into_iter()
        .map(|node| {
            let expiry = get_expiry_meta(&node.expires_at, node.auto_renew);
            let monthly_cost = calc_monthly_cost(node.price_cny, &node.billing_cycle);
            let flag = infer_exit_flag(&node.region, &node.name);
            EvaluatedNode { node, expiry, monthly_cost, flag }
        })
        .collect();
    NodePool { nodes, relay_groups, cost }
}

#[tauri::command]
fn domain_parse_quick_import(text: String) -> QuickImportParsed {
    parse_quick_import_text(&text)
}

#[tauri::command]
fn domain_parse_traffic_text(text: String) -> Option<TrafficSnapshot> {
    parse_traffic_text(&text)
}

#[tauri::command]
fn domain_describe_rules(rules: Vec<Fields>) -> Vec<RuleDescription> {
    rules
        .into_iter()
        .map(|rule| {
            let (title, detail, tone) = describe_singbox_rule(&Value::Object(rule));
            RuleDescription {
                title,
                detail,
                tone,
            }
        })
        .collect()
}

#[tauri::command]
fn domain_build_share_link_and_qr(input: NodeLinkInput) -> IpcResult<ShareLink> {
    if input.host.trim().is_empty() || input.port == 0 || protocol_spec(&input.proto).is_none() {
        return Err(CoreError::validation("请提供有效协议、主机和端口"));
    }
    let link = build_standard_node_link(&input);
    let qr = encode_qr(&link).map_err(CoreError::validation)?;
    Ok(ShareLink { link, qr })
}

#[tauri::command]
fn domain_build_export_preview(
    nodes: Vec<ExportNodeCtx>,
    options: ExportOptions,
) -> IpcResult<ExportPreview> {
    build_export_preview(&nodes, &options)
}

/// Only called for an explicit copy or save. Preview IPC never returns experimental credentials.
#[tauri::command]
fn domain_render_export_item(item: ExportBatchItem) -> IpcResult<String> {
    render_export_item(&item)
}

#[tauri::command]
async fn load_config(state: Desktop<'_>) -> IpcResult<AppConfig> {
    let session = state.session.read().await;
    let config = session.config().await;
    state.preferences(&config);
    Ok(config)
}

fn ssh_bindings_changed(prev: &AppConfig, next: &AppConfig) -> bool {
    if prev.host != next.host
        || prev.ssh_port != next.ssh_port
        || prev.user != next.user
        || prev.key_path != next.key_path
        || prev.nat_nodes.len() != next.nat_nodes.len()
    {
        return true;
    }
    prev.nat_nodes.iter().zip(next.nat_nodes.iter()).any(|(a, b)| {
        a.id != b.id
            || a.public_ip != b.public_ip
            || a.ssh_port != b.ssh_port
            || a.ssh_user != b.ssh_user
            || a.ssh_key_path != b.ssh_key_path
            || a.node_role != b.node_role
    })
}

#[tauri::command]
async fn save_config(state: Desktop<'_>, config: AppConfig) -> IpcResult<AppConfig> {
    let session = state.session.write().await;
    let prev = session.config().await;
    let saved = match &session.backend {
        Backend::Demo(demo) => demo.lock().await.save_config(config)?,
        Backend::Live(core) => core.save_full_config(config).await?,
    };
    state.preferences(&saved);
    if ssh_bindings_changed(&prev, &saved) {
        *session.audit.lock().await = Default::default();
    }
    Ok(saved)
}

#[tauri::command]
async fn save_member_quota(
    state: Desktop<'_>,
    node_id: String,
    member: String,
    quota_gb: Option<f64>,
    unlimited: bool,
) -> IpcResult<AppConfig> {
    let session = state.session.read().await;
    match &session.backend {
        Backend::Demo(demo) => demo
            .lock()
            .await
            .save_member_quota_setting(&node_id, &member, quota_gb, unlimited),
        Backend::Live(core) => {
            core.save_member_quota_setting(&node_id, &member, quota_gb, unlimited)
                .await
        }
    }
}

#[tauri::command]
async fn save_member_policy(
    state: Desktop<'_>,
    node_id: String,
    member: String,
    trust_multi_exit: bool,
    trusted_cidrs: Vec<TrustedCidrEntry>,
) -> IpcResult<AppConfig> {
    let session = state.session.read().await;
    match &session.backend {
        Backend::Demo(demo) => {
            demo.lock()
                .await
                .save_member_policy(&node_id, &member, trust_multi_exit, trusted_cidrs)
        }
        Backend::Live(core) => {
            core.save_member_policy(&node_id, &member, trust_multi_exit, trusted_cidrs)
                .await
        }
    }
}

#[tauri::command]
async fn promote_primary_node(state: Desktop<'_>, node_id: String) -> IpcResult<AppConfig> {
    let session = state.session.write().await;
    let config = match &session.backend {
        Backend::Demo(demo) => demo.lock().await.promote_node_to_primary(node_id)?,
        Backend::Live(core) => core.promote_node_to_primary(node_id).await?,
    };
    *session.audit.lock().await = Default::default();
    Ok(config)
}

#[tauri::command]
async fn unbind_primary_node(state: Desktop<'_>) -> IpcResult<AppConfig> {
    let session = state.session.write().await;
    let config = match &session.backend {
        Backend::Demo(demo) => demo.lock().await.unbind_primary_vps()?,
        Backend::Live(core) => core.unbind_primary_vps().await?,
    };
    session.audit.lock().await.clear_node(MAIN_VPS_NODE_ID);
    Ok(config)
}

// Both branches must type-check against the same core method signature.
macro_rules! dispatch {
    ($state:ident, $method:ident($($arg:expr),* $(,)?)) => {{
        let session = $state.session.read().await;
        match &session.backend {
            Backend::Demo(demo) => demo.lock().await.$method($($arg),*),
            Backend::Live(core) => core.$method($($arg),*).await,
        }
    }};
    ($state:ident, sync $method:ident($($arg:expr),* $(,)?)) => {{
        let session = $state.session.read().await;
        match &session.backend {
            Backend::Demo(demo) => demo.lock().await.$method($($arg),*),
            Backend::Live(core) => core.$method($($arg),*),
        }
    }};
}

#[tauri::command]
async fn fetch_audit(state: Desktop<'_>, node_id: String) -> IpcResult<AuditView> {
    let session = state.session.read().await;
    let is_demo = session.is_demo();
    let cfg = session.config().await;
    let generation = (!is_demo).then(nodedeck_core::telemetry_store::cache_generation);
    let raw = match &session.backend {
        Backend::Demo(demo) => demo.lock().await.get_audit(&node_id)?,
        Backend::Live(core) => core.get_audit(&node_id).await?,
    };
    sample_audit(&session, &node_id, raw, &cfg, is_demo, generation).await
}

async fn sample_audit(
    session: &crate::state::Session,
    node_id: &str,
    raw: Value,
    cfg: &AppConfig,
    is_demo: bool,
    generation: Option<u64>,
) -> IpcResult<AuditView> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    // Failed controller reads contain zero-filled member rows. Keep them out of
    // the live rate tracker, connection history and persistent sharing summary.
    let available = raw["enabled"] != false && raw["apiError"].is_null();
    let view = if available {
        let mut tracker = session.audit.lock().await;
        AuditView::sample(&mut tracker, node_id, raw, now, cfg, is_demo)?
    } else {
        AuditView::sample(&mut Default::default(), node_id, raw, now, cfg, is_demo)?
    };
    if let Some(generation) = generation.filter(|_| available) {
        let nid = node_id.to_owned();
        let summary = view.sharing_summary.clone();
        let sh = view.details.get("storageHealth").cloned();
        let _ = tokio::task::spawn_blocking(move || {
            record_audit_snapshot(&nid, summary, sh, generation);
        })
        .await;
    }
    Ok(view)
}

#[tauri::command]
async fn mihomo_set_mode(state: Desktop<'_>, mode: MihomoMode) -> IpcResult<Operation> {
    decode(state.set_mihomo_mode(mode.as_str()).await?)
}

#[tauri::command]
async fn fetch_subscription_snapshot(
    state: Desktop<'_>,
    sub_url: String,
    use_proxy: bool,
) -> IpcResult<Subscription> {
    let (snapshot, used_proxy) = dispatch!(state, sync_subscription_traffic(&sub_url, use_proxy))?;
    Ok(Subscription {
        snapshot,
        used_proxy,
    })
}

#[tauri::command]
async fn fetch_overview(
    state: Desktop<'_>,
    node_id: String,
    light: Option<bool>,
    force: Option<bool>,
) -> IpcResult<Overview> {
    let session = state.session.read().await;
    let is_demo = session.is_demo();
    let cfg = session.config().await;
    let light = light.unwrap_or(false);
    let mut overview = match &session.backend {
        Backend::Demo(demo) => {
            let mut demo = demo.lock().await;
            let mut overview = demo.get_overview_with_options(&node_id, light, force.unwrap_or(false))?;
            if !light {
                overview["auditSnapshot"] = demo.get_audit(&node_id)?;
            }
            overview
        }
        Backend::Live(core) => core.get_overview_with_options(&node_id, light, force.unwrap_or(false)).await?,
    };
    if let Some(raw) = overview.as_object_mut().and_then(|value| value.remove("auditSnapshot")) {
        if raw.is_object() {
            let generation = (!is_demo).then(nodedeck_core::telemetry_store::cache_generation);
            let view = sample_audit(&session, &node_id, raw, &cfg, is_demo, generation).await?;
            overview["auditSnapshot"] = serde_json::to_value(view)
                .map_err(|error| CoreError::new("AUDIT_RESPONSE", error.to_string(), None))?;
        }
    }
    decode(overview)
}

#[tauri::command]
async fn set_monitoring_config(
    state: Desktop<'_>,
    monitoring: MonitoringConfig,
) -> IpcResult<AppConfig> {
    dispatch!(state, set_monitoring_config(monitoring))
}

#[tauri::command]
async fn get_local_link_latency(
    state: Desktop<'_>,
    node_id: String,
    include_tcp: Option<bool>,
    force_refresh: Option<bool>,
) -> IpcResult<LocalLinkLatency> {
    dispatch!(state, get_local_link_latency_with_options(&node_id, include_tcp, force_refresh.unwrap_or_default()))
}

#[tauri::command]
async fn run_bidirectional_route_trace(state: Desktop<'_>, node_id: String, carrier: Carrier, skip_local_outbound: Option<bool>) -> IpcResult<BidirectionalRouteTrace> {
    dispatch!(state, run_bidirectional_route_trace(&node_id, carrier, skip_local_outbound.unwrap_or_default()))
}

#[tauri::command]
async fn run_fleet_packet_loss_test(
    state: Desktop<'_>,
    carrier: Carrier,
    count: u8,
) -> IpcResult<FleetPacketLossReport> {
    dispatch!(state, run_fleet_packet_loss_test(carrier, count))
}

#[tauri::command]
async fn inspect_relay_health(
    state: Desktop<'_>, node_id: String, landing_id: String,
) -> IpcResult<RelayHealth> {
    dispatch!(state, inspect_relay_health(&node_id, &landing_id))
}

#[tauri::command]
async fn inspect_wireguard_mesh(state: Desktop<'_>, test_node_id: Option<String>) -> IpcResult<Vec<MeshNode>> {
    dispatch!(state, inspect_wireguard_mesh(test_node_id))
}

#[tauri::command]
async fn get_health_events(state: Desktop<'_>) -> IpcResult<Vec<HealthEvent>> {
    dispatch!(state, get_health_events())
}

#[tauri::command]
async fn clear_health_events(state: Desktop<'_>) -> IpcResult<()> {
    dispatch!(state, clear_health_events())
}

#[tauri::command]
async fn prune_remote_history(
    state: Desktop<'_>,
    node_id: String,
    scope: String,
) -> IpcResult<PruneRemoteResult> {
    dispatch!(state, prune_remote_history(&node_id, &scope))
}

#[tauri::command]
async fn sync_node_cycle_traffic(
    state: Desktop<'_>,
    request: CycleTrafficSyncInput,
) -> IpcResult<CycleTrafficSyncResult> {
    dispatch!(state, sync_node_cycle_traffic(request))
}

#[tauri::command]
async fn load_telemetry_cache(state: Desktop<'_>) -> IpcResult<TelemetryCacheSnapshot> {
    Ok(dispatch!(state, load_telemetry_cache()))
}

#[tauri::command]
async fn clear_telemetry_cache(
    state: Desktop<'_>,
    node_id: Option<String>,
) -> IpcResult<TelemetryCacheSnapshot> {
    dispatch!(state, clear_telemetry_cache(node_id))
}

#[tauri::command]
async fn scan_all_nodes_overview(state: Desktop<'_>) -> IpcResult<Vec<NodeOverviewScanResult>> {
    dispatch!(state, scan_all_nodes_overview())
}

#[tauri::command]
async fn fetch_node_history(
    state: Desktop<'_>,
    node_id: String,
    hours: u32,
) -> IpcResult<NodeHistoryResult> {
    dispatch!(state, fetch_node_history(&node_id, hours))
}

#[tauri::command]
async fn run_ipcheck(state: Desktop<'_>, node_id: String) -> IpcResult<IpCheck> {
    decode(dispatch!(state, check_vps_ip(&node_id))?)
}

#[tauri::command]
async fn fetch_nat_exits(state: Desktop<'_>, node_id: String) -> IpcResult<NatExits> {
    decode(dispatch!(state, get_nat_exit_status(&node_id))?)
}

#[tauri::command]
async fn switch_nat_exit(state: Desktop<'_>, node_id: String, code: String) -> IpcResult<NatExits> {
    decode(dispatch!(state, switch_nat_exit(&node_id, &code))?)
}

#[tauri::command]
async fn test_nat_exit_latency(state: Desktop<'_>, node_id: String) -> IpcResult<NatLatency> {
    decode(dispatch!(state, get_nat_exit_latency(&node_id))?)
}

#[tauri::command]
async fn fetch_singbox_config(state: Desktop<'_>, node_id: String, include_raw: Option<bool>) -> IpcResult<SingboxConfig> {
    decode(dispatch!(state, get_singbox_config_with_options(&node_id, include_raw.unwrap_or(true)))?)
}

#[tauri::command]
async fn mutate_inbound(
    state: Desktop<'_>,
    node_id: String,
    request: InboundMutateInput,
) -> IpcResult<Operation> {
    decode(dispatch!(state, mutate_node_inbound(&node_id, request))?)
}

#[tauri::command]
async fn service_action(
    state: Desktop<'_>,
    node_id: String,
    action: ServiceAction,
) -> IpcResult<Operation> {
    decode(dispatch!(
        state,
        run_service_action(&node_id, action.as_str())
    )?)
}

#[tauri::command]
async fn toggle_antichina(
    state: Desktop<'_>,
    node_id: String,
    enable: bool,
) -> IpcResult<Protection> {
    decode(dispatch!(state, toggle_antichina(&node_id, enable))?)
}

#[tauri::command]
async fn inspect_server_tuning(
    state: Desktop<'_>,
    node_id: String,
    role: Option<String>,
) -> IpcResult<ServerTuningInspection> {
    dispatch!(state, inspect_server_tuning_node(&node_id, role))
}

#[tauri::command]
async fn apply_server_tuning(
    state: Desktop<'_>,
    node_id: String,
    request: ServerTuningApplyRequest,
) -> IpcResult<ServerTuningApplyResult> {
    dispatch!(state, apply_server_tuning_node(&node_id, request))
}

#[tauri::command]
async fn scan_all_nodes_users(state: Desktop<'_>) -> IpcResult<Vec<NodeUsersScanResult>> {
    dispatch!(state, scan_all_nodes_users())
}

#[tauri::command]
async fn mutate_user(
    state: Desktop<'_>,
    node_id: String,
    op: MemberAction,
    name: String,
    uuid: Option<String>,
    flow: Option<String>,
    new_name: Option<String>,
) -> IpcResult<Operation> {
    decode(dispatch!(
        state,
        mutate_vps_user(
            &node_id,
            op.as_str(),
            &name,
            uuid.as_deref(),
            flow.as_deref(),
            new_name.as_deref()
        )
    )?)
}

#[tauri::command]
async fn configure_audit(
    state: Desktop<'_>,
    node_id: String,
    enable: bool,
) -> IpcResult<Operation> {
    decode(dispatch!(state, configure_audit(&node_id, enable))?)
}

#[tauri::command]
async fn manage_ledger(
    state: Desktop<'_>,
    node_id: String,
    action: LedgerAction,
    username: Option<String>,
    scope: Option<String>,
    retention_days: Option<u32>,
) -> IpcResult<Operation> {
    decode(dispatch!(
        state,
        manage_node_ledger(
            &node_id,
            action.as_str(),
            username.as_deref(),
            scope.as_deref(),
            retention_days
        )
    )?)
}

#[tauri::command]
async fn kill_audit_connection(
    state: Desktop<'_>,
    node_id: String,
    conn_id: String,
) -> IpcResult<Operation> {
    decode(dispatch!(state, close_vps_conn(&node_id, &conn_id))?)
}

#[tauri::command]
async fn kill_member_connections(
    state: Desktop<'_>,
    node_id: String,
    member: String,
    conn_ids: Option<Vec<String>>,
) -> IpcResult<MemberDisconnectResult> {
    decode(dispatch!(
        state,
        kill_member_connections(&node_id, &member, conn_ids)
    )?)
}

#[tauri::command]
async fn probe_tcp_hop(
    state: Desktop<'_>,
    from_node_id: String,
    to_node_id: String,
) -> IpcResult<HopLatency> {
    decode(dispatch!(
        state,
        probe_hop_latency(&from_node_id, &to_node_id)
    )?)
}

#[tauri::command]
async fn fetch_mihomo_status(state: Desktop<'_>) -> IpcResult<MihomoStatus> {
    decode(dispatch!(state, get_mihomo_status()))
}

#[tauri::command]
async fn mihomo_switch_proxy(
    state: Desktop<'_>,
    group: String,
    node: String,
) -> IpcResult<Operation> {
    decode(dispatch!(state, select_mihomo_node(&group, &node))?)
}

#[tauri::command]
async fn mihomo_test_delay(
    state: Desktop<'_>,
    node: String,
    test_url: Option<String>,
    timeout_ms: Option<u64>,
) -> IpcResult<ProxyDelay> {
    decode(dispatch!(
        state,
        test_mihomo_delay(&node, test_url.as_deref(), timeout_ms)
    )?)
}

#[tauri::command]
async fn mihomo_test_group_delay(
    state: Desktop<'_>,
    group: String,
    test_url: Option<String>,
    timeout_ms: Option<u64>,
) -> IpcResult<GroupDelay> {
    decode(dispatch!(
        state,
        test_mihomo_group_delay(&group, test_url.as_deref(), timeout_ms)
    )?)
}

#[tauri::command]
async fn mihomo_close_connection(state: Desktop<'_>, conn_id: String) -> IpcResult<Operation> {
    decode(dispatch!(state, close_mihomo_conn(&conn_id))?)
}

#[tauri::command]
async fn mihomo_run_probes(state: Desktop<'_>) -> IpcResult<Probes> {
    decode(dispatch!(state, probe_connectivity()))
}

#[tauri::command]
async fn fetch_logs(state: Desktop<'_>, node_id: String, lines: u64) -> IpcResult<Logs> {
    decode(dispatch!(state, get_logs(&node_id, lines))?)
}

#[tauri::command]
async fn open_isolated_browser(
    state: Desktop<'_>,
    profile_id: String,
    url: String,
) -> IpcResult<BrowserLaunch> {
    decode(dispatch!(state, sync open_account_browser(&profile_id, &url))?)
}

#[tauri::command]
async fn clear_isolated_session(state: Desktop<'_>, profile_id: String) -> IpcResult<Operation> {
    decode(dispatch!(state, sync clear_account_session(&profile_id))?)
}

#[tauri::command]
async fn tcp_ping_node(state: Desktop<'_>, host: String, port: u16) -> IpcResult<TcpPing> {
    decode(dispatch!(state, tcp_ping_host(&host, port))?)
}

#[tauri::command]
async fn probe_ssh_quick_fill(state: Desktop<'_>, target: SshTarget) -> IpcResult<QuickFill> {
    decode(dispatch!(state, probe_ssh_quick_fill(&target))?)
}

#[tauri::command]
async fn launch_ssh_key_wizard(state: Desktop<'_>, target: SshTarget) -> IpcResult<Wizard> {
    decode(dispatch!(state, sync launch_ssh_wizard(&target))?)
}

#[tauri::command]
async fn save_export_file(
    state: Desktop<'_>,
    filename: String,
    content: String,
) -> IpcResult<PathBuf> {
    dispatch!(state, sync save_export_file(&filename, &content))
}

#[tauri::command]
async fn save_export_presets(state: Desktop<'_>, presets: Vec<ExportPresetConfig>) -> IpcResult<AppConfig> {
    dispatch!(state, save_export_presets(presets))
}
#[tauri::command]
async fn save_export_batch(state: Desktop<'_>, items: Vec<ExportBatchItem>) -> IpcResult<Vec<ExportBatchResult>> {
    dispatch!(state, sync save_export_batch(items))
}

#[tauri::command]
async fn open_exports_dir(state: Desktop<'_>) -> IpcResult<()> {
    dispatch!(state, sync open_export_folder())
}

#[tauri::command]
async fn preflight_machine(state: Desktop<'_>, node_id: String) -> IpcResult<PreflightReport> {
    dispatch!(state, preflight_setup_node(&node_id))
}

#[tauri::command]
async fn verify_domain_dns(
    state: Desktop<'_>,
    domain: String,
    expected_ip: String,
    require_gray_cloud: bool,
    check_ports: Vec<u16>,
) -> IpcResult<DnsVerifyReport> {
    dispatch!(
        state,
        verify_domain_dns(&domain, &expected_ip, require_gray_cloud, &check_ports)
    )
}

#[tauri::command]
async fn install_singbox_official(
    state: Desktop<'_>,
    node_id: String,
    request: InstallSingboxRequest,
) -> IpcResult<InstallReport> {
    dispatch!(state, install_singbox_node(&node_id, request))
}

#[tauri::command]
async fn start_remote_panel(state: Desktop<'_>, node_id: String) -> IpcResult<TunnelInfo> {
    dispatch!(state, open_remote_panel(&node_id))
}

#[tauri::command]
async fn poll_remote_panel(
    state: Desktop<'_>,
    node_id: String,
    include_rules: bool,
) -> IpcResult<Panel> {
    decode(dispatch!(
        state,
        poll_remote_panel(&node_id, include_rules)
    )?)
}

#[tauri::command]
async fn stop_remote_panel(state: Desktop<'_>, node_id: String) -> IpcResult<()> {
    dispatch!(state, close_remote_panel(&node_id));
    Ok(())
}

fn shell_error(error: impl std::fmt::Display) -> CoreError {
    CoreError::new("DESKTOP_ERROR", error.to_string(), None)
}

#[tauri::command]
async fn save_export_as<R: Runtime>(
    app: AppHandle<R>,
    state: Desktop<'_>,
    filename: String,
    content: String,
) -> IpcResult<Option<PathBuf>> {
    let session = state.session.read().await;
    if let Backend::Demo(demo) = &session.backend {
        return demo
            .lock()
            .await
            .save_export_file(&filename, &content)
            .map(Some);
    }
    nodedeck_domain::client_export::validate_export_filename(&filename)?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_file_name(filename)
        .save_file(move |path| {
            let _ = tx.send(path);
        });
    let Some(selected) = rx.await.map_err(shell_error)? else {
        return Ok(None);
    };
    let path = selected.into_path().map_err(shell_error)?;
    tokio::fs::write(&path, content)
        .await
        .map_err(shell_error)?;
    Ok(Some(path))
}

fn emit_pty<R: Runtime>(app: &AppHandle<R>, events: Vec<PtyEvent>) -> IpcResult<()> {
    for event in events {
        app.emit(PTY_EVENT, event).map_err(shell_error)?;
    }
    Ok(())
}

#[tauri::command]
async fn pty_spawn<R: Runtime>(
    app: AppHandle<R>,
    state: Desktop<'_>,
    node_id: String,
    cols: u16,
    rows: u16,
) -> IpcResult<PtySessionInfo> {
    let session = state.session.read().await;
    match &session.backend {
        Backend::Demo(demo) => {
            let (info, events) = demo.lock().await.open_pty(&node_id, cols, rows)?;
            emit_pty(&app, events)?;
            Ok(info)
        }
        Backend::Live(core) => {
            let (info, mut rx) = core.open_pty(&node_id, cols, rows).await?;
            tauri::async_runtime::spawn(async move {
                while let Some(event) = rx.recv().await {
                    let state = app.state::<DesktopState>();
                    let current = state.session.read().await;
                    if current.is_demo() || app.emit(PTY_EVENT, event).is_err() {
                        break;
                    }
                }
            });
            Ok(info)
        }
    }
}

#[tauri::command]
async fn pty_write<R: Runtime>(
    app: AppHandle<R>,
    state: Desktop<'_>,
    session_id: String,
    data: String,
) -> IpcResult<()> {
    if data.len() > PTY_COALESCE_MAX_BYTES {
        return Err(CoreError::validation("终端输入超过单帧上限"));
    }
    match &state.session.read().await.backend {
        Backend::Demo(demo) => emit_pty(
            &app,
            demo.lock().await.write_pty(&session_id, data.as_bytes())?,
        ),
        Backend::Live(core) => core.terminal.write(&session_id, data.as_bytes()),
    }
}

#[tauri::command]
async fn pty_resize(state: Desktop<'_>, session_id: String, cols: u16, rows: u16) -> IpcResult<()> {
    match &state.session.read().await.backend {
        Backend::Demo(demo) => demo.lock().await.resize_pty(&session_id, cols, rows),
        Backend::Live(core) => {
            core.terminal.resize(&session_id, cols, rows);
            Ok(())
        }
    }
}

#[tauri::command]
async fn pty_kill<R: Runtime>(
    app: AppHandle<R>,
    state: Desktop<'_>,
    session_id: String,
) -> IpcResult<()> {
    match &state.session.read().await.backend {
        Backend::Demo(demo) => emit_pty(&app, demo.lock().await.kill_pty(&session_id)?),
        Backend::Live(core) => {
            core.terminal.close(&session_id);
            Ok(())
        }
    }
}

// ---------- v3 遥测缝合、三网探针、3 秒试测与嵌入式批量部署 ----------

#[tauri::command]
async fn fetch_stitched_history(
    state: Desktop<'_>,
    query: TelemetryQuery,
) -> IpcResult<TelemetryFrame> {
    dispatch!(state, fetch_stitched_history(query))
}

#[tauri::command]
async fn fetch_probe_history(state: Desktop<'_>, query: TelemetryQuery) -> IpcResult<ProbeFrame> {
    dispatch!(state, fetch_probe_history(query))
}

#[tauri::command]
async fn fetch_fleet_probe_summary(
    state: Desktop<'_>,
    node_ids: Vec<String>,
    mode: String,
) -> IpcResult<Vec<FleetPill>> {
    if !matches!(mode.as_str(), "cacheOnly" | "sync") {
        return Err(CoreError::validation("mode 仅允许 cacheOnly 或 sync"));
    }
    dispatch!(state, fetch_fleet_probe_summary(node_ids, &mode))
}

#[tauri::command]
async fn get_probe_targets(
    state: Desktop<'_>,
    node_id: String,
    refresh: bool,
) -> IpcResult<TargetSnapshot> {
    dispatch!(state, get_probe_targets(&node_id, refresh))
}

#[tauri::command]
async fn save_probe_targets(
    state: Desktop<'_>,
    request: SaveTargetsInput,
) -> IpcResult<SaveTargetsResult> {
    dispatch!(state, save_probe_targets(request))
}

#[tauri::command]
async fn run_probe_trial_fleet(state: Desktop<'_>, request: TrialInput) -> IpcResult<Vec<TrialResult>> {
    dispatch!(state, run_probe_trial_fleet(request))
}

#[tauri::command]
async fn run_probe_now(state: Desktop<'_>, request: TrialInput) -> IpcResult<TrialResult> {
    dispatch!(state, run_probe_now(request))
}

#[tauri::command]
async fn cancel_probe_trial(state: Desktop<'_>, client_request_id: String) -> IpcResult<CancelAck> {
    let accepted = match &state.session.read().await.backend {
        Backend::Demo(demo) => demo.lock().await.cancel_probe_trial(&client_request_id),
        Backend::Live(core) => core.cancel_probe_trial(&client_request_id).await,
    };
    Ok(CancelAck { accepted })
}

#[tauri::command]
async fn plan_agent_deploy(
    state: Desktop<'_>,
    node_ids: Vec<String>,
    telemetry_only: bool,
) -> IpcResult<DeployPlan> {
    dispatch!(state, plan_agent_deploy(node_ids, telemetry_only))
}

fn build_deploy_emitter<R: Runtime>(
    app: AppHandle<R>,
) -> nodedeck_core::probe_service::DeployProgressCallback {
    Arc::new(move |job_id, revision, row, completed, total| {
        let _ = app.emit(
            AGENT_DEPLOY_EVENT,
            json!({
                "jobId": job_id,
                "revision": revision,
                "row": row,
                "completed": completed,
                "total": total,
            }),
        );
    })
}

#[tauri::command]
async fn deploy_agents_v3<R: Runtime>(
    app: AppHandle<R>,
    state: Desktop<'_>,
    request: DeployInput,
) -> IpcResult<DeployJob> {
    match &state.session.read().await.backend {
        Backend::Demo(demo) => {
            let job = demo.lock().await.deploy_agents_v3(request)?;
            for row in &job.rows {
                let _ = app.emit(
                    AGENT_DEPLOY_EVENT,
                    json!({
                        "jobId": job.job_id,
                        "revision": job.revision,
                        "row": row,
                        "completed": job.completed,
                        "total": job.total,
                    }),
                );
            }
            Ok(job)
        }
        Backend::Live(core) => {
            core.deploy_agents_v3(request, Some(build_deploy_emitter(app)))
                .await
        }
    }
}

#[tauri::command]
async fn get_agent_deploy_job(state: Desktop<'_>, job_id: String) -> IpcResult<DeployJob> {
    dispatch!(state, get_agent_deploy_job(&job_id))
}

#[tauri::command]
async fn cancel_agent_deploy(state: Desktop<'_>, job_id: String) -> IpcResult<DeployJob> {
    dispatch!(state, cancel_agent_deploy(&job_id))
}

#[tauri::command]
async fn retry_agent_deploy<R: Runtime>(
    app: AppHandle<R>,
    state: Desktop<'_>,
    job_id: String,
    node_ids: Vec<String>,
    client_request_id: String,
) -> IpcResult<DeployJob> {
    match &state.session.read().await.backend {
        Backend::Demo(demo) => {
            demo.lock()
                .await
                .retry_agent_deploy(&job_id, node_ids, &client_request_id)
        }
        Backend::Live(core) => {
            core.retry_agent_deploy(
                &job_id,
                node_ids,
                &client_request_id,
                Some(build_deploy_emitter(app)),
            )
            .await
        }
    }
}

#[tauri::command]
async fn set_telemetry_subscription(
    state: Desktop<'_>,
    node_id: Option<String>,
    page: String,
    generation: u64,
) -> IpcResult<SubscriptionAck> {
    if !matches!(page.as_str(), "detail" | "probe" | "fleet" | "mesh" | "other") {
        return Err(CoreError::validation("订阅页面标识无效"));
    }
    let gen = match &state.session.read().await.backend {
        Backend::Demo(demo) => demo
            .lock()
            .await
            .set_telemetry_subscription(node_id, page, generation),
        Backend::Live(core) => {
            core.set_telemetry_subscription(node_id, page, generation)
                .await
        }
    };
    Ok(SubscriptionAck { generation: gen })
}

pub fn handler<R: Runtime>() -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        get_app_meta,
        set_demo_mode,
        domain_get_constants,
        domain_normalize_pool,
        domain_parse_quick_import,
        domain_parse_traffic_text,
        domain_describe_rules,
        domain_build_share_link_and_qr,
        domain_build_export_preview,
        domain_render_export_item,
        load_config,
        save_config,
        save_member_quota,
        save_member_policy,
        promote_primary_node,
        unbind_primary_node,
        fetch_audit,
        mihomo_set_mode,
        fetch_subscription_snapshot,
        fetch_overview,
        set_monitoring_config,
        get_local_link_latency,
        run_bidirectional_route_trace,
        run_fleet_packet_loss_test,
        inspect_wireguard_mesh,
        inspect_relay_health,
        get_health_events,
        clear_health_events,
        prune_remote_history,
        sync_node_cycle_traffic,
        load_telemetry_cache,
        clear_telemetry_cache,
        scan_all_nodes_overview,
        fetch_node_history,
        fetch_stitched_history,
        fetch_probe_history,
        fetch_fleet_probe_summary,
        get_probe_targets,
        save_probe_targets,
        run_probe_now,
        run_probe_trial_fleet,
        cancel_probe_trial,
        plan_agent_deploy,
        deploy_agents_v3,
        get_agent_deploy_job,
        cancel_agent_deploy,
        retry_agent_deploy,
        set_telemetry_subscription,
        run_ipcheck,
        fetch_nat_exits,
        switch_nat_exit,
        test_nat_exit_latency,
        fetch_singbox_config,
        mutate_inbound,
        service_action,
        toggle_antichina,
        inspect_server_tuning,
        apply_server_tuning,
        scan_all_nodes_users,
        mutate_user,
        configure_audit,
        manage_ledger,
        kill_audit_connection,
        kill_member_connections,
        probe_tcp_hop,
        fetch_mihomo_status,
        mihomo_switch_proxy,
        mihomo_test_delay,
        mihomo_test_group_delay,
        mihomo_close_connection,
        mihomo_run_probes,
        fetch_logs,
        open_isolated_browser,
        clear_isolated_session,
        tcp_ping_node,
        probe_ssh_quick_fill,
        launch_ssh_key_wizard,
        save_export_file,
        save_export_presets,
        save_export_batch,
        open_exports_dir,
        preflight_machine,
        verify_domain_dns,
        install_singbox_official,
        start_remote_panel,
        poll_remote_panel,
        stop_remote_panel,
        save_export_as,
        pty_spawn,
        pty_write,
        pty_resize,
        pty_kill
    ]
}
