//! Offline hop signatures and conservative WireGuard checks. Missing evidence stays unknown.
use crate::constants::{TRACE_HOPS, WG_EXPECTED_MTU, WG_HANDSHAKE_WARN_SEC};
use crate::model::Carrier;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::IpAddr;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteHop {
    pub hop: usize,
    pub ip: Option<IpAddr>,
    pub rtt_ms: Option<f64>,
    #[serde(skip_deserializing)]
    pub label: Option<String>,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RouteLeg {
    pub target: String,
    pub hops: Vec<RouteHop>,
    pub summary: String,
    pub tun_detected: Option<bool>,
    pub note: Option<String>,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BidirectionalRouteTrace {
    pub node_id: String,
    pub carrier: Carrier,
    pub endpoint: String,
    pub outbound: RouteLeg,
    pub outbound_reused: bool,
    pub inbound: RouteLeg,
}

// These are route fingerprints, not proof of a commercial product or a province.
fn signature(ip: IpAddr) -> Option<&'static str> {
    let IpAddr::V4(v4) = ip else { return None };
    Some(match v4.octets() {
        [59, 43, ..] => "电信 CN2",
        [202, 97, ..] => "电信 163 骨干",
        [58, 83, ..] => "移动 CMIN2",
        [223, 118..=120, ..] => "移动 CMI",
        [221, 183, ..] => "移动 CMNet 骨干",
        [219, 158, ..] => "联通 AS4837",
        [218, 105, ..] | [210, 78, ..] => "联通 CUII AS9929",
        [184, 104..=105, ..] | [64, 71, ..] | [72, 52, 64..=95, _] => "HE",
        [62, 115, ..] => "Arelion/Telia",
        [4, 69, ..] | [4, 68, ..] | [4, 59, ..] => "Lumen/Level3",
        [63, 218, ..] | [63, 223, ..] => "PCCW",
        [89, 149, ..] | [213, 200, ..] => "GTT",
        [104, 16..=27, ..] | [172, 64..=71, ..] | [1, 1, 1, _] => "Cloudflare",
        [52, 95, ..] | [52, 93, ..] | [54, 239, ..] => "AWS",
        [72, 14, ..] | [209, 85, ..] | [108, 170, ..] => "Google/GCP",
        [129, 250, ..] => "NTT",
        [154, 54, ..] | [38, 104, ..] => "Cogent",
        _ => return None,
    })
}

pub fn classify_route(
    target: String,
    mut hops: Vec<RouteHop>,
    tun_detected: Option<bool>,
    note: Option<String>,
) -> RouteLeg {
    hops.retain(|h| (1..=TRACE_HOPS).contains(&h.hop));
    hops.sort_by_key(|h| h.hop);
    hops.dedup_by_key(|h| h.hop);
    let has_cn2 = hops
        .iter()
        .any(|hop| matches!(hop.ip, Some(IpAddr::V4(ip)) if ip.octets()[..2] == [59, 43]));
    let has_163 = hops
        .iter()
        .any(|hop| matches!(hop.ip, Some(IpAddr::V4(ip)) if ip.octets()[..2] == [202, 97]));
    collapse_trailing_timeouts(&mut hops);
    let mut labels = Vec::new();
    for hop in &mut hops {
        hop.rtt_ms = hop
            .rtt_ms
            .filter(|ms| hop.ip.is_some() && ms.is_finite() && *ms >= 0.0);
        if let Some(base_label) = hop.ip.and_then(signature) {
            let label = if base_label == "电信 CN2" && has_cn2 {
                if has_163 {
                    "电信 CN2 GT 特征"
                } else {
                    "电信 CN2 GIA 特征"
                }
            } else {
                base_label
            };
            hop.label = Some(label.to_owned());
            if !labels.contains(&label) {
                labels.push(label);
            }
        }
    }
    let summary = if labels.is_empty() {
        "关键跳不足，线路待核".into()
    } else {
        labels.join(" → ")
    };
    RouteLeg {
        target,
        hops,
        summary,
        tun_detected,
        note,
    }
}

/// Preserve one summary row for an unresponsive tail while retaining intermediate gaps.
fn collapse_trailing_timeouts(hops: &mut Vec<RouteHop>) {
    let first = hops
        .iter()
        .rposition(|hop| hop.ip.is_some())
        .map_or(0, |index| index + 1);
    if hops.len().saturating_sub(first) > 1 {
        let end = hops.last().map_or(0, |hop| hop.hop);
        let start = hops[first].hop;
        hops.truncate(first + 1);
        hops[first].label = Some(format!("{start}..{end} 无响应"));
    }
}

/// Parse numeric tracert output regardless of the system language, retaining silent hops.
pub fn parse_tracert(output: &str) -> Vec<RouteHop> {
    let mut hops = output
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let hop: usize = fields.next()?.parse().ok()?;
            if !(1..=TRACE_HOPS).contains(&hop) {
                return None;
            }
            let fields = fields.collect::<Vec<_>>();
            let ip = fields.iter().find_map(|f| f.parse::<IpAddr>().ok());
            if ip.is_none() && !fields.contains(&"*") {
                return None;
            }
            let mut samples = fields
                .windows(2)
                .filter(|pair| pair[1] == "ms")
                .filter_map(|pair| pair[0].trim_start_matches('<').parse::<f64>().ok())
                .collect::<Vec<_>>();
            samples.sort_by(f64::total_cmp);
            let rtt_ms = samples.get(samples.len() / 2).copied();
            Some(RouteHop {
                hop,
                ip,
                rtt_ms,
                label: None,
            })
        })
        .collect();
    collapse_trailing_timeouts(&mut hops);
    hops
}

#[derive(Debug, Default, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct MeshPeer {
    pub public_key_prefix: String,
    pub endpoint: String,
    pub allowed_ips: Vec<String>,
    pub latest_handshake: u64,
    pub handshake_age_sec: Option<u64>,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    #[serde(skip_deserializing)]
    pub linked_node_id: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct MeshInterface {
    pub name: String,
    pub public_key_prefix: String,
    pub mtu: Option<u32>,
    pub peers: Vec<MeshPeer>,
    pub mss_in: Option<bool>,
    pub mss_out: Option<bool>,
}

#[derive(Debug, Default, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Binding {
    pub interface: Option<String>,
    pub detour: bool,
}

#[derive(Debug, Default, Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct MeshBindings {
    pub outbound: Vec<Binding>,
    pub dns: Vec<Binding>,
    pub reality: Vec<Binding>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DfResult {
    Passed,
    Failed,
    Unavailable,
}

#[derive(Debug, Default, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct MeshNode {
    #[serde(skip_deserializing)]
    pub node_id: String,
    pub note: Option<String>,
    pub interfaces: Vec<MeshInterface>,
    pub default_interface: Option<String>,
    pub mtu_probing: Option<u8>,
    pub singbox_present: Option<bool>,
    pub bindings: Option<MeshBindings>,
    pub df_result: Option<DfResult>,
    #[serde(skip_deserializing)]
    pub checks: Vec<MeshCheck>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CheckStatus {
    Good,
    Warn,
    Bad,
}

#[derive(Debug, Clone, Serialize)]
pub struct MeshCheck {
    pub kind: &'static str,
    pub status: CheckStatus,
}

fn check(kind: &'static str, evidence: impl IntoIterator<Item = Option<bool>>) -> MeshCheck {
    let mut status = None;
    for sample in evidence {
        match sample {
            Some(false) => {
                return MeshCheck {
                    kind,
                    status: CheckStatus::Bad,
                }
            }
            None => status = Some(CheckStatus::Warn),
            Some(true) if status.is_none() => status = Some(CheckStatus::Good),
            Some(true) => {}
        }
    }
    let status = status.unwrap_or(CheckStatus::Warn);
    MeshCheck { kind, status }
}

fn mesh_checks(node: &MeshNode) -> Vec<MeshCheck> {
    let ifaces = &node.interfaces;
    let bound_to_wg = |binding: &Binding| {
        if ifaces.is_empty() {
            return None;
        }
        Some(
            ifaces
                .iter()
                .any(|wg| Some(&wg.name) == binding.interface.as_ref()),
        )
    };
    let bindings = node.bindings.as_ref();
    let reality = bindings
        .into_iter()
        .flat_map(|b| &b.reality)
        .map(|binding| {
            let public = node.default_interface.as_ref()?;
            let virtual_route = [
                "lo",
                "tun",
                "tap",
                "docker",
                "veth",
                "tailscale",
                "br-",
                "wg",
                "usvpswg",
            ]
            .iter()
            .any(|prefix| public.starts_with(prefix));
            Some(
                !virtual_route
                    && !ifaces.iter().any(|wg| &wg.name == public)
                    && binding.interface.as_ref() == Some(public),
            )
        });
    let mut checks = vec![
        check(
            "handshake",
            ifaces.iter().flat_map(|i| &i.peers).map(|p| {
                Some(
                    p.handshake_age_sec
                        .is_some_and(|age| age < WG_HANDSHAKE_WARN_SEC),
                )
            }),
        ),
        check(
            "mtu",
            ifaces
                .iter()
                .map(|i| i.mtu.map(|mtu| mtu == WG_EXPECTED_MTU)),
        ),
        check("mss", ifaces.iter().flat_map(|i| [i.mss_in, i.mss_out])),
    ];
    if node.singbox_present != Some(false) {
        checks.push(check(
            "outbound",
            bindings
                .into_iter()
                .flat_map(|b| &b.outbound)
                .map(bound_to_wg),
        ));
        checks.push(check(
            "dns",
            bindings.into_iter().flat_map(|b| &b.dns).map(bound_to_wg),
        ));
        checks.push(check("reality", reality));
    }
    checks
}

/// Match only unambiguous public prefixes. Never join peers by an address behind NAT.
pub fn correlate_mesh(nodes: &mut [MeshNode]) {
    let mut owners = HashMap::new();
    for node in nodes.iter_mut() {
        for iface in &mut node.interfaces {
            iface.public_key_prefix = iface.public_key_prefix.chars().take(8).collect();
            if iface.public_key_prefix.len() == 8 {
                owners
                    .entry(iface.public_key_prefix.clone())
                    .and_modify(|owner| *owner = None)
                    .or_insert_with(|| Some(node.node_id.clone()));
            }
        }
    }
    for node in nodes {
        for peer in node.interfaces.iter_mut().flat_map(|i| &mut i.peers) {
            peer.public_key_prefix = peer.public_key_prefix.chars().take(8).collect();
            peer.linked_node_id = owners
                .get(&peer.public_key_prefix)
                .cloned()
                .flatten()
                .filter(|id| id != &node.node_id);
        }
        node.checks = mesh_checks(node);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traces_keep_silent_hops_and_recognize_numeric_signatures() {
        let hops = parse_tracert("Tracing route\n  1    <1 ms   4 ms   2 ms  192.0.2.1\n 2 * * * 请求超时。\n 3 12 ms * 9 ms 203.0.113.4");
        assert_eq!(hops.len(), 3);
        assert_eq!(hops[0].rtt_ms, Some(2.0));
        assert_eq!(hops[1].ip, None);
        assert!(classify_route("example.com".into(), hops, None, None)
            .summary
            .contains("待核"));
        for (a, b, label) in [
            (59, 43, "CN2"),
            (202, 97, "163"),
            (58, 83, "CMIN2"),
            (223, 120, "CMI"),
            (221, 183, "CMNet"),
            (219, 158, "4837"),
            (218, 105, "9929"),
            (184, 104, "HE"),
            (129, 250, "NTT"),
            (154, 54, "Cogent"),
        ] {
            assert!(signature(IpAddr::from([a, b, 0, 0]))
                .unwrap()
                .contains(label));
        }
    }

    #[test]
    fn failures_take_priority_over_unknown_evidence() {
        for evidence in [[None, Some(false)], [Some(false), None]] {
            assert_eq!(check("mtu", evidence).status, CheckStatus::Bad);
        }
        assert_eq!(check("mtu", [None, Some(true)]).status, CheckStatus::Warn);
        assert_eq!(check("mtu", [Some(true), None]).status, CheckStatus::Warn);
    }

    #[test]
    fn mesh_boundaries_and_ambiguous_keys() {
        let mut n: MeshNode = serde_json::from_value(serde_json::json!({
            "interfaces":[{"name":"wg0","publicKeyPrefix":"abcd1234","mtu":1320,"mssIn":true,"mssOut":true,
            "peers":[{"publicKeyPrefix":"efgh5678","handshakeAgeSec":179}]}],
            "defaultInterface":"eth0","bindings":{"outbound":[{"interface":"wg0","detour":true}],
            "dns":[{"interface":"wg0"}],"reality":[{"interface":"eth0"}]}
        })).unwrap();
        n.node_id = "a".into();
        let mut other = n.clone();
        other.node_id = "b".into();
        other.interfaces[0].public_key_prefix = "efgh5678".into();
        other.interfaces[0].peers[0].handshake_age_sec = Some(180);
        other.interfaces[0].mss_out = Some(false);
        let mut nodes = [n, other];
        correlate_mesh(&mut nodes);
        assert!(nodes[0]
            .checks
            .iter()
            .all(|c| c.status == CheckStatus::Good));
        assert_eq!(
            nodes[0].interfaces[0].peers[0].linked_node_id.as_deref(),
            Some("b")
        );
        assert_eq!(nodes[1].checks[0].status, CheckStatus::Bad);
        assert_eq!(nodes[1].checks[2].status, CheckStatus::Bad);
        nodes[1].default_interface = Some("tun0".into());
        nodes[1].bindings.as_mut().unwrap().reality[0].interface = Some("tun0".into());
        assert_eq!(mesh_checks(&nodes[1])[5].status, CheckStatus::Bad);
        let mut duplicate = nodes.to_vec();
        duplicate.push(nodes[1].clone());
        correlate_mesh(&mut duplicate);
        assert!(duplicate[0].interfaces[0].peers[0].linked_node_id.is_none());
        assert!(mesh_checks(&MeshNode::default())
            .iter()
            .all(|c| c.status == CheckStatus::Warn));
        let pure_gw = MeshNode {
            singbox_present: Some(false),
            ..nodes[0].clone()
        };
        assert_eq!(mesh_checks(&pure_gw).len(), 3);
        assert!(mesh_checks(&pure_gw).iter().all(|c| c.status == CheckStatus::Good));
    }    #[test]
    fn cn2_gt_requires_163_and_silent_tail_is_collapsed() {
        let gia = classify_route(
            "example.com".into(),
            parse_tracert("1 59.43.1.1 1 ms"),
            None,
            None,
        );
        assert!(gia.summary.contains("CN2 GIA"));
        let gt = classify_route(
            "example.com".into(),
            parse_tracert("1 202.97.1.1 1 ms\n2 59.43.1.1 2 ms\n3 * * *\n4 * * *\n5 * * *"),
            None,
            None,
        );
        assert!(gt.summary.contains("CN2 GT"));
        assert!(!gt.summary.contains("CN2 GIA"));
        assert_eq!(gt.hops.len(), 3);
        assert_eq!(gt.hops[2].label.as_deref(), Some("3..5 无响应"));
        let cu = classify_route(
            "example.com".into(),
            parse_tracert("1 219.158.1.1 1 ms\n2 218.105.1.1 2 ms"),
            None,
            None,
        );
        assert!(cu.summary.contains("AS4837"));
        assert!(cu.summary.contains("AS9929"));
    }
}
