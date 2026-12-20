//! 本机监控快照与历史曲线持久化缓存（与 config.json 物理隔离，重启/离线可即刻回看上次记录）

use crate::config_store::resolve_panel_dir;
use nodedeck_domain::audit_engine::NodeSharingSummary;
use nodedeck_domain::constants::{
    ORPHAN_CACHE_TTL_MS, TELEMETRY_CACHE_FILE_NAME, TELEMETRY_CACHE_VERSION,
    TELEMETRY_FUTURE_TOLERANCE_MS, TELEMETRY_GAP_BREAK_MS, TELEMETRY_LOCAL_MAX_BYTES,
    TELEMETRY_LOCAL_MAX_SAMPLES, TELEMETRY_MERGE_BUCKET_MS, TELEMETRY_MIN_LEGACY_RATE_DELTA_MS,
    TELEMETRY_SLOT_MS, DIRECT_HISTORY_LIMIT, HEALTH_EVENT_LIMIT, WG_HANDSHAKE_WARN_SEC,
    PROBE_LOSS_ALARM_PCT, PROBE_RETRANS_WARN_PCT,
};
use nodedeck_domain::telemetry_agg::{AgentCaps, FleetPill};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static CACHE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static CACHE_GENERATION: AtomicU64 = AtomicU64::new(0);
static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

fn cache_lock() -> &'static Mutex<()> {
    CACHE_LOCK.get_or_init(|| Mutex::new(()))
}

#[cfg(test)]
thread_local! { static TEST_CACHE_PATH: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) }; }

pub fn telemetry_cache_path() -> PathBuf {
    #[cfg(test)]
    if let Some(path) = TEST_CACHE_PATH.with(|path| path.borrow().clone()) {
        return path;
    }
    resolve_panel_dir().join(TELEMETRY_CACHE_FILE_NAME)
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct TelemetrySample {
    pub time: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mem: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disk: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rx: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tx: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket_start: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monotonic_sec: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iface: Option<String>,
    /// Earlier distinct acquisitions contributing to this UTC slot, never nested.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot_points: Option<Vec<TelemetrySample>>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum HealthEventKind {
    Loss,
    Retrans,
    Offline,
    Recovered,
    Handshake,
    MemberRisk,
}

/// Fixed event kinds deliberately omit raw errors, member names, IPs and hostnames.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HealthEvent {
    pub node_id: String,
    pub at_ms: u64,
    pub kind: HealthEventKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectLatencySample {
    pub at_ms: u64,
    pub ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CachedNodeTelemetry {
    pub node_id: String,
    pub updated_at_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audit_updated_at_ms: Option<u64>,
    /// 仅完整成员采样更新，探针、存储维护等写入不能延长在线状态有效期。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub member_sampled_at_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error_at_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overview: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sharing: Option<NodeSharingSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage_health: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub probe_summary: Option<FleetPill>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_caps: Option<AgentCaps>,
    pub samples: Vec<TelemetrySample>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub direct_history: Vec<DirectLatencySample>,
    /// Persist active conditions so identical polls and process restarts do not repeat events.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub active_health_flags: Vec<HealthEventKind>,
}

/// 脱敏裁剪落盘总览快照：剥离原始来源 IP 与敏感域名，仅保留主机指标与聚合计数。
pub fn sanitize_overview_for_cache(overview: &Value) -> Value {
    let mut cleaned = overview.clone();
    if let Some(members) = cleaned
        .get_mut("memberLive")
        .and_then(|ml| ml.get_mut("members"))
        .and_then(Value::as_object_mut)
    {
        for m in members.values_mut() {
            if let Some(obj) = m.as_object_mut() {
                obj.remove("sourceIPs");
                obj.remove("suspiciousHosts");
            }
        }
    }
    cleaned
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct TelemetryCacheSnapshot {
    pub version: u32,
    pub updated_at_ms: u64,
    pub cache_bytes: u64,
    #[serde(default)]
    pub generation: u64,
    pub nodes: BTreeMap<String, CachedNodeTelemetry>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub health_events: Vec<HealthEvent>,
}

pub fn extract_sample_from_overview(overview: &Value, time_ms: u64) -> TelemetrySample {
    let cpu = overview
        .get("cpu")
        .and_then(|v| v.get("percent"))
        .and_then(Value::as_f64)
        .or_else(|| overview.get("cpuPercent").and_then(Value::as_f64))
        .or_else(|| {
            overview
                .get("system")
                .and_then(|s| s.get("cpuPct"))
                .and_then(Value::as_f64)
        });
    let mem = overview
        .get("memory")
        .and_then(|m| m.get("percent"))
        .and_then(Value::as_f64)
        .or_else(|| {
            let sys = overview.get("system")?;
            let total = sys.get("memTotalMB").and_then(Value::as_f64)?;
            let used = sys.get("memUsedMB").and_then(Value::as_f64)?;
            if total > 0.0 {
                Some(((used / total) * 1000.0).round() / 10.0)
            } else {
                None
            }
        });
    let disk = overview
        .get("disk")
        .and_then(|d| d.get("percent"))
        .and_then(Value::as_f64)
        .or_else(|| {
            overview
                .get("system")
                .and_then(|s| s.get("diskPct"))
                .and_then(Value::as_f64)
        });
    let net = overview.get("network");
    let rx = net.and_then(|n| n.get("rxBps")).and_then(Value::as_u64);
    let tx = net.and_then(|n| n.get("txBps")).and_then(Value::as_u64);
    TelemetrySample {
        time: time_ms,
        cpu,
        mem,
        disk,
        rx,
        tx,
        source: Some("local".into()),
        bucket_start: Some(time_ms / TELEMETRY_SLOT_MS * (TELEMETRY_SLOT_MS / 1_000)),
        monotonic_sec: net
            .and_then(|n| n.get("monotonicSec"))
            .or_else(|| overview.get("monotonicSec"))
            .and_then(Value::as_f64),
        agent_epoch: net
            .and_then(|n| n.get("agentEpoch"))
            .or_else(|| overview.get("agentEpoch"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        iface: net
            .and_then(|n| n.get("iface"))
            .or_else(|| overview.get("iface"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        ..Default::default()
    }
}

/// C5: one representative per source and UTC slot. Legacy, unbucketed
/// callers only deduplicate acquisitions within the short RPC retry window.
pub fn merge_samples(
    base: &[TelemetrySample],
    incoming: &[TelemetrySample],
    limit: usize,
) -> Vec<TelemetrySample> {
    let mut combined: Vec<_> = base
        .iter()
        .chain(incoming)
        .filter(|s| s.time > 0)
        .cloned()
        .collect();
    combined.sort_by_key(|s| (s.time, s.seq));
    let mut merged: Vec<TelemetrySample> = Vec::with_capacity(combined.len());
    for mut sample in combined {
        if let Some(previous) = merged.last_mut() {
            let retry = previous.time / TELEMETRY_MERGE_BUCKET_MS
                == sample.time / TELEMETRY_MERGE_BUCKET_MS;
            let same_bucket = match (previous.bucket_start, sample.bucket_start) {
                (Some(a), Some(b)) => a == b,
                _ => retry,
            };
            let same_source = previous.source == sample.source
                && previous.agent_epoch == sample.agent_epoch
                && previous.iface == sample.iface;
            if same_bucket && same_source {
                if sample.seq >= previous.seq {
                    // Keep original sub-samples for n/gap/peak computation. A
                    // concurrent retry cannot add a second observation.
                    let mut points = previous.slot_points.take().unwrap_or_default();
                    if !retry && sample.seq != previous.seq {
                        points.push(previous.clone());
                    }
                    if !points.is_empty() {
                        sample.slot_points = Some(points);
                    }
                    sample.cpu = sample.cpu.or(previous.cpu);
                    sample.mem = sample.mem.or(previous.mem);
                    sample.disk = sample.disk.or(previous.disk);
                    sample.rx = sample.rx.or(previous.rx);
                    sample.tx = sample.tx.or(previous.tx);
                    *previous = sample;
                }
                continue;
            }
        }
        merged.push(sample);
    }
    if merged.len() > limit {
        merged.drain(..merged.len() - limit);
    }
    debug_assert!(merged.windows(2).all(|pair| pair[0].time <= pair[1].time));
    merged
}

fn migrate_samples(samples: &[TelemetrySample], now: u64) -> Vec<TelemetrySample> {
    let mut ordered = samples.to_vec();
    ordered.sort_by_key(|sample| sample.time);
    let mut clean: Vec<TelemetrySample> = Vec::with_capacity(ordered.len());
    for mut sample in ordered {
        if sample.time == 0 || sample.time > now.saturating_add(TELEMETRY_FUTURE_TOLERANCE_MS) {
            continue;
        }
        // B3 copies an earlier CPU/network peak into a later timestamp.
        let copied_peak = sample.cpu.is_some_and(|cpu| cpu >= 99.0)
            && sample
                .rx
                .into_iter()
                .chain(sample.tx)
                .any(|rate| rate >= 1024 * 1024)
            && clean.iter().any(|previous| {
                sample.time.saturating_sub(previous.time) > TELEMETRY_GAP_BREAK_MS
                    && previous.cpu == sample.cpu
                    && previous.rx == sample.rx
                    && previous.tx == sample.tx
            });
        if copied_peak {
            continue;
        }
        if clean.last().is_some_and(|previous| {
            sample.time.saturating_sub(previous.time) < TELEMETRY_MIN_LEGACY_RATE_DELTA_MS
        }) {
            continue;
        }
        sample.seq = Some(clean.len() as u64 + 1);
        sample.source.get_or_insert_with(|| "local".into());
        sample.bucket_start = Some(sample.time / TELEMETRY_SLOT_MS * (TELEMETRY_SLOT_MS / 1_000));
        clean.push(sample);
    }
    merge_samples(&[], &clean, TELEMETRY_LOCAL_MAX_SAMPLES)
}

fn empty_snapshot() -> TelemetryCacheSnapshot {
    TelemetryCacheSnapshot {
        version: TELEMETRY_CACHE_VERSION,
        generation: CACHE_GENERATION.load(Ordering::Acquire),
        ..Default::default()
    }
}

fn read_cache_disk(path: &PathBuf) -> TelemetryCacheSnapshot {
    let Ok(raw) = fs::read(path) else {
        return empty_snapshot();
    };
    let Ok(mut snap) = serde_json::from_slice::<TelemetryCacheSnapshot>(&raw) else {
        let mut backup = path.with_file_name("telemetry_cache.v1.bak");
        if backup.exists() {
            backup = path.with_file_name(format!(
                "telemetry_cache.v1.{}.bak",
                uuid::Uuid::new_v4().simple()
            ));
        }
        if let Err(error) = fs::rename(path, &backup) {
            eprintln!("NodeDeck cache archive failed: {error}");
            return empty_snapshot();
        }
        let mut rebuilt = empty_snapshot();
        if let Err(error) = write_cache_disk(path, &mut rebuilt) {
            eprintln!("NodeDeck cache rebuild failed: {error}");
        }
        return rebuilt;
    };
    CACHE_GENERATION.fetch_max(snap.generation, Ordering::AcqRel);
    snap.generation = CACHE_GENERATION.load(Ordering::Acquire);
    snap.cache_bytes = raw.len() as u64;
    if snap.version < TELEMETRY_CACHE_VERSION {
        let mut dropped = 0;
        let now = now_ms();
        for node in snap.nodes.values_mut() {
            let clean = migrate_samples(&node.samples, now);
            dropped += node.samples.len().saturating_sub(clean.len());
            node.samples = clean;
            node.overview = node.overview.as_ref().map(sanitize_overview_for_cache);
        }
        eprintln!("NodeDeck cache v1 -> v2 migration dropped {dropped} samples");
        if let Err(error) = write_cache_disk(path, &mut snap) {
            eprintln!("NodeDeck cache migration write failed: {error}");
        }
    }
    snap
}

fn write_cache_disk(path: &PathBuf, snap: &mut TelemetryCacheSnapshot) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建缓存目录失败: {e}"))?;
    }
    snap.version = TELEMETRY_CACHE_VERSION;
    snap.updated_at_ms = now_ms();

    if snap.health_events.len() > HEALTH_EVENT_LIMIT {
        snap.health_events.drain(..snap.health_events.len() - HEALTH_EVENT_LIMIT);
    }
    // 严格遵守单节点上限与总文件 4 MB 硬上限，超限时逐级裁剪：最旧采样 -> 全部采样 -> 冷节点快照。
    for node in snap.nodes.values_mut() {
        if node.direct_history.len() > DIRECT_HISTORY_LIMIT {
            node.direct_history.drain(..node.direct_history.len() - DIRECT_HISTORY_LIMIT);
        }
        if node.samples.len() > TELEMETRY_LOCAL_MAX_SAMPLES {
            let drop_n = node.samples.len() - TELEMETRY_LOCAL_MAX_SAMPLES;
            node.samples.drain(0..drop_n);
        }
    }
    let mut body = serde_json::to_string(snap).map_err(|e| format!("序列化缓存失败: {e}"))?;
    while body.len() > TELEMETRY_LOCAL_MAX_BYTES {
        let mut trimmed_any = false;
        if !snap.health_events.is_empty() {
            snap.health_events.drain(..(snap.health_events.len() / 2).max(1));
            trimmed_any = true;
        }
        for node in snap.nodes.values_mut() {
            if !node.direct_history.is_empty() {
                node.direct_history.drain(..(node.direct_history.len() / 2).max(1));
                trimmed_any = true;
            }
            if !node.samples.is_empty() {
                let drop_n = (node.samples.len() / 2).max(1);
                node.samples.drain(0..drop_n);
                trimmed_any = true;
            }
        }
        if !trimmed_any {
            // 若所有采样点已清零仍超限，按更新时间从最冷节点逐出 overview 快照以严守 4 MiB 硬顶
            let coldest_key = snap
                .nodes
                .iter()
                .filter(|(_, n)| n.overview.is_some())
                .min_by_key(|(_, n)| n.updated_at_ms)
                .map(|(k, _)| k.clone());
            if let Some(key) = coldest_key {
                if let Some(entry) = snap.nodes.get_mut(&key) {
                    entry.overview = None;
                    entry.probe_summary = None;
                    trimmed_any = true;
                }
            }
        }
        if !trimmed_any {
            break;
        }
        body = serde_json::to_string(snap).map_err(|e| format!("序列化缓存失败: {e}"))?;
    }
    if body.len() > TELEMETRY_LOCAL_MAX_BYTES {
        return Err("本机监控缓存超出 4 MiB 硬上限且无可裁剪项".into());
    }
    loop {
        snap.cache_bytes = body.len() as u64;
        let updated = serde_json::to_string(snap).map_err(|e| format!("序列化缓存失败: {e}"))?;
        if updated.len() == body.len() {
            body = updated;
            break;
        }
        body = updated;
    }
    if body.len() > TELEMETRY_LOCAL_MAX_BYTES {
        return Err("本机监控缓存超出 4 MiB 硬上限".into());
    }

    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = path.with_extension(format!("json.tmp.{}.{seq}", std::process::id()));
    fs::write(&tmp_path, body.as_bytes()).map_err(|e| format!("写入缓存临时文件失败: {e}"))?;
    let mut last_err = None;
    for attempt in 0..4u32 {
        match fs::rename(&tmp_path, path) {
            Ok(()) => {
                last_err = None;
                break;
            }
            Err(e) => {
                last_err = Some(e);
                std::thread::sleep(Duration::from_millis(10 * u64::from(attempt + 1)));
            }
        }
    }
    if let Some(err) = last_err {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("无法原子替换缓存文件: {err}"));
    }
    Ok(())
}

pub fn cache_generation() -> u64 {
    // Initialize once from the disk header. A poll must not deserialize the
    // entire four-MiB cache just to take a generation ticket.
    static INITIALIZED: OnceLock<()> = OnceLock::new();
    INITIALIZED.get_or_init(|| { load_telemetry_cache(); });
    CACHE_GENERATION.load(Ordering::Acquire)
}

pub fn load_telemetry_cache() -> TelemetryCacheSnapshot {
    let _guard = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    read_cache_disk(&telemetry_cache_path())
}

pub async fn load_telemetry_cache_async() -> TelemetryCacheSnapshot {
    tokio::task::spawn_blocking(load_telemetry_cache)
        .await
        .unwrap_or_default()
}

/// Update one measured condition. Absent measurements leave the previous condition unchanged.
fn observe_health(entry: &mut CachedNodeTelemetry, kind: HealthEventKind, active: Option<bool>, events: &mut Vec<HealthEvent>, ts: u64) {
    let Some(active) = active else { return };
    let was_active = entry.active_health_flags.contains(&kind);
    if active && !was_active {
        entry.active_health_flags.push(kind);
        events.push(HealthEvent { node_id: entry.node_id.clone(), at_ms: ts, kind });
    } else if !active && was_active {
        entry.active_health_flags.retain(|flag| *flag != kind);
    }
}

fn handshake_expired(overview: &Value) -> Option<bool> {
    let wg = overview.get("wgTunnel")?;
    let mut measured = wg.get("handshakeAgeSec").and_then(Value::as_u64)
        .map(|age| age >= WG_HANDSHAKE_WARN_SEC);
    let peers = wg.get("interfaces").and_then(Value::as_array).into_iter().flatten()
        .flat_map(|iface| iface.get("peers").and_then(Value::as_array).into_iter().flatten());
    for peer in peers {
        if peer.get("latestHandshake").and_then(Value::as_u64) == Some(0) {
            return Some(true);
        }
        if let Some(age) = peer.get("handshakeAgeSec").and_then(Value::as_u64) {
            measured = Some(measured.unwrap_or(false) || age >= WG_HANDSHAKE_WARN_SEC);
        }
    }
    measured
}

pub fn get_health_events() -> Vec<HealthEvent> {
    let mut events = load_telemetry_cache().health_events;
    events.reverse();
    events
}

pub fn clear_health_events() -> Result<(), String> {
    let _guard = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = telemetry_cache_path();
    let mut snap = read_cache_disk(&path);
    snap.health_events.clear();
    write_cache_disk(&path, &mut snap)
}

/// Caller records only a successfully verified direct handshake median.
pub fn record_direct_latency(node_id: &str, ms: f64, generation: u64) {
    if !ms.is_finite() || ms < 0.0 { return; }
    let _guard = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = telemetry_cache_path();
    let mut snap = read_cache_disk(&path);
    if snap.generation != generation { return; }
    let entry = snap.nodes.entry(node_id.into()).or_insert_with(|| CachedNodeTelemetry {
        node_id: node_id.into(), ..Default::default()
    });
    let ts = now_ms();
    if entry.direct_history.last().is_none_or(|last| ts >= last.at_ms) {
        entry.direct_history.push(DirectLatencySample { at_ms: ts, ms });
    }
    let _ = write_cache_disk(&path, &mut snap);
}

pub fn record_overview_snapshot(
    node_id: &str,
    overview: &Value,
    sharing: Option<NodeSharingSummary>,
    generation: u64,
) {
    let _guard = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = telemetry_cache_path();
    let mut snap = read_cache_disk(&path);
    if snap.generation != generation {
        return;
    }
    let ts = now_ms();
    let mut sample = extract_sample_from_overview(overview, ts);
    let storage_health = overview.get("storageHealth").cloned();
    let entry = snap
        .nodes
        .entry(node_id.to_string())
        .or_insert_with(|| CachedNodeTelemetry {
            node_id: node_id.to_string(),
            ..Default::default()
        });
    entry.node_id = node_id.to_string();
    entry.updated_at_ms = ts;
    if entry.last_error.is_some() {
        snap.health_events.push(HealthEvent { node_id: node_id.into(), at_ms: ts, kind: HealthEventKind::Recovered });
    }
    observe_health(entry, HealthEventKind::Handshake, handshake_expired(overview), &mut snap.health_events, ts);
    observe_health(entry, HealthEventKind::MemberRisk, sharing.as_ref().map(|value| value.high_risk_members > 0), &mut snap.health_events, ts);
    entry.last_error = None;
    entry.last_error_at_ms = None;
    entry.overview = Some(sanitize_overview_for_cache(overview));
    entry.member_sampled_at_ms = overview["memberLive"]["members"].is_object().then_some(ts);
    if sharing.is_some() {
        entry.sharing = sharing;
    }
    if storage_health.is_some() {
        entry.storage_health = storage_health;
    }
    // Clock rollback cannot rewrite an earlier observation's timestamp.
    if entry
        .samples
        .last()
        .is_none_or(|previous| sample.time >= previous.time)
    {
        sample.seq = Some(
            entry
                .samples
                .iter()
                .filter_map(|point| point.seq)
                .max()
                .unwrap_or(0)
                .saturating_add(1),
        );
        entry.samples = merge_samples(&entry.samples, &[sample], TELEMETRY_LOCAL_MAX_SAMPLES);
    }
    let _ = write_cache_disk(&path, &mut snap);
}

/// 缓存单节点三网探针 Fleet 摘要与能力快照（仅存聚合指标与状态，不落盘目标地址或凭据）。
pub fn record_probe_summary_snapshot(
    node_id: &str,
    pill: Option<FleetPill>,
    caps: Option<AgentCaps>,
    generation: u64,
) {
    let _guard = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = telemetry_cache_path();
    let mut snap = read_cache_disk(&path);
    if snap.generation != generation {
        return;
    }
    let entry = snap
        .nodes
        .entry(node_id.to_string())
        .or_insert_with(|| CachedNodeTelemetry {
            node_id: node_id.to_string(),
            ..Default::default()
        });
    entry.node_id = node_id.to_string();
    entry.updated_at_ms = now_ms();
    if let Some(pill) = pill {
        observe_health(entry, HealthEventKind::Loss, pill.max_loss_pct.map(|value| value >= PROBE_LOSS_ALARM_PCT), &mut snap.health_events, now_ms());
        observe_health(entry, HealthEventKind::Retrans, pill.tcp_retrans_pct.map(|value| value >= PROBE_RETRANS_WARN_PCT), &mut snap.health_events, now_ms());
        entry.probe_summary = Some(pill);
    }
    if caps.is_some() {
        entry.agent_caps = caps;
    }
    let _ = write_cache_disk(&path, &mut snap);
}

pub fn record_overview_error(node_id: &str, error_msg: &str, generation: u64) {
    let _guard = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = telemetry_cache_path();
    let mut snap = read_cache_disk(&path);
    if snap.generation != generation {
        return;
    }
    let ts = now_ms();
    let entry = snap
        .nodes
        .entry(node_id.to_string())
        .or_insert_with(|| CachedNodeTelemetry {
            node_id: node_id.to_string(),
            ..Default::default()
        });
    entry.node_id = node_id.to_string();
    entry.updated_at_ms = ts;
    if entry.last_error.is_none() {
        snap.health_events.push(HealthEvent { node_id: node_id.into(), at_ms: ts, kind: HealthEventKind::Offline });
    }
    entry.last_error = Some(error_msg.to_string());
    entry.last_error_at_ms = Some(ts);
    let _ = write_cache_disk(&path, &mut snap);
}

pub fn record_audit_snapshot(
    node_id: &str,
    sharing: NodeSharingSummary,
    storage_health: Option<Value>,
    generation: u64,
) {
    let _guard = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = telemetry_cache_path();
    let mut snap = read_cache_disk(&path);
    if snap.generation != generation {
        return;
    }
    let entry = snap
        .nodes
        .entry(node_id.to_string())
        .or_insert_with(|| CachedNodeTelemetry {
            node_id: node_id.to_string(),
            ..Default::default()
        });
    entry.node_id = node_id.to_string();
    entry.updated_at_ms = now_ms();
    entry.audit_updated_at_ms = Some(entry.updated_at_ms);
    observe_health(entry, HealthEventKind::MemberRisk, Some(sharing.high_risk_members > 0), &mut snap.health_events, entry.updated_at_ms);
    entry.sharing = Some(sharing);
    if storage_health.is_some() {
        entry.storage_health = storage_health;
    }
    let _ = write_cache_disk(&path, &mut snap);
}

pub fn clear_telemetry_cache(node_id: Option<&str>) -> Result<TelemetryCacheSnapshot, String> {
    let _guard = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = telemetry_cache_path();
    let mut snap = read_cache_disk(&path);
    snap.generation = snap.generation.saturating_add(1);
    match node_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(id) => {
            snap.nodes.remove(id);
            snap.health_events.retain(|event| event.node_id != id);
        }
        None => {
            snap.nodes.clear();
            snap.health_events.clear();
        }
    }
    if snap.nodes.is_empty() {
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("清空本机缓存失败: {e}")),
        }
        snap.cache_bytes = 0;
        snap.updated_at_ms = now_ms();
    } else {
        write_cache_disk(&path, &mut snap)?;
    }
    CACHE_GENERATION.store(snap.generation, Ordering::Release);
    Ok(snap)
}

/// Called after configuration loading or by the six-hour maintenance task.
pub fn prune_orphan_nodes(valid: &HashSet<String>, active: &HashSet<String>) {
    let _guard = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = telemetry_cache_path();
    let mut snap = read_cache_disk(&path);
    let before = snap.nodes.len();
    retain_live_nodes(&mut snap, valid, active, now_ms());
    if snap.nodes.len() != before {
        let _ = write_cache_disk(&path, &mut snap);
    }
}

fn retain_live_nodes(
    snap: &mut TelemetryCacheSnapshot,
    valid: &HashSet<String>,
    active: &HashSet<String>,
    now: u64,
) {
    snap.nodes.retain(|id, node| {
        valid.contains(id)
            || active.contains(id)
            || now.saturating_sub(node.updated_at_ms) <= ORPHAN_CACHE_TTL_MS
    });
}

pub fn update_storage_health(node_id: &str, health: &Value, generation: u64) {
    let _guard = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = telemetry_cache_path();
    let mut snap = read_cache_disk(&path);
    if snap.generation != generation {
        return;
    }
    let entry = snap
        .nodes
        .entry(node_id.into())
        .or_insert_with(|| CachedNodeTelemetry {
            node_id: node_id.into(),
            ..Default::default()
        });
    entry.updated_at_ms = now_ms();
    entry.storage_health = Some(health.clone());
    entry.probe_summary = None;
    if let Some(overview) = entry.overview.as_mut().and_then(Value::as_object_mut) {
        overview.insert("storageHealth".into(), health.clone());
    }
    let _ = write_cache_disk(&path, &mut snap);
}

pub async fn clear_telemetry_cache_async(
    node_id: Option<String>,
) -> Result<TelemetryCacheSnapshot, String> {
    tokio::task::spawn_blocking(move || clear_telemetry_cache(node_id.as_deref()))
        .await
        .map_err(|e| format!("清理本机缓存任务异常: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    static TEST_CACHE_SERIAL: Mutex<()> = Mutex::new(());

    #[test]
    fn health_events_follow_transitions_and_clear_without_repeating_active_alerts() {
        let _serial = TEST_CACHE_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!("nodedeck-events-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&tmp).unwrap();
        TEST_CACHE_PATH.with(|slot| *slot.borrow_mut() = Some(tmp.join(TELEMETRY_CACHE_FILE_NAME)));
        let generation = load_telemetry_cache().generation;
        let unhealthy = json!({"network":{},"wgTunnel":{"interfaces":[{"peers":[{"handshakeAgeSec":180}]}]}});
        let healthy = json!({"network":{},"wgTunnel":{"handshakeAgeSec":179}});
        let risk = NodeSharingSummary { high_risk_members: 1, ..Default::default() };
        record_overview_error("a", "192.0.2.99 example.com private-value", generation);
        record_overview_error("a", "repeated", generation);
        record_overview_snapshot("a", &unhealthy, Some(risk.clone()), generation);
        record_overview_snapshot("a", &unhealthy, Some(risk.clone()), generation);
        let events = get_health_events();
        assert_eq!(events.len(), 4);
        for kind in [HealthEventKind::Offline, HealthEventKind::Recovered, HealthEventKind::Handshake, HealthEventKind::MemberRisk] {
            assert_eq!(events.iter().filter(|event| event.kind == kind).count(), 1);
        }
        let encoded = serde_json::to_string(&events).unwrap();
        for excluded in ["192.0.2.99", "example.com", "private-value", "repeated"] {
            assert!(!encoded.contains(excluded));
        }
        clear_health_events().unwrap();
        record_overview_snapshot("a", &unhealthy, Some(risk.clone()), generation);
        assert!(get_health_events().is_empty());
        record_overview_snapshot("a", &healthy, Some(NodeSharingSummary::default()), generation);
        record_overview_snapshot("a", &unhealthy, Some(risk), generation);
        assert_eq!(get_health_events().len(), 2);
        let cleared = clear_telemetry_cache(Some("a")).unwrap();
        record_direct_latency("a", 12.0, generation);
        record_overview_error("a", "late", generation);
        assert!(load_telemetry_cache().nodes.is_empty());
        assert!(get_health_events().is_empty());
        assert!(cleared.generation > generation);
        TEST_CACHE_PATH.with(|slot| *slot.borrow_mut() = None);
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn health_missing_measurements_do_not_rearm_alerts() {
        let mut entry = CachedNodeTelemetry { node_id: "a".into(), ..Default::default() };
        let mut events = Vec::new();
        for kind in [HealthEventKind::Loss, HealthEventKind::Retrans] {
            observe_health(&mut entry, kind, Some(true), &mut events, 1);
            observe_health(&mut entry, kind, None, &mut events, 2);
            observe_health(&mut entry, kind, Some(true), &mut events, 3);
            observe_health(&mut entry, kind, Some(false), &mut events, 4);
            observe_health(&mut entry, kind, Some(true), &mut events, 5);
        }
        assert_eq!(events.len(), 4);
        assert_eq!(events.iter().map(|e| e.at_ms).collect::<Vec<_>>(), vec![1, 5, 1, 5]);
        assert_eq!(handshake_expired(&json!({"wgTunnel":null})), None);
        let never = json!({"wgTunnel":{"interfaces":[{"peers":[{"latestHandshake":0,"handshakeAgeSec":null}]}]}});
        assert_eq!(handshake_expired(&never), Some(true));
        assert_eq!(handshake_expired(&json!({"wgTunnel":{"handshakeAgeSec":179}})), Some(false));
    }

    #[test]
    fn direct_history_and_events_share_disk_budget_and_keep_latest_values() {
        let _serial = TEST_CACHE_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!("nodedeck-direct-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&tmp).unwrap();
        let path = tmp.join(TELEMETRY_CACHE_FILE_NAME);
        TEST_CACHE_PATH.with(|slot| *slot.borrow_mut() = Some(path.clone()));
        let generation = load_telemetry_cache().generation;
        for ms in 0..DIRECT_HISTORY_LIMIT + 3 {
            record_direct_latency("a", ms as f64, generation);
        }
        record_direct_latency("a", f64::NAN, generation);
        record_direct_latency("a", -1.0, generation);
        let mut snap = load_telemetry_cache();
        assert_eq!(snap.nodes["a"].direct_history.len(), DIRECT_HISTORY_LIMIT);
        assert_eq!(snap.nodes["a"].direct_history[0].ms, 3.0);
        assert_eq!(snap.nodes["a"].direct_history.last().unwrap().ms, (DIRECT_HISTORY_LIMIT + 2) as f64);
        snap.health_events = (0..HEALTH_EVENT_LIMIT + 2).map(|at_ms| HealthEvent {
            node_id: "a".into(), at_ms: at_ms as u64, kind: HealthEventKind::Offline,
        }).collect();
        write_cache_disk(&path, &mut snap).unwrap();
        assert_eq!(snap.health_events.len(), HEALTH_EVENT_LIMIT);
        assert_eq!(snap.health_events[0].at_ms, 2);
        snap.nodes.get_mut("a").unwrap().overview = Some(json!({"padding":"x".repeat(TELEMETRY_LOCAL_MAX_BYTES)}));
        write_cache_disk(&path, &mut snap).unwrap();
        assert!(fs::metadata(&path).unwrap().len() <= TELEMETRY_LOCAL_MAX_BYTES as u64);
        assert!(snap.nodes["a"].overview.is_none());
        TEST_CACHE_PATH.with(|slot| *slot.borrow_mut() = None);
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn t4_fifo_361_720_721_preserves_original_time_and_peak() {
        let samples: Vec<TelemetrySample> = (0..800u64)
            .map(|index| TelemetrySample {
                time: 1_000_000 + index * 10_000,
                seq: Some(index + 1),
                cpu: Some(if index == 150 { 100.0 } else { 2.0 }),
                rx: Some(if index == 150 { 10_000_000 } else { 100 }),
                ..Default::default()
            })
            .collect();
        let mut stored = Vec::new();
        for sample in &samples {
            stored = merge_samples(
                &stored,
                std::slice::from_ref(sample),
                TELEMETRY_LOCAL_MAX_SAMPLES,
            );
            assert_eq!(stored.last(), Some(sample));
        }
        assert_eq!(stored, samples[80..]);
        assert_eq!(
            stored.iter().find(|s| s.cpu == Some(100.0)).unwrap().time,
            samples[150].time
        );
        let final_point = TelemetrySample {
            time: samples[799].time + 10_000,
            seq: Some(801),
            ..Default::default()
        };
        let trimmed = merge_samples(&stored, &[final_point], TELEMETRY_LOCAL_MAX_SAMPLES);
        assert_eq!(trimmed.len(), 720);
        assert_eq!(trimmed.first(), Some(&samples[81]));
        assert_eq!(merge_samples(&samples[..361], &[], 720).len(), 361);
        assert_eq!(merge_samples(&samples[..720], &[], 720).len(), 720);
        assert_eq!(
            merge_samples(&samples[..721], &[], 720).first(),
            Some(&samples[1])
        );
    }

    #[test]
    fn merge_deduplicates_by_sequence_without_none_or_timestamp_rewrites() {
        let old = TelemetrySample {
            time: 10_000,
            seq: Some(2),
            cpu: Some(5.0),
            rx: Some(100),
            ..Default::default()
        };
        let new = TelemetrySample {
            time: 11_000,
            seq: Some(3),
            cpu: Some(6.0),
            ..Default::default()
        };
        let merged = merge_samples(std::slice::from_ref(&old), std::slice::from_ref(&new), 10);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].time, new.time);
        assert_eq!(merged[0].rx, old.rx);
        let stale = TelemetrySample {
            time: 11_500,
            seq: Some(1),
            cpu: Some(100.0),
            ..Default::default()
        };
        assert_eq!(merge_samples(&merged, &[stale], 10), merged);
        let points = (0..12)
            .map(|i| TelemetrySample {
                time: 120_000 + i * 5_000,
                ..Default::default()
            })
            .collect::<Vec<_>>();
        assert_eq!(merge_samples(&[], &points, 720).len(), 12);
    }

    #[test]
    fn utc_slot_keeps_latest_seq_and_distinct_original_acquisitions() {
        let points = [30_000, 40_000, 40_100, 50_000].map(|time| TelemetrySample {
            time,
            seq: Some(time),
            cpu: Some(if time == 30_000 { 95.0 } else { 2.0 }),
            bucket_start: Some(30),
            ..Default::default()
        });
        let stored = merge_samples(&[], &points, TELEMETRY_LOCAL_MAX_SAMPLES);
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].time, 50_000);
        let inner = stored[0].slot_points.as_ref().unwrap();
        assert_eq!(inner, &[points[0].clone(), points[2].clone()]);
        assert!(inner.iter().all(|point| point.slot_points.is_none()));
    }

    #[test]
    fn t5_v1_migration_removes_future_duplicate_and_copied_peak() {
        let now = 1_000_000;
        let peak = TelemetrySample {
            time: 100_000,
            cpu: Some(100.0),
            rx: Some(10_000_000),
            ..Default::default()
        };
        let samples = vec![
            TelemetrySample {
                time: now + TELEMETRY_FUTURE_TOLERANCE_MS + 1,
                ..Default::default()
            },
            TelemetrySample {
                time: 200_000,
                cpu: Some(2.0),
                rx: Some(100),
                ..Default::default()
            },
            TelemetrySample {
                time: 200_100,
                cpu: Some(3.0),
                rx: Some(50_000_000),
                ..Default::default()
            },
            TelemetrySample {
                time: 500_000,
                ..peak.clone()
            },
            peak.clone(),
        ];
        let clean = migrate_samples(&samples, now);
        assert_eq!(clean.len(), 2);
        assert_eq!(clean[0].time, peak.time);
        assert_eq!(clean[1].time, 200_000);
        assert_eq!(clean[1].rx, Some(100));
        assert_eq!(clean[1].seq, Some(2));
    }

    #[test]
    fn orphan_pruning_requires_all_three_conditions() {
        let now = ORPHAN_CACHE_TTL_MS * 3;
        let mut snap = empty_snapshot();
        for (id, updated_at_ms) in [
            ("removed", 0),
            ("configured", 0),
            ("active", 0),
            ("recent", now),
            ("boundary", now - ORPHAN_CACHE_TTL_MS),
        ] {
            snap.nodes.insert(
                id.into(),
                CachedNodeTelemetry {
                    node_id: id.into(),
                    updated_at_ms,
                    ..Default::default()
                },
            );
        }
        retain_live_nodes(
            &mut snap,
            &HashSet::from(["configured".into()]),
            &HashSet::from(["active".into()]),
            now,
        );
        assert!(!snap.nodes.contains_key("removed"));
        assert_eq!(snap.nodes.len(), 4);
    }

    #[test]
    fn t10_clear_generation_discards_in_flight_writes_and_keeps_other_nodes() {
        let _serial = TEST_CACHE_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!(
            "nodedeck-clear-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&tmp).unwrap();
        let path = tmp.join(TELEMETRY_CACHE_FILE_NAME);
        TEST_CACHE_PATH.with(|slot| *slot.borrow_mut() = Some(path));
        let generation = cache_generation();
        let overview = json!({"cpu":{"percent":2.0},"network":{"iface":"eth0","rxBps":100}});
        record_overview_snapshot("a", &overview, None, generation);
        record_overview_snapshot("b", &overview, None, generation);
        let cleared = clear_telemetry_cache(Some("a")).unwrap();
        assert!(cleared.generation > generation);
        record_overview_snapshot("a", &overview, None, generation);
        record_overview_error("a", "stale", generation);
        record_probe_summary_snapshot("a", None, None, generation);
        record_audit_snapshot("a", Default::default(), None, generation);
        update_storage_health("a", &json!({"guard":"none"}), generation);
        let after_stale = load_telemetry_cache();
        assert!(!after_stale.nodes.contains_key("a"));
        assert!(after_stale.nodes.contains_key("b"));
        record_overview_snapshot("a", &overview, None, cleared.generation);
        assert!(load_telemetry_cache().nodes.contains_key("a"));
        let empty = clear_telemetry_cache(None).unwrap();
        assert!(empty.nodes.is_empty());
        assert!(empty.generation > cleared.generation);
        TEST_CACHE_PATH.with(|slot| *slot.borrow_mut() = None);
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn corrupt_cache_is_archived_and_valid_v1_is_migrated_in_place() {
        let _serial = TEST_CACHE_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!(
            "nodedeck-migration-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&tmp).unwrap();
        let path = tmp.join(TELEMETRY_CACHE_FILE_NAME);
        fs::write(&path, "invalid json").unwrap();
        assert!(read_cache_disk(&path).nodes.is_empty());
        assert_eq!(
            fs::read_to_string(tmp.join("telemetry_cache.v1.bak")).unwrap(),
            "invalid json"
        );
        assert_eq!(
            serde_json::from_str::<TelemetryCacheSnapshot>(&fs::read_to_string(&path).unwrap())
                .unwrap()
                .version,
            TELEMETRY_CACHE_VERSION
        );
        fs::write(&path, [0xff, 0xfe]).unwrap();
        assert!(read_cache_disk(&path).nodes.is_empty());
        assert_eq!(fs::read(tmp.join("telemetry_cache.v1.bak")).unwrap(), b"invalid json");
        assert!(fs::read_dir(&tmp).unwrap().flatten().any(|entry| {
            entry.path().extension().is_some_and(|ext| ext == "bak")
                && fs::read(entry.path()).unwrap() == [0xff, 0xfe]
        }));
        fs::write(
            &path,
            json!({"version":1,"nodes":{"a":{"samples":[{"time":now_ms(),"cpu":2.0}]}}})
                .to_string(),
        )
        .unwrap();
        let snap = read_cache_disk(&path);
        assert_eq!(snap.nodes["a"].samples.len(), 1);
        assert_eq!(snap.nodes["a"].samples[0].source.as_deref(), Some("local"));
        assert_eq!(
            serde_json::from_str::<TelemetryCacheSnapshot>(&fs::read_to_string(&path).unwrap())
                .unwrap()
                .version,
            TELEMETRY_CACHE_VERSION
        );
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn cache_sanitization_strips_raw_source_ips_and_hosts() {
        let raw = json!({
            "cpu": { "percent": 10.0 },
            "memberLive": {
                "totalConnections": 2,
                "members": {
                    "Alice": {
                        "activeConnections": 2,
                        "sourceIPs": ["192.0.2.15"],
                        "suspiciousHosts": ["example.com"]
                    }
                }
            }
        });
        let cleaned = sanitize_overview_for_cache(&raw);
        let alice = &cleaned["memberLive"]["members"]["Alice"];
        assert_eq!(alice["activeConnections"], 2);
        assert!(alice.get("sourceIPs").is_none());
        assert!(alice.get("suspiciousHosts").is_none());
    }

    #[test]
    fn telemetry_cache_roundtrips_and_clears_isolated_dir() {
        let _serial = TEST_CACHE_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!(
            "nodedeck_telemetry_test_{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&tmp).unwrap();
        let path = tmp.join(TELEMETRY_CACHE_FILE_NAME);

        let ov = json!({
            "cpu": { "percent": 12.4 },
            "memory": { "percent": 31.2 },
            "disk": { "percent": 20.0 },
            "network": { "rxBytes": 1000, "txBytes": 500, "rxBps": 2048, "txBps": 1024 }
        });
        let sample = extract_sample_from_overview(&ov, 1_765_900_000_000);
        let mut snap = TelemetryCacheSnapshot {
            version: 1,
            ..Default::default()
        };
        snap.nodes.insert(
            "vps_main".into(),
            CachedNodeTelemetry {
                node_id: "vps_main".into(),
                updated_at_ms: 1_765_900_000_000,
                overview: Some(ov),
                samples: vec![sample],
                ..Default::default()
            },
        );
        write_cache_disk(&path, &mut snap).unwrap();

        let loaded = read_cache_disk(&path);
        assert!(loaded.nodes.contains_key("vps_main"));
        assert_eq!(loaded.nodes["vps_main"].samples.len(), 1);
        assert_eq!(loaded.nodes["vps_main"].samples[0].rx, Some(2048));
        assert!(loaded.cache_bytes > 0);

        let mut cleared = loaded;
        cleared.nodes.remove("vps_main");
        write_cache_disk(&path, &mut cleared).unwrap();
        let after = read_cache_disk(&path);
        assert!(!after.nodes.contains_key("vps_main"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
