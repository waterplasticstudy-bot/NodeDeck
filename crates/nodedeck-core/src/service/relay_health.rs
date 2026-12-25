//! Read-only SS-2022 checks. Association is a hint, never evidence of the actual route.
use super::{load_config_async, now_ms, NodeDeckCore};
use crate::ssh_client::exec_ssh_script;
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use nodedeck_domain::constants::{
    DEFAULT_VPS_SINGBOX_CONFIG, MONITOR_CONCURRENCY, RELAY_REQUEST_TIMEOUT_SEC,
    RELAY_SSH_TIMEOUT_MS, RELAY_TRACE_DOMAIN_URL, RELAY_TRACE_IP_URL,
};
use nodedeck_domain::model::{CoreError, ManagedNode};
use nodedeck_domain::node_pool::{is_monitor_only, normalize_node_pool};
use nodedeck_domain::probe_policy::is_globally_routable_ip;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::net::IpAddr;
use tokio::sync::Semaphore;

const CHECK: &str = include_str!("../../assets/relay_health.py");
static LIMIT: Semaphore = Semaphore::const_new(MONITOR_CONCURRENCY);

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RelayGroup {
    pub landing_id: String,
    pub front_ids: Vec<String>,
}

/// Only probe explicitly labelled relay assets. An ambiguous provider requires manual review.
pub fn relay_groups(nodes: &[ManagedNode]) -> Vec<RelayGroup> {
    let eligible = |node: &&ManagedNode| {
        node.node_role == "vps"
            && !is_monitor_only(node)
            && !node.host.trim().is_empty()
            && node
                .notes
                .to_ascii_lowercase()
                .replace('-', "")
                .contains("ss2022")
    };
    let landings: Vec<_> = nodes
        .iter()
        .filter(eligible)
        .filter(|n| n.topology_role == "landing" && !n.provider_name.trim().is_empty())
        .collect();
    let mut groups: Vec<_> = landings
        .iter()
        .map(|n| RelayGroup {
            landing_id: n.id.clone(),
            front_ids: Vec::new(),
        })
        .collect();
    for front in nodes
        .iter()
        .filter(eligible)
        .filter(|n| n.topology_role == "front")
    {
        let notes = front.notes.to_lowercase();
        let mut matches = landings
            .iter()
            .enumerate()
            .filter(|(_, landing)| notes.contains(&landing.provider_name.trim().to_lowercase()));
        if let (Some((index, landing)), None) = (matches.next(), matches.next()) {
            if front.host != landing.host && front.id != landing.id {
                groups[index].front_ids.push(front.id.clone());
            }
        }
    }
    groups.retain(|g| !g.front_ids.is_empty());
    groups
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RelayStatus {
    Ok,
    Listening,
    ServiceDown,
    ListenerMissing,
    RouteMismatch,
    DnsMismatch,
    ExitMismatch,
    ProbeFailed,
    DomainFailed,
    Unverified,
    Unreachable,
    Timeout,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayHealth {
    pub status: RelayStatus,
    pub checked_at: u64,
}

fn script(expected: IpAddr, port: u16, landing: bool) -> String {
    let settings = json!({
        "path": DEFAULT_VPS_SINGBOX_CONFIG,
        "expected": expected, "port": port, "landing": landing,
        "timeout": RELAY_REQUEST_TIMEOUT_SEC,
        "urls": [RELAY_TRACE_IP_URL, RELAY_TRACE_DOMAIN_URL],
    });
    let data = B64.encode(settings.to_string());
    format!("exec python3 -IB - <<'NODEDECK_RELAY'\nimport base64,json\nOPTIONS=json.loads(base64.b64decode('{data}'))\n{CHECK}\nNODEDECK_RELAY\n")
}

fn decode_status(reply: &str, landing: bool) -> RelayStatus {
    match serde_json::from_str::<RelayStatus>(reply.trim()) {
        Ok(RelayStatus::Ok) if landing => RelayStatus::Unverified,
        Ok(RelayStatus::Listening) if !landing => RelayStatus::Unverified,
        Ok(status) => status,
        Err(_) => RelayStatus::Unverified,
    }
}

impl NodeDeckCore {
    pub async fn inspect_relay_health(
        &self,
        node_id: &str,
        landing_id: &str,
    ) -> Result<RelayHealth, CoreError> {
        let cfg = load_config_async().await;
        let pool = normalize_node_pool(&cfg);
        let landing = node_id == landing_id;
        if !relay_groups(&pool).iter().any(|g| {
            g.landing_id == landing_id && (landing || g.front_ids.iter().any(|id| id == node_id))
        }) {
            return Err(CoreError::validation(
                "未找到唯一匹配的中转与家宽，请核对资产角色和备注",
            ));
        }
        let node = pool
            .iter()
            .find(|n| n.id == node_id)
            .ok_or_else(|| CoreError::validation("找不到节点"))?;
        let exit = pool
            .iter()
            .find(|n| n.id == landing_id)
            .ok_or_else(|| CoreError::validation("找不到落地节点"))?;
        let expected = exit
            .host
            .parse::<IpAddr>()
            .ok()
            .filter(|ip| ip.is_ipv4() && is_globally_routable_ip(*ip, false));
        let status = if let Some(ip) = expected.filter(|_| {
            exit.service_port != 0 && node.engine_profile.config_path == DEFAULT_VPS_SINGBOX_CONFIG
        }) {
            let (target, ..) = Self::resolve_vps_target(&cfg, node_id)?;
            let _permit = LIMIT.acquire().await.expect("relay semaphore stays open");
            let body = script(ip, exit.service_port, landing);
            match exec_ssh_script(&target, &body, RELAY_SSH_TIMEOUT_MS).await {
                Ok(reply) => decode_status(&reply, landing),
                Err(err) if err.code == "SSH_TIMEOUT" => RelayStatus::Timeout,
                Err(_) => RelayStatus::Unreachable,
            }
        } else {
            RelayStatus::Unverified
        };
        Ok(RelayHealth {
            status,
            checked_at: now_ms(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nodedeck_domain::model::AppConfig;

    #[test]
    fn only_the_unambiguous_explicit_relay_is_selected() {
        let config: AppConfig = serde_json::from_value(json!({"natNodes":[
            {"id":"primary","nodeRole":"vps","topologyRole":"front","notes":"SS-2022 EXAMPLE","publicIp":"192.0.2.1"},
            {"id":"backup","nodeRole":"vps","topologyRole":"front","notes":"ss2022 Example","publicIp":"192.0.2.2"},
            {"id":"other","nodeRole":"vps","topologyRole":"front","notes":"WireGuard Example","publicIp":"192.0.2.3"},
            {"id":"exit","nodeRole":"vps","topologyRole":"landing","providerName":"Example","notes":"SS-2022","publicIp":"192.0.2.4"}
        ]})).unwrap();
        let mut pool = normalize_node_pool(&config);
        assert_eq!(
            relay_groups(&pool),
            vec![RelayGroup {
                landing_id: "exit".into(),
                front_ids: vec!["primary".into(), "backup".into()]
            }]
        );
        pool[0].engine_profile.engine_hint = "monitor_only".into();
        assert_eq!(relay_groups(&pool)[0].front_ids, ["backup"]);
        let mut duplicate = pool[3].clone();
        duplicate.id = "ambiguous".into();
        pool.push(duplicate);
        assert!(relay_groups(&pool).is_empty());
    }

    #[test]
    fn invalid_or_wrong_role_payloads_never_signal_success() {
        for payload in [
            "",
            "junk",
            r#"{"status":"ok","extra":"raw"}"#,
            "\"ok\"\nextra",
            "\"listening\"",
        ] {
            assert_eq!(decode_status(payload, false), RelayStatus::Unverified);
        }
        assert_eq!(decode_status("\"ok\"", true), RelayStatus::Unverified);
        assert_eq!(decode_status("\"ok\"\n", false), RelayStatus::Ok);
        assert_eq!(
            decode_status("\"exitMismatch\"", false),
            RelayStatus::ExitMismatch
        );
        assert!(!script("192.0.2.1".parse().unwrap(), 443, false).contains('\r'));
    }
}
