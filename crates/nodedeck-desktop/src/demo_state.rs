//! Stateful demonstration backend. This module performs no network, process or filesystem I/O.

use nodedeck_core::alpine::InboundMutateInput;
use nodedeck_core::config_store::{clear_primary_binding, promote_primary_binding};
use nodedeck_core::dns_check::{DnsVerifyReport, PortResult};
use nodedeck_core::provision::{InstallReport, InstallSingboxRequest, PreflightReport};
use nodedeck_core::service::NodeUsersScanResult;
use nodedeck_core::ssh_client::SshTarget;
use nodedeck_core::terminal::{PtyEvent, PtySessionInfo};
use nodedeck_core::tunnel::TunnelInfo;
use nodedeck_domain::constants::{
    DEFAULT_CLASH_API_PORT, DEFAULT_VPS_SINGBOX_CONFIG, DEMO_EXPORT_ROOT, DEMO_LATENCY_MS,
    DEMO_TERMINAL_GREETING, DEMO_TERMINAL_UNSUPPORTED, DEMO_TRAFFIC_INCREMENT_BYTES, DEMO_VERSION,
    EXPORT_ANTI_LOCATION_DOMAINS, MAIN_VPS_NODE_ID, MEMBER_NAME_PATTERN, PROTOCOL_SPECS,
    PTY_COALESCE_MAX_BYTES,
};
use nodedeck_domain::demo_data::{
    demo_audit, demo_config, demo_mihomo_status, demo_nat_exits, demo_overview, demo_singbox_config,
};
use nodedeck_domain::model::{AppConfig, CoreError, ManagedNode, TrafficSnapshot};
use nodedeck_domain::node_pool::normalize_node_pool;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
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

    pub fn get_overview(&self, node_id: &str) -> Result<Value, CoreError> {
        let mut overview = self.node(node_id)?.overview.clone();
        overview["serverName"] = json!(self.node_info(node_id)?.name);
        Ok(overview)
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
        remove_connection(&mut self.node_mut(node_id)?.audit, conn_id)
    }

    pub fn manage_node_ledger(
        &mut self,
        node_id: &str,
        action: &str,
        username: Option<&str>,
        scope: Option<&str>,
    ) -> Result<Value, CoreError> {
        let ledger = &mut self.node_mut(node_id)?.audit["ledger"];
        match action {
            "install" | "enable" | "start" => ledger["active"] = json!(true),
            "disable" | "stop" => ledger["active"] = json!(false),
            "reset_user" | "reset" | "clear" => {
                if let Some(name) = username.filter(|name| *name != "__ALL__") {
                    ledger["users"][name] = json!({"upload":0,"download":0});
                } else {
                    ledger["users"] = json!({});
                }
                ledger["resetScope"] = json!(scope.unwrap_or("month"));
            }
            "delete" | "delete_user" => {
                let name = username.ok_or_else(|| CoreError::validation("需要成员名"))?;
                if let Some(users) = ledger["users"].as_object_mut() {
                    users.remove(name);
                }
            }
            _ => return Err(CoreError::validation("不支持的账本操作")),
        }
        Ok(json!({"ok":true,"ledger":ledger}))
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

fn remove_connection(snapshot: &mut Value, id: &str) -> Result<Value, CoreError> {
    let rows = snapshot["connections"]
        .as_array_mut()
        .ok_or_else(|| CoreError::validation("演示连接列表缺失"))?;
    let previous = rows.len();
    rows.retain(|row| row["id"] != id);
    if rows.len() == previous {
        return Err(CoreError::validation("未找到演示连接"));
    }
    Ok(json!({"ok":true,"id":id}))
}

#[cfg(test)]
mod tests;
