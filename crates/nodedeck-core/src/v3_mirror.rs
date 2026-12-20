//! Private, replayable v3 facts. File names are opaque and each JSONL row has a typed allowlist.
//! A single writer orders replacements and clears. No cache lock is held during compression.
use crate::config_store::resolve_panel_dir;
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use nodedeck_domain::constants::{
    TELEMETRY_REMOTE_METRIC_CAP, TELEMETRY_REMOTE_PROBE_CAP, V3_MIRROR_DIR, V3_MIRROR_MAX_BYTES,
    V3_MIRROR_OVERLAP_SEC,
};
use nodedeck_domain::probe_policy::sha256_hex;
use nodedeck_domain::telemetry_agg::{DataSource, KernelInterval, MetricFrame, ProbeAttempt};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, OnceLock};

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub(crate) struct Coverage {
    pub from_sec: u64,
    pub tip_sec: u64,
    pub synced_at_ms: u64,
}

impl Coverage {
    pub fn since(self, from_sec: u64) -> Option<u64> {
        // Widening a window must fetch the missing prefix before switching to tail-only reads.
        (self.tip_sec > 0 && self.from_sec <= from_sec)
            .then(|| self.tip_sec.saturating_sub(V3_MIRROR_OVERLAP_SEC))
    }
}

pub(crate) enum Stream {
    Metrics(Arc<Vec<MetricFrame>>, Arc<Vec<KernelInterval>>),
    Probes(Arc<Vec<ProbeAttempt>>),
}

#[derive(Deserialize)]
struct MetricRow {
    t: u64,
    w: u64,
    d: u64,
    q: u64,
    e: String,
    iface: Option<String>,
    x: [Option<f64>; 5],
    k: Option<[Option<u64>; 6]>,
}

pub(crate) fn valid_iface(name: &str) -> bool {
    (1..=15).contains(&name.len())
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
        && name.parse::<std::net::IpAddr>().is_err()
        && name
            .split('.')
            .skip(1)
            .all(|vlan| !vlan.is_empty() && vlan.bytes().all(|c| c.is_ascii_digit()))
}

// Preserve only the daemon's numeric epochs, UUIDs and compact revision fingerprints.
pub(crate) fn identifier(raw: &str) -> String {
    let suffix = raw
        .strip_prefix("rev-")
        .or_else(|| raw.strip_prefix('e'))
        .unwrap_or(raw);
    if !suffix.is_empty() && suffix.len() <= 64 && suffix.bytes().all(|b| b.is_ascii_hexdigit()) {
        raw.to_owned()
    } else {
        sha256_hex(raw.as_bytes())[..16].to_owned()
    }
}

fn prefix(node: &str) -> String {
    format!("{}-", &sha256_hex(node.as_bytes())[..32])
}

fn path_for(root: &Path, node: &str, binding: &str, stream: &str) -> PathBuf {
    let key = &sha256_hex(binding.as_bytes())[..32];
    root.join(V3_MIRROR_DIR)
        .join(format!("{}{key}-{stream}.jsonl.gz", prefix(node)))
}

fn encode(coverage: Coverage, stream: &Stream) -> io::Result<Vec<u8>> {
    let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
    fn line(gz: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
        serde_json::to_writer(&mut *gz, value)?;
        gz.write_all(b"\n")
    }
    line(&mut gz, &coverage)?;
    match stream {
        Stream::Metrics(metrics, kernels) => {
            for m in metrics.iter() {
                let kernel = kernels
                    .binary_search_by_key(&m.t_ms, |k| k.t_ms)
                    .ok()
                    .map(|i| {
                        let k = &kernels[i];
                        [
                            k.out_segs,
                            k.retrans_segs,
                            k.rx_packets,
                            k.rx_drops,
                            k.tx_packets,
                            k.tx_drops,
                        ]
                    });
                // MetricRow accepts this field order. Share interval metadata with the kernel counters.
                line(
                    &mut gz,
                    &(
                        m.t_ms,
                        m.width_ms,
                        m.covered_ms,
                        m.seq,
                        identifier(&m.epoch),
                        m.iface.as_deref().filter(|name| valid_iface(name)),
                        [m.cpu, m.mem, m.disk, m.rx_bps, m.tx_bps],
                        kernel,
                    ),
                )?;
            }
        }
        Stream::Probes(probes) => {
            for a in probes.iter().filter(|a| !a.is_trial) {
                let mut row = a.clone();
                row.session_epoch = row.session_epoch.as_deref().map(identifier);
                row.endpoint_epoch = identifier(&row.endpoint_epoch);
                row.target_version = identifier(&row.target_version);
                if !matches!(row.family.as_str(), "v4" | "v6") {
                    row.family = "unknown".into();
                }
                line(&mut gz, &row)?;
            }
        }
    }
    gz.finish()
}

fn decode(reader: impl Read, stream: &str) -> Option<(Coverage, Stream)> {
    // Never trust the gzip size trailer. Bound decompression even for a damaged local file.
    let limit = V3_MIRROR_MAX_BYTES * 2;
    let mut bytes = Vec::new();
    GzDecoder::new(reader)
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > limit {
        return None;
    }
    let mut lines = bytes.split(|b| *b == b'\n');
    let coverage: Coverage = serde_json::from_slice(lines.next()?).ok()?;
    let stream = if stream == "metrics" {
        let capacity = (bytes.len() / 100).min(TELEMETRY_REMOTE_METRIC_CAP);
        let mut metrics = Vec::with_capacity(capacity);
        let mut kernels = Vec::with_capacity(capacity);
        for row in lines
            .filter_map(|line| serde_json::from_slice::<MetricRow>(line).ok())
            .take(TELEMETRY_REMOTE_METRIC_CAP)
        {
            if row.t == 0 || row.t > coverage.synced_at_ms.saturating_add(row.w) || row.w == 0 {
                continue;
            }
            let [cpu, mem, disk, rx, tx] = row.x;
            let mut m = MetricFrame::from_point(
                row.t,
                row.w,
                DataSource::Remote,
                row.w >= 60_000,
                cpu,
                mem,
                disk,
                rx,
                tx,
            );
            m.seq = row.q;
            m.epoch = identifier(&row.e);
            m.covered_ms = row.d.min(row.w);
            m.iface = row.iface.filter(|s| valid_iface(s));
            metrics.push(m);
            if let Some([out_segs, retrans_segs, rx_packets, rx_drops, tx_packets, tx_drops]) =
                row.k
            {
                kernels.push(KernelInterval {
                    t_ms: row.t,
                    width_ms: row.w,
                    covered_ms: row.d.min(row.w),
                    out_segs,
                    retrans_segs,
                    rx_packets,
                    rx_drops,
                    tx_packets,
                    tx_drops,
                });
            }
        }
        if metrics.is_empty() {
            return None;
        }
        Stream::Metrics(Arc::new(metrics), Arc::new(kernels))
    } else {
        let probes: Vec<_> = lines
            .filter_map(|line| serde_json::from_slice::<ProbeAttempt>(line).ok())
            .filter(|a| {
                !a.is_trial
                    && a.t_ms > 0
                    && a.t_ms <= coverage.synced_at_ms.saturating_add(a.interval_ms)
            })
            .take(TELEMETRY_REMOTE_PROBE_CAP)
            .collect();
        if probes.is_empty() {
            return None;
        }
        Stream::Probes(Arc::new(probes))
    };
    Some((coverage, stream))
}

pub(crate) async fn read(
    node: &str,
    binding: &str,
    stream: &'static str,
) -> Option<(Coverage, Stream)> {
    let path = path_for(&resolve_panel_dir(), node, binding, stream);
    tokio::task::spawn_blocking(move || {
        let file = fs::File::open(&path).ok()?;
        if file.metadata().ok()?.len() > V3_MIRROR_MAX_BYTES {
            return None;
        }
        decode(io::BufReader::new(file), stream)
    })
    .await
    .ok()
    .flatten()
}

fn files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    match fs::read_dir(dir) {
        Ok(entries) => entries
            .filter_map(|entry| match entry {
                Ok(e) if e.file_name().to_string_lossy().ends_with(".jsonl.gz") => {
                    Some(Ok(e.path()))
                }
                Ok(_) => None,
                Err(e) => Some(Err(e)),
            })
            .collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

fn replace(path: &Path, body: &[u8], limit: u64) -> io::Result<()> {
    if body.len() as u64 > limit {
        return Err(io::Error::other("镜像超过空间上限"));
    }
    let dir = path.parent().expect("mirror directory");
    fs::create_dir_all(dir)?;
    let mut total = body.len() as u64;
    let mut victims = Vec::new();
    for file in files(dir)?.into_iter().filter(|file| file != path) {
        let meta = file.metadata()?;
        total += meta.len();
        victims.push((meta.modified()?, file, meta.len()));
    }
    victims.sort_unstable();
    let temp = dir
        .parent()
        .expect("data directory")
        .join(format!(".mirror-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        fs::write(&temp, body)?;
        for (_, victim, len) in victims {
            if total <= limit {
                break;
            }
            fs::remove_file(victim)?;
            total -= len;
        }
        let mut last_err = None;
        for attempt in 0..4 {
            match fs::rename(&temp, path) {
                Ok(()) => return Ok(()),
                Err(err) if err.kind() == io::ErrorKind::PermissionDenied && attempt < 3 => {
                    last_err = Some(err);
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
                Err(err) => return Err(err),
            }
        }
        Err(last_err.unwrap_or_else(|| io::Error::other("镜像替换失败")))
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

type Job = Box<dyn FnOnce() + Send>;
fn writer() -> &'static mpsc::Sender<Job> {
    static WRITER: OnceLock<mpsc::Sender<Job>> = OnceLock::new();
    WRITER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::spawn(move || {
            for job in rx {
                job();
            }
        });
        tx
    })
}

pub(crate) fn persist(
    node: &str,
    binding: &str,
    coverage: Coverage,
    stream: Stream,
    generation: u64,
) {
    let name = match stream {
        Stream::Metrics(..) => "metrics",
        Stream::Probes(..) => "probe",
    };
    let path = path_for(&resolve_panel_dir(), node, binding, name);
    let _ = writer().send(Box::new(move || {
        if generation != crate::telemetry_store::published_generation() {
            return;
        }
        if let Err(e) =
            encode(coverage, &stream).and_then(|body| replace(&path, &body, V3_MIRROR_MAX_BYTES))
        {
            eprintln!("NodeDeck v3 mirror write failed: {}", e.kind());
        }
    }));
}

fn barrier(job: impl FnOnce() -> io::Result<()> + Send + 'static) -> Result<(), String> {
    let (tx, rx) = mpsc::channel();
    writer()
        .send(Box::new(move || {
            let _ = tx.send(job());
        }))
        .map_err(|e| e.to_string())?;
    rx.recv()
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

pub(crate) fn clear(root: &Path, node: Option<&str>) -> Result<(), String> {
    let dir = root.join(V3_MIRROR_DIR);
    let prefix = node.map(prefix).unwrap_or_default();
    barrier(move || {
        for path in files(&dir)? {
            if path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with(&prefix))
            {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    })
}

pub(crate) fn flush() -> Result<(), String> {
    barrier(|| Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry_store::now_ms;

    fn metric(t: u64, sequence: u64) -> MetricFrame {
        let mut frame = MetricFrame::from_point(
            t,
            30_000,
            DataSource::Remote,
            false,
            Some(12.0),
            Some(32.0),
            None,
            Some(10.0),
            Some(20.0),
        );
        frame.seq = sequence;
        frame.epoch = "do-not-persist.example.com".into();
        frame.iface = Some("192.0.2.123".into());
        frame
    }

    #[test]
    fn v3_mirror_incremental_watermarks_and_corruption() {
        let now = now_ms();
        let start = now / 1000 - 3_600;
        let coverage = Coverage {
            from_sec: start,
            tip_sec: now / 1000,
            synced_at_ms: now,
        };
        assert_eq!(coverage.since(start), Some(now / 1000 - 60));
        assert_eq!(coverage.since(start - 1), None);
        let stream = Stream::Metrics(Arc::new(vec![metric(now, 42)]), Arc::default());
        let bytes = encode(coverage, &stream).unwrap();
        let mut plain = String::new();
        GzDecoder::new(&bytes[..])
            .read_to_string(&mut plain)
            .unwrap();
        assert!(!plain.contains("192.0.2.123") && !plain.contains("do-not-persist"));
        let mut damaged = GzEncoder::new(Vec::new(), Compression::fast());
        damaged
            .write_all(plain.replacen('\n', "\n{broken\n", 1).as_bytes())
            .unwrap();
        let damaged = damaged.finish().unwrap();
        let (_, Stream::Metrics(metrics, _)) = decode(&damaged[..], "metrics").unwrap() else {
            panic!()
        };
        assert_eq!(metrics[0].seq, 42);
        assert_eq!(metrics[0].rx_bps, Some(10.0));
        assert!(decode(&bytes[..bytes.len() - 4], "metrics").is_none());
    }

    #[test]
    fn v3_mirror_directory_budget_oldest_eviction_binding_and_scoped_clear() {
        let root = std::env::temp_dir().join(format!("nd-mirror-{}", uuid::Uuid::new_v4()));
        let a = path_for(&root, "../node", "binding", "metrics");
        let b = path_for(&root, "../node", "replacement", "metrics");
        let c = path_for(&root, "other", "binding", "probe");
        assert_ne!(a, b);
        assert!(!a.file_name().unwrap().to_string_lossy().contains("node"));
        replace(&a, &[0; 8], 16).unwrap();
        fs::File::options()
            .write(true)
            .open(&a)
            .unwrap()
            .set_modified(std::time::SystemTime::UNIX_EPOCH)
            .unwrap();
        replace(&b, &[1; 8], 16).unwrap();
        replace(&c, &[2; 8], 16).unwrap();
        assert!(!a.exists() && b.exists() && c.exists());
        assert!(replace(&c, &[3; 17], 16).is_err());
        clear(&root, Some("../node")).unwrap();
        assert!(!b.exists() && c.exists());
        clear(&root, None).unwrap();
        assert!(!c.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn v3_mirror_hydration_timing() {
        let now = now_ms();
        for (count, interval) in [(120, 30), (5040, 120)] {
            let rows: Vec<_> = (0..count)
                .map(|q| metric(now - (count - 1 - q) * interval * 1000, q))
                .collect();
            let coverage = Coverage {
                from_sec: now / 1000 - count * interval,
                tip_sec: now / 1000,
                synced_at_ms: now,
            };
            let bytes = encode(coverage, &Stream::Metrics(Arc::new(rows), Arc::default())).unwrap();
            let root = std::env::temp_dir().join(format!("nd-timing-{}", uuid::Uuid::new_v4()));
            let path = path_for(&root, "demo", "binding", "metrics");
            replace(&path, &bytes, V3_MIRROR_MAX_BYTES).unwrap();
            let start = std::time::Instant::now();
            let file = io::BufReader::new(fs::File::open(path).unwrap());
            let (_, Stream::Metrics(rows, _)) = decode(file, "metrics").unwrap() else {
                panic!()
            };
            let elapsed = start.elapsed().as_micros();
            assert_eq!(rows.len(), count as usize);
            println!(
                "v3 mirror read+decode {count} rows in {elapsed} us, {} compressed bytes",
                bytes.len()
            );
            fs::remove_dir_all(root).unwrap();
        }
    }
}
