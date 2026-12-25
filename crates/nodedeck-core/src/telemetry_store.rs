//! 本机监控快照与历史曲线持久化缓存（与 config.json 物理隔离，重启/离线可即刻回看上次记录）

use crate::config_store::resolve_panel_dir;
use nodedeck_domain::audit_engine::NodeSharingSummary;
use nodedeck_domain::constants::{
    DIRECT_HISTORY_LIMIT, HEALTH_EVENT_LIMIT, ORPHAN_CACHE_TTL_MS, PROBE_LOSS_ALARM_PCT,
    PROBE_RETRANS_WARN_PCT, TELEMETRY_CACHE_FILE_NAME, TELEMETRY_CACHE_VERSION, TELEMETRY_FLUSH_MS,
    TELEMETRY_FUTURE_TOLERANCE_MS, TELEMETRY_GAP_BREAK_MS, TELEMETRY_LOCAL_MAX_BYTES,
    TELEMETRY_LOCAL_MAX_SAMPLES, TELEMETRY_MERGE_BUCKET_MS, TELEMETRY_MIN_LEGACY_RATE_DELTA_MS,
    TELEMETRY_SLOT_MS, WG_HANDSHAKE_WARN_SEC,
};
use nodedeck_domain::telemetry_agg::{AgentCaps, FleetPill};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(test)]
use std::sync::Mutex;
use std::sync::{mpsc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static CACHE_GENERATION: AtomicU64 = AtomicU64::new(0);
static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

type CacheChange = Box<dyn FnOnce(&mut TelemetryCacheSnapshot) -> bool + Send>;

enum CacheCommand {
    Read(PathBuf, mpsc::Sender<TelemetryCacheSnapshot>),
    Update(PathBuf, Option<u64>, CacheChange, mpsc::Sender<()>),
    Clear(
        PathBuf,
        Option<String>,
        mpsc::Sender<Result<TelemetryCacheSnapshot, String>>,
    ),
    Flush(mpsc::Sender<Result<(), String>>),
}

struct MemoryCache {
    snapshot: TelemetryCacheSnapshot,
    dirty_since: Option<Instant>,
    writing: Option<std::thread::JoinHandle<Result<TelemetryCacheSnapshot, String>>>,
}

impl MemoryCache {
    fn load(path: &Path) -> Self {
        Self {
            snapshot: read_cache_disk(path),
            dirty_since: None,
            writing: None,
        }
    }

    // Serialization, pruning and filesystem retries run outside the memory owner.
    // A flush has its own snapshot. Newer updates always win in memory.
    fn begin_write(&mut self, path: PathBuf) {
        let mut snapshot = self.snapshot.clone();
        self.dirty_since = None;
        self.writing = Some(std::thread::spawn(move || {
            write_cache_disk(&path, &mut snapshot)?;
            Ok(snapshot)
        }));
    }

    fn finish_write(&mut self) {
        let Some(writer) = self.writing.take() else { return };
        match writer.join().unwrap_or_else(|_| Err("监控缓存写入线程异常退出".into())) {
            Ok(snapshot) if self.dirty_since.is_none() => self.snapshot = snapshot,
            Ok(snapshot) => self.snapshot.cache_bytes = snapshot.cache_bytes,
            Err(error) => {
                eprintln!("NodeDeck cache flush failed: {error}");
                self.dirty_since.get_or_insert_with(Instant::now);
            }
        }
    }

    fn flush(&mut self, path: &Path) -> Result<(), String> {
        self.finish_write();
        if self.dirty_since.is_none() {
            return Ok(());
        }
        write_cache_disk(path, &mut self.snapshot)?;
        self.dirty_since = None;
        Ok(())
    }

    fn clear(
        &mut self,
        path: &Path,
        node_id: Option<&str>,
    ) -> Result<TelemetryCacheSnapshot, String> {
        self.finish_write();
        self.snapshot.generation = CACHE_GENERATION
            .fetch_add(1, Ordering::AcqRel)
            .saturating_add(1);
        match node_id {
            Some(id) => {
                self.snapshot.nodes.remove(id);
                self.snapshot
                    .health_events
                    .retain(|event| event.node_id != id);
            }
            None => {
                self.snapshot.nodes.clear();
                self.snapshot.health_events.clear();
            }
        }
        self.snapshot.updated_at_ms = now_ms();
        self.dirty_since = Some(Instant::now());
        // This actor is the only writer. A pre-clear snapshot can never be
        // persisted after this generation has been published.
        if self.snapshot.nodes.is_empty() {
            match fs::remove_file(path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("清空本机缓存失败: {error}")),
            }
            self.snapshot.cache_bytes = 0;
            self.dirty_since = None;
        } else {
            self.flush(path)?;
        }
        crate::v3_mirror::clear(path.parent().unwrap_or_else(|| Path::new(".")), node_id)?;
        Ok(self.snapshot.clone())
    }
}

fn cache_sender() -> &'static mpsc::Sender<CacheCommand> {
    static SENDER: OnceLock<mpsc::Sender<CacheCommand>> = OnceLock::new();
    SENDER.get_or_init(|| {
        let (sender, receiver) = mpsc::channel();
        std::thread::Builder::new()
            .name("nodedeck-telemetry-cache".into())
            .spawn(move || cache_worker(receiver))
            .expect("telemetry cache worker");
        sender
    })
}

fn cache_worker(receiver: mpsc::Receiver<CacheCommand>) {
    let mut entries: BTreeMap<PathBuf, MemoryCache> = BTreeMap::new();
    let delay = Duration::from_millis(TELEMETRY_FLUSH_MS);
    loop {
        let wait = entries
            .values()
            .filter_map(|entry| {
                if entry.writing.is_some() {
                    Some(delay)
                } else {
                    entry.dirty_since.map(|started| delay.saturating_sub(started.elapsed()))
                }
            })
            .min();
        let command = match wait {
            Some(wait) => match receiver.recv_timeout(wait) {
                Ok(command) => Some(command),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            },
            None => match receiver.recv() {
                Ok(command) => Some(command),
                Err(_) => break,
            },
        };
        match command {
            Some(CacheCommand::Read(path, reply)) => {
                let entry = entries
                    .entry(path.clone())
                    .or_insert_with(|| MemoryCache::load(&path));
                let _ = reply.send(entry.snapshot.clone());
            }
            Some(CacheCommand::Update(path, generation, change, reply)) => {
                let entry = entries
                    .entry(path.clone())
                    .or_insert_with(|| MemoryCache::load(&path));
                if generation.is_none_or(|generation| generation == entry.snapshot.generation)
                    && change(&mut entry.snapshot)
                {
                    if entry.snapshot.health_events.len() > HEALTH_EVENT_LIMIT {
                        entry
                            .snapshot
                            .health_events
                            .drain(..entry.snapshot.health_events.len() - HEALTH_EVENT_LIMIT);
                    }
                    entry.snapshot.updated_at_ms = now_ms();
                    entry.dirty_since.get_or_insert_with(Instant::now);
                }
                let _ = reply.send(());
            }
            Some(CacheCommand::Clear(path, node_id, reply)) => {
                let entry = entries
                    .entry(path.clone())
                    .or_insert_with(|| MemoryCache::load(&path));
                let _ = reply.send(entry.clear(&path, node_id.as_deref()));
            }
            Some(CacheCommand::Flush(reply)) => {
                let result = entries
                    .iter_mut()
                    .try_for_each(|(path, entry)| entry.flush(path));
                let _ = reply.send(result);
            }
            None => {}
        }
        for (path, entry) in &mut entries {
            if entry.writing.as_ref().is_some_and(std::thread::JoinHandle::is_finished) {
                entry.finish_write();
            }
            if entry.writing.is_none() && entry.dirty_since.is_some_and(|started| started.elapsed() >= delay) {
                entry.begin_write(path.clone());
            }
        }
    }
}

fn update_cache(
    generation: Option<u64>,
    change: impl FnOnce(&mut TelemetryCacheSnapshot) + Send + 'static,
) {
    update_if_changed(generation, move |snapshot| {
        change(snapshot);
        true
    });
}

fn update_if_changed(
    generation: Option<u64>,
    change: impl FnOnce(&mut TelemetryCacheSnapshot) -> bool + Send + 'static,
) {
    let (reply, result) = mpsc::channel();
    if cache_sender()
        .send(CacheCommand::Update(
            telemetry_cache_path(),
            generation,
            Box::new(change),
            reply,
        ))
        .is_ok()
    {
        let _ = result.recv();
    }
}

/// Wait for every accepted mutation to reach disk before application shutdown.
pub fn flush_telemetry_cache() -> Result<(), String> {
    let (reply, result) = mpsc::channel();
    cache_sender()
        .send(CacheCommand::Flush(reply))
        .map_err(|error| error.to_string())?;
    result.recv().map_err(|error| error.to_string())?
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
    fn remove_private(value: &mut Value) {
        match value {
            Value::Object(fields) => {
                fields.retain(|key, _| {
                    !matches!(
                        key.to_ascii_lowercase().as_str(),
                        "auditsnapshot"
                            | "sourceips"
                            | "sourceip"
                            | "suspicioushosts"
                            | "password"
                            | "passwd"
                            | "uuid"
                            | "privatekey"
                            | "private_key"
                            | "secret"
                            | "token"
                            | "apitoken"
                            | "authorization"
                            | "cookie"
                            | "cookies"
                    )
                });
                fields.values_mut().for_each(remove_private);
            }
            Value::Array(items) => items.iter_mut().for_each(remove_private),
            _ => {}
        }
    }
    remove_private(&mut cleaned);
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

fn read_cache_disk(path: &Path) -> TelemetryCacheSnapshot {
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
    for node in snap.nodes.values_mut() {
        node.overview = node.overview.as_ref().map(sanitize_overview_for_cache);
    }
    if snap.version < TELEMETRY_CACHE_VERSION {
        let mut dropped = 0;
        let now = now_ms();
        for node in snap.nodes.values_mut() {
            let clean = migrate_samples(&node.samples, now);
            dropped += node.samples.len().saturating_sub(clean.len());
            node.samples = clean;
        }
        eprintln!("NodeDeck cache v1 -> v2 migration dropped {dropped} samples");
        if let Err(error) = write_cache_disk(path, &mut snap) {
            eprintln!("NodeDeck cache migration write failed: {error}");
        }
    }
    snap
}

fn encode_snapshot(snap: &mut TelemetryCacheSnapshot) -> Result<Vec<u8>, String> {
    snap.cache_bytes = 0;
    let mut body = serde_json::to_vec(snap).map_err(|error| format!("序列化缓存失败: {error}"))?;
    // cacheBytes is a fixed top-level field. Patch only its numeric token so a
    // normal flush traverses the full snapshot exactly once.
    let marker = b"\"cacheBytes\":0";
    let offset = body
        .windows(marker.len())
        .position(|part| part == marker)
        .ok_or_else(|| "本机缓存缺少 cacheBytes 字段".to_string())?
        + marker.len()
        - 1;
    let base_len = body.len() - 1;
    let mut size = body.len();
    loop {
        let adjusted = base_len + size.to_string().len();
        if adjusted == size {
            break;
        }
        size = adjusted;
    }
    body.splice(offset..offset + 1, size.to_string().bytes());
    snap.cache_bytes = size as u64;
    Ok(body)
}

fn write_cache_disk(path: &Path, snap: &mut TelemetryCacheSnapshot) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建缓存目录失败: {e}"))?;
    }
    snap.version = TELEMETRY_CACHE_VERSION;
    snap.updated_at_ms = now_ms();

    if snap.health_events.len() > HEALTH_EVENT_LIMIT {
        snap.health_events
            .drain(..snap.health_events.len() - HEALTH_EVENT_LIMIT);
    }
    // 严格遵守单节点上限与总文件 4 MB 硬上限，超限时逐级裁剪：最旧采样 -> 全部采样 -> 冷节点快照。
    for node in snap.nodes.values_mut() {
        if node.direct_history.len() > DIRECT_HISTORY_LIMIT {
            node.direct_history
                .drain(..node.direct_history.len() - DIRECT_HISTORY_LIMIT);
        }
        if node.samples.len() > TELEMETRY_LOCAL_MAX_SAMPLES {
            let drop_n = node.samples.len() - TELEMETRY_LOCAL_MAX_SAMPLES;
            node.samples.drain(0..drop_n);
        }
    }
    let mut body = encode_snapshot(snap)?;
    while body.len() > TELEMETRY_LOCAL_MAX_BYTES {
        let mut trimmed_any = false;
        if !snap.health_events.is_empty() {
            snap.health_events
                .drain(..(snap.health_events.len() / 2).max(1));
            trimmed_any = true;
        }
        for node in snap.nodes.values_mut() {
            if !node.direct_history.is_empty() {
                node.direct_history
                    .drain(..(node.direct_history.len() / 2).max(1));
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
        body = encode_snapshot(snap)?;
    }
    if body.len() > TELEMETRY_LOCAL_MAX_BYTES {
        return Err("本机监控缓存超出 4 MiB 硬上限且无可裁剪项".into());
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = path.with_extension(format!("json.tmp.{}.{seq}", std::process::id()));
    fs::write(&tmp_path, &body).map_err(|e| format!("写入缓存临时文件失败: {e}"))?;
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

/// Never queue a callback to the cache worker from the mirror writer: clear waits on that writer.
pub(crate) fn published_generation() -> u64 {
    CACHE_GENERATION.load(Ordering::Acquire)
}

pub fn cache_generation() -> u64 {
    static INITIALIZED: OnceLock<()> = OnceLock::new();
    INITIALIZED.get_or_init(|| {
        load_telemetry_cache();
    });
    CACHE_GENERATION.load(Ordering::Acquire)
}

pub fn load_telemetry_cache() -> TelemetryCacheSnapshot {
    load_cache_at(telemetry_cache_path())
}

fn load_cache_at(path: PathBuf) -> TelemetryCacheSnapshot {
    let (reply, result) = mpsc::channel();
    if cache_sender()
        .send(CacheCommand::Read(path, reply))
        .is_err()
    {
        return empty_snapshot();
    }
    result.recv().unwrap_or_else(|_| empty_snapshot())
}

pub async fn load_telemetry_cache_async() -> TelemetryCacheSnapshot {
    let path = telemetry_cache_path();
    tokio::task::spawn_blocking(move || load_cache_at(path))
        .await
        .unwrap_or_default()
}

/// Update one measured condition. Absent measurements leave the previous condition unchanged.
fn observe_health(
    entry: &mut CachedNodeTelemetry,
    kind: HealthEventKind,
    active: Option<bool>,
    events: &mut Vec<HealthEvent>,
    ts: u64,
) {
    let Some(active) = active else { return };
    let was_active = entry.active_health_flags.contains(&kind);
    if active && !was_active {
        entry.active_health_flags.push(kind);
        events.push(HealthEvent {
            node_id: entry.node_id.clone(),
            at_ms: ts,
            kind,
        });
    } else if !active && was_active {
        entry.active_health_flags.retain(|flag| *flag != kind);
    }
}

fn handshake_expired(overview: &Value) -> Option<bool> {
    let wg = overview.get("wgTunnel")?;
    let mut measured = wg
        .get("handshakeAgeSec")
        .and_then(Value::as_u64)
        .map(|age| age >= WG_HANDSHAKE_WARN_SEC);
    let peers = wg
        .get("interfaces")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|iface| {
            iface
                .get("peers")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
        });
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
    update_cache(None, |snapshot| snapshot.health_events.clear());
    flush_telemetry_cache()
}

/// Caller records only a successfully verified direct handshake median.
pub fn record_direct_latency(node_id: &str, ms: f64, generation: u64) {
    if !ms.is_finite() || ms < 0.0 {
        return;
    }
    let node_id = node_id.to_owned();
    update_cache(Some(generation), move |snap| {
        let entry = snap
            .nodes
            .entry(node_id.clone())
            .or_insert_with(|| CachedNodeTelemetry {
                node_id: node_id.clone(),
                ..Default::default()
            });
        let ts = now_ms();
        if entry
            .direct_history
            .last()
            .is_none_or(|last| ts >= last.at_ms)
        {
            entry
                .direct_history
                .push(DirectLatencySample { at_ms: ts, ms });
            if entry.direct_history.len() > DIRECT_HISTORY_LIMIT {
                entry
                    .direct_history
                    .drain(..entry.direct_history.len() - DIRECT_HISTORY_LIMIT);
            }
        }
    });
}

pub fn record_overview_snapshot(
    node_id: &str,
    overview: &Value,
    sharing: Option<NodeSharingSummary>,
    generation: u64,
) {
    let node_id = node_id.to_owned();
    let overview = overview.clone();
    update_cache(Some(generation), move |snap| {
        let ts = now_ms();
        let mut sample = extract_sample_from_overview(&overview, ts);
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
            snap.health_events.push(HealthEvent {
                node_id: node_id.clone(),
                at_ms: ts,
                kind: HealthEventKind::Recovered,
            });
        }
        observe_health(
            entry,
            HealthEventKind::Handshake,
            handshake_expired(&overview),
            &mut snap.health_events,
            ts,
        );
        observe_health(
            entry,
            HealthEventKind::MemberRisk,
            sharing.as_ref().map(|value| value.high_risk_members > 0),
            &mut snap.health_events,
            ts,
        );
        entry.last_error = None;
        entry.last_error_at_ms = None;
        entry.overview = Some(sanitize_overview_for_cache(&overview));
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
    });
}

/// 缓存单节点三网探针 Fleet 摘要与能力快照（仅存聚合指标与状态，不落盘目标地址或凭据）。
pub fn record_probe_summary_snapshot(
    node_id: &str,
    pill: Option<FleetPill>,
    caps: Option<AgentCaps>,
    generation: u64,
) {
    let node_id = node_id.to_owned();
    update_cache(Some(generation), move |snap| {
        let entry = snap
            .nodes
            .entry(node_id.to_string())
            .or_insert_with(|| CachedNodeTelemetry {
                node_id: node_id.to_string(),
                ..Default::default()
            });
        entry.node_id = node_id.to_string();
        let now = now_ms();
        if let Some(mut pill) = pill {
            if entry.probe_summary.as_ref().is_some_and(|previous| {
                previous.binding_id == pill.binding_id && previous.as_of_ms <= now
                    && previous.as_of_ms > pill.as_of_ms
            }) {
                return;
            }
            pill.refresh_freshness(now);
            observe_health(
                entry,
                HealthEventKind::Loss,
                pill.max_loss_pct.map(|value| value >= PROBE_LOSS_ALARM_PCT),
                &mut snap.health_events,
                now_ms(),
            );
            observe_health(
                entry,
                HealthEventKind::Retrans,
                pill.tcp_retrans_pct
                    .map(|value| value >= PROBE_RETRANS_WARN_PCT),
                &mut snap.health_events,
                now_ms(),
            );
            entry.probe_summary = Some(pill);
        }
        entry.updated_at_ms = now;
        if caps.is_some() {
            entry.agent_caps = caps;
        }
    });
}

pub fn record_overview_error(node_id: &str, error_msg: &str, generation: u64) {
    let node_id = node_id.to_owned();
    let error_msg = error_msg.to_owned();
    update_cache(Some(generation), move |snap| {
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
            snap.health_events.push(HealthEvent {
                node_id: node_id.clone(),
                at_ms: ts,
                kind: HealthEventKind::Offline,
            });
        }
        entry.last_error = Some(error_msg.to_string());
        entry.last_error_at_ms = Some(ts);
    });
}

pub fn record_audit_snapshot(
    node_id: &str,
    sharing: NodeSharingSummary,
    storage_health: Option<Value>,
    generation: u64,
) {
    let node_id = node_id.to_owned();
    update_cache(Some(generation), move |snap| {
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
        observe_health(
            entry,
            HealthEventKind::MemberRisk,
            Some(sharing.high_risk_members > 0),
            &mut snap.health_events,
            entry.updated_at_ms,
        );
        entry.sharing = Some(sharing);
        if storage_health.is_some() {
            entry.storage_health = storage_health;
        }
    });
}

pub fn clear_telemetry_cache(node_id: Option<&str>) -> Result<TelemetryCacheSnapshot, String> {
    cache_generation();
    let node_id = node_id
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    clear_cache_at(telemetry_cache_path(), node_id)
}

fn clear_cache_at(
    path: PathBuf,
    node_id: Option<String>,
) -> Result<TelemetryCacheSnapshot, String> {
    let (reply, result) = mpsc::channel();
    cache_sender()
        .send(CacheCommand::Clear(path, node_id, reply))
        .map_err(|error| error.to_string())?;
    result.recv().map_err(|error| error.to_string())?
}

/// Called after configuration loading or by the six-hour maintenance task.
pub fn prune_orphan_nodes(valid: &HashSet<String>, active: &HashSet<String>) {
    let valid = valid.clone();
    let active = active.clone();
    update_if_changed(None, move |snapshot| {
        let before = snapshot.nodes.len();
        retain_live_nodes(snapshot, &valid, &active, now_ms());
        snapshot.nodes.len() != before
    });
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
    let node_id = node_id.to_owned();
    let health = health.clone();
    update_cache(Some(generation), move |snap| {
        let entry = snap
            .nodes
            .entry(node_id.clone())
            .or_insert_with(|| CachedNodeTelemetry {
                node_id: node_id.clone(),
                ..Default::default()
            });
        entry.updated_at_ms = now_ms();
        entry.storage_health = Some(health.clone());
        entry.probe_summary = None;
        if let Some(overview) = entry.overview.as_mut().and_then(Value::as_object_mut) {
            overview.insert("storageHealth".into(), health.clone());
        }
    });
}

pub async fn clear_telemetry_cache_async(
    node_id: Option<String>,
) -> Result<TelemetryCacheSnapshot, String> {
    cache_generation();
    let path = telemetry_cache_path();
    let node_id = node_id
        .map(|id| id.trim().to_owned())
        .filter(|id| !id.is_empty());
    tokio::task::spawn_blocking(move || clear_cache_at(path, node_id))
        .await
        .map_err(|e| format!("清理本机缓存任务异常: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    static TEST_CACHE_SERIAL: Mutex<()> = Mutex::new(());

    fn test_cache_root() -> PathBuf {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/telemetry-tests");
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn memory_is_authoritative_and_flush_persists_the_latest_snapshot() {
        let _serial = TEST_CACHE_SERIAL
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let directory = test_cache_root().join(format!("memory-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join(TELEMETRY_CACHE_FILE_NAME);
        TEST_CACHE_PATH.with(|slot| *slot.borrow_mut() = Some(path.clone()));
        let generation = cache_generation();
        record_overview_snapshot(
            "a",
            &json!({"cpu":{"percent": 12.0}, "network":{}}),
            None,
            generation,
        );
        flush_telemetry_cache().unwrap();
        fs::write(&path, "external invalid JSON").unwrap();
        assert_eq!(
            load_telemetry_cache().nodes["a"].overview.as_ref().unwrap()["cpu"]["percent"],
            12.0
        );
        record_overview_snapshot(
            "a",
            &json!({"cpu":{"percent": 21.0}, "network":{}}),
            None,
            generation,
        );
        flush_telemetry_cache().unwrap();
        let bytes = fs::read(&path).unwrap();
        let saved: TelemetryCacheSnapshot = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            saved.nodes["a"].overview.as_ref().unwrap()["cpu"]["percent"],
            21.0
        );
        assert_eq!(saved.cache_bytes, bytes.len() as u64);
        TEST_CACHE_PATH.with(|slot| *slot.borrow_mut() = None);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn concurrent_mutations_and_clear_never_resurrect_an_old_generation() {
        let _serial = TEST_CACHE_SERIAL
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let directory =
            test_cache_root().join(format!("concurrent-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join(TELEMETRY_CACHE_FILE_NAME);
        TEST_CACHE_PATH.with(|slot| *slot.borrow_mut() = Some(path.clone()));
        let generation = cache_generation();
        std::thread::scope(|scope| {
            for index in 0..8 {
                let path = path.clone();
                scope.spawn(move || {
                    TEST_CACHE_PATH.with(|slot| *slot.borrow_mut() = Some(path));
                    record_direct_latency(&format!("node-{index}"), index as f64, generation);
                    TEST_CACHE_PATH.with(|slot| *slot.borrow_mut() = None);
                });
            }
        });
        assert_eq!(load_telemetry_cache().nodes.len(), 8);
        let cleared = clear_telemetry_cache(None).unwrap();
        assert!(cleared.generation > generation);
        record_direct_latency("late", 1.0, generation);
        flush_telemetry_cache().unwrap();
        assert!(load_telemetry_cache().nodes.is_empty());
        assert!(!path.exists());
        TEST_CACHE_PATH.with(|slot| *slot.borrow_mut() = None);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn encoded_cache_size_matches_single_serialization_output() {
        let mut snapshot = empty_snapshot();
        snapshot.nodes.insert(
            "a".into(),
            CachedNodeTelemetry {
                node_id: "a".into(),
                overview: Some(json!({"padding": "x".repeat(1000)})),
                ..Default::default()
            },
        );
        let bytes = encode_snapshot(&mut snapshot).unwrap();
        assert_eq!(snapshot.cache_bytes, bytes.len() as u64);
        let decoded: TelemetryCacheSnapshot = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(decoded.cache_bytes, bytes.len() as u64);
    }

    #[test]
    fn concurrent_snapshot_flush_preserves_later_samples_and_clear_wins() {
        let _serial = TEST_CACHE_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let root = test_cache_root().join(format!("flush-{}", uuid::Uuid::new_v4()));
        let path = root.join(TELEMETRY_CACHE_FILE_NAME);
        let mut entry = MemoryCache::load(&path);
        entry.snapshot.nodes.insert("first".into(), CachedNodeTelemetry::default());
        entry.begin_write(path.clone());
        entry.snapshot.nodes.insert("later".into(), CachedNodeTelemetry::default());
        entry.dirty_since = Some(Instant::now());
        entry.flush(&path).unwrap();
        assert!(read_cache_disk(&path).nodes.contains_key("later"));
        entry.begin_write(path.clone());
        assert!(entry.clear(&path, None).unwrap().nodes.is_empty());
        assert!(!path.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn asynchronous_cache_calls_keep_the_callers_resolved_path() {
        let _serial = TEST_CACHE_SERIAL.lock().unwrap_or_else(|error| error.into_inner());
        let directory = test_cache_root().join(format!("async-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&directory).unwrap();
        TEST_CACHE_PATH.with(|slot| *slot.borrow_mut() = Some(directory.join(TELEMETRY_CACHE_FILE_NAME)));
        let generation = cache_generation();
        record_direct_latency("async-node", 4.0, generation);
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        runtime.block_on(async {
            assert!(load_telemetry_cache_async().await.nodes.contains_key("async-node"));
            assert!(clear_telemetry_cache_async(None).await.unwrap().nodes.is_empty());
        });
        TEST_CACHE_PATH.with(|slot| *slot.borrow_mut() = None);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn health_events_follow_transitions_and_clear_without_repeating_active_alerts() {
        let _serial = TEST_CACHE_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let tmp =
            test_cache_root().join(format!("nodedeck-events-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&tmp).unwrap();
        TEST_CACHE_PATH.with(|slot| *slot.borrow_mut() = Some(tmp.join(TELEMETRY_CACHE_FILE_NAME)));
        let generation = load_telemetry_cache().generation;
        let unhealthy =
            json!({"network":{},"wgTunnel":{"interfaces":[{"peers":[{"handshakeAgeSec":180}]}]}});
        let healthy = json!({"network":{},"wgTunnel":{"handshakeAgeSec":179}});
        let risk = NodeSharingSummary {
            high_risk_members: 1,
            ..Default::default()
        };
        record_overview_error("a", "192.0.2.99 example.com private-value", generation);
        record_overview_error("a", "repeated", generation);
        record_overview_snapshot("a", &unhealthy, Some(risk.clone()), generation);
        record_overview_snapshot("a", &unhealthy, Some(risk.clone()), generation);
        let events = get_health_events();
        assert_eq!(events.len(), 4);
        for kind in [
            HealthEventKind::Offline,
            HealthEventKind::Recovered,
            HealthEventKind::Handshake,
            HealthEventKind::MemberRisk,
        ] {
            assert_eq!(events.iter().filter(|event| event.kind == kind).count(), 1);
        }
        let encoded = serde_json::to_string(&events).unwrap();
        for excluded in ["192.0.2.99", "example.com", "private-value", "repeated"] {
            assert!(!encoded.contains(excluded));
        }
        clear_health_events().unwrap();
        record_overview_snapshot("a", &unhealthy, Some(risk.clone()), generation);
        assert!(get_health_events().is_empty());
        record_overview_snapshot(
            "a",
            &healthy,
            Some(NodeSharingSummary::default()),
            generation,
        );
        record_overview_snapshot("a", &unhealthy, Some(risk), generation);
        assert_eq!(get_health_events().len(), 2);
        let cleared = clear_telemetry_cache(Some("a")).unwrap();
        record_direct_latency("a", 12.0, generation);
        record_overview_error("a", "late", generation);
        assert!(load_telemetry_cache().nodes.is_empty());
        assert!(get_health_events().is_empty());
        assert!(cleared.generation > generation);
        TEST_CACHE_PATH.with(|slot| *slot.borrow_mut() = None);
        flush_telemetry_cache().unwrap();
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn health_missing_measurements_do_not_rearm_alerts() {
        let mut entry = CachedNodeTelemetry {
            node_id: "a".into(),
            ..Default::default()
        };
        let mut events = Vec::new();
        for kind in [HealthEventKind::Loss, HealthEventKind::Retrans] {
            observe_health(&mut entry, kind, Some(true), &mut events, 1);
            observe_health(&mut entry, kind, None, &mut events, 2);
            observe_health(&mut entry, kind, Some(true), &mut events, 3);
            observe_health(&mut entry, kind, Some(false), &mut events, 4);
            observe_health(&mut entry, kind, Some(true), &mut events, 5);
        }
        assert_eq!(events.len(), 4);
        assert_eq!(
            events.iter().map(|e| e.at_ms).collect::<Vec<_>>(),
            vec![1, 5, 1, 5]
        );
        assert_eq!(handshake_expired(&json!({"wgTunnel":null})), None);
        let never = json!({"wgTunnel":{"interfaces":[{"peers":[{"latestHandshake":0,"handshakeAgeSec":null}]}]}});
        assert_eq!(handshake_expired(&never), Some(true));
        assert_eq!(
            handshake_expired(&json!({"wgTunnel":{"handshakeAgeSec":179}})),
            Some(false)
        );
    }

    #[test]
    fn direct_history_and_events_share_disk_budget_and_keep_latest_values() {
        let _serial = TEST_CACHE_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let tmp =
            test_cache_root().join(format!("nodedeck-direct-{}", uuid::Uuid::new_v4().simple()));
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
        assert_eq!(
            snap.nodes["a"].direct_history.last().unwrap().ms,
            (DIRECT_HISTORY_LIMIT + 2) as f64
        );
        flush_telemetry_cache().unwrap();
        snap.health_events = (0..HEALTH_EVENT_LIMIT + 2)
            .map(|at_ms| HealthEvent {
                node_id: "a".into(),
                at_ms: at_ms as u64,
                kind: HealthEventKind::Offline,
            })
            .collect();
        write_cache_disk(&path, &mut snap).unwrap();
        assert_eq!(snap.health_events.len(), HEALTH_EVENT_LIMIT);
        assert_eq!(snap.health_events[0].at_ms, 2);
        snap.nodes.get_mut("a").unwrap().overview =
            Some(json!({"padding":"x".repeat(TELEMETRY_LOCAL_MAX_BYTES)}));
        write_cache_disk(&path, &mut snap).unwrap();
        assert!(fs::metadata(&path).unwrap().len() <= TELEMETRY_LOCAL_MAX_BYTES as u64);
        assert!(snap.nodes["a"].overview.is_none());
        TEST_CACHE_PATH.with(|slot| *slot.borrow_mut() = None);
        flush_telemetry_cache().unwrap();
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
        let tmp = test_cache_root().join(format!(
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
        flush_telemetry_cache().unwrap();
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn corrupt_cache_is_archived_and_valid_v1_is_migrated_in_place() {
        let _serial = TEST_CACHE_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = test_cache_root().join(format!(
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
        assert_eq!(
            fs::read(tmp.join("telemetry_cache.v1.bak")).unwrap(),
            b"invalid json"
        );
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
        flush_telemetry_cache().unwrap();
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn cache_sanitization_strips_raw_source_ips_and_hosts() {
        let raw = json!({
            "cpu": { "percent": 10.0 },
            "auditSnapshot": {"connections": [{"sourceIP": "192.0.2.15"}]},
            "nested": {"password": "sample-secret", "children": [{"privateKey": "private-value", "safe": 7}]},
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
        assert!(cleaned.get("auditSnapshot").is_none());
        assert_eq!(cleaned["nested"]["children"][0]["safe"], 7);
        let encoded = cleaned.to_string();
        for private in ["sample-secret", "private-value", "192.0.2.15"] {
            assert!(!encoded.contains(private));
        }
    }

    #[test]
    fn telemetry_cache_roundtrips_and_clears_isolated_dir() {
        let _serial = TEST_CACHE_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = test_cache_root().join(format!(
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

        flush_telemetry_cache().unwrap();
        let _ = fs::remove_dir_all(&tmp);
    }
}
