//! 本机监控快照与历史曲线持久化缓存（与 config.json 物理隔离，重启/离线可即刻回看上次记录）

use crate::config_store::resolve_panel_dir;
use nodedeck_domain::audit_engine::NodeSharingSummary;
use nodedeck_domain::constants::{
    TELEMETRY_CACHE_FILE_NAME, TELEMETRY_LOCAL_MAX_BYTES, TELEMETRY_LOCAL_MAX_SAMPLES,
    TELEMETRY_MERGE_BUCKET_MS,
};
use nodedeck_domain::telemetry_agg::{AgentCaps, FleetPill};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static CACHE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

fn cache_lock() -> &'static Mutex<()> {
    CACHE_LOCK.get_or_init(|| Mutex::new(()))
}

pub fn telemetry_cache_path() -> PathBuf {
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
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CachedNodeTelemetry {
    pub node_id: String,
    pub updated_at_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audit_updated_at_ms: Option<u64>,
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
    pub nodes: BTreeMap<String, CachedNodeTelemetry>,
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
    }
}

/// 跨长周期保峰降采样至上限点数（保留首尾与每桶最大吞吐/CPU 峰值，不裁掉 7 天曲线前段）。
pub fn downsample_samples(samples: Vec<TelemetrySample>, limit: usize) -> Vec<TelemetrySample> {
    if samples.len() <= limit || limit < 3 {
        return samples;
    }
    let inner_buckets = limit - 2;
    let first = samples[0].clone();
    let last = samples[samples.len() - 1].clone();
    let span = last.time.saturating_sub(first.time);
    if span == 0 {
        return samples.into_iter().take(limit).collect();
    }
    let middle = &samples[1..samples.len() - 1];
    let mut out = Vec::with_capacity(limit);
    out.push(first);
    let chunk_size = (middle.len() as f64 / inner_buckets as f64).max(1.0);
    for b in 0..inner_buckets {
        let start = (b as f64 * chunk_size).floor() as usize;
        let end = (((b + 1) as f64 * chunk_size).floor() as usize).min(middle.len());
        if start >= end || start >= middle.len() {
            continue;
        }
        let slice = &middle[start..end];
        let mut rep = slice[slice.len() - 1].clone();
        for s in slice {
            rep.cpu = match (rep.cpu, s.cpu) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            };
            rep.mem = match (rep.mem, s.mem) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            };
            rep.disk = match (rep.disk, s.disk) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            };
            rep.rx = match (rep.rx, s.rx) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            };
            rep.tx = match (rep.tx, s.tx) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            };
        }
        out.push(rep);
    }
    out.push(last);
    out
}

/// 合并远端历史与本机实时采样，按时间排序并以固定桶锚点去重（防止 5 秒等距采样连续滑动折叠）。
pub fn merge_samples(
    base: &[TelemetrySample],
    incoming: &[TelemetrySample],
    limit: usize,
) -> Vec<TelemetrySample> {
    let mut combined: Vec<TelemetrySample> = base
        .iter()
        .chain(incoming.iter())
        .filter(|s| s.time > 0)
        .cloned()
        .collect();
    combined.sort_by_key(|s| s.time);
    let mut merged: Vec<TelemetrySample> = Vec::with_capacity(combined.len());
    let mut bucket_anchor: u64 = 0;
    for item in combined {
        if let Some(last) = merged.last_mut() {
            if item.time.saturating_sub(bucket_anchor) < TELEMETRY_MERGE_BUCKET_MS {
                if item.cpu.is_some() {
                    last.cpu = item.cpu;
                }
                if item.mem.is_some() {
                    last.mem = item.mem;
                }
                if item.disk.is_some() {
                    last.disk = item.disk;
                }
                if item.rx.is_some() {
                    last.rx = item.rx;
                }
                if item.tx.is_some() {
                    last.tx = item.tx;
                }
                last.time = item.time;
                continue;
            }
        }
        bucket_anchor = item.time;
        merged.push(item);
    }
    downsample_samples(merged, limit)
}

fn read_cache_disk(path: &PathBuf) -> TelemetryCacheSnapshot {
    let Ok(raw) = fs::read_to_string(path) else {
        return TelemetryCacheSnapshot {
            version: 1,
            ..Default::default()
        };
    };
    let mut snap = serde_json::from_str::<TelemetryCacheSnapshot>(&raw).unwrap_or_else(|_| {
        TelemetryCacheSnapshot {
            version: 1,
            ..Default::default()
        }
    });
    snap.cache_bytes = raw.len() as u64;
    snap
}

fn write_cache_disk(path: &PathBuf, snap: &mut TelemetryCacheSnapshot) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建缓存目录失败: {e}"))?;
    }
    snap.version = 1;
    snap.updated_at_ms = now_ms();

    // 严格遵守单节点上限与总文件 4 MB 硬上限，超限时逐级裁剪：最旧采样 -> 全部采样 -> 冷节点快照。
    for node in snap.nodes.values_mut() {
        if node.samples.len() > TELEMETRY_LOCAL_MAX_SAMPLES {
            let drop_n = node.samples.len() - TELEMETRY_LOCAL_MAX_SAMPLES;
            node.samples.drain(0..drop_n);
        }
    }
    let mut body = serde_json::to_string(snap).map_err(|e| format!("序列化缓存失败: {e}"))?;
    while body.len() > TELEMETRY_LOCAL_MAX_BYTES {
        let mut trimmed_any = false;
        for node in snap.nodes.values_mut() {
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
    snap.cache_bytes = body.len() as u64;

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

pub fn load_telemetry_cache() -> TelemetryCacheSnapshot {
    let _guard = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    read_cache_disk(&telemetry_cache_path())
}

pub async fn load_telemetry_cache_async() -> TelemetryCacheSnapshot {
    tokio::task::spawn_blocking(load_telemetry_cache)
        .await
        .unwrap_or_default()
}

pub fn record_overview_snapshot(
    node_id: &str,
    overview: &Value,
    sharing: Option<NodeSharingSummary>,
) {
    let _guard = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = telemetry_cache_path();
    let mut snap = read_cache_disk(&path);
    let ts = now_ms();
    let sample = extract_sample_from_overview(overview, ts);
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
    entry.last_error = None;
    entry.last_error_at_ms = None;
    entry.overview = Some(sanitize_overview_for_cache(overview));
    if sharing.is_some() {
        entry.sharing = sharing;
    }
    if storage_health.is_some() {
        entry.storage_health = storage_health;
    }
    entry.samples = merge_samples(&entry.samples, &[sample], TELEMETRY_LOCAL_MAX_SAMPLES);
    let _ = write_cache_disk(&path, &mut snap);
}

/// 缓存单节点三网探针 Fleet 摘要与能力快照（仅存聚合指标与状态，不落盘目标地址或凭据）。
pub fn record_probe_summary_snapshot(
    node_id: &str,
    pill: Option<FleetPill>,
    caps: Option<AgentCaps>,
) {
    let _guard = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = telemetry_cache_path();
    let mut snap = read_cache_disk(&path);
    let entry = snap
        .nodes
        .entry(node_id.to_string())
        .or_insert_with(|| CachedNodeTelemetry {
            node_id: node_id.to_string(),
            ..Default::default()
        });
    entry.node_id = node_id.to_string();
    if pill.is_some() {
        entry.probe_summary = pill;
    }
    if caps.is_some() {
        entry.agent_caps = caps;
    }
    let _ = write_cache_disk(&path, &mut snap);
}

pub fn record_overview_error(node_id: &str, error_msg: &str) {
    let _guard = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = telemetry_cache_path();
    let mut snap = read_cache_disk(&path);
    let ts = now_ms();
    let entry = snap
        .nodes
        .entry(node_id.to_string())
        .or_insert_with(|| CachedNodeTelemetry {
            node_id: node_id.to_string(),
            ..Default::default()
        });
    entry.node_id = node_id.to_string();
    entry.last_error = Some(error_msg.to_string());
    entry.last_error_at_ms = Some(ts);
    let _ = write_cache_disk(&path, &mut snap);
}

pub fn record_audit_snapshot(
    node_id: &str,
    sharing: NodeSharingSummary,
    storage_health: Option<Value>,
) {
    let _guard = cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    let path = telemetry_cache_path();
    let mut snap = read_cache_disk(&path);
    let entry = snap
        .nodes
        .entry(node_id.to_string())
        .or_insert_with(|| CachedNodeTelemetry {
            node_id: node_id.to_string(),
            ..Default::default()
        });
    entry.node_id = node_id.to_string();
    entry.audit_updated_at_ms = Some(now_ms());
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
    match node_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(id) => {
            snap.nodes.remove(id);
        }
        None => {
            snap.nodes.clear();
        }
    }
    write_cache_disk(&path, &mut snap)?;
    Ok(snap)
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

    #[test]
    fn merge_samples_dedupes_close_timestamps_and_bounds_length() {
        let a = vec![
            TelemetrySample {
                time: 10_000,
                cpu: Some(5.0),
                ..Default::default()
            },
            TelemetrySample {
                time: 70_000,
                cpu: Some(8.0),
                rx: Some(1024),
                ..Default::default()
            },
        ];
        let b = vec![TelemetrySample {
            time: 12_000,
            cpu: Some(6.0),
            rx: Some(512),
            ..Default::default()
        }];
        let merged = merge_samples(&a, &b, 10);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].cpu, Some(6.0));
        assert_eq!(merged[0].rx, Some(512));
        assert_eq!(merged[1].time, 70_000);

        // 12 consecutive 5-second samples must NOT collapse into 1 point!
        let five_sec: Vec<TelemetrySample> = (0..12u64)
            .map(|i| TelemetrySample {
                time: 100_000 + i * 5_000,
                cpu: Some(10.0 + i as f64),
                ..Default::default()
            })
            .collect();
        let preserved = merge_samples(&five_sec, &[], 360);
        assert_eq!(preserved.len(), 12);

        // Downsampling preserves start & end timestamps across long range
        let long_range: Vec<TelemetrySample> = (0..500u64)
            .map(|i| TelemetrySample {
                time: 1_000_000 + i * 60_000,
                rx: Some(if i == 250 { 999_999 } else { 100 }),
                ..Default::default()
            })
            .collect();
        let ds = downsample_samples(long_range, 60);
        assert_eq!(ds.len(), 60);
        assert_eq!(ds.first().unwrap().time, 1_000_000);
        assert_eq!(ds.last().unwrap().time, 1_000_000 + 499 * 60_000);
        assert!(ds.iter().any(|s| s.rx == Some(999_999)));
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
