//! Stateful demonstration backend. This module performs no network, process or filesystem I/O.

use nodedeck_core::alpine::InboundMutateInput;
use nodedeck_core::config_store::{clear_primary_binding, promote_primary_binding};
use nodedeck_core::dns_check::{DnsVerifyReport, PortResult};
use nodedeck_core::provision::{InstallReport, InstallSingboxRequest, PreflightReport};
use nodedeck_core::service::{NodeHistoryResult, NodeOverviewScanResult, NodeUsersScanResult};
use nodedeck_core::ssh_client::SshTarget;
use nodedeck_core::telemetry_store::{
    now_ms, CachedNodeTelemetry, TelemetryCacheSnapshot, TelemetrySample,
};
use nodedeck_core::terminal::{PtyEvent, PtySessionInfo};
use nodedeck_core::tunnel::TunnelInfo;
use nodedeck_domain::audit_engine::{
    assess_all_members_sharing_with_context, extract_relay_ips, normalize_cidr,
    summarize_node_sharing,
};
use nodedeck_domain::constants::{
    AUDIT_GLOBAL_SENTINEL, DEFAULT_CLASH_API_PORT, DEFAULT_VPS_SINGBOX_CONFIG, DEMO_EXPORT_ROOT,
    DEMO_LATENCY_MS, DEMO_TERMINAL_GREETING, DEMO_TERMINAL_UNSUPPORTED,
    DEMO_TRAFFIC_INCREMENT_BYTES, DEMO_VERSION, EXPORT_ANTI_LOCATION_DOMAINS, MAIN_VPS_NODE_ID,
    MEMBER_NAME_PATTERN, MEMBER_SHARING_MAX_TRUSTED_CIDRS, PROTOCOL_SPECS, PTY_COALESCE_MAX_BYTES,
    REMOTE_HISTORY_ALLOWED_RETENTION_DAYS, REMOTE_HISTORY_DEFAULT_RETENTION_DAYS,
    UNATTRIBUTED_MEMBER_LABEL,
};
use nodedeck_domain::demo_data::{
    demo_audit, demo_config, demo_metrics_history, demo_mihomo_status, demo_nat_exits,
    demo_overview, demo_singbox_config, demo_storage_health,
};
use nodedeck_domain::model::{
    AppConfig, CoreError, ManagedNode, MemberPolicy, TrafficSnapshot, TrustedCidrEntry,
};
use nodedeck_domain::node_pool::normalize_node_pool;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::LazyLock;
use uuid::Uuid;

mod operations;

static MEMBER_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(MEMBER_NAME_PATTERN).expect("valid member name pattern"));

struct DemoNode {
    singbox: Value,
    overview: Value,
    audit: Value,
    exits: Value,
    logs: Vec<String>,
    retention_days: u32,
    metrics_cleared: bool,
    cache_cleared: bool,
}

impl DemoNode {
    fn new(id: &str) -> Self {
        let logs = vec![
            format!("2026-12-16 17:12:04 INFO sing-box[1402]: inbound/vless[vless-reality-in] listening on [::]:443 (node={id})"),
            "2026-12-16 17:12:18 INFO sing-box[1402]: inbound/hysteria2[hy2-in] listening on [::]:8443".into(),
            "2026-12-16 17:13:09 INFO sing-box[1402]: [Alice] accepted 192.0.2.15:52814 -> generativelanguage.googleapis.com:443 (direct)".into(),
            "2026-12-16 17:14:22 WARN sing-box[1402]: route/reject blocked QUIC/UDP 443 probe from 192.0.2.28 -> fallback TCP".into(),
            "2026-12-16 17:15:01 INFO sing-box[1402]: [Bob] accepted 192.0.2.28:61042 -> github.com:443 (direct)".into(),
        ];
        Self {
            singbox: demo_singbox_config(id),
            overview: demo_overview(id),
            audit: demo_audit(),
            exits: demo_nat_exits(),
            logs,
            retention_days: REMOTE_HISTORY_DEFAULT_RETENTION_DAYS,
            metrics_cleared: false,
            cache_cleared: false,
        }
    }
}

struct DemoTerminal {
    node_id: String,
    cols: u16,
    rows: u16,
    input: String,
}

/// A fresh instance is an independent sandbox, including connections, exports and terminals.
pub struct DemoState {
    config: AppConfig,
    nodes: HashMap<String, DemoNode>,
    mihomo: Value,
    panels: HashSet<String>,
    profiles: HashMap<String, String>,
    exports: HashMap<String, String>,
    terminals: HashMap<String, DemoTerminal>,
}

impl Default for DemoState {
    fn default() -> Self {
        let config = demo_config();
        let nodes = normalize_node_pool(&config)
            .into_iter()
            .map(|node| (node.id.clone(), DemoNode::new(&node.id)))
            .collect();
        Self {
            config,
            nodes,
            mihomo: demo_mihomo_status(),
            panels: HashSet::new(),
            profiles: HashMap::new(),
            exports: HashMap::new(),
            terminals: HashMap::new(),
        }
    }
}

impl DemoState {
    fn node_info(&self, node_id: &str) -> Result<ManagedNode, CoreError> {
        normalize_node_pool(&self.config)
            .into_iter()
            .find(|node| node.id == node_id)
            .ok_or_else(|| CoreError::validation(format!("未找到演示节点 {node_id}")))
    }

    fn node(&self, node_id: &str) -> Result<&DemoNode, CoreError> {
        self.node_info(node_id)?;
        self.nodes
            .get(node_id)
            .ok_or_else(|| CoreError::validation("演示节点状态尚未初始化"))
    }

    fn node_mut(&mut self, node_id: &str) -> Result<&mut DemoNode, CoreError> {
        self.node_info(node_id)?;
        Ok(self
            .nodes
            .entry(node_id.into())
            .or_insert_with(|| DemoNode::new(node_id)))
    }

    pub fn get_config(&self) -> AppConfig {
        self.config.clone()
    }

    pub fn save_config(&mut self, next: AppConfig) -> Result<AppConfig, CoreError> {
        next.validate_node_ids()?;
        let node_ids: HashSet<String> = normalize_node_pool(&next)
            .into_iter()
            .map(|node| node.id)
            .collect();
        self.nodes.retain(|id, _| node_ids.contains(id));
        self.panels.retain(|id| node_ids.contains(id));
        self.terminals
            .retain(|_, terminal| node_ids.contains(&terminal.node_id));
        for id in node_ids {
            self.nodes
                .entry(id.clone())
                .or_insert_with(|| DemoNode::new(&id));
        }
        self.config = next;
        Ok(self.config.clone())
    }

    pub fn promote_node_to_primary(&mut self, node_id: String) -> Result<AppConfig, CoreError> {
        self.node_info(&node_id)?;
        let demoted =
            promote_primary_binding(&mut self.config, &node_id).map_err(CoreError::validation)?;
        let promoted_state = self.nodes.remove(&node_id);
        let primary_state = self.nodes.remove(MAIN_VPS_NODE_ID);
        if let Some(state) = promoted_state {
            self.nodes.insert(MAIN_VPS_NODE_ID.into(), state);
        }
        if let (Some(id), Some(state)) = (demoted, primary_state) {
            self.nodes.insert(id, state);
        }
        self.panels.clear();
        self.terminals.clear();
        Ok(self.config.clone())
    }

    pub fn unbind_primary_vps(&mut self) -> Result<AppConfig, CoreError> {
        clear_primary_binding(&mut self.config);
        self.nodes.remove(MAIN_VPS_NODE_ID);
        self.panels.remove(MAIN_VPS_NODE_ID);
        self.terminals
            .retain(|_, terminal| terminal.node_id != MAIN_VPS_NODE_ID);
        Ok(self.config.clone())
    }

    pub fn save_member_quota_setting(
        &mut self,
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
                return Err(CoreError::validation(
                    "月度配额必须为 0.1–1,000,000 GB 之间的有效数字",
                ));
            }
            Some((gb * 100.0).round() / 100.0)
        };
        let scoped_key = format!("{nid}:{uname}");
        if let Some(gb) = val {
            self.config.member_quotas_gb.insert(scoped_key.clone(), gb);
            self.config.member_quota_unlimited.remove(&scoped_key);
        } else {
            self.config.member_quotas_gb.remove(&scoped_key);
            self.config.member_quota_unlimited.insert(scoped_key, true);
        }
        Ok(self.config.clone())
    }

    pub fn save_member_policy(
        &mut self,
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
        let mut normalized = Vec::with_capacity(trusted_cidrs.len());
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
        self.config.member_policy_version = self.config.member_policy_version.max(1);
        self.config
            .member_policies
            .retain(|p| !(p.node_id == nid && p.name == uname));
        if trust_multi_exit || !normalized.is_empty() {
            self.config.member_policies.push(MemberPolicy {
                node_id: nid,
                name: uname,
                trust_multi_exit,
                trusted_cidrs: normalized,
                updated_at: now_ms() / 1000,
            });
        }
        Ok(self.config.clone())
    }

    pub fn get_overview(&self, node_id: &str) -> Result<Value, CoreError> {
        let node = self.node(node_id)?;
        let mut overview = node.overview.clone();
        overview["serverName"] = json!(self.node_info(node_id)?.name);
        if let Some(members) = overview.get("memberLive").and_then(|ml| ml.get("members")) {
            let relays = extract_relay_ips(&self.config, node_id);
            let assessed = assess_all_members_sharing_with_context(
                node_id,
                &[],
                &[],
                Some(members),
                None,
                now_ms() / 1000,
                &relays,
                &self.config.member_policies,
                None,
            );
            overview["sharingSummary"] = json!(summarize_node_sharing(&assessed));
        }
        Ok(overview)
    }

    pub fn load_telemetry_cache(&self) -> TelemetryCacheSnapshot {
        let now = now_ms();
        let mut nodes_map = BTreeMap::new();
        for info in normalize_node_pool(&self.config) {
            let Some(demo_node) = self.nodes.get(&info.id) else {
                continue;
            };
            if demo_node.cache_cleared {
                continue;
            }
            let mut ov = demo_node.overview.clone();
            ov["serverName"] = json!(info.name);
            let relays = extract_relay_ips(&self.config, &info.id);
            let sharing = ov
                .get("memberLive")
                .and_then(|ml| ml.get("members"))
                .map(|m| {
                    summarize_node_sharing(&assess_all_members_sharing_with_context(
                        &info.id,
                        &[],
                        &[],
                        Some(m),
                        None,
                        now / 1000,
                        &relays,
                        &self.config.member_policies,
                        None,
                    ))
                });
            let samples: Vec<TelemetrySample> = if demo_node.metrics_cleared {
                Vec::new()
            } else {
                serde_json::from_value(demo_metrics_history(&info.id, 1)).unwrap_or_default()
            };
            nodes_map.insert(
                info.id.clone(),
                CachedNodeTelemetry {
                    node_id: info.id.clone(),
                    updated_at_ms: now.saturating_sub(15_000),
                    audit_updated_at_ms: Some(now.saturating_sub(15_000)),
                    last_error: None,
                    last_error_at_ms: None,
                    storage_health: ov.get("storageHealth").cloned(),
                    overview: Some(ov),
                    sharing,
                    samples,
                },
            );
        }
        let approx_bytes = (nodes_map.len() as u64) * 4_200;
        TelemetryCacheSnapshot {
            version: 1,
            updated_at_ms: now,
            cache_bytes: approx_bytes,
            nodes: nodes_map,
        }
    }

    pub fn clear_telemetry_cache(
        &mut self,
        node_id: Option<String>,
    ) -> Result<TelemetryCacheSnapshot, CoreError> {
        match node_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => {
                if let Some(n) = self.nodes.get_mut(id) {
                    n.cache_cleared = true;
                }
            }
            None => {
                for n in self.nodes.values_mut() {
                    n.cache_cleared = true;
                }
            }
        }
        Ok(self.load_telemetry_cache())
    }

    pub fn scan_all_nodes_overview(&mut self) -> Result<Vec<NodeOverviewScanResult>, CoreError> {
        let now = now_ms();
        let pool = normalize_node_pool(&self.config);
        let mut rows = Vec::with_capacity(pool.len());
        for info in pool {
            if let Some(n) = self.nodes.get_mut(&info.id) {
                n.cache_cleared = false;
            }
            let ov = self.get_overview(&info.id)?;
            let sharing = ov
                .get("sharingSummary")
                .and_then(|v| serde_json::from_value(v.clone()).ok());
            let storage_health = ov.get("storageHealth").cloned();
            rows.push(NodeOverviewScanResult {
                node_id: info.id,
                node_name: info.name,
                node_role: info.node_role,
                host: info.host,
                is_primary: info.is_primary,
                ok: true,
                error: None,
                checked_at_ms: now,
                overview: Some(ov),
                sharing,
                storage_health,
            });
        }
        Ok(rows)
    }

    pub fn fetch_node_history(&self, node_id: &str, hours: u32) -> Result<NodeHistoryResult, CoreError> {
        let node = self.node(node_id)?;
        let hours = hours.clamp(1, 168);
        let samples: Vec<TelemetrySample> = if node.metrics_cleared {
            Vec::new()
        } else {
            serde_json::from_value(demo_metrics_history(node_id, hours)).unwrap_or_default()
        };
        Ok(NodeHistoryResult {
            node_id: node_id.to_string(),
            hours,
            source: if node.metrics_cleared { "local".into() } else { "remote".into() },
            samples,
            storage_health: node.audit.get("storageHealth").cloned().or_else(|| node.overview.get("storageHealth").cloned()),
            local_cache_bytes: 12_600,
        })
    }

    pub fn check_vps_ip(&self, node_id: &str) -> Result<Value, CoreError> {
        let node = self.node_info(node_id)?;
        Ok(
            json!({"ip":node.host,"country":"Demo","countryCode":"ZZ","region":"Demo region",
            "city":"Demo city","org":"Example Network","isp":"Example ISP","timezone":"UTC",
            "postal":"","loc":"0,0","hosting":true,"proxy":false,"mobile":false,"demo":true}),
        )
    }

    pub fn get_singbox_config(&self, node_id: &str) -> Result<Value, CoreError> {
        Ok(self.node(node_id)?.singbox.clone())
    }

    pub fn toggle_antichina(&mut self, node_id: &str, enable: bool) -> Result<Value, CoreError> {
        let node = self.node_mut(node_id)?;
        let rules = node.singbox["routeRules"]
            .as_array_mut()
            .ok_or_else(|| CoreError::validation("演示配置缺少路由规则"))?;
        rules.retain(|rule| {
            !rule["domain_suffix"].as_array().is_some_and(|domains| {
                domains
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|domain| EXPORT_ANTI_LOCATION_DOMAINS.contains(&domain))
            })
        });
        if enable {
            rules.push(json!({"domain_suffix":EXPORT_ANTI_LOCATION_DOMAINS,"action":"reject"}));
        }
        node.singbox["antichina"] = json!(enable);
        node.overview["service"]["antichina"] = json!(enable);
        node.logs.push(format!("antichina={enable}"));
        Ok(json!({"ok":true,"antichina":enable}))
    }

    pub fn run_service_action(&mut self, node_id: &str, action: &str) -> Result<Value, CoreError> {
        if matches!(action, "check" | "ports") {
            let config = &self.node(node_id)?.singbox;
            let output = if action == "ports" {
                config["inbounds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|row| row["listenPort"].as_u64())
                    .map(|port| port.to_string())
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                "演示配置校验通过".to_owned()
            };
            return Ok(json!({"ok":true, "output":output}));
        }
        let status = match action {
            "start" | "restart" | "reload" => "active",
            "stop" => "inactive",
            _ => return Err(CoreError::validation("不支持的服务操作")),
        };
        let node = self.node_mut(node_id)?;
        node.overview["service"]["status"] = json!(status);
        node.logs.push(format!("sing-box {action}: {status}"));
        Ok(json!({"ok":true,"status":status}))
    }

    pub fn get_audit(&mut self, node_id: &str) -> Result<Value, CoreError> {
        let node = self.node_mut(node_id)?;
        if node.audit["enabled"] == false {
            let mut disabled = node.audit.clone();
            disabled["connections"] = json!([]);
            return Ok(disabled);
        }
        let mut added_bytes = 0u64;
        if let Some(connections) = node.audit["connections"].as_array_mut() {
            added_bytes = DEMO_TRAFFIC_INCREMENT_BYTES.saturating_mul(connections.len() as u64);
            for connection in connections {
                for key in ["upload", "download"] {
                    let previous = connection[key].as_u64().unwrap_or_default();
                    connection[key] = json!(previous.saturating_add(DEMO_TRAFFIC_INCREMENT_BYTES));
                }
            }
        }
        for key in ["uploadTotal", "downloadTotal"] {
            let previous = node.audit[key].as_u64().unwrap_or_default();
            node.audit[key] = json!(previous.saturating_add(added_bytes));
        }
        Ok(node.audit.clone())
    }

    pub fn configure_audit(&mut self, node_id: &str, enable: bool) -> Result<Value, CoreError> {
        self.node_mut(node_id)?.audit["enabled"] = json!(enable);
        Ok(json!({"ok":true,"enabled":enable}))
    }

    pub fn close_vps_conn(&mut self, node_id: &str, conn_id: &str) -> Result<Value, CoreError> {
        let cid = conn_id.trim();
        if cid.is_empty()
            || cid == AUDIT_GLOBAL_SENTINEL
            || cid.contains(['/', '\\', '?', '#', ' '])
        {
            return Err(CoreError::validation("连接 ID 无效或不允许通配断开"));
        }
        remove_connection(&mut self.node_mut(node_id)?.audit, cid)
    }

    pub fn kill_member_connections(
        &mut self,
        node_id: &str,
        member: &str,
        conn_ids: Option<Vec<String>>,
    ) -> Result<Value, CoreError> {
        let uname = member.trim();
        if uname.is_empty() || uname == AUDIT_GLOBAL_SENTINEL {
            return Err(CoreError::validation("必须指定单个有效成员名"));
        }
        let allowed: Option<HashSet<String>> = conn_ids.and_then(|ids| {
            let set: HashSet<String> = ids
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            if set.is_empty() {
                None
            } else {
                Some(set)
            }
        });
        let snapshot = &mut self.node_mut(node_id)?.audit;
        let rows = snapshot["connections"]
            .as_array_mut()
            .ok_or_else(|| CoreError::validation("演示连接列表缺失"))?;
        let mut matched = 0usize;
        rows.retain(|row| {
            let row_user = row["user"].as_str().unwrap_or(UNATTRIBUTED_MEMBER_LABEL);
            let row_id = row["id"].as_str().unwrap_or("");
            let is_target = row_user == uname
                && allowed
                    .as_ref()
                    .is_none_or(|set| set.contains(row_id));
            if is_target {
                matched += 1;
                false
            } else {
                true
            }
        });
        rebuild_demo_user_summary(snapshot);
        Ok(json!({
            "ok": true,
            "matched": matched,
            "closed": matched,
            "alreadyGone": 0,
            "failed": 0,
            "message": format!("已断开成员「{uname}」{matched}/{matched} 条活动连接"),
        }))
    }

    pub fn manage_node_ledger(
        &mut self,
        node_id: &str,
        action: &str,
        username: Option<&str>,
        scope: Option<&str>,
        retention_days: Option<u32>,
    ) -> Result<Value, CoreError> {
        let is_nat = node_id.starts_with("nat_");
        let node = self.node_mut(node_id)?;
        match action {
            "install" | "enable" | "start" | "restart" => {
                node.audit["ledger"]["active"] = json!(true);
                node.audit["ledger"]["installed"] = json!(true);
                let sh = demo_storage_health(is_nat, node.retention_days);
                node.audit["storageHealth"] = sh.clone();
                node.overview["storageHealth"] = sh;
            }
            "disable" | "stop" => {
                node.audit["ledger"]["active"] = json!(false);
                if let Some(sh) = node.audit.get_mut("storageHealth").and_then(Value::as_object_mut) {
                    sh.insert("ledgerActive".into(), json!(false));
                    sh.insert("guardStatus".into(), json!("inactive"));
                    sh.insert("guardMessage".into(), json!("远端持久化采集守护已停用（历史文件已保留）"));
                    sh.insert("problems".into(), json!([{"code": "inactive", "severity": "warn", "message": "远端持久化采集守护未运行"}]));
                }
            }
            "prune_metrics" => {
                node.metrics_cleared = true;
                if let Some(sh) = node.audit.get_mut("storageHealth").and_then(Value::as_object_mut) {
                    sh.insert("sampleCount".into(), json!(0));
                    sh.insert("metricsBytes".into(), json!(0));
                    sh.insert("usedBytes".into(), sh.get("ledgerBytes").cloned().unwrap_or(json!(0)));
                    sh.insert("lastPruneAt".into(), json!(now_ms() / 1000));
                }
            }
            "clear_ip_history" => {
                if let Some(users) = node.audit["ledger"]["users"].as_object_mut() {
                    for u in users.values_mut() {
                        if let Some(obj) = u.as_object_mut() {
                            obj.insert("recentIps".into(), json!([]));
                            obj.insert("peakConcurrentSubnets24h".into(), json!(0));
                            obj.insert("lastConcurrentAt".into(), json!(0));
                            obj.insert("lastConcurrentIps".into(), json!([]));
                        }
                    }
                }
            }
            "purge_history" => {
                node.metrics_cleared = true;
                if let Some(sh) = node.audit.get_mut("storageHealth").and_then(Value::as_object_mut) {
                    sh.insert("sampleCount".into(), json!(0));
                    sh.insert("metricsBytes".into(), json!(0));
                    sh.insert("usedBytes".into(), sh.get("ledgerBytes").cloned().unwrap_or(json!(0)));
                    sh.insert("lastPruneAt".into(), json!(now_ms() / 1000));
                }
                if let Some(users) = node.audit["ledger"]["users"].as_object_mut() {
                    for u in users.values_mut() {
                        if let Some(obj) = u.as_object_mut() {
                            obj.insert("recentIps".into(), json!([]));
                            obj.insert("peakConcurrentSubnets24h".into(), json!(0));
                            obj.insert("lastConcurrentAt".into(), json!(0));
                            obj.insert("lastConcurrentIps".into(), json!([]));
                        }
                    }
                }
            }
            "set_policy" => {
                let days = retention_days.unwrap_or(REMOTE_HISTORY_DEFAULT_RETENTION_DAYS);
                if !REMOTE_HISTORY_ALLOWED_RETENTION_DAYS.contains(&days) {
                    return Err(CoreError::validation("保留天数仅支持 1/3/7/14/30 天"));
                }
                node.retention_days = days;
                let sh = demo_storage_health(is_nat, days);
                node.audit["storageHealth"] = sh.clone();
                node.overview["storageHealth"] = sh;
            }
            "reset_member_month" => {
                let name = username
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && *s != AUDIT_GLOBAL_SENTINEL)
                    .ok_or_else(|| CoreError::validation("必须指定单个有效成员名"))?;
                if let Some(users) = node.audit["ledger"]["users"].as_object_mut() {
                    let entry = users
                        .entry(name.to_string())
                        .or_insert_with(|| json!({}));
                    if let Some(obj) = entry.as_object_mut() {
                        obj.insert("monthUp".into(), json!(0));
                        obj.insert("monthDown".into(), json!(0));
                    }
                }
                node.audit["ledger"]["resetScope"] = json!("month");
            }
            "reset_user" | "reset" | "clear" => {
                let name = username
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && *s != AUDIT_GLOBAL_SENTINEL)
                    .ok_or_else(|| CoreError::validation("必须指定单个有效成员名"))?;
                let reset_scope = scope.unwrap_or("month");
                if let Some(users) = node.audit["ledger"]["users"].as_object_mut() {
                    let entry = users
                        .entry(name.to_string())
                        .or_insert_with(|| json!({}));
                    if let Some(obj) = entry.as_object_mut() {
                        obj.insert("upload".into(), json!(0));
                        obj.insert("download".into(), json!(0));
                        obj.insert("monthUp".into(), json!(0));
                        obj.insert("monthDown".into(), json!(0));
                        if reset_scope == "all" {
                            obj.insert("todayUp".into(), json!(0));
                            obj.insert("todayDown".into(), json!(0));
                            obj.insert("totalUp".into(), json!(0));
                            obj.insert("totalDown".into(), json!(0));
                        }
                    }
                }
                node.audit["ledger"]["resetScope"] = json!(reset_scope);
            }
            "delete" | "delete_user" => {
                let name = username
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && *s != AUDIT_GLOBAL_SENTINEL)
                    .ok_or_else(|| CoreError::validation("需要成员名"))?;
                if let Some(users) = node.audit["ledger"]["users"].as_object_mut() {
                    users.remove(name);
                }
            }
            _ => return Err(CoreError::validation("不支持的账本操作")),
        }
        Ok(json!({
            "ok": true,
            "ledger": node.audit["ledger"],
            "storageHealth": node.audit.get("storageHealth").cloned().unwrap_or(Value::Null)
        }))
    }

    pub fn get_logs(&self, node_id: &str, lines: u64) -> Result<Value, CoreError> {
        let logs = &self.node(node_id)?.logs;
        let count = usize::try_from(lines).unwrap_or(usize::MAX);
        Ok(
            json!({"logs":logs.iter().skip(logs.len().saturating_sub(count)).cloned().collect::<Vec<_>>().join("\n"),
            "source":"demo","installed":self.node(node_id)?.singbox["installed"]==true}),
        )
    }

    pub fn get_nat_exit_status(&self, node_id: &str) -> Result<Value, CoreError> {
        Ok(self.node(node_id)?.exits.clone())
    }

    pub fn get_nat_exit_latency(&mut self, node_id: &str) -> Result<Value, CoreError> {
        let exits = &mut self.node_mut(node_id)?.exits;
        if let Some(rows) = exits["exits"].as_array_mut() {
            for row in rows {
                row["latencyMs"] = json!(DEMO_LATENCY_MS);
            }
        }
        Ok(
            json!({"ok":true,"items":exits["exits"].as_array().into_iter().flatten().map(|row| json!({
            "label":row["label"],"code":row["code"],"reachable":true,"ms":row["latencyMs"],"rawText":"Demo"
        })).collect::<Vec<_>>() }),
        )
    }

    pub fn switch_nat_exit(&mut self, node_id: &str, code: &str) -> Result<Value, CoreError> {
        let exits = &mut self.node_mut(node_id)?.exits;
        let rows = exits["exits"]
            .as_array_mut()
            .ok_or_else(|| CoreError::validation("演示节点缺少出口"))?;
        if !rows.iter().any(|row| row["code"] == code) {
            return Err(CoreError::validation("未找到演示出口"));
        }
        for row in rows {
            row["active"] = json!(row["code"] == code);
        }
        exits["current"] = json!(code);
        Ok(exits.clone())
    }
}

fn rebuild_demo_user_summary(snapshot: &mut Value) {
    let mut summary: serde_json::Map<String, Value> = serde_json::Map::new();
    let mut total = 0usize;
    if let Some(rows) = snapshot["connections"].as_array() {
        total = rows.len();
        let mut ip_sets: HashMap<String, std::collections::BTreeSet<String>> = HashMap::new();
        for row in rows {
            let user = row["user"]
                .as_str()
                .unwrap_or(UNATTRIBUTED_MEMBER_LABEL)
                .to_string();
            let up = row["upload"].as_u64().unwrap_or(0);
            let down = row["download"].as_u64().unwrap_or(0);
            let src = row["sourceIP"].as_str().unwrap_or("").trim();
            if !src.is_empty() {
                ip_sets.entry(user.clone()).or_default().insert(src.to_string());
            }
            let entry = summary.entry(user).or_insert_with(|| {
                json!({
                    "activeConnections": 0,
                    "upload": 0,
                    "download": 0,
                    "sourceIPs": [],
                    "suspiciousHosts": [],
                })
            });
            entry["activeConnections"] = json!(entry["activeConnections"].as_u64().unwrap_or(0) + 1);
            entry["upload"] = json!(entry["upload"].as_u64().unwrap_or(0).saturating_add(up));
            entry["download"] = json!(entry["download"].as_u64().unwrap_or(0).saturating_add(down));
        }
        for (user, ips) in ip_sets {
            if let Some(entry) = summary.get_mut(&user) {
                entry["sourceIPs"] = json!(ips.into_iter().collect::<Vec<_>>());
            }
        }
    }
    snapshot["userSummary"] = Value::Object(summary);
    snapshot["totalActiveConnections"] = json!(total);
    snapshot["truncated"] = json!(false);
}

fn remove_connection(snapshot: &mut Value, id: &str) -> Result<Value, CoreError> {
    let rows = snapshot["connections"]
        .as_array_mut()
        .ok_or_else(|| CoreError::validation("演示连接列表缺失"))?;
    let previous = rows.len();
    rows.retain(|row| row["id"] != id);
    if rows.len() == previous {
        return Err(CoreError::validation("未找到演示连接"));
    }
    rebuild_demo_user_summary(snapshot);
    Ok(json!({"ok":true,"id":id}))
}

#[cfg(test)]
mod tests;
