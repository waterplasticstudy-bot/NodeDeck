//! Stateful demonstration backend. This module performs no network, process or filesystem I/O.

use nodedeck_core::alpine::InboundMutateInput;
use nodedeck_core::config_store::{clear_primary_binding, promote_primary_binding};
use nodedeck_core::dns_check::{DnsVerifyReport, PortResult};
use nodedeck_core::probe_service::{embedded_v3_py_b64_and_sha256, embedded_v3_sh_b64_and_sha256};
use nodedeck_core::provision::{
    InstallReport, InstallSingboxRequest, PreflightReport, ServerTuningApplyRequest,
    ServerTuningApplyResult, ServerTuningInspection, ServerTuningItem,
};
use nodedeck_core::service::{
    LocalLinkLatency, NodeHistoryResult, NodeOverviewScanResult, NodeUsersScanResult,
    PruneRemoteResult,
};
use nodedeck_core::ssh_client::SshTarget;
use nodedeck_core::telemetry_store::{
    now_ms, HealthEvent, HealthEventKind, CachedNodeTelemetry, TelemetryCacheSnapshot, TelemetrySample,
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
    MEMBER_NAME_PATTERN, MEMBER_SHARING_MAX_TRUSTED_CIDRS, PROBE_DEPLOY_MAX_CONCURRENCY,
    PROBE_DEPLOY_PLAN_TTL_MS, PROBE_TRIAL_DEADLINE_MS, PROBE_TRIAL_ROUNDS, PROTOCOL_SPECS,
    PTY_COALESCE_MAX_BYTES, REMOTE_HISTORY_ALLOWED_RETENTION_DAYS,
    REMOTE_HISTORY_DEFAULT_RETENTION_DAYS, REMOTE_TELEMETRY_SCHEMA_VERSION,
    UNATTRIBUTED_MEMBER_LABEL,
};
use nodedeck_domain::demo_data::{
    demo_agent_caps, demo_audit, demo_config, demo_metrics_history, demo_mihomo_status,
    demo_nat_exits, demo_overview, demo_raw_metrics, demo_raw_probes, demo_singbox_config,
    demo_storage_health, demo_storage_v3,
};
use nodedeck_domain::model::{
    AppConfig, Carrier, CoreError, CycleTrafficSyncInput, CycleTrafficSyncResult, ManagedNode,
    MemberPolicy, MonitoringConfig, TrafficSnapshot, Tri, TrustedCidrEntry,
};
use nodedeck_domain::node_pool::normalize_node_pool;
use nodedeck_domain::probe_policy::{
    compute_target_version, effective_probe_targets_equal, resolve_effective_targets, sha256_hex,
    validate_probe_policy,
    validate_probe_target,
};
use nodedeck_domain::telemetry_agg::{
    aggregate_probes, aggregate_telemetry, bucket_spec, build_fleet_pill,
    evaluate_trial_comparison, select_render_indices, summarize_attempts, AttemptOutcome,
    DataSource, DeployInput, DeployJob, DeployPlan, DeployPlanRow, DeployRow, FleetPill,
    ProbeAttempt, ProbeFrame, QueryMode, SaveTargetRow, SaveTargetsInput, SaveTargetsResult,
    TargetSnapshot, TelemetryFrame, TelemetryQuery, TrialInput, TrialResult, WindowId,
};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::LazyLock;
use uuid::Uuid;

mod operations;
mod diagnostics;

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
    probes_cleared: bool,
    cache_cleared: bool,
    tuning_applied: bool,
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
            probes_cleared: false,
            cache_cleared: false,
            tuning_applied: false,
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
    v3_upgraded: HashSet<String>,
    telemetry_frames: HashMap<String, TelemetryFrame>,
    probe_frames: HashMap<String, ProbeFrame>,
    deploy_plans: HashMap<String, DeployPlan>,
    deploy_jobs: HashMap<String, DeployJob>,
    sub_generation: u64,
    cache_generation: u64,
    overview_epochs: HashMap<String, u64>,
    health_events: Vec<HealthEvent>,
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
            v3_upgraded: HashSet::new(),
            telemetry_frames: HashMap::new(),
            probe_frames: HashMap::new(),
            deploy_plans: HashMap::new(),
            deploy_jobs: HashMap::new(),
            sub_generation: 0,
            cache_generation: 0,
            overview_epochs: HashMap::new(),
            health_events: [HealthEventKind::Recovered, HealthEventKind::Offline, HealthEventKind::Loss]
                .into_iter().enumerate().map(|(index, kind)| HealthEvent {
                    node_id: MAIN_VPS_NODE_ID.into(), at_ms: now_ms().saturating_sub(60_000 * (index as u64 + 1)), kind,
                }).collect(),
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

    pub fn set_monitoring_config(
        &mut self,
        mut monitoring: MonitoringConfig,
    ) -> Result<AppConfig, CoreError> {
        monitoring.normalize();
        self.config.monitoring = monitoring;
        Ok(self.config.clone())
    }

    pub fn get_local_link_latency_with_options(
        &self, node_id: &str, include_tcp: Option<bool>, _force_refresh: bool,
    ) -> Result<LocalLinkLatency, CoreError> {
        self.get_local_link_latency(node_id, include_tcp)
    }

    pub fn get_local_link_latency(
        &self,
        node_id: &str,
        include_tcp: Option<bool>,
    ) -> Result<LocalLinkLatency, CoreError> {
        self.node_info(node_id)?;
        Ok(LocalLinkLatency {
            node_id: node_id.into(),
            ssh_rtt_ms: Some(DEMO_LATENCY_MS as f64),
            ssh_samples: nodedeck_domain::constants::HOP_PROBE_SAMPLE_COUNT,
            tcp_samples: if include_tcp.unwrap_or(self.config.monitoring.tcp_handshake_probe) {
                nodedeck_domain::constants::HOP_PROBE_SAMPLE_COUNT
            } else { 0 },
            direct_bypass_verified: include_tcp.unwrap_or(self.config.monitoring.tcp_handshake_probe),
            direct_note: None,
            tcp_handshake_ms: include_tcp
                .unwrap_or(self.config.monitoring.tcp_handshake_probe)
                .then_some(DEMO_LATENCY_MS as f64 + 2.0),
            measured_at_sec: Some(now_ms() / 1000),
        })
    }

    pub fn get_overview_with_options(
        &mut self,
        node_id: &str,
        light: bool,
        force: bool,
    ) -> Result<Value, CoreError> {
        self.node_mut(node_id)?.cache_cleared = false;
        let epoch = self.overview_epochs.entry(node_id.into()).or_default();
        *epoch += 1;
        let epoch = *epoch;
        let mut overview = self.get_overview(node_id)?;
        overview["requestEpoch"] = json!(epoch);
        overview["generation"] = json!(self.cache_generation);
        overview["light"] = json!(light);
        overview["forced"] = json!(force);
        overview["rpcMs"] = json!(DEMO_LATENCY_MS);
        // Repeatable movement for the Fleet sparkline and rate readouts.
        for (field, phase) in [("rxBps", 3), ("txBps", 7)] {
            if let Some(base) = overview["network"][field].as_u64() {
                let percent = 90 + (epoch * phase) % 21;
                overview["network"][field] = json!(base * percent / 100);
            }
        }
        if light {
            overview["security"] = Value::Null;
        }
        Ok(overview)
    }

    fn storage_health(&self, node_id: &str) -> Result<Value, CoreError> {
        let node = self.node(node_id)?;
        let mut health = node.audit["storageHealth"].clone();
        let caps = demo_agent_caps(
            node_id,
            self.v3_upgraded.contains(node_id),
            &self.config.probe_policy.revision,
            now_ms(),
        );
        let v3 = caps.status == "ready";
        let v2 = health["ledgerActive"] == true;
        let metrics = if node.metrics_cleared {
            0
        } else {
            health["metricsBytes"].as_u64().unwrap_or(0)
        };
        let probes = if v3 && !node.probes_cleared {
            32_768
        } else {
            0
        };
        let ledger = health["ledgerBytes"].as_u64().unwrap_or(0);
        health["guard"] = json!(if v3 {
            "v3_healthy"
        } else if v2 {
            "v2_only"
        } else {
            "none"
        });
        health["v3Active"] = json!(v3);
        health["v3MetricsBytes"] = json!(if v3 { metrics } else { 0 });
        health["v2MetricsBytes"] = json!(if v3 { 0 } else { metrics });
        health["v3ProbeBytes"] = json!(probes);
        health["v2LedgerBytes"] = json!(ledger);
        health["metricsBytes"] = json!(metrics);
        health["usedBytes"] = json!(ledger + metrics + probes);
        health["totalBytes"] = json!(ledger + metrics + probes);
        health["lastWriteAgeSec"] = if v3 { json!(12) } else { Value::Null };
        health["daemonAck"] = json!(true);
        health["retentionDays"] = json!(node.retention_days);
        Ok(health)
    }

    pub fn get_overview(&self, node_id: &str) -> Result<Value, CoreError> {
        let node = self.node(node_id)?;
        let mut overview = node.overview.clone();
        overview["serverName"] = json!(self.node_info(node_id)?.name);
        overview["storageHealth"] = self.storage_health(node_id)?;
        overview["generation"] = json!(self.cache_generation);
        overview["iface"] = json!("eth0");
        overview["network"]["iface"] = json!("eth0");
        overview["agentEpoch"] = json!(format!("demo-{node_id}"));
        overview["monotonicSec"] = json!(now_ms() as f64 / 1000.0);
        overview["serverTimeSec"] = json!(now_ms() as f64 / 1000.0);
        overview["cpuSource"] = json!("jiffies");
        if !node_id.starts_with("nat_") {
            overview["wgRttMs"] = json!(if node_id == MAIN_VPS_NODE_ID { 18.4 } else { 21.7 });
        }
        if node.audit["enabled"] == false {
            overview["memberLive"] = Value::Null;
        } else {
            overview["memberLive"] = json!({
                "uploadTotal": node.audit["uploadTotal"],
                "downloadTotal": node.audit["downloadTotal"],
                "totalConnections": node.audit["totalActiveConnections"],
                "members": node.audit["userSummary"],
            });
        }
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
            let mut ov = self.get_overview(&info.id).expect("known demo node");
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
            let upgraded = self.v3_upgraded.contains(&info.id);
            let caps = demo_agent_caps(&info.id, upgraded, &self.config.probe_policy.revision, now);
            let probe_summary = self
                .fetch_fleet_probe_summary(vec![info.id.clone()], "cacheOnly")
                .ok()
                .and_then(|mut v| v.pop());
            nodes_map.insert(
                info.id.clone(),
                CachedNodeTelemetry {
                    node_id: info.id.clone(),
                    updated_at_ms: now.saturating_sub(15_000),
                    audit_updated_at_ms: Some(now.saturating_sub(15_000)),
                    member_sampled_at_ms: sharing.as_ref().map(|_| now.saturating_sub(15_000)),
                    last_error: None,
                    last_error_at_ms: None,
                    storage_health: ov.get("storageHealth").cloned(),
                    probe_summary,
                    agent_caps: Some(caps),
                    overview: Some(ov),
                    sharing,
                    samples,
                    ..Default::default()
                },
            );
        }
        let mut snapshot = TelemetryCacheSnapshot {
            version: 2,
            generation: self.cache_generation,
            updated_at_ms: now,
            cache_bytes: 0,
            nodes: nodes_map,
            health_events: self.health_events.clone(),
        };
        snapshot.cache_bytes = if snapshot.nodes.is_empty() {
            0
        } else {
            serde_json::to_vec(&snapshot)
                .map(|buf| buf.len() as u64)
                .unwrap_or(0)
        };
        snapshot
    }

    pub fn clear_telemetry_cache(
        &mut self,
        node_id: Option<String>,
    ) -> Result<TelemetryCacheSnapshot, CoreError> {
        let target = node_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
        if let Some(id) = target {
            self.node_info(id)?;
        }
        self.cache_generation += 1;
        self.health_events.retain(|event| target.is_some_and(|id| event.node_id != id));
        self.telemetry_frames
            .retain(|_, frame| target.is_some_and(|id| frame.meta.node_id != id));
        self.probe_frames
            .retain(|_, frame| target.is_some_and(|id| frame.meta.node_id != id));
        match target {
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
            let ov = self.get_overview_with_options(&info.id, true, false)?;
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

    pub fn fetch_node_history(
        &self,
        node_id: &str,
        hours: u32,
    ) -> Result<NodeHistoryResult, CoreError> {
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
            local_cache_bytes: self.load_telemetry_cache().cache_bytes,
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

    pub fn get_singbox_config_with_options(&self, node_id: &str, include_raw: bool) -> Result<Value, CoreError> {
        let mut config = self.get_singbox_config(node_id)?;
        if !include_raw { config["rawJson"] = json!(""); }
        Ok(config)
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
        let health = self.storage_health(node_id)?;
        let node = self.node_mut(node_id)?;
        node.audit["storageHealth"] = health;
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
                    sh.insert(
                        "guardMessage".into(),
                        json!("远端持久化采集守护已停用（历史文件已保留）"),
                    );
                    sh.insert("problems".into(), json!([{"code": "inactive", "severity": "warn", "message": "远端持久化采集守护未运行"}]));
                }
            }
            "prune_probes" => {
                node.probes_cleared = true;
                node.audit["storageHealth"]["v3ProbeBytes"] = json!(0);
                node.audit["storageHealth"]["v3ProbeCount"] = json!(0);
            }
            "prune_metrics" => {
                node.metrics_cleared = true;
                if let Some(sh) = node.audit.get_mut("storageHealth").and_then(Value::as_object_mut) {
                    sh.insert("sampleCount".into(), json!(0));
                    sh.insert("metricsBytes".into(), json!(0));
                    sh.insert(
                        "usedBytes".into(),
                        sh.get("ledgerBytes").cloned().unwrap_or(json!(0)),
                    );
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
                node.probes_cleared = true;
                node.audit["storageHealth"]["v3ProbeBytes"] = json!(0);
                if let Some(sh) = node
                    .audit
                    .get_mut("storageHealth")
                    .and_then(Value::as_object_mut)
                {
                    sh.insert("sampleCount".into(), json!(0));
                    sh.insert("metricsBytes".into(), json!(0));
                    sh.insert(
                        "usedBytes".into(),
                        sh.get("ledgerBytes").cloned().unwrap_or(json!(0)),
                    );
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
        let ledger = node.audit["ledger"].clone();
        let health = self.storage_health(node_id)?;
        let node = self.node_mut(node_id)?;
        node.audit["storageHealth"] = health.clone();
        node.overview["storageHealth"] = health.clone();
        Ok(json!({
            "ok": true,
            "applied": true,
            "ledger": ledger,
            "storageHealth": health
        }))
    }

    pub fn prune_remote_history(
        &mut self,
        node_id: &str,
        scope: &str,
    ) -> Result<PruneRemoteResult, CoreError> {
        let action = match scope {
            "metrics" => "prune_metrics",
            "probes" => "prune_probes",
            "all" => "purge_history",
            _ => {
                return Err(CoreError::validation(
                    "清理范围必须是 metrics、probes 或 all",
                ))
            }
        };
        let before = self.storage_health(node_id)?["usedBytes"]
            .as_u64()
            .unwrap_or(0);
        self.manage_node_ledger(node_id, action, None, None, None)?;
        self.telemetry_frames
            .retain(|_, frame| frame.meta.node_id != node_id);
        self.probe_frames
            .retain(|_, frame| frame.meta.node_id != node_id);
        let health = self.storage_health(node_id)?;
        let after = health["usedBytes"].as_u64().unwrap_or(0);
        Ok(PruneRemoteResult {
            applied: true,
            bytes_freed: Some(before.saturating_sub(after)),
            reason: None,
            storage_health: Some(health),
        })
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

    // ---------- v3 遥测缝合、三网探针与嵌入式部署离线演示引擎 ----------
    pub fn fetch_stitched_history(
        &mut self,
        query: TelemetryQuery,
    ) -> Result<TelemetryFrame, CoreError> {
        self.node_info(&query.node_id)?;
        if query.plot_width_px == 0 || query.plot_width_px > 8192 {
            return Err(CoreError::validation("plotWidthPx 必须在 1–8192 之间"));
        }
        let binding_id = format!("bind-{}", query.node_id);
        if query.mode == QueryMode::Reproject {
            if let Some(ref fid) = query.frame_id {
                if let Some(existing) = self.telemetry_frames.get_mut(fid) {
                    if existing.meta.binding_id == binding_id && existing.meta.window == query.window {
                        for s in &mut existing.series {
                            s.draw_indices = select_render_indices(
                                &s.points,
                                &existing.meta.gaps,
                                query.plot_width_px,
                            );
                        }
                        existing.meta.request_id = query.request_id;
                        return Ok(existing.clone());
                    }
                }
            }
            return Err(CoreError::new("FRAME_EXPIRED", "演示投影缓存已过期", None));
        }
        let as_of = now_ms();
        let spec = bucket_spec(query.window, as_of);
        let retention = self
            .nodes
            .get(&query.node_id)
            .map(|n| n.retention_days)
            .unwrap_or(REMOTE_HISTORY_DEFAULT_RETENTION_DAYS);
        let cleared = self.nodes.get(&query.node_id).is_some_and(|n| {
            n.metrics_cleared || (query.mode == QueryMode::CacheOnly && n.cache_cleared)
        });
        let (frames, gaps) = if cleared {
            (Vec::new(), Vec::new())
        } else {
            demo_raw_metrics(&query.node_id, &spec)
        };
        let frame_id = format!("demo-tf-{}", &Uuid::new_v4().simple().to_string()[..8]);
        let tf = aggregate_telemetry(
            &frames,
            &spec,
            &query.node_id,
            &binding_id,
            &query.request_id,
            &frame_id,
            query.plot_width_px,
            &gaps,
            Some(as_of),
            Some(12),
            false,
            Vec::new(),
            Some(demo_storage_v3(&query.node_id, retention, as_of)),
        );
        self.telemetry_frames.insert(frame_id, tf.clone());
        Ok(tf)
    }

    pub fn fetch_probe_history(&mut self, query: TelemetryQuery) -> Result<ProbeFrame, CoreError> {
        self.node_info(&query.node_id)?;
        let binding_id = format!("bind-{}", query.node_id);
        if query.mode == QueryMode::Reproject {
            if let Some(ref fid) = query.frame_id {
                if let Some(existing) = self.probe_frames.get_mut(fid) {
                    if existing.meta.binding_id == binding_id && existing.meta.window == query.window {
                        existing.meta.request_id = query.request_id;
                        return Ok(existing.clone());
                    }
                }
            }
            return Err(CoreError::new(
                "FRAME_EXPIRED",
                "演示探针投影缓存已过期",
                None,
            ));
        }
        let as_of = now_ms();
        let spec = bucket_spec(query.window, as_of);
        let upgraded = self.v3_upgraded.contains(&query.node_id);
        let retention = self
            .nodes
            .get(&query.node_id)
            .map(|n| n.retention_days)
            .unwrap_or(REMOTE_HISTORY_DEFAULT_RETENTION_DAYS);
        let (attempts, kernels) = if self.node(&query.node_id)?.probes_cleared
            || (query.mode == QueryMode::CacheOnly && self.node(&query.node_id)?.cache_cleared)
        {
            (Vec::new(), Vec::new())
        } else {
            demo_raw_probes(&query.node_id, &spec, &self.config.probe_policy, upgraded)
        };
        let frame_id = format!("demo-pf-{}", &Uuid::new_v4().simple().to_string()[..8]);
        let pf = aggregate_probes(
            &attempts,
            &kernels,
            &spec,
            &self.config.probe_policy,
            &query.node_id,
            &binding_id,
            &query.request_id,
            &frame_id,
            query.plot_width_px,
            DataSource::Demo,
            &[],
            Some(as_of),
            false,
            Vec::new(),
            Some(demo_storage_v3(&query.node_id, retention, as_of)),
        );
        self.probe_frames.insert(frame_id, pf.clone());
        Ok(pf)
    }

    pub fn fetch_fleet_probe_summary(
        &self,
        node_ids: Vec<String>,
        _mode: &str,
    ) -> Result<Vec<FleetPill>, CoreError> {
        let pool = normalize_node_pool(&self.config);
        let target_ids: Vec<String> = if node_ids.is_empty() {
            pool.into_iter().map(|n| n.id).collect()
        } else {
            let valid: HashSet<String> = pool.into_iter().map(|n| n.id).collect();
            node_ids.into_iter().filter(|id| valid.contains(id)).collect()
        };
        let as_of = now_ms();
        let spec = bucket_spec(WindowId::M15, as_of);
        let mut pills = Vec::with_capacity(target_ids.len());
        for nid in target_ids {
            let binding_id = format!("bind-{nid}");
            let upgraded = self.v3_upgraded.contains(&nid);
            let caps = demo_agent_caps(&nid, upgraded, &self.config.probe_policy.revision, as_of);
            let (attempts, kernels) = if self.node(&nid)?.probes_cleared
                || (_mode == "cacheOnly" && self.node(&nid)?.cache_cleared)
            {
                (Vec::new(), Vec::new())
            } else {
                demo_raw_probes(&nid, &spec, &self.config.probe_policy, upgraded)
            };
            let pf = aggregate_probes(
                &attempts,
                &kernels,
                &spec,
                &self.config.probe_policy,
                &nid,
                &binding_id,
                "demo-fleet",
                "demo-pf",
                240,
                DataSource::Demo,
                &[],
                Some(as_of),
                false,
                Vec::new(),
                None,
            );
            pills.push(build_fleet_pill(&nid, &binding_id, &pf, caps, None));
        }
        Ok(pills)
    }

    pub fn get_probe_targets(
        &self,
        node_id: &str,
        _refresh: bool,
    ) -> Result<TargetSnapshot, CoreError> {
        self.node_info(node_id)?;
        let as_of = now_ms();
        let upgraded = self.v3_upgraded.contains(node_id);
        let caps = demo_agent_caps(node_id, upgraded, &self.config.probe_policy.revision, as_of);
        let effective = resolve_effective_targets(&self.config.probe_policy, node_id);
        let applied = if caps.status == "ready" {
            Some(effective.clone())
        } else {
            None
        };
        Ok(TargetSnapshot {
            estimated_monthly_bytes: nodedeck_domain::probe_policy::estimate_policy_monthly_probe_bytes(
                &self.config.probe_policy, node_id,
            ),
            node_id: node_id.to_string(),
            policy: self.config.probe_policy.clone(),
            effective,
            applied,
            caps,
            sync_error: None,
        })
    }

    pub fn save_probe_targets(
        &mut self,
        req: SaveTargetsInput,
    ) -> Result<SaveTargetsResult, CoreError> {
        self.node_info(&req.node_id)?;
        if !req.expected_revision.is_empty()
            && self.config.probe_policy.revision != req.expected_revision
        {
            return Err(CoreError::new(
                "REVISION_CONFLICT",
                "演示探针策略版本冲突，请刷新后重试",
                None,
            ));
        }
        let valid_ids: Vec<String> = normalize_node_pool(&self.config)
            .into_iter()
            .map(|n| n.id)
            .collect();
        let mut clean = validate_probe_policy(&req.policy, &valid_ids, true)?;
        let new_rev = if self.config.probe_policy.revision != "rev-0"
            && effective_probe_targets_equal(&self.config.probe_policy, &clean, &valid_ids)
        {
            self.config.probe_policy.revision.clone()
        } else {
            format!("rev-demo-{}", &Uuid::new_v4().simple().to_string()[..6])
        };
        clean.revision = new_rev.clone();
        self.config.probe_policy = clean;
        let apply_ids = if req.apply_node_ids.is_empty() {
            vec![req.node_id.clone()]
        } else {
            req.apply_node_ids
        };
        let now = now_ms();
        let rows = apply_ids
            .into_iter()
            .map(|nid| SaveTargetRow {
                node_id: nid,
                state: "applied".into(),
                operation_id: format!("demo-op-{}", &Uuid::new_v4().simple().to_string()[..6]),
                applied_revision: Some(new_rev.clone()),
                next_due_at_ms: Tri {
                    ct: Some(now + 15_000),
                    cu: Some(now + 20_000),
                    cm: Some(now + 25_000),
                },
                error: None,
            })
            .collect();
        let snapshot = self.get_probe_targets(&req.node_id, false)?;
        Ok(SaveTargetsResult {
            saved_revision: new_rev,
            snapshot,
            rows,
        })
    }

    pub fn run_probe_trial_fleet(&self, request: TrialInput) -> Result<Vec<TrialResult>, CoreError> {
        normalize_node_pool(&self.config).into_iter()
            .filter(|node| self.config.probe_policy.includes_node(&node.id))
            .enumerate().map(|(index, node)| self.run_probe_now(TrialInput {
                binding_id: format!("bind-{}", node.id),
                node_id: node.id,
                client_request_id: format!("{}:{index}", request.client_request_id),
                ..request.clone()
            })).collect()
    }

    pub fn run_probe_now(&self, req: TrialInput) -> Result<TrialResult, CoreError> {
        self.node_info(&req.node_id)?;
        let started = now_ms();
        let baseline_spec = bucket_spec(WindowId::D1, started);
        let upgraded = self.v3_upgraded.contains(&req.node_id);
        let (base_att, base_k) = demo_raw_probes(
            &req.node_id,
            &baseline_spec,
            &self.config.probe_policy,
            upgraded,
        );
        let base_frame = aggregate_probes(
            &base_att,
            &base_k,
            &baseline_spec,
            &self.config.probe_policy,
            &req.node_id,
            &req.binding_id,
            "demo-base",
            "demo-base-f",
            240,
            DataSource::Demo,
            &[],
            Some(started),
            false,
            Vec::new(),
            None,
        );
        let current_eff = resolve_effective_targets(&self.config.probe_policy, &req.node_id);

        let mut rows = Vec::new();
        for (carrier, sim_rtts) in [
            (
                Carrier::Ct,
                [117_000u64, 119_500, 118_200, 120_100, 117_800],
            ),
            (
                Carrier::Cu,
                [136_000u64, 138_200, 137_400, 139_100, 137_000],
            ),
            (
                Carrier::Cm,
                [152_000u64, 155_400, 153_200, 154_800, 151_900],
            ),
        ] {
            let Some(raw_cand) = req.candidates.get(carrier) else {
                continue;
            };
            let cand = validate_probe_target(
                raw_cand,
                &self.config.probe_policy.approved_endpoints,
                true,
            )?;
            let ver = compute_target_version(&cand);
            let atts: Vec<ProbeAttempt> = sim_rtts
                .iter()
                .enumerate()
                .map(|(i, &us)| ProbeAttempt {
                    carrier,
                    t_ms: started + (i as u64) * 300,
                    seq: (i + 1) as u64,
                    carrier_seq: Some((i + 1) as u64),
                    session_epoch: Some("demo-trial".into()),
                    outcome: AttemptOutcome::Ok,
                    rtt_us: Some(us),
                    target_version: ver.clone(),
                    endpoint_epoch: "demo-trial".into(),
                    effective_proto: cand.proto,
                    family: if cand.host.contains(':') { "v6" } else { "v4" }.into(),
                    interval_ms: 300,
                    precision_ms: Some(0.1),
                    is_trial: true,
                })
                .collect();
            let refs: Vec<&ProbeAttempt> = atts.iter().collect();
            let cs = summarize_attempts(&refs, None).expect("5 demo attempts");
            let base_sum = base_frame.carriers.get(carrier);
            let different_target = current_eff
                .get(carrier)
                .as_ref()
                .is_some_and(|old| old.host != cand.host || old.port != cand.port);
            rows.push(evaluate_trial_comparison(
                carrier,
                cs,
                base_sum.sample.clone(),
                started.saturating_sub(86_400_000),
                started,
                base_sum.coverage_pct,
                different_target,
                5,
                0,
                false,
            ));
        }
        if rows.is_empty() {
            return Err(CoreError::validation("请至少勾选一个待测运营商候选目标"));
        }
        Ok(TrialResult {
            error: None,
            trial_id: format!("demo-trial-{}", &Uuid::new_v4().simple().to_string()[..8]),
            node_id: req.node_id,
            client_request_id: req.client_request_id,
            started_at_ms: started,
            deadline_ms: started + PROBE_TRIAL_DEADLINE_MS,
            rounds: PROBE_TRIAL_ROUNDS,
            rows,
            partial: false,
        })
    }

    pub fn cancel_probe_trial(&self, _client_request_id: &str) -> bool {
        true
    }

    pub fn plan_agent_deploy(
        &mut self,
        node_ids: Vec<String>,
        telemetry_only: bool,
    ) -> Result<DeployPlan, CoreError> {
        let pool = normalize_node_pool(&self.config);
        let ids: Vec<String> = if node_ids.is_empty() {
            pool.into_iter().map(|n| n.id).collect()
        } else {
            let valid: HashSet<String> = pool.into_iter().map(|n| n.id).collect();
            node_ids.into_iter().filter(|id| valid.contains(id)).collect()
        };
        let as_of = now_ms();
        let rows: Vec<DeployPlanRow> = ids
            .iter()
            .map(|nid| {
                let upgraded = self.v3_upgraded.contains(nid);
                let caps = demo_agent_caps(nid, upgraded, &self.config.probe_policy.revision, as_of);
                let action = if caps.status == "ready" && !caps.update_available { "skip" } else { "upgrade" };
                DeployPlanRow {
                    node_id: nid.clone(),
                    binding_id: caps.binding_id.clone(),
                    caps,
                    eligible: true,
                    action: action.into(),
                    required_bytes: 512 * 1024,
                    impact: vec![if action == "skip" {
                        "已运行 v3 独立遥测与三网探针守护".into()
                    } else {
                        "升级为独立 nodedeck-telemetry v3（保留原成员账本无损）".into()
                    }],
                    error: None,
                }
            })
            .collect();
        let (_, py_sha) = embedded_v3_py_b64_and_sha256();
        let (_, sh_sha) = embedded_v3_sh_b64_and_sha256();
        let asset_sha = format!("py:{}|sh:{}", &py_sha[..16], &sh_sha[..16]);
        let plan_id = format!("demo-plan-{}", &Uuid::new_v4().simple().to_string()[..8]);
        let plan_hash = sha256_hex(
            format!("{plan_id}|{}|{telemetry_only}|{asset_sha}", ids.join(",")).as_bytes(),
        );
        let plan = DeployPlan {
            plan_id: plan_id.clone(),
            plan_hash,
            expires_at_ms: as_of + PROBE_DEPLOY_PLAN_TTL_MS,
            concurrency: PROBE_DEPLOY_MAX_CONCURRENCY as u8,
            asset_sha256: asset_sha,
            rows,
        };
        self.deploy_plans.insert(plan_id, plan.clone());
        Ok(plan)
    }

    pub fn deploy_agents_v3(&mut self, req: DeployInput) -> Result<DeployJob, CoreError> {
        let plan = self
            .deploy_plans
            .get(&req.plan_id)
            .ok_or_else(|| CoreError::new("PLAN_STALE", "演示部署计划已失效，请重新预检", None))?;
        if plan.plan_hash != req.plan_hash {
            return Err(CoreError::new("PLAN_STALE", "演示部署计划摘要不匹配", None));
        }
        let now = now_ms();
        let job_id = format!("demo-job-{}", &Uuid::new_v4().simple().to_string()[..8]);
        let mut rows = Vec::with_capacity(req.node_ids.len());
        for nid in req.node_ids {
            self.v3_upgraded.insert(nid.clone());
            rows.push(DeployRow {
                node_id: nid,
                operation_id: format!("demo-op-{}", &Uuid::new_v4().simple().to_string()[..6]),
                phase: "ready".into(),
                retryable: false,
                previous_version: Some(2),
                running_version: Some(REMOTE_TELEMETRY_SCHEMA_VERSION),
                started_at_ms: Some(now),
                ended_at_ms: Some(now + 420),
                first_sample_at_ms: Some(now + 420),
                error: None,
                warnings: Vec::new(),
            });
        }
        let total = rows.len();
        let job = DeployJob {
            job_id: job_id.clone(),
            revision: 2,
            concurrency: PROBE_DEPLOY_MAX_CONCURRENCY as u8,
            started_at_ms: now,
            ended_at_ms: Some(now + 420),
            total,
            completed: total,
            succeeded: total,
            failed: 0,
            cancelled: 0,
            rows,
        };
        self.deploy_jobs.insert(job_id, job.clone());
        Ok(job)
    }

    pub fn get_agent_deploy_job(&self, job_id: &str) -> Result<DeployJob, CoreError> {
        self.deploy_jobs
            .get(job_id)
            .cloned()
            .ok_or_else(|| CoreError::validation(format!("未找到演示部署任务: {job_id}")))
    }

    pub fn cancel_agent_deploy(&mut self, job_id: &str) -> Result<DeployJob, CoreError> {
        let job = self
            .deploy_jobs
            .get_mut(job_id)
            .ok_or_else(|| CoreError::validation(format!("未找到演示部署任务: {job_id}")))?;
        job.revision += 1;
        Ok(job.clone())
    }

    pub fn retry_agent_deploy(
        &mut self,
        job_id: &str,
        _node_ids: Vec<String>,
        _client_request_id: &str,
    ) -> Result<DeployJob, CoreError> {
        let job = self
            .deploy_jobs
            .get_mut(job_id)
            .ok_or_else(|| CoreError::validation(format!("未找到演示部署任务: {job_id}")))?;
        job.revision += 1;
        Ok(job.clone())
    }

    pub fn set_telemetry_subscription(
        &mut self,
        _node_id: Option<String>,
        _page: String,
        generation: u64,
    ) -> u64 {
        if generation >= self.sub_generation {
            self.sub_generation = generation;
        }
        self.sub_generation
    }
}

fn rebuild_demo_user_summary(snapshot: &mut Value) {
    let mut summary: serde_json::Map<String, Value> = serde_json::Map::new();
    if let Some(users) = snapshot["configuredUsers"].as_array() {
        for name in users.iter().filter_map(Value::as_str) {
            summary.insert(name.into(), json!({
                "activeConnections": 0, "upload": 0, "download": 0, "sourceIPs": [], "suspiciousHosts": []
            }));
        }
    }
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
