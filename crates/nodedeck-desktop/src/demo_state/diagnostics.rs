use super::{
    normalize_node_pool, now_ms, resolve_effective_targets, Carrier, CoreError, DemoState,
    HealthEvent,
};
use nodedeck_core::service::relay_health::{RelayHealth, RelayStatus};
use nodedeck_domain::constants::{
    DEFAULT_SERVICE_PORT, MAIN_VPS_NODE_ID, PACKET_LOSS_PUBLIC_SIZES, PACKET_LOSS_WG_SIZES,
    WG_EXPECTED_MTU,
};
use nodedeck_domain::packet_loss::{
    finalize_fleet_packet_loss_report, packet_loss_nodes, summarize_packet_loss_samples,
    validate_packet_loss_count, FleetPacketLossReport, NodePacketLossRow, PacketLossLeg,
};
use nodedeck_domain::route_classify::{
    classify_route, correlate_mesh, BidirectionalRouteTrace, Binding, DfResult, MeshBindings,
    MeshInterface, MeshNode, MeshPeer, RouteHop,
};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

fn demo_address(raw: &str, fallback: Ipv4Addr) -> Ipv4Addr {
    raw.parse::<Ipv4Addr>()
        .ok()
        .filter(Ipv4Addr::is_documentation)
        .unwrap_or(fallback)
}

fn demo_packet_leg(
    target: Ipv4Addr,
    sizes: &[u16],
    count: u8,
    base_ms: f64,
    misses: [u8; 3],
) -> PacketLossLeg {
    let buckets = sizes
        .iter()
        .zip(misses)
        .map(|(&size, missed)| {
            let samples = (0..count - missed)
                .map(|seq| base_ms + f64::from(size) / 1000.0 + f64::from(seq % 4) * 0.6)
                .collect::<Vec<_>>();
            summarize_packet_loss_samples(size, count, &samples, false, None)
        })
        .collect();
    PacketLossLeg {
        target: target.to_string(),
        buckets,
        ..Default::default()
    }
}

impl DemoState {
    pub fn inspect_relay_health(&self, node_id: &str, landing_id: &str) -> Result<RelayHealth, CoreError> {
        self.node_info(node_id)?;
        self.node_info(landing_id)?;
        Ok(RelayHealth {
            status: if node_id == landing_id { RelayStatus::Listening } else { RelayStatus::Ok },
            checked_at: now_ms(),
        })
    }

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

    pub fn run_fleet_packet_loss_test(
        &self,
        carrier: Carrier,
        count: u8,
    ) -> Result<FleetPacketLossReport, CoreError> {
        validate_packet_loss_count(count)?;
        let policy = &self.config.probe_policy;
        let mut rows = Vec::new();
        for node in packet_loss_nodes(&self.config) {
            let dst = demo_address(&node.host, Ipv4Addr::new(192, 0, 2, 18));
            let port = if node.service_port == 0 {
                DEFAULT_SERVICE_PORT
            } else {
                node.service_port
            };
            let mut outbound = demo_packet_leg(
                dst,
                PACKET_LOSS_PUBLIC_SIZES,
                count,
                if node.is_primary { 35.0 } else { 83.0 },
                [0; 3],
            );
            let supported = node.node_role == "vps";
            outbound.bypass_verified = Some(supported);
            outbound.note = (!supported).then(|| "模拟系统路由，未验证物理网卡绕过 TUN。".into());
            let mut row = NodePacketLossRow {
                node_id: node.id,
                node_name: node.name,
                endpoint: SocketAddr::new(dst.into(), port).to_string(),
                outbound: Some(outbound),
                ..Default::default()
            };
            if !supported {
                row.error = Some("模拟 Alpine 节点，仅有本机去程结果。".into());
                rows.push(row);
                continue;
            }
            let targets = resolve_effective_targets(policy, &row.node_id);
            if let Some(target) = targets.get(carrier) {
                let address = demo_address(&target.host, Ipv4Addr::new(203, 0, 113, 99));
                let mut misses = if node.is_primary { [0; 3] } else { [0, 1, 1] };
                if carrier == Carrier::Cu {
                    misses[2] = count - 1;
                }
                let mut inbound = demo_packet_leg(
                    address,
                    PACKET_LOSS_PUBLIC_SIZES,
                    count,
                    if node.is_primary { 48.0 } else { 92.0 },
                    misses,
                );
                inbound.interface = policy.egress_interfaces.get(&row.node_id).cloned();
                row.inbound = Some(inbound);
            } else {
                row.error = Some("该运营商未配置有效回程目标。".into());
            }
            if node.is_primary || row.node_id == "vps_us_home" {
                let peer = Ipv4Addr::new(192, 0, 2, if node.is_primary { 21 } else { 18 });
                let blocked = !node.is_primary && carrier == Carrier::Cm;
                let mut wg = demo_packet_leg(
                    peer,
                    PACKET_LOSS_WG_SIZES,
                    count,
                    24.0,
                    [0, 0, if blocked { count } else { 0 }],
                );
                wg.interface = Some("wg0".into());
                if let Some(large) = wg.buckets.last_mut() {
                    large.mtu_blocked = blocked;
                }
                row.wireguard = Some(wg);
            }
            rows.push(row);
        }
        Ok(finalize_fleet_packet_loss_report(carrier, count, now_ms(), rows))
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
