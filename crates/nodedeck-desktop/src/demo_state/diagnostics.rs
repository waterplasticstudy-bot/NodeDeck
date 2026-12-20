use super::{
    normalize_node_pool, now_ms, resolve_effective_targets, Carrier, CoreError, DemoState,
    HealthEvent,
};
use nodedeck_domain::constants::{MAIN_VPS_NODE_ID, WG_EXPECTED_MTU};
use nodedeck_domain::route_classify::{
    classify_route, correlate_mesh, BidirectionalRouteTrace, Binding, DfResult, MeshBindings,
    MeshInterface, MeshNode, MeshPeer, RouteHop,
};
use std::net::{IpAddr, SocketAddr};

impl DemoState {
    pub fn get_health_events(&self) -> Result<Vec<HealthEvent>, CoreError> {
        Ok(self.health_events.clone())
    }

    pub fn clear_health_events(&mut self) -> Result<(), CoreError> {
        self.health_events.clear();
        Ok(())
    }

    pub fn run_bidirectional_route_trace(
        &self,
        node_id: &str,
        carrier: Carrier,
        skip_local_outbound: bool,
    ) -> Result<BidirectionalRouteTrace, CoreError> {
        let node = self.node_info(node_id)?;
        let targets = resolve_effective_targets(&self.config.probe_policy, node_id);
        let target = targets
            .get(carrier)
            .as_ref()
            .ok_or_else(|| CoreError::validation("该运营商尚未配置探针目标"))?;
        let dst = node.host.parse().unwrap_or(IpAddr::from([192, 0, 2, 18]));
        let remote = target
            .host
            .parse()
            .unwrap_or(IpAddr::from([203, 0, 113, 99]));
        let hop = |hop, ip, ms| RouteHop {
            hop,
            ip: Some(ip),
            rtt_ms: Some(ms),
            label: None,
        };
        let outbound = classify_route(
            dst.to_string(),
            vec![
                hop(1, IpAddr::from([192, 0, 2, 1]), 1.1),
                hop(2, IpAddr::from([198, 51, 100, 8]), 24.7),
                hop(3, dst, 78.3),
            ],
            Some(false),
            None,
        );
        let inbound = classify_route(
            format!("eth0 → {remote}"),
            vec![
                hop(1, IpAddr::from([203, 0, 113, 1]), 0.8),
                hop(2, IpAddr::from([198, 51, 100, 7]), 37.5),
                hop(3, remote, 92.1),
            ],
            None,
            None,
        );
        Ok(BidirectionalRouteTrace {
            node_id: node_id.into(),
            carrier,
            endpoint: SocketAddr::new(dst, node.service_port).to_string(),
            outbound,
            outbound_reused: skip_local_outbound,
            inbound,
        })
    }

    pub fn inspect_wireguard_mesh(
        &self,
        test_node_id: Option<String>,
    ) -> Result<Vec<MeshNode>, CoreError> {
        if let Some(id) = &test_node_id {
            self.node_info(id)?;
        }
        let mut rows = Vec::new();
        for node in normalize_node_pool(&self.config)
            .into_iter()
            .filter(|node| !node.host.is_empty())
        {
            let test = test_node_id.as_ref() == Some(&node.id);
            let main = node.id == MAIN_VPS_NODE_ID;
            let mut row = MeshNode {
                node_id: node.id,
                default_interface: Some("eth0".into()),
                ..Default::default()
            };
            if main || row.node_id == "vps_us_home" {
                let age = if main { 24 } else { 214 };
                let bound = |name: &str| Binding {
                    interface: Some(name.into()),
                    detour: false,
                };
                row.interfaces.push(MeshInterface {
                    name: "wg0".into(),
                    public_key_prefix: if main { "DemoHub1" } else { "DemoEnd2" }.into(),
                    mtu: Some(WG_EXPECTED_MTU),
                    mss_in: Some(true),
                    mss_out: Some(main),
                    peers: vec![MeshPeer {
                        public_key_prefix: if main { "DemoEnd2" } else { "DemoHub1" }.into(),
                        endpoint: if main {
                            "203.0.113.21:51820"
                        } else {
                            "192.0.2.18:51820"
                        }
                        .into(),
                        allowed_ips: vec![if main {
                            "192.0.2.21/32"
                        } else {
                            "192.0.2.18/32"
                        }
                        .into()],
                        latest_handshake: now_ms() / 1000 - age,
                        handshake_age_sec: Some(age),
                        rx_bytes: 128_400_000_000,
                        tx_bytes: 121_900_000_000,
                        linked_node_id: None,
                    }],
                });
                row.mtu_probing = Some(1);
                row.bindings = Some(MeshBindings {
                    outbound: vec![bound("wg0")],
                    dns: vec![Binding {
                        interface: Some("wg0".into()),
                        detour: true,
                    }],
                    reality: vec![bound("eth0")],
                });
                row.df_result = test.then_some(if main {
                    DfResult::Passed
                } else {
                    DfResult::Failed
                });
            } else {
                row.note = Some("此演示节点未配置 WireGuard".into());
                row.df_result = test.then_some(DfResult::Unavailable);
            }
            rows.push(row);
        }
        correlate_mesh(&mut rows);
        Ok(rows)
    }
}
