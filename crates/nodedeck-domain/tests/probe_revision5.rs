use nodedeck_domain::constants::{PROBE_HEAT_SLOT_COUNT, PROBE_MONTHLY_BUDGET_BYTES};
use nodedeck_domain::demo_data::demo_probe_policy;
use nodedeck_domain::model::{AppConfig, Carrier, ProbePolicy, ProbeProto, ProbeTarget};
use nodedeck_domain::probe_policy::{
    estimate_policy_monthly_probe_bytes, resolve_comparison_targets, validate_probe_policy,
};
use nodedeck_domain::telemetry_agg::{
    aggregate_probes, bucket_spec, AttemptOutcome, DataSource, ProbeAttempt, ProbeFrame, WindowId,
};

fn attempt(t_ms: u64, seq: u64, proto: ProbeProto, interval_ms: u64) -> ProbeAttempt {
    ProbeAttempt {
        carrier: Carrier::Ct,
        t_ms,
        seq,
        carrier_seq: Some(seq),
        session_epoch: Some("sandbox".into()),
        outcome: AttemptOutcome::Ok,
        rtt_us: Some(if proto == ProbeProto::Icmp {
            10_000
        } else {
            30_000
        }),
        target_version: "r1".into(),
        endpoint_epoch: "e1".into(),
        effective_proto: proto,
        family: "v4".into(),
        interval_ms,
        precision_ms: Some(0.1),
        is_trial: false,
    }
}
fn frame(rows: &[ProbeAttempt]) -> ProbeFrame {
    frame_for(rows, &ProbePolicy::default())
}
fn frame_for(rows: &[ProbeAttempt], policy: &ProbePolicy) -> ProbeFrame {
    let spec = bucket_spec(WindowId::M15, 1_800_000_900_000);
    aggregate_probes(
        rows,
        &[],
        &spec,
        policy,
        "demo",
        "binding",
        "req",
        "frame",
        500,
        DataSource::Remote,
        &[],
        None,
        false,
        vec![],
        None,
    )
}
#[test]
fn scheduled_round_coverage_and_real_gaps() {
    let spec = bucket_spec(WindowId::M15, 1_800_000_900_000);
    for interval in [60_000, 240_000] {
        let rows: Vec<_> = (0..)
            .map(|i| {
                attempt(
                    spec.start_ms + i * interval,
                    i + 1,
                    ProbeProto::Icmp,
                    interval,
                )
            })
            .take_while(|a| a.t_ms < spec.as_of_ms)
            .collect();
        let output = frame(&rows);
        assert_eq!(output.carriers.ct.coverage_pct, Some(100.0));
        assert!(output.meta.gaps.is_empty());
        assert_eq!(output.heat_slots.ct.len(), PROBE_HEAT_SLOT_COUNT);
        assert_eq!(
            output.heat_slots.ct.iter().map(|s| s.sent).sum::<u32>(),
            rows.len() as u32
        );
        let missing: Vec<_> = rows
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != 1)
            .map(|(_, row)| row.clone())
            .collect();
        let interrupted = frame(&missing);
        if rows.len() > 3 {
            assert!(!interrupted.meta.gaps.is_empty());
        }
        assert!(interrupted.carriers.ct.coverage_pct.unwrap() < 100.0);
    }
}
#[test]
fn cadence_changes_and_legacy_slot_jitter_keep_continuous_coverage() {
    let start = bucket_spec(WindowId::M15, 1_800_000_900_000).start_ms;
    let times = [0, 240, 480, 540, 630, 690, 750, 810, 870];
    let rows: Vec<_> = times
        .into_iter()
        .enumerate()
        .map(|(i, seconds)| {
            let interval = if i < 3 { 240_000 } else { 60_000 };
            attempt(
                start + seconds * 1_000,
                i as u64 + 1,
                ProbeProto::Tcping,
                interval,
            )
        })
        .collect();
    let output = frame(&rows);
    assert!(output.meta.gaps.is_empty());
    assert_eq!(output.carriers.ct.coverage_pct, Some(100.0));
}

#[test]
fn protocols_never_mix_latency_or_jitter() {
    let spec = bucket_spec(WindowId::M15, 1_800_000_900_000);
    let mut rows = Vec::new();
    for i in 0..10 {
        rows.push(attempt(
            spec.start_ms + i * 60_000,
            i + 1,
            ProbeProto::Icmp,
            60_000,
        ));
        rows.push(attempt(
            spec.start_ms + i * 60_000,
            i + 1,
            ProbeProto::Tcping,
            60_000,
        ));
    }
    let mut policy = demo_probe_policy();
    policy.dual_protocol = true;
    rows.push(attempt(
        spec.start_ms + 11 * 60_000,
        12,
        ProbeProto::Icmp,
        60_000,
    ));
    let output = frame_for(&rows, &policy);
    assert_eq!(
        output.carriers.ct.sample.as_ref().unwrap().effective_proto,
        ProbeProto::Tcping
    );
    assert!(output.meta.gaps.is_empty());
    assert_eq!(output.protocols["icmp"].gaps.len(), 1);
    assert!(output.protocols["tcping"].gaps.is_empty());
    assert_eq!(output.protocols.len(), 2);
    assert_eq!(
        output.protocols["icmp"]
            .carriers
            .ct
            .sample
            .as_ref()
            .unwrap()
            .rtt_avg,
        Some(10.0)
    );
    assert_eq!(
        output.protocols["tcping"]
            .carriers
            .ct
            .sample
            .as_ref()
            .unwrap()
            .rtt_avg,
        Some(30.0)
    );
    assert_eq!(
        output.protocols["icmp"]
            .carriers
            .ct
            .sample
            .as_ref()
            .unwrap()
            .jitter_ms,
        Some(0.0)
    );
}
#[test]
fn dual_targets_validate_and_share_budget() {
    let mut policy = demo_probe_policy();
    assert!(!policy.dual_protocol);
    assert_eq!(resolve_comparison_targets(&policy, "demo").ct, None);
    policy.dual_protocol = true;
    assert!(validate_probe_policy(&policy, &["demo".into()], true).is_err());
    for carrier in Carrier::ALL {
        *policy.comparison_targets.get_mut(carrier) = Some(ProbeTarget {
            host: "192.0.2.99".into(),
            proto: ProbeProto::Icmp,
            port: None,
            timeout_ms: 1000,
        });
    }
    assert!(validate_probe_policy(&policy, &["demo".into()], true).is_ok());
    assert!(estimate_policy_monthly_probe_bytes(&policy, "demo") < PROBE_MONTHLY_BUDGET_BYTES);
    let old: AppConfig = serde_json::from_str("{}").unwrap();
    assert_eq!(old.ui_fleet_view, "cards");
    assert!(!old.probe_policy.dual_protocol);
}

#[test]
fn mixed_single_protocol_carriers_remain_visible() {
    let spec = bucket_spec(WindowId::M15, 1_800_000_900_000);
    let ct = attempt(spec.start_ms, 1, ProbeProto::Icmp, 60_000);
    let mut cu = attempt(spec.start_ms, 1, ProbeProto::Tcping, 240_000);
    cu.carrier = Carrier::Cu;
    let output = frame(&[ct, cu]);
    assert!(output.protocols.is_empty());
    assert_eq!(
        output.carriers.ct.sample.unwrap().effective_proto,
        ProbeProto::Icmp
    );
    assert_eq!(
        output.carriers.cu.sample.unwrap().effective_proto,
        ProbeProto::Tcping
    );
}
