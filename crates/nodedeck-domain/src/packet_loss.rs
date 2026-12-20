//! 一次性大小包对比。只汇总本次发包，绝不混入常驻探针或历史窗口。
use crate::constants::{
    PACKET_LOSS_ALLOWED_COUNTS, PACKET_LOSS_PUBLIC_SIZES, PACKET_LOSS_RATE_LIMIT_LARGE_PCT,
    PACKET_LOSS_RATE_LIMIT_MIN_NODES, PACKET_LOSS_RATE_LIMIT_SMALL_PCT,
};
use crate::model::{AppConfig, Carrier, CoreError, ManagedNode};
use crate::node_pool::normalize_node_pool;
use crate::telemetry_agg::nearest_rank_p95;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PacketLossBucket {
    pub size_bytes: u16,
    pub sent: u8,
    pub received: u8,
    pub loss_pct: f64,
    pub avg_ms: Option<f64>,
    pub p95_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub mtu_blocked: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PacketLossLeg {
    pub target: String,
    pub interface: Option<String>,
    pub bypass_verified: Option<bool>,
    pub buckets: Vec<PacketLossBucket>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NodePacketLossRow {
    pub node_id: String,
    pub node_name: String,
    pub endpoint: String,
    pub outbound: Option<PacketLossLeg>,
    pub inbound: Option<PacketLossLeg>,
    pub wireguard: Option<PacketLossLeg>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FleetPacketLossReport {
    pub carrier: Carrier,
    pub count: u8,
    pub tested_at_ms: u64,
    pub rows: Vec<NodePacketLossRow>,
    pub best_node_id: Option<String>,
    pub diagnostics: Vec<String>,
}

pub fn validate_packet_loss_count(count: u8) -> Result<(), CoreError> {
    if !PACKET_LOSS_ALLOWED_COUNTS.contains(&count) {
        return Err(CoreError::validation("每档发包数仅支持 10 或 20 包"));
    }
    Ok(())
}

/// Live 与 Demo 共用同一份参与清单，保留配置顺序。
pub fn packet_loss_nodes(cfg: &AppConfig) -> Vec<ManagedNode> {
    normalize_node_pool(cfg)
        .into_iter()
        .filter(|node| {
            !node.host.trim().is_empty()
                && node.topology_role != "gateway"
                && cfg.probe_policy.includes_node(&node.id)
        })
        .collect()
}

pub fn summarize_packet_loss_samples(
    size_bytes: u16,
    sent: u8,
    samples_ms: &[f64],
    mtu_blocked: bool,
    error: Option<String>,
) -> PacketLossBucket {
    let samples: Vec<_> = samples_ms
        .iter()
        .copied()
        .filter(|ms| ms.is_finite() && *ms >= 0.0)
        .take(usize::from(sent))
        .collect();
    let n = samples.len();
    let avg_ms = (n > 0).then(|| samples.iter().sum::<f64>() / n as f64);
    // 在原始接收顺序上计算抖动，不能用 P95 的排序结果。
    let jitter_ms = (n > 1).then(|| {
        samples
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .sum::<f64>()
            / (n - 1) as f64
    });
    PacketLossBucket {
        size_bytes,
        sent,
        received: n as u8,
        loss_pct: loss_pct(sent, n as u8),
        avg_ms,
        p95_ms: nearest_rank_p95(&samples),
        jitter_ms,
        mtu_blocked,
        error,
    }
}

fn loss_pct(sent: u8, received: u8) -> f64 {
    if sent == 0 {
        return 0.0;
    }
    (f64::from(sent - received) * 1000.0 / f64::from(sent)).round() / 10.0
}

impl PacketLossBucket {
    /// 系统 ping 汇总可能含未输出 RTT 的回包，只修正计数，不补造延迟样本。
    pub fn with_received_count(mut self, received: u8) -> Self {
        self.received = received.min(self.sent);
        self.loss_pct = loss_pct(self.sent, self.received);
        self
    }
}

impl PacketLossLeg {
    fn measured(&self, size: u16) -> Option<&PacketLossBucket> {
        self.buckets.iter().find(|bucket| {
            bucket.size_bytes == size && bucket.sent > 0 && bucket.error.is_none() && !bucket.mtu_blocked
        })
    }

    fn score(&self) -> Option<(f64, f64)> {
        let small = self.measured(PACKET_LOSS_PUBLIC_SIZES[0])?;
        let medium = self.measured(PACKET_LOSS_PUBLIC_SIZES[1])?;
        let delay = match (small.avg_ms, medium.avg_ms) {
            (Some(a), Some(b)) => (a + b) / 2.0,
            (a, b) => a.or(b)?,
        };
        Some((small.loss_pct + medium.loss_pct, delay))
    }
}

fn suspected_rate_limit(rows: &[NodePacketLossRow]) -> bool {
    // 单机覆盖和 DNS 调度可能把同一运营商分到不同地址，只比较相同的实际目标。
    let mut by_target = HashMap::<&str, HashMap<&str, bool>>::new();
    for row in rows {
        let Some(leg) = &row.inbound else { continue };
        let (Some(small), Some(large)) = (
            leg.measured(PACKET_LOSS_PUBLIC_SIZES[0]),
            leg.measured(PACKET_LOSS_PUBLIC_SIZES[2]),
        ) else {
            continue;
        };
        let suspect = large.loss_pct >= PACKET_LOSS_RATE_LIMIT_LARGE_PCT
            && small.loss_pct < PACKET_LOSS_RATE_LIMIT_SMALL_PCT;
        by_target
            .entry(&leg.target)
            .or_default()
            .insert(&row.node_id, suspect);
    }
    by_target.values().any(|nodes| {
        nodes.len() >= PACKET_LOSS_RATE_LIMIT_MIN_NODES && nodes.values().all(|&suspect| suspect)
    })
}

pub fn finalize_fleet_packet_loss_report(
    carrier: Carrier,
    count: u8,
    tested_at_ms: u64,
    rows: Vec<NodePacketLossRow>,
) -> FleetPacketLossReport {
    let mut diagnostics = Vec::new();
    if suspected_rate_limit(&rows) {
        diagnostics.push("多台线路机对该目标大包均高丢包，疑似公网目标自身限速大包 ICMP，请结合小/中包与 TCPing 443 判断".into());
    }
    if rows.iter().any(|row| {
        [&row.outbound, &row.inbound, &row.wireguard]
            .into_iter()
            .flatten()
            .any(|leg| leg.buckets.iter().any(|bucket| bucket.mtu_blocked))
    }) {
        diagnostics.push(
            "检测到 MTU 分片阻断。请检查标红链路的路径 MTU 和隧道 MTU，DF 禁分片报文可能无法通过。".into(),
        );
    }
    if rows
        .iter()
        .filter_map(|row| row.outbound.as_ref())
        .any(|leg| leg.bypass_verified == Some(false))
    {
        diagnostics.push("部分去程未验证物理网卡绕过，结果可能受 TUN 或虚拟网卡影响。".into());
    }
    // 全机先比较回程；仅在没有可比回程时使用去程，避免缺少 SSH 的节点凭单向结果胜出。
    let best = |select: fn(&NodePacketLossRow) -> Option<&PacketLossLeg>| {
        rows.iter()
            .filter_map(|row| Some((&row.node_id, select(row)?.score()?)))
            .min_by(|(_, a), (_, b)| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)))
            .map(|(id, _)| id.clone())
    };
    let best_node_id = best(|row| row.inbound.as_ref()).or_else(|| best(|row| row.outbound.as_ref()));
    FleetPacketLossReport {
        carrier,
        count,
        tested_at_ms,
        rows,
        best_node_id,
        diagnostics,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constants::{
        PACKET_LOSS_DEFAULT_COUNT, PACKET_LOSS_MAX_PUBLIC_SIZE, PACKET_LOSS_MAX_WG_SIZE,
        PACKET_LOSS_WG_SIZES, WG_DF_PAYLOAD,
    };
    use crate::demo_data::demo_config;

    fn row(id: &str, rtt: f64, received: [usize; 3]) -> NodePacketLossRow {
        let buckets = PACKET_LOSS_PUBLIC_SIZES
            .iter()
            .zip(received)
            .map(|(&size, n)| summarize_packet_loss_samples(size, 10, &vec![rtt; n], false, None))
            .collect();
        NodePacketLossRow {
            node_id: id.into(),
            inbound: Some(PacketLossLeg {
                target: "192.0.2.101".into(),
                buckets,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn report(rows: Vec<NodePacketLossRow>) -> FleetPacketLossReport {
        finalize_fleet_packet_loss_report(Carrier::Ct, PACKET_LOSS_DEFAULT_COUNT, 42, rows)
    }

    #[test]
    fn three_sizes_preserve_sample_order_nearest_rank_and_loss_precision() {
        for &size in PACKET_LOSS_PUBLIC_SIZES {
            let samples = [1.0, 6.0, f64::NAN, -1.0, 3.0, 2.0];
            let bucket = summarize_packet_loss_samples(size, 6, &samples, false, None);
            assert_eq!((bucket.sent, bucket.received, bucket.loss_pct), (6, 4, 33.3));
            assert_eq!(
                (bucket.avg_ms, bucket.p95_ms, bucket.jitter_ms),
                (Some(3.0), Some(6.0), Some(3.0))
            );
            let samples: Vec<_> = (1..=20).map(f64::from).collect();
            let full = summarize_packet_loss_samples(size, 20, &samples, false, None);
            assert_eq!(full.p95_ms, Some(19.0));
            assert_eq!(full.loss_pct, 0.0);
        }
        let single = summarize_packet_loss_samples(56, 10, &[0.5], false, None).with_received_count(2);
        assert_eq!(
            (single.loss_pct, single.avg_ms, single.jitter_ms),
            (80.0, Some(0.5), None)
        );
    }

    #[test]
    fn blocked_and_unsent_buckets_have_no_synthetic_latency() {
        let size = PACKET_LOSS_MAX_WG_SIZE;
        let blocked = summarize_packet_loss_samples(size, 10, &[], true, None);
        assert!(blocked.mtu_blocked);
        assert_eq!(blocked.loss_pct, 100.0);
        assert_eq!(
            (blocked.avg_ms, blocked.p95_ms, blocked.jitter_ms),
            (None, None, None)
        );
        let unsent = summarize_packet_loss_samples(56, 0, &[], false, Some("工具不可用".into()));
        assert_eq!((unsent.sent, unsent.received, unsent.loss_pct), (0, 0, 0.0));
        let result = report(vec![NodePacketLossRow {
            wireguard: Some(PacketLossLeg {
                buckets: vec![blocked],
                ..Default::default()
            }),
            outbound: Some(PacketLossLeg {
                bypass_verified: Some(false),
                ..Default::default()
            }),
            ..Default::default()
        }]);
        assert!(result.diagnostics.iter().any(|s| s.contains("MTU")));
        assert!(result.diagnostics.iter().any(|s| s.contains("TUN")));
        assert_eq!(result.best_node_id, None);
    }

    #[test]
    fn rate_limit_requires_distinct_nodes_and_consistent_same_target_evidence() {
        let a = row("a", 40.0, [10, 9, 2]);
        let b = row("b", 25.0, [9, 10, 0]);
        let result = report(vec![a.clone(), b.clone()]);
        assert_eq!(result.diagnostics.len(), 1);
        assert!(result.diagnostics[0].contains("TCPing 443"));
        assert_eq!(result.best_node_id.as_deref(), Some("b"));
        let mut different = b.clone();
        different.inbound.as_mut().unwrap().target = "198.51.100.101".into();
        let mut failed = b.clone();
        failed.inbound.as_mut().unwrap().buckets[2].error = Some("超时".into());
        for other in [
            a.clone(),
            different,
            failed,
            row("b", 5.0, [8, 10, 1]),
            row("b", 5.0, [10, 10, 3]),
        ] {
            assert!(report(vec![a.clone(), other]).diagnostics.is_empty());
        }
        assert!(report(vec![a, b, row("c", 2.0, [10; 3])]).diagnostics.is_empty());
    }

    #[test]
    fn recommendation_prefers_return_loss_then_delay_and_falls_back_as_a_fleet() {
        let a = row("a", 70.0, [10, 10, 0]);
        let b = row("b", 10.0, [10, 9, 10]);
        let mut local = row("local", 1.0, [10; 3]);
        local.outbound = local.inbound.take();
        assert_eq!(
            report(vec![local.clone(), b, a]).best_node_id.as_deref(),
            Some("a")
        );
        assert_eq!(
            report(vec![local, row("empty", 1.0, [0; 3])])
                .best_node_id
                .as_deref(),
            Some("local")
        );
        assert_eq!(report(vec![]).best_node_id, None);
    }

    #[test]
    fn only_supported_counts_and_participating_line_hosts_are_selected() {
        for count in 0..=u8::MAX {
            assert_eq!(
                validate_packet_loss_count(count).is_ok(),
                matches!(count, 10 | 20)
            );
        }
        assert!(PACKET_LOSS_PUBLIC_SIZES
            .iter()
            .all(|&size| size <= PACKET_LOSS_MAX_PUBLIC_SIZE));
        assert_eq!(u32::from(PACKET_LOSS_MAX_WG_SIZE), WG_DF_PAYLOAD);
        assert_eq!(PACKET_LOSS_WG_SIZES.last(), Some(&PACKET_LOSS_MAX_WG_SIZE));
        let mut cfg = demo_config();
        cfg.probe_policy.probe_node_ids =
            Some(vec![cfg.nat_nodes[0].id.clone(), cfg.nat_nodes[1].id.clone()]);
        cfg.nat_nodes[1].public_ip = "  ".into();
        assert_eq!(packet_loss_nodes(&cfg).len(), 1);
        cfg.nat_nodes[0].topology_role = "gateway".into();
        assert!(packet_loss_nodes(&cfg).is_empty());
    }
}
