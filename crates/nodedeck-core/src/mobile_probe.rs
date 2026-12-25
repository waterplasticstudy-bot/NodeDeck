//! 从 NodeDeck 已有遥测缓存生成手机只读探针快照。
//!
//! 只读桌面端缓存。VPS 直接读取 v3 遥测，电脑离线时也不依赖此模块。

use crate::telemetry_store::{CachedNodeTelemetry, TelemetryCacheSnapshot, TelemetrySample};
use nodedeck_domain::mobile_probe::{
    MobileProbeBot, MobileProbeBotProcessState, MobileProbeCheck, MobileProbeCheckState,
    MobileProbeDns, MobileProbeEgressState, MobileProbeHost, MobileProbePath, MobileProbeRole,
    MobileProbeSnapshot, MobileProbeSource, MobileProbeState, MOBILE_PROBE_SCHEMA_VERSION,
};
use nodedeck_domain::model::{Carrier, CoreError, Tri};
use nodedeck_domain::telemetry_agg::{FleetCarrierPill, FleetPill};
use serde_json::{Map, Value};

const MBPS: f64 = 1_000_000.0;

/// Build a public phone-probe payload from a cached, already sanitized NodeDeck frame.
///
/// The caller supplies the stable source/role mapping. No node id or host name is included
/// in the returned payload, which keeps the Worker contract independent of local inventory.
pub fn snapshot_from_cache(
    source: MobileProbeSource,
    role: MobileProbeRole,
    node_id: &str,
    cache: &TelemetryCacheSnapshot,
    now_ms: u64,
    bot: Option<MobileProbeBot>,
) -> Result<MobileProbeSnapshot, CoreError> {
    let node = cache
        .nodes
        .get(node_id)
        .ok_or_else(|| CoreError::new("NO_TELEMETRY", "未找到该节点的遥测缓存", None))?;
    snapshot_from_node(source, role, node, now_ms, bot)
}

pub fn snapshot_from_node(
    source: MobileProbeSource,
    role: MobileProbeRole,
    node: &CachedNodeTelemetry,
    now_ms: u64,
    bot: Option<MobileProbeBot>,
) -> Result<MobileProbeSnapshot, CoreError> {
    let latest = latest_sample(&node.samples);
    // A cache write or a fresh aggregation pass cannot renew an older observation.
    let probe_at = node.probe_summary.as_ref().and_then(|summary| {
        Carrier::ALL
            .into_iter()
            .filter_map(|id| summary.carriers.get(id).last_at_ms)
            .max()
    });
    let observed_at_ms = latest.map(|sample| sample.time).max(probe_at).unwrap_or(0);
    if observed_at_ms == 0 {
        return Err(CoreError::new(
            "NO_TELEMETRY",
            "该节点还没有有效遥测样本",
            None,
        ));
    }

    let host = host_from_node(node, latest);
    let path = path_from_overview(node.overview.as_ref());
    let dns = dns_from_overview(node.overview.as_ref());
    let carriers = node
        .probe_summary
        .as_ref()
        .map(carriers_from_summary)
        .unwrap_or_default();
    let stale = now_ms.saturating_sub(observed_at_ms)
        > nodedeck_domain::mobile_probe::MOBILE_PROBE_STALE_AFTER_MS;
    let health = if stale {
        MobileProbeState::Stale
    } else if node.last_error_at_ms.is_some_and(|at| at >= observed_at_ms) {
        MobileProbeState::Degraded
    } else {
        MobileProbeState::Ok
    };
    let outlet = (source == MobileProbeSource::Exit).then(|| {
        nodedeck_domain::mobile_probe::MobileProbeOutlet {
            state: MobileProbeState::Unknown,
            last_verified_at_ms: None,
            ipv4_only: read_bool(node.overview.as_ref(), &["ipv4Only", "ipv4_only"]),
            dns: dns.clone(),
        }
    });
    let snapshot = MobileProbeSnapshot {
        schema_version: MOBILE_PROBE_SCHEMA_VERSION,
        source,
        role,
        observed_at_ms,
        health,
        host,
        path,
        carriers,
        dns,
        bot,
        outlet,
    };
    snapshot.validate(now_ms).map_err(|error| {
        CoreError::new(
            "MOBILE_PROBE_INVALID",
            "遥测无法转换为手机探针快照",
            Some(error),
        )
    })?;
    Ok(snapshot)
}

/// Convert the internal millisecond-based model to the JSON contract accepted by
/// `mobile-probe/agent/report_snapshot.py` and the Worker.
///
/// The desktop model deliberately uses fixed carrier slots and numeric timestamps.
/// The public upload contract uses an array of carrier rows and ISO timestamps. Keeping
/// this conversion explicit prevents a direct `serde_json::to_string` call from leaking
/// internal fields or producing a payload the Worker would reject.
pub fn snapshot_to_worker_payload(snapshot: &MobileProbeSnapshot) -> Result<Value, CoreError> {
    snapshot
        .validate(snapshot.observed_at_ms)
        .map_err(CoreError::validation)?;
    let observed_at = utc_iso_millis(snapshot.observed_at_ms).ok_or_else(|| {
        CoreError::new(
            "MOBILE_PROBE_INVALID",
            "遥测时间无法转换为 UTC 时间戳",
            None,
        )
    })?;

    let mut payload = Map::new();
    payload.insert("schemaVersion".into(), Value::from(snapshot.schema_version));
    payload.insert("observedAt".into(), Value::String(observed_at));
    payload.insert(
        "health".into(),
        Value::String(worker_health(snapshot.health).into()),
    );

    let mut host = Map::new();
    add_number(&mut host, "cpuPct", snapshot.host.cpu_pct);
    add_number(&mut host, "memoryPct", snapshot.host.memory_pct);
    add_number(&mut host, "diskPct", snapshot.host.disk_pct);
    add_number(&mut host, "rxMbps", snapshot.host.rx_mbps);
    add_number(&mut host, "txMbps", snapshot.host.tx_mbps);
    add_number(&mut host, "tcpRetransmitPct", snapshot.host.tcp_retrans_pct);
    if !host.is_empty() {
        payload.insert("host".into(), Value::Object(host));
        if let Some(iso) = snapshot.host.measured_at_ms.and_then(utc_iso_millis) {
            payload.insert("measuredAt".into(), serde_json::json!({ "host": iso }));
        }
    }

    let mut path = Map::new();
    add_check(&mut path, "tcp443", &snapshot.path.tcp443);
    add_check(&mut path, "proxy204", &snapshot.path.proxy204);
    add_check(&mut path, "ipv4", &snapshot.path.ipv4);
    add_check(&mut path, "ipv6", &snapshot.path.ipv6);
    path.insert(
        "egress".into(),
        Value::String(worker_egress(snapshot.path.egress).into()),
    );
    payload.insert("path".into(), Value::Object(path));

    let carriers: Vec<_> = [
        ("telecom", &snapshot.carriers.ct),
        ("unicom", &snapshot.carriers.cu),
        ("mobile", &snapshot.carriers.cm),
    ]
    .into_iter()
    .filter(|(_, row)| row.tested > 0)
    .map(|(id, row)| carrier_payload(id, row))
    .collect();
    if !carriers.is_empty() {
        payload.insert("carriers".into(), Value::Array(carriers));
    }

    payload.insert("dns".into(), dns_payload(&snapshot.dns));
    if let Some(bot) = snapshot.bot.as_ref() {
        let mut value = Map::new();
        value.insert(
            "process".into(),
            Value::String(worker_bot_process(bot.process).into()),
        );
        if let Some(last_poll_at_ms) = bot.last_poll_at_ms {
            if let Some(timestamp) = utc_iso_millis(last_poll_at_ms) {
                value.insert("lastPollAt".into(), Value::String(timestamp));
            }
        }
        if let Some(last_poll_ok) = bot.last_poll_ok {
            value.insert("lastPollOk".into(), Value::Bool(last_poll_ok));
        }
        if let Some(restart_count) = bot.restart_count {
            value.insert("restartCount".into(), Value::from(restart_count));
        }
        payload.insert("bot".into(), Value::Object(value));
    }
    if let Some(outlet) = snapshot.outlet.as_ref() {
        let mut value = Map::new();
        value.insert(
            "state".into(),
            Value::String(worker_health(outlet.state).into()),
        );
        if let Some(last_verified_at_ms) = outlet.last_verified_at_ms {
            if let Some(timestamp) = utc_iso_millis(last_verified_at_ms) {
                value.insert("lastVerifiedAt".into(), Value::String(timestamp));
            }
        }
        if let Some(ipv4_only) = outlet.ipv4_only {
            value.insert("ipv4Only".into(), Value::Bool(ipv4_only));
        }
        value.insert("dns".into(), dns_payload(&outlet.dns));
        payload.insert("outlet".into(), Value::Object(value));
    }

    Ok(Value::Object(payload))
}

fn add_number(map: &mut Map<String, Value>, key: &str, value: Option<f64>) {
    if let Some(value) = value.filter(|value| value.is_finite()) {
        if let Some(value) = serde_json::Number::from_f64(value) {
            map.insert(key.into(), Value::Number(value));
        }
    }
}

fn add_check(map: &mut Map<String, Value>, key: &str, check: &MobileProbeCheck) {
    let mut value = Map::new();
    match check.state {
        MobileProbeCheckState::Ok => {
            value.insert("ok".into(), Value::Bool(true));
        }
        MobileProbeCheckState::Failed => {
            value.insert("ok".into(), Value::Bool(false));
        }
        MobileProbeCheckState::Unknown => {}
    }
    add_number(&mut value, "latencyMs", check.latency_ms);
    if !value.is_empty() {
        map.insert(key.into(), Value::Object(value));
    }
}

fn carrier_payload(id: &str, carrier: &nodedeck_domain::mobile_probe::MobileProbeCarrier) -> Value {
    let mut value = Map::new();
    value.insert("id".into(), Value::String(id.into()));
    value.insert("success".into(), Value::from(carrier.success));
    value.insert("tested".into(), Value::from(carrier.tested));
    for (key, at) in [
        ("lastAt", carrier.last_at_ms),
        ("lastSuccessAt", carrier.last_success_at_ms),
    ] {
        if let Some(iso) = at.and_then(utc_iso_millis) {
            value.insert(key.into(), Value::String(iso));
        }
    }
    add_number(&mut value, "rttAvgMs", carrier.rtt_avg_ms);
    add_number(&mut value, "p95Ms", carrier.p95_ms);
    add_number(&mut value, "jitterMs", carrier.jitter_ms);
    Value::Object(value)
}

fn dns_payload(dns: &MobileProbeDns) -> Value {
    let mut value = Map::new();
    value.insert(
        "dot".into(),
        Value::String(worker_check_state(dns.dot).into()),
    );
    value.insert(
        "doh".into(),
        Value::String(worker_check_state(dns.doh).into()),
    );
    value.insert(
        "failover".into(),
        Value::String(worker_check_state(dns.failover).into()),
    );
    Value::Object(value)
}

fn worker_health(state: MobileProbeState) -> &'static str {
    match state {
        MobileProbeState::Ok => "ok",
        MobileProbeState::Degraded => "degraded",
        MobileProbeState::Stale | MobileProbeState::Unknown => "unknown",
    }
}

fn worker_check_state(state: MobileProbeCheckState) -> &'static str {
    match state {
        MobileProbeCheckState::Ok => "ok",
        MobileProbeCheckState::Failed => "failed",
        MobileProbeCheckState::Unknown => "unknown",
    }
}

fn worker_egress(state: MobileProbeEgressState) -> &'static str {
    match state {
        MobileProbeEgressState::Match => "match",
        MobileProbeEgressState::Mismatch => "mismatch",
        MobileProbeEgressState::Unverified => "unverified",
    }
}

fn worker_bot_process(state: MobileProbeBotProcessState) -> &'static str {
    match state {
        MobileProbeBotProcessState::Running => "running",
        MobileProbeBotProcessState::Stopped => "stopped",
        MobileProbeBotProcessState::Unknown => "unknown",
    }
}

fn utc_iso_millis(milliseconds: u64) -> Option<String> {
    let seconds = milliseconds / 1_000;
    let millis = milliseconds % 1_000;
    let days = seconds / 86_400;
    let days = i64::try_from(days).ok()?;
    let seconds_of_day = seconds % 86_400;
    let hour = seconds_of_day / 3_600;
    let minute = (seconds_of_day % 3_600) / 60;
    let second = seconds_of_day % 60;
    let (year, month, day) = civil_from_days(days);
    if !(0..=9_999).contains(&year) {
        return None;
    }
    Some(format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z"
    ))
}

// Howard Hinnant's proleptic Gregorian conversion, with days relative to 1970-01-01.
fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if month <= 2 { 1 } else { 0 };
    (year, month as u32, day as u32)
}

fn latest_sample(samples: &[TelemetrySample]) -> Option<&TelemetrySample> {
    samples.iter().max_by_key(|sample| sample.time)
}

fn rate_mbps(bytes_per_second: u64) -> f64 {
    bytes_per_second as f64 * 8.0 / MBPS
}

fn host_from_node(node: &CachedNodeTelemetry, latest: Option<&TelemetrySample>) -> MobileProbeHost {
    let overview = node.overview.as_ref();
    MobileProbeHost {
        measured_at_ms: latest.map(|sample| sample.time),
        cpu_pct: latest
            .and_then(|sample| sample.cpu)
            .or_else(|| read_number(overview, &["cpuPct", "cpuPercent", "cpu"])),
        memory_pct: latest
            .and_then(|sample| sample.mem)
            .or_else(|| read_number(overview, &["memoryPct", "memoryPercent", "memPct"])),
        disk_pct: latest
            .and_then(|sample| sample.disk)
            .or_else(|| read_number(overview, &["diskPct", "diskPercent"])),
        rx_mbps: latest.and_then(|s| s.rx).map(rate_mbps),
        tx_mbps: latest.and_then(|s| s.tx).map(rate_mbps),
        tcp_retrans_pct: node
            .probe_summary
            .as_ref()
            .filter(|summary| !summary.stale)
            .and_then(|summary| summary.tcp_retrans_pct)
            .or_else(|| read_number(overview, &["tcpRetransPct", "tcp_retrans_pct"])),
    }
}

fn carrier_from_pill(pill: &FleetCarrierPill) -> nodedeck_domain::mobile_probe::MobileProbeCarrier {
    nodedeck_domain::mobile_probe::MobileProbeCarrier {
        success: pill.recv,
        tested: pill.sent,
        last_at_ms: pill.last_at_ms,
        last_success_at_ms: pill.last_success_at_ms,
        rtt_avg_ms: pill.rtt_avg,
        p95_ms: None,
        jitter_ms: pill.jitter_ms,
    }
}

fn carriers_from_summary(
    summary: &FleetPill,
) -> Tri<nodedeck_domain::mobile_probe::MobileProbeCarrier> {
    Tri {
        ct: carrier_from_pill(summary.carriers.get(Carrier::Ct)),
        cu: carrier_from_pill(summary.carriers.get(Carrier::Cu)),
        cm: carrier_from_pill(summary.carriers.get(Carrier::Cm)),
    }
}

fn path_from_overview(overview: Option<&Value>) -> MobileProbePath {
    MobileProbePath {
        tcp443: check_from_overview(overview, &["tcp443Ok", "tcp443", "tcpConnectOk"]),
        proxy204: check_from_overview(overview, &["proxy204Ok", "http204Ok", "relayHealthOk"]),
        egress: egress_from_overview(overview),
        ipv4: check_from_overview(overview, &["ipv4Ok", "ipv4"]),
        ipv6: check_from_overview(overview, &["ipv6Ok", "ipv6"]),
    }
}

fn dns_from_overview(overview: Option<&Value>) -> MobileProbeDns {
    MobileProbeDns {
        dot: check_state(read_string(overview, &["dot", "dotStatus", "dnsDot"])),
        doh: check_state(read_string(overview, &["doh", "dohStatus", "dnsDoh"])),
        failover: check_state(read_string(overview, &["dnsFailover", "failover"])),
    }
}

fn check_from_overview(overview: Option<&Value>, keys: &[&str]) -> MobileProbeCheck {
    MobileProbeCheck {
        state: read_bool(overview, keys)
            .map(|ok| {
                if ok {
                    MobileProbeCheckState::Ok
                } else {
                    MobileProbeCheckState::Failed
                }
            })
            .unwrap_or(MobileProbeCheckState::Unknown),
        // A generic desktop or SSH RTT is not a path measurement.
        latency_ms: None,
    }
}

fn egress_from_overview(overview: Option<&Value>) -> MobileProbeEgressState {
    match read_string(overview, &["egressMatch", "exitMatch", "outletState"])
        .as_deref()
        .map(|value| value.to_ascii_lowercase())
        .as_deref()
    {
        Some("match") | Some("matched") | Some("ok") => MobileProbeEgressState::Match,
        Some("mismatch") | Some("different") | Some("failed") => MobileProbeEgressState::Mismatch,
        _ => MobileProbeEgressState::Unverified,
    }
}

fn check_state(value: Option<String>) -> MobileProbeCheckState {
    match value
        .as_deref()
        .map(|value| value.to_ascii_lowercase())
        .as_deref()
    {
        Some("ok") | Some("ready") | Some("success") => MobileProbeCheckState::Ok,
        Some("failed") | Some("error") | Some("down") => MobileProbeCheckState::Failed,
        _ => MobileProbeCheckState::Unknown,
    }
}

fn read_bool(value: Option<&Value>, keys: &[&str]) -> Option<bool> {
    find_value(value?, keys).and_then(Value::as_bool)
}

fn read_number(value: Option<&Value>, keys: &[&str]) -> Option<f64> {
    find_value(value?, keys).and_then(Value::as_f64)
}

fn read_string(value: Option<&Value>, keys: &[&str]) -> Option<String> {
    find_value(value?, keys)
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn find_value<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|key| value.get(*key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nodedeck_domain::mobile_probe::{MobileProbeRole, MobileProbeSource};
    use std::collections::BTreeMap;

    fn node() -> CachedNodeTelemetry {
        let first = TelemetrySample {
            time: 1_000,
            cpu: Some(10.0),
            rx: Some(1_000_000),
            tx: Some(2_000_000),
            ..Default::default()
        };
        let mut second = first.clone();
        second.time = 11_000;
        second.cpu = Some(20.0);
        second.rx = Some(2_000_000);
        second.tx = Some(3_000_000);
        CachedNodeTelemetry {
            node_id: "node".into(),
            updated_at_ms: 11_000,
            overview: Some(serde_json::json!({
                "tcp443Ok": true,
                "proxy204Ok": true,
                "egressMatch": "match",
                "dotStatus": "ok",
            })),
            samples: vec![first, second],
            ..Default::default()
        }
    }

    #[test]
    fn builds_a_redacted_snapshot_and_rates() {
        let mut cache = TelemetryCacheSnapshot::default();
        cache.nodes.insert("node".into(), node());
        let snapshot = snapshot_from_cache(
            MobileProbeSource::EntryA,
            MobileProbeRole::Internet,
            "node",
            &cache,
            11_000,
            None,
        )
        .expect("snapshot");
        assert_eq!(snapshot.host.cpu_pct, Some(20.0));
        assert_eq!(snapshot.host.rx_mbps, Some(16.0));
        assert_eq!(snapshot.host.tx_mbps, Some(24.0));
        assert_eq!(snapshot.carriers.ct.success, 0);
        assert_eq!(snapshot.path.proxy204.state, MobileProbeCheckState::Ok);
        assert_eq!(snapshot.dns.dot, MobileProbeCheckState::Ok);
        let json = serde_json::to_string(&snapshot).expect("json");
        assert!(!json.contains("hidden"));
        assert!(!json.contains("node"));
    }

    #[test]
    fn old_cache_is_marked_stale_and_bad_source_is_rejected() {
        let mut old = node();
        old.updated_at_ms = 400_000; // Unrelated audit write.
        let mut cache = TelemetryCacheSnapshot {
            nodes: BTreeMap::from([("node".into(), old)]),
            ..Default::default()
        };
        let snapshot = snapshot_from_cache(
            MobileProbeSource::EntryA,
            MobileProbeRole::Internet,
            "node",
            &cache,
            11_000 + nodedeck_domain::mobile_probe::MOBILE_PROBE_STALE_AFTER_MS + 1,
            None,
        )
        .expect("snapshot");
        assert_eq!(snapshot.health, MobileProbeState::Stale);
        assert_eq!(snapshot.observed_at_ms, 11_000);
        cache.nodes.clear();
        assert!(snapshot_from_cache(
            MobileProbeSource::EntryA,
            MobileProbeRole::Internet,
            "node",
            &cache,
            11_000,
            None,
        )
        .is_err());
    }

    #[test]
    fn worker_payload_uses_external_iso_and_array_shapes() {
        let mut snapshot = snapshot_from_node(
            MobileProbeSource::EntryA,
            MobileProbeRole::Internet,
            &node(),
            11_000,
            None,
        )
        .expect("snapshot");
        snapshot.path.ipv4.state = MobileProbeCheckState::Ok;
        snapshot.carriers.ct.tested = 1;
        snapshot.carriers.ct.success = 1;
        snapshot.carriers.ct.rtt_avg_ms = Some(12.5);
        let payload = snapshot_to_worker_payload(&snapshot).expect("worker payload");
        assert_eq!(payload["observedAt"], "1970-01-01T00:00:11.000Z");
        assert_eq!(payload["path"]["ipv4"]["ok"], true);
        assert_eq!(payload["carriers"][0]["id"], "telecom");
        assert_eq!(payload["carriers"][0]["rttAvgMs"], 12.5);
        assert!(!payload.to_string().contains("observedAtMs"));
        assert!(!payload.to_string().contains("node"));
    }

    #[test]
    fn worker_payload_maps_stale_and_bot_without_internal_enum_names() {
        let snapshot = snapshot_from_node(
            MobileProbeSource::EntryB,
            MobileProbeRole::DownloadBot,
            &node(),
            11_000,
            Some(MobileProbeBot {
                process: MobileProbeBotProcessState::Running,
                last_poll_at_ms: Some(10_000),
                last_poll_ok: Some(true),
                restart_count: Some(2),
            }),
        )
        .expect("snapshot");
        let mut stale = snapshot;
        stale.health = MobileProbeState::Stale;
        let payload = snapshot_to_worker_payload(&stale).expect("worker payload");
        assert_eq!(payload["health"], "unknown");
        assert_eq!(payload["bot"]["process"], "running");
        assert_eq!(payload["bot"]["lastPollAt"], "1970-01-01T00:00:10.000Z");
        assert_eq!(payload["bot"]["restartCount"], 2);
    }

    #[test]
    fn worker_payload_rejects_wrong_service_and_invalid_metrics() {
        let mut snap = snapshot_from_node(
            MobileProbeSource::EntryA,
            MobileProbeRole::Internet,
            &node(),
            11_000,
            None,
        )
        .unwrap();
        snap.bot = Some(MobileProbeBot::default());
        assert!(snapshot_to_worker_payload(&snap).is_err());
        snap.bot = None;
        snap.host.rx_mbps = Some(100_001.0);
        assert!(snapshot_to_worker_payload(&snap).is_err());
        snap.host.rx_mbps = None;
        snap.carriers.ct.rtt_avg_ms = Some(f64::NAN);
        assert!(snapshot_to_worker_payload(&snap).is_err());
    }

    #[test]
    fn desktop_wire_payload_matches_python_and_worker_fixture() {
        let mut snap = snapshot_from_node(
            MobileProbeSource::EntryB,
            MobileProbeRole::DownloadBot,
            &node(),
            11_000,
            Some(MobileProbeBot {
                process: MobileProbeBotProcessState::Running,
                restart_count: Some(2),
                ..Default::default()
            }),
        )
        .unwrap();
        snap.observed_at_ms = 1_797_984_000_000;
        snap.host.measured_at_ms = Some(snap.observed_at_ms - 30_000);
        snap.path.ipv4.state = MobileProbeCheckState::Ok;
        snap.carriers.ct.tested = 10;
        snap.carriers.ct.success = 9;
        snap.carriers.ct.rtt_avg_ms = Some(12.5);
        snap.carriers.ct.last_at_ms = Some(snap.observed_at_ms);
        let payload = snapshot_to_worker_payload(&snap).unwrap();
        let expected: Value =
            serde_json::from_str(include_str!("../../../mobile-probe/tests/cache.json")).unwrap();
        assert_eq!(payload, expected);
    }
}
