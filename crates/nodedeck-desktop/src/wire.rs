//! Validate the stable parts of remote responses at the IPC boundary. Protocol-
//! specific extension fields survive a round trip without exposing untyped commands.
use crate::state::IpcResult;
pub use nodedeck_domain::client_export::{ExportBatchItem, ExportBatchResult};
pub use nodedeck_domain::model::ExportPresetConfig;
use nodedeck_domain::{
    audit_engine::{
        assess_all_members_sharing_with_context, extract_relay_ips, is_domestic_leak_domain,
        is_suspicious_location_domain, parse_conn_rows, summarize_node_sharing, AuditConnRow,
        AuditRates, AuditTracker, MemberSharingAssessment, NodeSharingSummary,
    },
    client_export::{ExportOptions, ScenarioTemplate},
    constants::ProtocolSpec,
    format::ExpiryMeta,
    model::{AppConfig, CoreError, ManagedNode, TrafficSnapshot},
    node_pool::CostSummary,
    qr::QrMatrix,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

pub type Fields = Map<String, Value>;

pub fn decode<T: DeserializeOwned>(value: Value) -> IpcResult<T> {
    serde_json::from_value(value).map_err(|error| {
        CoreError::new(
            "RESPONSE_FORMAT",
            format!("后端响应字段格式不兼容：{error}"),
            None,
        )
    })
}

// Keep accepted IPC action strings and their core representation in one table.
macro_rules! action_type {
    ($name:ident { $($variant:ident => $key:literal),+ $(,)? }) => {
        #[derive(Deserialize)]
        pub enum $name {
            $(#[serde(rename = $key)] $variant),+
        }

        impl $name {
            pub fn as_str(&self) -> &'static str {
                match self { $(Self::$variant => $key),+ }
            }
        }
    }
}

action_type!(MihomoMode { Rule => "rule", Global => "global", Direct => "direct" });
action_type!(ServiceAction { Restart => "restart", Reload => "reload", Check => "check", Ports => "ports" });
action_type!(MemberAction { Add => "add", Edit => "edit", Pause => "pause", Resume => "resume", Delete => "delete" });
action_type!(LedgerAction {
    Install => "install",
    Disable => "disable",
    Restart => "restart",
    ResetUser => "reset_user",
    ResetMemberMonth => "reset_member_month",
    PruneMetrics => "prune_metrics",
    PruneProbes => "prune_probes",
    ClearIpHistory => "clear_ip_history",
    PurgeHistory => "purge_history",
    SetPolicy => "set_policy"
});

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DomainConstants {
    pub main_vps_node_id: &'static str,
    pub protocols: &'static [ProtocolSpec],
    pub anti_location_domains: &'static [&'static str],
    pub ai_rule_providers: &'static [(&'static str, &'static str)],
    pub mrs_mirrors: &'static [(&'static str, &'static str, &'static str)],
    pub terminal_snippets: &'static [(&'static str, &'static str, &'static str)],
    pub export_templates: &'static [ScenarioTemplate],
    pub default_config: AppConfig,
    pub default_export_options: ExportOptions,
    pub audit_recent_ttl_ms: u64,
    pub audit_recent_limit: usize,
    pub nat_min_poll_ms: u64,
    pub pty_scrollback_lines: usize,
    pub pty_frame_bytes: usize,
    pub mihomo_delay_ms: u64,
    pub mihomo_delay_url: &'static str,
    pub telemetry_gap_break_ms: u64,
    pub remote_history_allowed_days: &'static [u32],
    pub remote_history_allowed_hours: &'static [u32],
    pub remote_ledger_schema_version: u32,
    pub member_sharing_subnet_threshold: usize,
    pub member_sharing_carrier_prefix_v4: u8,
    pub member_sharing_sustain_min_secs: u64,
    pub window_visibility_event: &'static str,
    pub remote_telemetry_schema_version: u32,
    pub remote_v3_max_bytes: u64,
    pub probe_monthly_budget_bytes: u64,
    pub probe_default_baseline_rtt_ms: u16,
    pub probe_deploy_max_concurrency: usize,
    pub probe_trial_deadline_ms: u64,
    pub telemetry_windows: &'static [&'static str],
    pub agent_deploy_event: &'static str,
    pub probe_trial_event: &'static str,
    pub telemetry_ready_event: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelAck {
    pub accepted: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionAck {
    pub generation: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberDisconnectResult {
    pub ok: bool,
    #[serde(default)]
    pub matched: usize,
    #[serde(default)]
    pub closed: usize,
    #[serde(default)]
    pub already_gone: usize,
    #[serde(default)]
    pub failed: usize,
    #[serde(default)]
    pub message: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EvaluatedNode {
    pub monthly_cost: f64,
    pub flag: &'static str,
    #[serde(flatten)]
    pub node: ManagedNode,
    pub expiry: ExpiryMeta,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NodePool {
    pub nodes: Vec<EvaluatedNode>,
    pub relay_groups: Vec<nodedeck_core::service::relay_health::RelayGroup>,
    pub cost: CostSummary,
}

#[derive(Serialize)]
pub struct RuleDescription {
    pub title: String,
    pub detail: String,
    pub tone: &'static str,
}

#[derive(Serialize)]
pub struct ShareLink {
    pub link: String,
    pub qr: QrMatrix,
}

pub use nodedeck_domain::client_export::ExportPreview;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Subscription {
    pub snapshot: TrafficSnapshot,
    pub used_proxy: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Operation {
    #[serde(default = "success")]
    ok: bool,
    #[serde(flatten)]
    details: Fields,
}

fn success() -> bool {
    true
}

#[derive(Serialize, Deserialize)]
pub struct Protection {
    pub antichina: bool,
    #[serde(flatten)]
    result: Operation,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    network: Network,
    #[serde(flatten)]
    details: Fields,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Network {
    rx_bytes: u64,
    tx_bytes: u64,
    #[serde(flatten)]
    metrics: Fields,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IpCheck {
    ip: String,
    country: String,
    country_code: String,
    region: String,
    city: String,
    org: String,
    isp: String,
    timezone: String,
    postal: String,
    loc: String,
    hosting: Option<bool>,
    proxy: Option<bool>,
    mobile: Option<bool>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NatExits {
    exits: Vec<NatExit>,
    #[serde(flatten)]
    details: Fields,
}

#[derive(Serialize, Deserialize)]
struct NatExit {
    code: String,
    label: String,
    #[serde(flatten)]
    details: Fields,
}

#[derive(Serialize, Deserialize)]
pub struct NatLatency {
    ok: bool,
    items: Vec<ExitLatency>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExitLatency {
    code: String,
    label: String,
    reachable: bool,
    ms: Option<f64>,
    raw_text: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SingboxConfig {
    installed: bool,
    version: String,
    config_path: String,
    antichina: Option<bool>,
    inbounds: Vec<Inbound>,
    #[serde(alias = "routeRules", default)]
    rules: Vec<Fields>,
    backups: Vec<String>,
    #[serde(flatten)]
    details: Fields,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Inbound {
    tag: String,
    #[serde(rename = "type")]
    protocol: String,
    listen_port: Option<u16>,
    #[serde(default)]
    users_detail: Vec<Fields>,
    #[serde(flatten)]
    options: Fields,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HopLatency {
    ok: bool,
    host: String,
    port: u16,
    samples_ms: Vec<Option<f64>>,
    avg_ms: Option<f64>,
    loss_pct: f64,
    error: String,
}

#[derive(Serialize, Deserialize)]
pub struct MihomoStatus {
    #[serde(alias = "online")]
    connected: bool,
    #[serde(default)]
    groups: Vec<ProxyGroup>,
    #[serde(default)]
    connections: Vec<Fields>,
    #[serde(flatten)]
    details: Fields,
}

#[derive(Serialize, Deserialize)]
struct ProxyGroup {
    name: String,
    now: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(alias = "all")]
    nodes: Vec<Proxy>,
}

#[derive(Serialize, Deserialize)]
struct Proxy {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    delay: Option<u64>,
}

#[derive(Serialize, Deserialize)]
pub struct ProxyDelay {
    ok: bool,
    name: String,
    delay: Option<u64>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupDelay {
    ok: bool,
    group: String,
    tested_count: usize,
    delays: BTreeMap<String, u64>,
}

#[derive(Serialize, Deserialize)]
pub struct Probes {
    ok: bool,
    results: Vec<Probe>,
}

#[derive(Serialize, Deserialize)]
struct Probe {
    id: String,
    name: String,
    url: String,
    ok: bool,
    status: u16,
    ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Logs {
    logs: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    installed: Option<bool>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserLaunch {
    ok: bool,
    mode: String,
    profile_dir: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    browser: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct TcpPing {
    ok: bool,
    reachable: bool,
    host: String,
    port: u16,
    ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickFill {
    #[serde(skip_serializing_if = "Option::is_none")]
    os: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    service_port: Option<u16>,
    #[serde(flatten)]
    details: Fields,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wizard {
    ok: bool,
    key_path: String,
    pub_key: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Panel {
    ok: bool,
    node_id: String,
    node_name: String,
    local_port: u16,
    remote_port: u16,
    version: Value,
    connections: Value,
    rules: Value,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditView {
    upload_total: u64,
    download_total: u64,
    total_active_connections: usize,
    truncated: bool,
    rates: AuditRates,
    connections: Vec<FlaggedConnection>,
    recent: Vec<FlaggedConnection>,
    pub member_sharing: BTreeMap<String, MemberSharingAssessment>,
    pub sharing_summary: NodeSharingSummary,
    #[serde(flatten)]
    pub details: Fields,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FlaggedConnection {
    #[serde(flatten)]
    row: AuditConnRow,
    suspicious_location: bool,
    domestic_leak: bool,
}

fn flag(row: AuditConnRow) -> FlaggedConnection {
    FlaggedConnection {
        suspicious_location: is_suspicious_location_domain(&row.host),
        domestic_leak: is_domestic_leak_domain(&row.host),
        row,
    }
}

impl AuditView {
    pub fn sample(
        tracker: &mut AuditTracker,
        id: &str,
        raw: Value,
        now: u64,
        config: &AppConfig,
        is_demo: bool,
    ) -> IpcResult<Self> {
        let mut rows = parse_conn_rows(&raw);
        let mut details: Fields = decode(raw)?;
        details.remove("connections");
        let upload_total = decode(details.remove("uploadTotal").unwrap_or_default())?;
        let download_total = decode(details.remove("downloadTotal").unwrap_or_default())?;
        let total_active_connections = details
            .remove("totalActiveConnections")
            .and_then(|v| v.as_u64())
            .map(|n| n as usize)
            .unwrap_or(rows.len());
        let truncated = details
            .remove("truncated")
            .and_then(|v| v.as_bool())
            .unwrap_or(total_active_connections > rows.len());
        let rates = tracker.compute_rates(id, upload_total, download_total, &rows, now);
        let recent = tracker.merge_recent(id, &rows, now);
        for row in &mut rows {
            row.last_seen_ms = now;
        }
        let configured_users: Vec<String> = details
            .get("configuredUsers")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        let relay_ips = extract_relay_ips(config, id);
        let confirm = if is_demo {
            None
        } else {
            Some(&mut tracker.concurrent_state)
        };
        let member_sharing = assess_all_members_sharing_with_context(
            id,
            &configured_users,
            &rows,
            details.get("userSummary"),
            details.get("ledger"),
            now / 1000,
            &relay_ips,
            &config.member_policies,
            confirm,
        );
        let sharing_summary = summarize_node_sharing(&member_sharing);
        Ok(Self {
            upload_total,
            download_total,
            total_active_connections,
            truncated,
            rates,
            details,
            connections: rows.into_iter().map(flag).collect(),
            recent: recent.into_iter().map(flag).collect(),
            member_sharing,
            sharing_summary,
        })
    }
}
