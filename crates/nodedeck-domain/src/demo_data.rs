//! 纯内存 RFC-5737 演示数据生成器（替代 1,734 行 demo-mock.js，供离线预览与自动视觉/交互验证）

use crate::constants::{
    DEFAULT_VPS_SINGBOX_CONFIG, DEMO_VERSION, EXPORT_ANTI_LOCATION_DOMAINS, MAIN_VPS_NODE_ID,
    PROBE_DEFAULT_BASELINE_RTT_MS, PROBE_MONTHLY_BUDGET_BYTES, REMOTE_HISTORY_DEFAULT_RETENTION_DAYS,
    REMOTE_HISTORY_MAX_BYTES, REMOTE_LEDGER_SCHEMA_VERSION, REMOTE_TELEMETRY_SCHEMA_VERSION,
    REMOTE_V3_MAX_BYTES,
};
use crate::model::{
    AppConfig, Carrier, CatalogTarget, EngineProfileConfig, ExitAdapterConfig, NatNodeConfig,
    ProbeCadenceMode, ProbePolicy, ProbeProto, ProbeTarget, ProviderAccountConfig, TrafficSnapshot,
    Tri,
};
use crate::probe_policy::compute_target_version;
use crate::telemetry_agg::{
    AgentCaps, AttemptOutcome, BucketSpec, DataSource, GapEvidence, GapReason, GapSpan,
    KernelInterval, MetricFrame, ProbeAttempt, StorageBudget, StorageStreamRange, StorageV3,
};
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};

fn now_epoch_sec() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1_765_900_000)
}

pub fn demo_config() -> AppConfig {
    AppConfig {
        name: "Tokyo-Front-VPS".into(),
        provider_name: "DemoCloud JP".into(),
        group_name: "亚太前置".into(),
        topology_role: "front".into(),
        provider_profile_id: "democloud_jp".into(),
        price_cny: 42.0,
        expires_at: "2027-01-20".into(),
        auto_renew: true,
        plan: "2C / 2G / 1Gbps".into(),
        service_port: 443,
        billing_cycle: "monthly".into(),
        region: "JP".into(),
        host: "198.51.100.10".into(),
        ssh_port: 22,
        user: "root".into(),
        key_path: "%USERPROFILE%\\.ssh\\id_ed25519".into(),
        reality_public_key: "DemoPublicKeyX25519Placeholder1234567890ABCD".into(),
        monthly_quota_gb: 2000,
        traffic_billing_mode: "bidirectional".into(),
        port_bandwidth_mbps: 1000,
        nat_nodes: vec![
            NatNodeConfig {
                id: "vps_us_home".into(),
                name: "US-Home-WG-Landing".into(),
                node_role: "vps".into(),
                topology_role: "landing".into(),
                provider_name: "DemoHome US".into(),
                group_name: "美西家宽".into(),
                region: "US".into(),
                plan: "ATT Residential 1Gbps".into(),
                provider_profile_id: "demohome_us".into(),
                public_ip: "203.0.113.21".into(),
                service_port: 8443,
                monthly_quota_gb: 4000,
                traffic_billing_mode: "unidirectional".into(),
                port_bandwidth_mbps: 500,
                price_cny: 68.0,
                billing_cycle: "monthly".into(),
                expires_at: "2027-02-15".into(),
                ssh_port: 2222,
                ssh_user: "root".into(),
                engine_profile: EngineProfileConfig {
                    engine_hint: "sing-box".into(),
                    config_path: DEFAULT_VPS_SINGBOX_CONFIG.into(),
                    ..Default::default()
                },
                exit_adapter: ExitAdapterConfig { adapter_type: "none".into(), ..Default::default() },
                ..Default::default()
            },
            NatNodeConfig {
                id: "nat_jp_softbank".into(),
                name: "JP-SoftBank-NAT".into(),
                node_role: "nat".into(),
                topology_role: "landing".into(),
                provider_name: "DemoNAT Studio".into(),
                group_name: "家宽 NAT".into(),
                region: "JP".into(),
                plan: "Alpine LXC 128M".into(),
                provider_profile_id: "demonat".into(),
                public_ip: "192.0.2.55".into(),
                service_port: 25000,
                monthly_quota_gb: 200,
                price_cny: 18.0,
                billing_cycle: "monthly".into(),
                expires_at: "2026-12-21".into(),
                ssh_port: 25022,
                ssh_user: "root".into(),
                exit_adapter: ExitAdapterConfig { adapter_type: "auto_host_api".into(), ..Default::default() },
                ..Default::default()
            },
        ],
        provider_accounts: vec![
            ProviderAccountConfig {
                id: "acc_airport".into(),
                profile_id: "demo_airport".into(),
                name: "DemoLine 专线订阅".into(),
                category: "airport".into(),
                accent_color: "blue".into(),
                account_label: "demo@example.com".into(),
                portal_url: "https://example.com/portal".into(),
                plan_name: "月付 300GB IPLC".into(),
                billing_cycle: "monthly".into(),
                price_cny: 28.0,
                expires_at: "2027-01-12".into(),
                traffic_snapshot: Some(TrafficSnapshot {
                    used_bytes: 88_000_000_000,
                    total_bytes: 322_122_547_200,
                    used_text: "81.9 GB".into(),
                    total_text: "300 GB".into(),
                    percent: 27.3,
                    expires_at: "2027-01-12".into(),
                    source: "subscription".into(),
                    ..Default::default()
                }),
                ..Default::default()
            },
        ],
        member_quotas_gb: std::collections::HashMap::from([
            (format!("{MAIN_VPS_NODE_ID}:Me"), 200.0),
            (format!("{MAIN_VPS_NODE_ID}:Alice"), 100.0),
        ]),
        probe_policy: demo_probe_policy(),
        ..Default::default()
    }
}

/// 离线演示专用三网探针配置（严格采用 RFC 5737 保留网段，绝不含真实第三方地址）
pub fn demo_probe_policy() -> ProbePolicy {
    let mk = |id: &str, carrier: Carrier, name: &str, region: &str, host: &str| CatalogTarget {
        id: id.into(),
        carrier,
        name: name.into(),
        region: region.into(),
        provenance: "preset".into(),
        verified_at_ms: Some(1_765_900_000_000),
        target: ProbeTarget {
            host: host.into(),
            proto: ProbeProto::Tcping,
            port: Some(443),
            timeout_ms: 1000,
        },
        fallback: Some(ProbeTarget {
            host: host.into(),
            proto: ProbeProto::Icmp,
            port: None,
            timeout_ms: 1000,
        }),
    };
    ProbePolicy {
        version: 1,
        revision: "rev-demo-1".into(),
        enabled: true,
        preset: "triDefault".into(),
        primary: None,
        cadence_mode: ProbeCadenceMode::Budget20m,
        dual_protocol: false,
        comparison_targets: Tri::default(),
        baseline_rtt_ms: PROBE_DEFAULT_BASELINE_RTT_MS,
        catalog: vec![
            mk("demo_ct", Carrier::Ct, "电信演示探测点", "华东 CT", "192.0.2.101"),
            mk("demo_cu", Carrier::Cu, "联通演示探测点", "华东 CU", "198.51.100.102"),
            mk("demo_cm", Carrier::Cm, "移动演示探测点", "华南 CM", "203.0.113.103"),
        ],
        defaults: Tri {
            ct: Some("demo_ct".into()),
            cu: Some("demo_cu".into()),
            cm: Some("demo_cm".into()),
        },
        overrides: std::collections::BTreeMap::new(),
        egress_interfaces: std::collections::BTreeMap::new(),
        probe_node_ids: None,
        approved_endpoints: Vec::new(),
        extra: std::collections::BTreeMap::new(),
    }
}

/// 离线演示节点能力握手视图（`nat_jp_softbank` 默认 v2 以便一键升级 v3 演练）
pub fn demo_agent_caps(node_id: &str, upgraded_v3: bool, revision: &str, as_of_ms: u64) -> AgentCaps {
    let is_nat = node_id.starts_with("nat_");
    let ready_v3 = !is_nat || upgraded_v3;
    AgentCaps {
        node_id: node_id.to_string(),
        binding_id: format!("bind-{node_id}"),
        installation_id: Some(format!("inst-{node_id}")),
        status: if ready_v3 { "ready" } else { "legacy" }.into(),
        update_available: node_id == "vps_us_home" && !upgraded_v3,
        agent_schema: Some(if ready_v3 { REMOTE_TELEMETRY_SCHEMA_VERSION } else { REMOTE_LEDGER_SCHEMA_VERSION }),
        history_schema: Some(if ready_v3 { REMOTE_TELEMETRY_SCHEMA_VERSION } else { REMOTE_LEDGER_SCHEMA_VERSION }),
        ledger_format: Some(REMOTE_LEDGER_SCHEMA_VERSION),
        transport: if is_nat { "posix" } else { "pythonRpc" }.into(),
        supervisor: if is_nat { "openrc" } else { "systemd" }.into(),
        physical_interfaces: vec!["eth0".into()],
        methods: if ready_v3 {
            vec![ProbeProto::Tcping, ProbeProto::Icmp]
        } else {
            vec![ProbeProto::Tcping]
        },
        features: if ready_v3 {
            vec![
                "telemetry30s".into(),
                "triProbe".into(),
                "kernelSnmp".into(),
                "pagedHistory".into(),
                "quota4MiB".into(),
            ]
        } else {
            vec!["ledgerV2".into()]
        },
        limitations: if is_nat && !ready_v3 {
            vec!["需升级至 v3 独立遥测守护以启用三网探针与 30s 连续采样".into()]
        } else if is_nat {
            vec!["Alpine BusyBox POSIX 模式：支持 30s 采样与轻量探测".into()]
        } else {
            Vec::new()
        },
        last_heartbeat_at_ms: Some(as_of_ms.saturating_sub(14_000)),
        effective_interval_ms: if ready_v3 {
            Tri {
                ct: Some(60_000),
                cu: Some(60_000),
                cm: Some(60_000),
            }
        } else {
            Tri::default()
        },
        next_due_at_ms: if ready_v3 {
            Tri {
                ct: Some(as_of_ms.saturating_add(18_000)),
                cu: Some(as_of_ms.saturating_add(24_000)),
                cm: Some(as_of_ms.saturating_add(31_000)),
            }
        } else {
            Tri::default()
        },
        desired_revision: revision.to_string(),
        applied_revision: if ready_v3 { Some(revision.to_string()) } else { None },
    }
}

pub fn demo_storage_v3(node_id: &str, retention_days: u32, as_of_ms: u64) -> StorageV3 {
    let is_nat = node_id.starts_with("nat_");
    let metrics_bytes = u64::from(retention_days).min(30) * 42_000;
    let probe_bytes = if is_nat { 18_400 } else { u64::from(retention_days).min(30) * 28_500 };
    let ledger_bytes = 6_420u64;
    let reserved_bytes = 262_144u64;
    let used_bytes = metrics_bytes + probe_bytes + ledger_bytes;
    let oldest = as_of_ms.saturating_sub(u64::from(retention_days) * 86_400_000);
    StorageV3 {
        requested_days: retention_days,
        used_bytes,
        max_bytes: REMOTE_V3_MAX_BYTES,
        ledger_bytes,
        metrics_bytes,
        probe_bytes,
        reserved_bytes,
        other_bytes: 4_096,
        allocated_bytes: used_bytes + 16_384,
        disk_free_bytes: if is_nat { 2_400_000_000 } else { 18_600_000_000 },
        disk_used_pct: Some(if is_nat { 40.0 } else { 24.5 }),
        guard: "ok".into(),
        ranges: vec![
            StorageStreamRange {
                stream: "metrics".into(),
                oldest_ms: Some(oldest),
                newest_ms: Some(as_of_ms.saturating_sub(12_000)),
                effective_coverage_ms: u64::from(retention_days) * 86_400_000,
                evicted_before_ms: None,
                reason: None,
            },
            StorageStreamRange {
                stream: "probe".into(),
                oldest_ms: Some(oldest),
                newest_ms: Some(as_of_ms.saturating_sub(18_000)),
                effective_coverage_ms: u64::from(retention_days) * 86_400_000,
                evicted_before_ms: None,
                reason: None,
            },
        ],
        budget: StorageBudget {
            used_bytes: 5_420_000,
            reserved_bytes: 1_200_000,
            limit_bytes: PROBE_MONTHLY_BUDGET_BYTES,
            metering: "estimated".into(),
            reset_at_ms: Some(as_of_ms.saturating_add(14 * 86_400_000)),
        },
        problems: Vec::new(),
    }
}

/// 确定性离线演示原始系统指标流（由 Rust 统一聚合器处理；6h/1d 注入一段真实 13 分钟守护离线缺口以验证优雅断档）
pub fn demo_raw_metrics(node_id: &str, spec: &BucketSpec) -> (Vec<MetricFrame>, Vec<GapSpan>) {
    let is_main = node_id == MAIN_VPS_NODE_ID;
    let is_nat = node_id.starts_with("nat_");
    let seed: u64 = node_id.bytes().fold(17u64, |a, b| a.wrapping_mul(31).wrapping_add(u64::from(b)));

    // 针对 15m/1h 采用 30s 真实热采样，更长窗口用 1/3 桶步长保证每桶均能体现真实均/峰差异
    let step_ms = (spec.bucket_ms / 3).clamp(10_000, 300_000);
    let mut frames = Vec::new();
    let mut confirmed_gaps = Vec::new();

    // 在 6h/1d/7d 中段制造一段确定性的 13 分钟真实守护离线缺口（15m 保持 100% 连续无空档）
    let gap_window = if spec.window_ms >= 21_600_000 {
        let g_from = spec.start_ms + spec.window_ms / 3;
        let g_len = (13 * 60_000u64).max(spec.bucket_ms * 2);
        let g_to = (g_from + g_len).min(spec.as_of_ms.saturating_sub(spec.bucket_ms));
        if g_to > g_from {
            confirmed_gaps.push(GapSpan {
                from: g_from,
                to: g_to,
                reason: Some(GapReason::DaemonOffline),
                tracks: vec!["cpu".into(), "mem".into(), "disk".into(), "rx".into(), "tx".into()],
                evidence: GapEvidence::Confirmed,
            });
            Some((g_from, g_to))
        } else {
            None
        }
    } else {
        None
    };

    let mut t = spec.start_ms;
    let mut seq = 1u64;
    while t <= spec.as_of_ms {
        if let Some((gf, gt)) = gap_window {
            if t >= gf && t < gt {
                t = t.saturating_add(step_ms);
                seq += 1;
                continue;
            }
        }
        let phase = (t / 30_000) as f64 * 0.22 + (seed % 19) as f64 * 0.3;
        let cpu_base = if is_main { 14.2 } else if is_nat { 7.4 } else { 11.0 };
        let mem_base = if is_main { 20.4 } else if is_nat { 31.2 } else { 20.4 };
        let rx_base = if is_main { 4_200_000.0 } else if is_nat { 1_350_000.0 } else { 2_600_000.0 };
        let tx_base = if is_main { 3_850_000.0 } else if is_nat { 1_180_000.0 } else { 2_450_000.0 };

        let is_last = t.saturating_add(step_ms) > spec.as_of_ms;
        let burst = if is_last {
            1.0
        } else if seq.is_multiple_of(11) {
            1.95
        } else if seq.is_multiple_of(7) {
            1.35
        } else {
            1.0
        };
        let cpu = if is_last {
            cpu_base
        } else {
            (cpu_base + phase.sin() * 4.5 + (phase * 0.37).cos() * 2.1 + if burst > 1.5 { 8.5 } else { 0.0 })
                .clamp(1.2, 94.0)
        };
        let mem = if is_last {
            mem_base
        } else {
            (mem_base + (phase * 0.14).sin() * 1.9).clamp(8.0, 92.0)
        };
        let rx = (rx_base * (0.48 + 0.42 * (phase * 0.45).sin().abs()) * burst).max(0.0);
        let tx = (tx_base * (0.42 + 0.38 * (phase * 0.39).cos().abs()) * if seq.is_multiple_of(13) { 1.8 } else { 1.0 }).max(0.0);

        frames.push(MetricFrame {
            t_ms: t,
            width_ms: step_ms,
            covered_ms: step_ms,
            source: DataSource::Demo,
            epoch: "e1".into(),
            seq,
            iface: Some("eth0".into()),
            coarse: false,
            cpu: Some((cpu * 10.0).round() / 10.0),
            cpu_min: Some(((cpu - 1.4).max(0.5) * 10.0).round() / 10.0),
            cpu_max: Some(((cpu * burst.min(1.45)).min(98.0) * 10.0).round() / 10.0),
            cpu_peak_at_ms: Some(t + step_ms / 2),
            mem: Some((mem * 10.0).round() / 10.0),
            mem_min: Some(((mem - 0.5).max(1.0) * 10.0).round() / 10.0),
            mem_max: Some(((mem + 0.6).min(98.0) * 10.0).round() / 10.0),
            mem_peak_at_ms: Some(t + step_ms / 3),
            disk: Some(if is_nat { 31.0 } else { 24.5 }),
            rx_bps: Some(rx.round()),
            rx_min_bps: Some((rx * 0.72).round()),
            rx_max_bps: Some((rx * (1.15 + if burst > 1.5 { 0.45 } else { 0.1 })).round()),
            rx_peak_at_ms: Some(t + step_ms / 2),
            tx_bps: Some(tx.round()),
            tx_min_bps: Some((tx * 0.70).round()),
            tx_max_bps: Some((tx * 1.28).round()),
            tx_peak_at_ms: Some(t + (step_ms * 2) / 3),
        });
        t = t.saturating_add(step_ms);
        seq += 1;
    }
    (frames, confirmed_gaps)
}

/// 确定性离线演示三网原始试次与内核重传/丢弃区间（完整涵盖晚高峰 CT 丢包簇、CU 稳定、CM 轻抖与 TCP 3.5% 重传尖峰）
pub fn demo_raw_probes(
    node_id: &str,
    spec: &BucketSpec,
    policy: &ProbePolicy,
    upgraded_v3: bool,
) -> (Vec<ProbeAttempt>, Vec<KernelInterval>) {
    let is_nat = node_id.starts_with("nat_");
    if is_nat && !upgraded_v3 {
        return (Vec::new(), Vec::new());
    }
    let is_main = node_id == MAIN_VPS_NODE_ID;
    let seed: u64 = node_id.bytes().fold(29u64, |a, b| a.wrapping_mul(37).wrapping_add(u64::from(b)));

    let effective = crate::probe_policy::resolve_effective_targets(policy, node_id);
    let comparison = crate::probe_policy::resolve_comparison_targets(policy, node_id);
    // All supported cadences are whole multiples of a telemetry slot, even on 7d.
    let step_ms = crate::constants::TELEMETRY_SLOT_MS;
    let mut attempts = Vec::new();
    let mut kernels = Vec::new();
    let start_with_pre = spec.start_ms.saturating_sub(step_ms);
    let mut t = start_with_pre;
    let mut seq = 1u64;
    let total_steps = ((spec.as_of_ms.saturating_sub(start_with_pre)) / step_ms).max(1);

    while t <= spec.as_of_ms {
        let rel = (seq as f64) / (total_steps as f64);
        let phase = seq as f64 * 0.28 + (seed % 11) as f64 * 0.4;

        // CT 电信：基准 142ms，在后半段晚高峰区间出现成簇超时（模拟典型晚高峰电信拥塞）
        for (carrier, base_ms, jitter_amp) in [
            (Carrier::Ct, if is_main { 142.0 } else { 158.0 }, 4.2),
            (Carrier::Cu, if is_main { 138.0 } else { 146.0 }, 2.6),
            (Carrier::Cm, if is_main { 165.0 } else { 174.0 }, 6.8),
        ] {
            for target in [effective.get(carrier), comparison.get(carrier)].into_iter().flatten() {
                let interval_ms = crate::probe_policy::effective_interval_ms(target, policy.cadence_mode);
                if !t.is_multiple_of(interval_ms) {
                    continue;
                }
                let round = t / interval_ms;
                let ver = compute_target_version(target);
                let is_ct_peak_loss = is_main
                    && carrier == Carrier::Ct
                    && (0.46..=0.78).contains(&rel)
                    && round.is_multiple_of(2);
                let is_cm_single_drop = is_main && carrier == Carrier::Cm
                    && round == (spec.start_ms + spec.window_ms * 4 / 5) / interval_ms;
                let (outcome, rtt_us) = if is_ct_peak_loss || is_cm_single_drop {
                    (AttemptOutcome::Timeout, None)
                } else {
                    let peak_bump = if carrier == Carrier::Ct && (0.58..=0.82).contains(&rel) {
                        24.0 * (((rel - 0.58) / 0.24) * std::f64::consts::PI).sin().max(0.0)
                    } else if carrier == Carrier::Cm && rel >= 0.70 {
                        11.0 * (((rel - 0.70) / 0.30).min(1.0) * std::f64::consts::FRAC_PI_2).sin()
                    } else {
                        0.0
                    };
                    let rtt = (base_ms
                        + peak_bump
                        + phase.sin() * jitter_amp
                        + (phase * 1.7).cos() * (jitter_amp * 0.55))
                        .max(12.0);
                    (AttemptOutcome::Ok, Some((rtt * 1000.0).round() as u64))
                };

                attempts.push(ProbeAttempt {
                    carrier_seq: Some(round),
                    session_epoch: Some("demo".into()),
                    carrier,
                    t_ms: t,
                    seq,
                    outcome,
                    rtt_us,
                    target_version: ver,
                    endpoint_epoch: "ep-demo-1".into(),
                    effective_proto: target.proto,
                    family: if target.host.contains(':') { "v6" } else { "v4" }.into(),
                    interval_ms,
                    precision_ms: Some(0.1),
                    is_trial: false,
                });
            }
        }

        // Linux 内核 TCP 重传（常态 0.12%，在 40%–45% 区间出现 3.5% 重传尖峰且三网健康，展示精准解耦）
        if t >= spec.start_ms {
            let retrans_spike = is_main && (0.38..=0.44).contains(&rel);
            let retrans_warn = is_main && (0.72..=0.76).contains(&rel);
            let out_segs = 10_000u64;
            let retrans_segs = if retrans_spike {
                350
            } else if retrans_warn {
                160
            } else {
                12 + (seq % 7)
            };
            let rx_drops = if retrans_spike { 18 } else { 0 };
            kernels.push(KernelInterval {
                t_ms: t,
                width_ms: step_ms,
                covered_ms: step_ms,
                out_segs: Some(out_segs),
                retrans_segs: Some(retrans_segs),
                rx_packets: Some(25_000),
                rx_drops: Some(rx_drops),
                tx_packets: Some(24_000),
                tx_drops: Some(0),
            });
        }

        t = t.saturating_add(step_ms);
        seq += 1;
    }

    (attempts, kernels)
}

pub fn demo_overview(node_id: &str) -> Value {
    let is_main = node_id == MAIN_VPS_NODE_ID;
    let is_nat = node_id.starts_with("nat_");
    json!({
        "nodeId": node_id,
        "installed": true,
        "service": { "status": "active", "version": DEMO_VERSION, "antichina": true },
        "system": {
            "os": if is_nat { "Alpine Linux 3.21 (LXC)" } else { "Debian GNU/Linux 12 (bookworm)" },
            "uptimeSec": if is_main { 1_482_300 } else { 624_900 },
            "cpuPct": if is_main { 14.2 } else { 8.6 },
            "memUsedMB": if is_nat { 42 } else { 418 },
            "memTotalMB": if is_nat { 128 } else { 2048 },
            "diskPct": if is_nat { 31.0 } else { 24.5 },
            "loadAvg": "0.18, 0.22, 0.19"
        },
        "network": {
            "iface": "eth0",
            "rxBps": if is_main { 4_280_000 } else { 1_850_000 },
            "txBps": if is_main { 4_120_000 } else { 1_790_000 },
            "rxBytes": 284_500_000_000u64,
            "txBytes": 276_100_000_000u64,
            "rxDropDelta": 0,
            "txDropDelta": 0,
            "rxDropPct": 0.0,
            "tcpRetrans": { "totalPct": 0.34, "deltaPct": 0.12 },
            "tcpStates": { "ESTABLISHED": 48, "TIME_WAIT": 12, "SYN_RECV": 1 },
            "conntrack": { "used": 142, "max": 65536, "pct": 0.22 },
            "monthlyBilled": if !is_nat {
                json!({
                    "rxBytes": if is_main { 124_000_000_000u64 } else { 62_000_000_000u64 },
                    "txBytes": if is_main { 118_500_000_000u64 } else { 58_400_000_000u64 },
                    "cycleStart": "2026-12-05",
                    "resetDay": 5,
                    "tzOffsetMin": 480,
                    "calibratedAt": Value::Null,
                    "source": "v3_cycle"
                })
            } else { Value::Null },
            "wireguard": if !is_nat {
                json!({
                    "interface": "wg0",
                    "listenPort": 51820,
                    "rxBps": 3_950_000,
                    "txBps": 3_880_000,
                    "peers": [{ "endpoint": "203.0.113.21:51820", "latestHandshakeSec": 24, "rxBytes": 128_400_000_000u64, "txBytes": 121_900_000_000u64 }]
                })
            } else { Value::Null }
        },
        "security": {
            "sshPasswordAuth": if is_main { "no" } else { "yes" },
            "ufwActive": true,
            "ufwRules": ["22/tcp", "443/tcp", "51820/udp"],
            "fail2banActive": true,
            "bannedCount": 14
        },
        "memberLive": if is_main {
            json!({
                "uploadTotal": 14_280_000_000u64,
                "downloadTotal": 68_940_000_000u64,
                "totalConnections": 5,
                "members": {
                    "Alice": {
                        "activeConnections": 2,
                        "upload": 11_540_000u64,
                        "download": 60_820_000u64,
                        "sourceIPs": ["192.0.2.15", "198.51.100.77"],
                        "suspiciousHosts": []
                    },
                    "Me": {
                        "activeConnections": 2,
                        "upload": 6_420_000u64,
                        "download": 48_900_000u64,
                        "sourceIPs": ["2001:db8:abcd:12::99", "2001:db8:abcd:99::1"],
                        "suspiciousHosts": []
                    },
                    "Bob": {
                        "activeConnections": 1,
                        "upload": 1_240_000u64,
                        "download": 9_510_000u64,
                        "sourceIPs": ["192.0.2.28", "2001:db8:1:2::9"],
                        "suspiciousHosts": []
                    }
                }
            })
        } else {
            json!({
                "uploadTotal": 3_120_000_000u64,
                "downloadTotal": 18_400_000_000u64,
                "totalConnections": 1,
                "members": {
                    "Bob": {
                        "activeConnections": 1,
                        "upload": 960_000u64,
                        "download": 6_420_000u64,
                        "sourceIPs": ["192.0.2.28"],
                        "suspiciousHosts": []
                    }
                }
            })
        },
        "storageHealth": demo_storage_health(is_nat, REMOTE_HISTORY_DEFAULT_RETENTION_DAYS),
        "rttMs": if is_main { 46 } else { 118 }
    })
}

pub fn demo_storage_health(is_nat: bool, retention_days: u32) -> Value {
    let now = now_epoch_sec();
    let sample_count = (retention_days as u64).min(7) * 240;
    let metrics_bytes = sample_count * 78;
    let ledger_bytes = 6_420u64;
    json!({
        "schemaVersion": REMOTE_LEDGER_SCHEMA_VERSION,
        "ledgerInstalled": true,
        "ledgerActive": true,
        "updatedAt": now.saturating_sub(12),
        "staleSec": 12,
        "usedBytes": metrics_bytes + ledger_bytes,
        "metricsBytes": metrics_bytes,
        "ledgerBytes": ledger_bytes,
        "maxBytes": REMOTE_HISTORY_MAX_BYTES,
        "retentionDays": retention_days,
        "sampleCount": sample_count,
        "oldestTs": now.saturating_sub(u64::from(retention_days) * 86_400),
        "newestTs": now.saturating_sub(12),
        "diskFreeBytes": if is_nat { 2_400_000_000u64 } else { 18_600_000_000u64 },
        "diskTotalBytes": if is_nat { 4_000_000_000u64 } else { 42_000_000_000u64 },
        "diskUsedPct": if is_nat { 40.0 } else { 24.5 },
        "guardStatus": "ok",
        "guardMessage": "VPS 硬盘时序与防共用守护运行正常",
        "problems": [],
        "lastPruneAt": now.saturating_sub(1800)
    })
}

pub fn demo_metrics_history(node_id: &str, hours: u32) -> Value {
    let now = now_epoch_sec();
    let is_main = node_id == MAIN_VPS_NODE_ID;
    let step_sec: u64 = if hours <= 1 {
        60
    } else if hours <= 6 {
        300
    } else if hours <= 24 {
        600
    } else {
        1800
    };
    let total_points = ((u64::from(hours) * 3600) / step_sec).clamp(12, 180) as usize;
    let mut samples = Vec::with_capacity(total_points);
    for idx in 0..total_points {
        // Leave a realistic brief sampling gap around 1/3 mark when hours >= 6 to demonstrate gap rendering cleanly
        if hours >= 6 && idx >= total_points / 3 && idx < total_points / 3 + 3 {
            continue;
        }
        let ts = now.saturating_sub((total_points - 1 - idx) as u64 * step_sec);
        let phase = idx as f64 * 0.35;
        let cpu_base = if is_main { 14.0 } else { 8.5 };
        let mem_base = if is_main { 24.0 } else { 31.0 };
        let rx_base = if is_main { 3_600_000.0 } else { 1_500_000.0 };
        let tx_base = if is_main { 3_100_000.0 } else { 1_250_000.0 };
        let cpu = ((cpu_base + phase.sin() * 5.2 + (phase * 0.4).cos() * 2.1).clamp(1.0, 95.0) * 10.0).round() / 10.0;
        let mem = ((mem_base + (phase * 0.25).sin() * 2.4).clamp(5.0, 92.0) * 10.0).round() / 10.0;
        let rx = (rx_base * (0.65 + 0.55 * (phase * 0.6).sin().abs())).round() as u64;
        let tx = (tx_base * (0.58 + 0.48 * (phase * 0.5).cos().abs())).round() as u64;
        samples.push(json!({
            "time": ts * 1000,
            "cpu": cpu,
            "mem": mem,
            "disk": if is_main { 24.5 } else { 31.0 },
            "rx": rx,
            "tx": tx
        }));
    }
    json!(samples)
}

pub fn demo_singbox_config(node_id: &str) -> Value {
    json!({
        "installed": true,
        "configPath": DEFAULT_VPS_SINGBOX_CONFIG,
        "version": DEMO_VERSION,
        "antichina": true,
        "backups": ["config.json.bak.20261215_235012", "config.json.bak.20261214_190005"],
        "inbounds": [
            {
                "tag": "vless-reality-in",
                "type": "vless",
                "listenPort": 443,
                "sni": "www.example.com",
                "shortId": "a1b2c3d4",
                "reality": true,
                "usersDetail": [
                    { "name": "Me", "uuid": "11111111-4444-4aaa-8bbb-000000000000", "flow": "xtls-rprx-vision", "enabled": true },
                    { "name": "Alice", "uuid": "11111111-4444-4aaa-8bbb-000000000001", "flow": "xtls-rprx-vision", "enabled": true },
                    { "name": "Bob", "uuid": "11111111-4444-4aaa-8bbb-000000000002", "flow": "xtls-rprx-vision", "enabled": true },
                    { "name": "Carol", "uuid": "11111111-4444-4aaa-8bbb-000000000003", "flow": "xtls-rprx-vision", "enabled": true },
                    { "name": "Dave", "uuid": "11111111-4444-4aaa-8bbb-000000000004", "flow": "xtls-rprx-vision", "enabled": true }
                ]
            },
            {
                "tag": if node_id.starts_with("nat_") { "socks-in-25000" } else { "hy2-in" },
                "type": if node_id.starts_with("nat_") { "socks" } else { "hysteria2" },
                "listenPort": if node_id.starts_with("nat_") { 25000 } else { 8443 },
                "sni": "node.example.com",
                "usersDetail": [
                    { "name": "Alice", "username": "Alice", "password": "demo-password-alpha", "enabled": true }
                ]
            }
        ],
        "routeRules": [
            { "action": "sniff" },
            { "protocol": "quic", "action": "reject" },
            { "domain_suffix": EXPORT_ANTI_LOCATION_DOMAINS, "action": "reject" }
        ]
    })
}

pub fn demo_audit() -> Value {
    let now = now_epoch_sec();
    json!({
        "installed": true,
        "enabled": true,
        "configuredUsers": ["Me", "Alice", "Bob", "Carol", "Dave"],
        "uploadTotal": 14_280_000_000u64,
        "downloadTotal": 68_940_000_000u64,
        "totalActiveConnections": 5,
        "truncated": false,
        "connections": [
            { "id": "c1", "user": "Alice", "host": "ai.example.com", "sourceIP": "192.0.2.15", "destIP": "198.51.100.44", "port": 443, "network": "tcp", "upload": 8_420_000, "download": 42_180_000, "inboundTag": "vless-reality-in" },
            { "id": "c2", "user": "Alice", "host": "api.example.com", "sourceIP": "198.51.100.77", "destIP": "203.0.113.88", "port": 443, "network": "tcp", "upload": 3_120_000, "download": 18_640_000, "inboundTag": "vless-reality-in" },
            { "id": "c4", "user": "Me", "host": "cdn.example.com", "sourceIP": "2001:db8:abcd:12::99", "destIP": "203.0.113.12", "port": 443, "network": "tcp", "upload": 4_120_000, "download": 31_400_000, "inboundTag": "vless-reality-in" },
            { "id": "c5", "user": "Me", "host": "docs.example.com", "sourceIP": "2001:db8:abcd:99::1", "destIP": "203.0.113.14", "port": 443, "network": "tcp", "upload": 2_300_000, "download": 17_500_000, "inboundTag": "vless-reality-in" },
            { "id": "c3", "user": "Bob", "host": "git.example.com", "sourceIP": "192.0.2.28", "destIP": "203.0.113.99", "port": 443, "network": "tcp", "upload": 1_240_000, "download": 9_510_000, "inboundTag": "vless-reality-in" }
        ],
        "userSummary": {
            "Me": {
                "activeConnections": 2,
                "upload": 6_420_000u64,
                "download": 48_900_000u64,
                "sourceIPs": ["2001:db8:abcd:12::99", "2001:db8:abcd:99::1"],
                "suspiciousHosts": []
            },
            "Alice": {
                "activeConnections": 2,
                "upload": 11_540_000u64,
                "download": 60_820_000u64,
                "sourceIPs": ["192.0.2.15", "198.51.100.77"],
                "suspiciousHosts": []
            },
            "Bob": {
                "activeConnections": 1,
                "upload": 1_240_000u64,
                "download": 9_510_000u64,
                "sourceIPs": ["192.0.2.28", "2001:db8:1:2::9"],
                "suspiciousHosts": []
            },
            "Carol": {
                "activeConnections": 0,
                "upload": 0u64,
                "download": 0u64,
                "sourceIPs": [],
                "suspiciousHosts": []
            },
            "Dave": {
                "activeConnections": 0,
                "upload": 0u64,
                "download": 0u64,
                "sourceIPs": [],
                "suspiciousHosts": []
            }
        },
        "ledger": {
            "version": REMOTE_LEDGER_SCHEMA_VERSION,
            "installed": true,
            "active": true,
            "month": "2026-12",
            "updatedAt": now.saturating_sub(10),
            "users": {
                "Me": {
                    "upload": 14_200_000_000u64,
                    "download": 139_800_000_000u64,
                    "todayUp": 620_000_000u64,
                    "todayDown": 6_320_000_000u64,
                    "monthUp": 14_200_000_000u64,
                    "monthDown": 139_800_000_000u64,
                    "peakConcurrentSubnets24h": 2,
                    "lastConcurrentAt": now.saturating_sub(10),
                    "lastConcurrentIps": ["2001:db8:abcd:12::99", "2001:db8:abcd:99::1"],
                    "recentIps": [
                        { "ip": "2001:db8:abcd:12::99", "subnet": "2001:db8:abcd:12::/64", "isIpv6": true, "firstSeen": now.saturating_sub(21600), "lastSeen": now.saturating_sub(10), "hits": 142 },
                        { "ip": "2001:db8:abcd:99::1", "subnet": "2001:db8:abcd:99::/64", "isIpv6": true, "firstSeen": now.saturating_sub(7200), "lastSeen": now.saturating_sub(10), "hits": 58 }
                    ]
                },
                "Alice": {
                    "upload": 12_500_000_000u64,
                    "download": 54_800_000_000u64,
                    "todayUp": 1_200_000_000u64,
                    "todayDown": 5_900_000_000u64,
                    "monthUp": 12_500_000_000u64,
                    "monthDown": 54_800_000_000u64,
                    "peakConcurrentSubnets24h": 2,
                    "lastConcurrentAt": now.saturating_sub(10),
                    "lastConcurrentIps": ["192.0.2.15", "198.51.100.77"],
                    "recentIps": [
                        { "ip": "192.0.2.15", "subnet": "192.0.2.0/24", "isIpv6": false, "firstSeen": now.saturating_sub(14400), "lastSeen": now.saturating_sub(10), "hits": 86 },
                        { "ip": "198.51.100.77", "subnet": "198.51.100.0/24", "isIpv6": false, "firstSeen": now.saturating_sub(1800), "lastSeen": now.saturating_sub(10), "hits": 24 }
                    ]
                },
                "Bob": {
                    "upload": 1_780_000_000u64,
                    "download": 14_140_000_000u64,
                    "todayUp": 310_000_000u64,
                    "todayDown": 2_450_000_000u64,
                    "monthUp": 1_780_000_000u64,
                    "monthDown": 14_140_000_000u64,
                    "peakConcurrentSubnets24h": 1,
                    "recentIps": [
                        { "ip": "192.0.2.28", "subnet": "192.0.2.0/24", "isIpv6": false, "firstSeen": now.saturating_sub(28800), "lastSeen": now.saturating_sub(10), "hits": 112 },
                        { "ip": "2001:db8:1:2::9", "subnet": "2001:db8:1:2::/64", "isIpv6": true, "firstSeen": now.saturating_sub(14400), "lastSeen": now.saturating_sub(10), "hits": 64 }
                    ]
                },
                "Carol": {
                    "upload": 420_000_000u64,
                    "download": 3_180_000_000u64,
                    "todayUp": 95_000_000u64,
                    "todayDown": 740_000_000u64,
                    "monthUp": 420_000_000u64,
                    "monthDown": 3_180_000_000u64,
                    "peakConcurrentSubnets24h": 1,
                    "recentIps": [
                        { "ip": "192.0.2.41", "subnet": "192.0.2.0/24", "isIpv6": false, "firstSeen": now.saturating_sub(18000), "lastSeen": now.saturating_sub(10800), "hits": 19 },
                        { "ip": "203.0.113.62", "subnet": "203.0.113.0/24", "isIpv6": false, "firstSeen": now.saturating_sub(5400), "lastSeen": now.saturating_sub(2400), "hits": 14 }
                    ]
                },
                "Dave": {
                    "upload": 18_000_000u64,
                    "download": 174_000_000u64,
                    "todayUp": 0u64,
                    "todayDown": 0u64,
                    "monthUp": 18_000_000u64,
                    "monthDown": 174_000_000u64,
                    "peakConcurrentSubnets24h": 0,
                    "recentIps": []
                }
            }
        },
        "storageHealth": demo_storage_health(false, REMOTE_HISTORY_DEFAULT_RETENTION_DAYS)
    })
}

pub fn demo_mihomo_status() -> Value {
    json!({
        "online": true,
        "version": "Mihomo Meta v1.19.34 (Demo)",
        "mode": "rule",
        "mixedPort": 7890,
        "uploadTotal": 4_120_000_000u64,
        "downloadTotal": 28_600_000_000u64,
        "groups": [
            {
                "name": "落地出口",
                "type": "Selector",
                "now": "落地-US-Home-WG(直连)",
                "all": [
                    { "name": "落地-US-Home-WG(直连)", "type": "VLESS", "delay": 118 },
                    { "name": "落地-JP-SoftBank-NAT(链式)", "type": "Socks5", "delay": 64 }
                ]
            },
            {
                "name": "前置代理",
                "type": "Selector",
                "now": "前置-Tokyo-Front-VPS",
                "all": [
                    { "name": "前置-Tokyo-Front-VPS", "type": "VLESS", "delay": 42 },
                    { "name": "香港 IPLC 01", "type": "Shadowsocks", "delay": 29 },
                    { "name": "日本 东京 02", "type": "Trojan", "delay": 51 }
                ]
            }
        ],
        "connections": [
            { "id": "m1", "process": "Antigravity.exe", "host": "ai.example.com", "rule": "DOMAIN-SUFFIX", "chains": ["🤖 AI 服务", "落地出口"], "upload": 420_000, "download": 2_840_000 }
        ]
    })
}

pub fn demo_nat_exits() -> Value {
    json!({
        "current": "jp",
        "exits": [
            { "code": "jp", "label": "日本 SoftBank 家宽", "latencyMs": 48, "active": true },
            { "code": "hk", "label": "香港 HKT 商宽", "latencyMs": 32, "active": false },
            { "code": "us", "label": "美国 AT&T 原生", "latencyMs": 136, "active": false },
            { "code": "sg", "label": "新加坡 ViewQwest", "latencyMs": 68, "active": false }
        ]
    })
}
