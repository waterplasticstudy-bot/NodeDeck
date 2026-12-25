//! v3 遥测缝合编排、三网探针目标管理、3 秒即时对比测速与嵌入式并发 4 原子部署服务（纯 Rust 零 Tauri 依赖）

use crate::alpine::{
    apply_alpine_probe_targets, deploy_alpine_telemetry_v3, fetch_alpine_telemetry_caps,
    fetch_alpine_telemetry_page,
};
use crate::v3_mirror::{self, Coverage, Stream};
use crate::config_store::{load_config_async, try_update_config_async};
use crate::ssh_client::{PersistentSshClient, SshTarget};
use crate::telemetry_store::{
    cache_generation, clear_telemetry_cache_async, load_telemetry_cache_async, now_ms,
    record_probe_summary_snapshot, TelemetryCacheSnapshot, TelemetrySample,
};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use nodedeck_domain::constants::{
    LEGACY_PAGE_MAX_BYTES, LEGACY_PAGE_MAX_ROWS, V3_PAGE_GZIP_BYTES, V3_PAGE_MAX_BYTES, V3_PAGE_MAX_ROWS,
    MAIN_VPS_NODE_ID, PROBE_DEPLOY_MAX_CONCURRENCY, PROBE_DEPLOY_PLAN_TTL_MS,
    PROBE_MONTHLY_BUDGET_BYTES, PROBE_TRIAL_DEADLINE_MS, PROBE_TRIAL_ROUNDS,
    REMOTE_TELEMETRY_SCHEMA_VERSION, REMOTE_V3_MAX_BYTES, SSH_DEFAULT_CALL_TIMEOUT_MS,
    SSH_MUTATE_CALL_TIMEOUT_MS, TELEMETRY_READ_MAX_CONCURRENCY,
    TELEMETRY_REMOTE_MAX_PAGES, TELEMETRY_REMOTE_METRIC_CAP, TELEMETRY_REMOTE_PROBE_CAP,
    ORPHAN_CACHE_TTL_MS, TELEMETRY_FRAME_CACHE_CAP, TELEMETRY_REMOTE_FUTURE_MS, TELEMETRY_SLOT_MS,
};
use nodedeck_domain::model::{
    AppConfig, Carrier, CoreError, NatNodeConfig, ProbeProto, ProbeTarget, Tri,
};
use nodedeck_domain::node_pool::normalize_node_pool;
use nodedeck_domain::probe_policy::{
    compute_target_version, effective_interval_ms, effective_probe_targets_equal,
    resolve_effective_targets, resolve_comparison_targets, sha256_hex,
    validate_probe_policy, validate_probe_target,
};
use nodedeck_domain::telemetry_agg::{
    aggregate_probes, aggregate_telemetry, bucket_spec, build_fleet_pill,
    evaluate_trial_comparison, select_render_indices, summarize_attempts, AgentCaps,
    AttemptOutcome, DataSource, DeployInput, DeployJob, DeployPlan, DeployPlanRow, DeployRow,
    Failure, FleetPill, KernelInterval, MetricFrame, ProbeAttempt, ProbeFrame, QueryMode,
    SaveTargetRow, SaveTargetsInput, SaveTargetsResult, StorageBudget, StorageV3, TargetSnapshot,
    TelemetryFrame, TelemetryQuery, TrialInput, TrialResult, TrialRow, WindowId,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use tokio::sync::{Mutex, Semaphore};
use tokio::task::JoinSet;
use uuid::Uuid;

const TELEMETRY_V3_PY: &str = include_str!("../assets/nodedeck_telemetry_v3.py");
const TELEMETRY_V3_ALPINE_SH: &str = include_str!("../assets/nodedeck_telemetry_alpine.sh");

static PY_ASSET_CACHE: OnceLock<(String, String)> = OnceLock::new();
static SH_ASSET_CACHE: OnceLock<(String, String)> = OnceLock::new();

pub fn embedded_v3_py_b64_and_sha256() -> &'static (String, String) {
    PY_ASSET_CACHE.get_or_init(|| {
        let lf = TELEMETRY_V3_PY.replace('\r', "");
        let sha = sha256_hex(lf.as_bytes());
        (B64.encode(lf.as_bytes()), sha)
    })
}

pub fn embedded_v3_sh_b64_and_sha256() -> &'static (String, String) {
    SH_ASSET_CACHE.get_or_init(|| {
        let lf = TELEMETRY_V3_ALPINE_SH.replace('\r', "");
        let sha = sha256_hex(lf.as_bytes());
        (B64.encode(lf.as_bytes()), sha)
    })
}

pub type DeployProgressCallback = Arc<dyn Fn(String, u32, DeployRow, usize, usize) + Send + Sync>;

struct CachedDeployPlan {
    plan: DeployPlan,
    telemetry_only: bool,
    expected_revision: String,
    node_ids: Vec<String>,
}

struct StoredDeployJob {
    job: DeployJob,
    cancelled: Arc<AtomicBool>,
    telemetry_only: bool,
}

#[derive(Default)]
struct SubscriptionState {
    node_id: Option<String>,
    page: String,
    generation: u64,
}

#[derive(Clone)]
struct RemoteHistory<T> {
    binding_id: String,
    rows: Arc<Vec<T>>,
    coverage: Coverage,
    storage: Option<StorageV3>,
}

struct RemotePage {
    rows: Vec<Value>,
    server_ms: Option<u64>,
    storage: Option<Value>,
    started_ms: u64,
    coverage: Coverage,
    v3: bool,
}

fn cursor_value(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

fn unpack_rows(page: &mut Value) -> Result<Vec<Value>, CoreError> {
    let invalid = || CoreError::new("INVALID_HISTORY", "远端历史页损坏或超过上限", None);
    let Some(encoded) = page["rowsGzipB64"].as_str() else {
        return page["rows"].as_array_mut().map(std::mem::take).ok_or_else(invalid);
    };
    if encoded.len() > V3_PAGE_GZIP_BYTES.div_ceil(3) * 4 { return Err(invalid()); }
    let compressed = B64.decode(encoded).map_err(|_| invalid())?;
    let mut plain = Vec::new();
    flate2::read::GzDecoder::new(compressed.as_slice())
        .take(V3_PAGE_MAX_BYTES as u64 + 1)
        .read_to_end(&mut plain).map_err(|_| invalid())?;
    if plain.len() > V3_PAGE_MAX_BYTES { return Err(invalid()); }
    let rows: Vec<Value> = serde_json::from_slice(&plain).map_err(|_| invalid())?;
    if rows.len() > V3_PAGE_MAX_ROWS { return Err(invalid()); }
    Ok(rows)
}

pub struct ProbeService {
    ssh: Arc<PersistentSshClient>,
    read_sem: Arc<Semaphore>,
    write_sem: Arc<Semaphore>,
    telemetry_frames: Mutex<HashMap<String, TelemetryFrame>>,
    probe_frames: Mutex<HashMap<String, ProbeFrame>>,
    remote_metrics_cache: Mutex<HashMap<String, RemoteHistory<MetricFrame>>>,
    remote_probes_cache: Mutex<HashMap<String, RemoteHistory<ProbeAttempt>>>,
    remote_kernels_cache: Mutex<HashMap<String, RemoteHistory<KernelInterval>>>,
    cache_gate: Mutex<()>,
    cache_epoch: AtomicU64,
    deploy_plans: Mutex<HashMap<String, CachedDeployPlan>>,
    deploy_jobs: Arc<Mutex<HashMap<String, StoredDeployJob>>>,
    active_trials: Mutex<HashMap<String, Arc<AtomicBool>>>,
    subscription: Mutex<SubscriptionState>,
    frame_seq: AtomicU64,
}

impl ProbeService {
    pub fn new(ssh: Arc<PersistentSshClient>) -> Self {
        Self {
            ssh,
            read_sem: Arc::new(Semaphore::new(TELEMETRY_READ_MAX_CONCURRENCY)),
            write_sem: Arc::new(Semaphore::new(PROBE_DEPLOY_MAX_CONCURRENCY)),
            telemetry_frames: Mutex::new(HashMap::new()),
            probe_frames: Mutex::new(HashMap::new()),
            remote_metrics_cache: Mutex::new(HashMap::new()),
            remote_probes_cache: Mutex::new(HashMap::new()),
            remote_kernels_cache: Mutex::new(HashMap::new()),
            cache_gate: Mutex::new(()),
            cache_epoch: AtomicU64::new(0),
            deploy_plans: Mutex::new(HashMap::new()),
            deploy_jobs: Arc::new(Mutex::new(HashMap::new())),
            active_trials: Mutex::new(HashMap::new()),
            subscription: Mutex::new(SubscriptionState::default()),
            frame_seq: AtomicU64::new(1),
        }
    }

    pub async fn shutdown(&self) {
        let _ = tokio::task::spawn_blocking(|| {
            if let Err(err) = crate::telemetry_store::flush_telemetry_cache().and_then(|_| v3_mirror::flush()) {
                eprintln!("NodeDeck cache shutdown: {err}");
            }
        }).await;
        let trials = self.active_trials.lock().await;
        for flag in trials.values() {
            flag.store(true, Ordering::Release);
        }
        let jobs = self.deploy_jobs.lock().await;
        for st in jobs.values() {
            st.cancelled.store(true, Ordering::Release);
        }
    }

    fn next_frame_id(&self, prefix: &str) -> String {
        let seq = self.frame_seq.fetch_add(1, Ordering::Relaxed);
        format!("{prefix}-{seq}")
    }

    fn binding_id_for(cfg: &AppConfig, node_id: &str) -> String {
        if let Some(existing) = cfg.monitoring.binding_ids.get(node_id) {
            if !existing.trim().is_empty() {
                return existing.clone();
            }
        }
        let fingerprint = if node_id == MAIN_VPS_NODE_ID {
            format!("{}|{}|{}", cfg.host.trim(), cfg.ssh_port, cfg.user.trim())
        } else if let Some(n) = cfg.nat_nodes.iter().find(|n| n.id == node_id) {
            format!("{}|{}|{}", n.public_ip.trim(), n.ssh_port, n.ssh_user.trim())
        } else {
            node_id.to_string()
        };
        format!("bind-{}", &sha256_hex(fingerprint.as_bytes())[..12])
    }

    fn is_alpine_only(cfg: &AppConfig, node_id: &str) -> bool {
        node_id != MAIN_VPS_NODE_ID
            && cfg
                .nat_nodes
                .iter()
                .any(|n| n.id == node_id && n.node_role != "vps")
    }

    fn resolve_ssh_target(cfg: &AppConfig, node_id: &str) -> Result<SshTarget, CoreError> {
        if node_id == MAIN_VPS_NODE_ID {
            if cfg.host.trim().is_empty() {
                return Err(CoreError::new("NO_HOST", "主 VPS 尚未配置公网 IP", None));
            }
            return Ok(SshTarget {
                node_id: MAIN_VPS_NODE_ID.into(),
                host: cfg.host.trim().into(),
                ssh_port: cfg.ssh_port,
                user: if cfg.user.trim().is_empty() {
                    "root".into()
                } else {
                    cfg.user.trim().into()
                },
                key_path: cfg.key_path.clone(),
            });
        }
        let n = cfg
            .nat_nodes
            .iter()
            .find(|n| n.id == node_id)
            .ok_or_else(|| CoreError::validation(format!("未找到节点: {node_id}")))?;
        if n.public_ip.trim().is_empty() {
            return Err(CoreError::new("NO_HOST", "该节点尚未配置主机地址", None));
        }
        Ok(SshTarget {
            node_id: n.id.clone(),
            host: n.public_ip.trim().into(),
            ssh_port: if n.ssh_port == 0 { 22 } else { n.ssh_port },
            user: if n.ssh_user.trim().is_empty() {
                "root".into()
            } else {
                n.ssh_user.trim().into()
            },
            key_path: if n.ssh_key_path.trim().is_empty() {
                cfg.key_path.clone()
            } else {
                n.ssh_key_path.clone()
            },
        })
    }

    fn node_as_nat_view(cfg: &AppConfig, node_id: &str) -> Result<NatNodeConfig, CoreError> {
        if node_id == MAIN_VPS_NODE_ID {
            return Ok(NatNodeConfig {
                id: MAIN_VPS_NODE_ID.into(),
                name: cfg.name.clone(),
                node_role: "vps".into(),
                public_ip: cfg.host.clone(),
                ssh_port: cfg.ssh_port,
                ssh_user: cfg.user.clone(),
                ssh_key_path: cfg.key_path.clone(),
                singbox_config_path: if cfg.engine_profile.config_path.trim().is_empty() {
                    "/etc/sing-box/config.json".into()
                } else {
                    cfg.engine_profile.config_path.clone()
                },
                ..Default::default()
            });
        }
        cfg.nat_nodes
            .iter()
            .find(|n| n.id == node_id)
            .cloned()
            .ok_or_else(|| CoreError::validation(format!("未找到节点: {node_id}")))
    }

    fn validate_query(query: &TelemetryQuery) -> Result<(), CoreError> {
        if query.node_id.trim().is_empty() {
            return Err(CoreError::validation("nodeId 不能为空"));
        }
        if query.plot_width_px == 0 || query.plot_width_px > 8192 {
            return Err(CoreError::validation("plotWidthPx 必须在 1–8192 之间"));
        }
        if query.request_id.trim().is_empty() || query.request_id.len() > 128 {
            return Err(CoreError::validation("requestId 无效"));
        }
        Ok(())
    }

    async fn fetch_remote_pages(
        &self,
        cfg: &AppConfig,
        node_id: &str,
        stream: &str,
        from_sec: u64,
        to_sec: u64,
        previous: Coverage,
    ) -> Result<RemotePage, CoreError> {
        let _permit = self.read_sem.acquire().await
            .map_err(|_| CoreError::new("SCHEDULER_CLOSED", "调度器已关闭", None))?;
        let mut rows = Vec::new();
        let mut cursor = 0;
        let mut byte_cursor = None;
        let mut server_ms = None;
        let mut storage = None;
        let mut alpine = Self::is_alpine_only(cfg, node_id);
        let mut enhanced = !alpine;
        let mut started_ms = now_ms();
        let mut v3 = false;
        let since = previous.since(from_sec);
        for _ in 0..TELEMETRY_REMOTE_MAX_PAGES {
            let mut page = if alpine {
                let nat = Self::node_as_nat_view(cfg, node_id)?;
                fetch_alpine_telemetry_page(&nat, &cfg.key_path, stream, from_sec, to_sec, cursor).await?
            } else {
                let target = Self::resolve_ssh_target(cfg, node_id)?;
                let mut params = json!({
                    "stream":stream, "fromSec":from_sec, "toSec":to_sec,
                    "lookbackSec":to_sec.saturating_sub(from_sec), "cursor":cursor,
                    "maxRows":LEGACY_PAGE_MAX_ROWS, "maxBytes":LEGACY_PAGE_MAX_BYTES
                });
                if enhanced {
                    params["gzip"] = json!(true);
                    params["maxRows"] = json!(V3_PAGE_MAX_ROWS);
                    params["maxBytes"] = json!(V3_PAGE_MAX_BYTES);
                    if let Some(offset) = byte_cursor {
                        params["byteCursor"] = json!(offset);
                        if let Some(clock) = server_ms {
                            // Keep the first server-side window fixed across continuations.
                            let anchor: u64 = clock / 1000;
                            params["lookbackSec"] = Value::Null;
                            params["fromSec"] = json!(anchor.saturating_sub(to_sec.saturating_sub(from_sec)));
                            params["toSec"] = json!(anchor + 5);
                        }
                    }
                    if let Some(since) = since { params["sinceSec"] = json!(since); }
                }
                match self.ssh.call_target(&target, "telemetry_page", params, SSH_DEFAULT_CALL_TIMEOUT_MS).await {
                    Ok((val, _)) => val,
                    Err(e) if e.code == "NO_PYTHON3" || (enhanced && matches!(e.code.as_str(),
                        "INVALID_PARAMS" | "INVALID_ARGUMENT" | "VALIDATION" | "UNSUPPORTED" | "REMOTE_ERROR" | "BAD_REQUEST")) => {
                        // Old guards may reject unknown keys instead of ignoring them.
                        alpine = e.code == "NO_PYTHON3";
                        enhanced = false;
                        rows.clear();
                        cursor = 0;
                        byte_cursor = None;
                        server_ms = None;
                        storage = None;
                        started_ms = now_ms();
                        continue;
                    }
                    Err(e) => return Err(e),
                }
            };
            if cursor == 0 && byte_cursor.is_none() {
                server_ms = page["serverNowMs"].as_u64();
                storage = page.get("storageHealth").cloned();
                v3 = page["schema"].as_u64() == Some(3) || page["format"] == "v3";
            }
            enhanced &= page["rowsGzipB64"].is_string();
            rows.extend(unpack_rows(&mut page)?);
            if page["complete"].as_bool().unwrap_or(true) {
                let rows = Self::filter_future_rows(rows, server_ms);
                let tip_sec = rows.iter().filter_map(|r| r["t"].as_u64()).max().unwrap_or(0);
                let coverage = Coverage {
                    from_sec: if previous.from_sec == 0 { from_sec } else { previous.from_sec.min(from_sec) },
                    tip_sec: previous.tip_sec.max(tip_sec),
                    synced_at_ms: now_ms(),
                };
                return Ok(RemotePage { rows, server_ms, storage, started_ms, coverage, v3 });
            }
            let invalid = || CoreError::new("INVALID_CURSOR", "远端分页游标缺失或未前进", None);
            if enhanced {
                let next = cursor_value(&page["nextByteCursor"]).ok_or_else(invalid)?;
                if next <= byte_cursor.unwrap_or(0) { return Err(invalid()); }
                byte_cursor = Some(next);
            } else {
                let next = cursor_value(&page["nextCursor"]).ok_or_else(invalid)?;
                if next <= cursor { return Err(invalid()); }
                cursor = next;
            }
        }
        Err(CoreError::new("HISTORY_LIMIT", "远端历史超过单次读取上限", None))
    }

    fn decode_remote_metrics_rows(
        rows: &[Value],
        clock_offset_ms: i64,
    ) -> (Vec<MetricFrame>, Vec<KernelInterval>) {
        let mut metrics = Vec::with_capacity(rows.len());
        let mut kernels = Vec::new();
        for (idx, row) in rows.iter().enumerate() {
            let Some(t_sec) = row.get("t").and_then(Value::as_u64) else {
                continue;
            };
            let raw_ms = t_sec.saturating_mul(1000) as i64;
            let adj_ms = (raw_ms - clock_offset_ms).max(0) as u64;
            let version = row.get("v").and_then(Value::as_u64).unwrap_or(2);

            if version >= 3 {
                let adj_ms = ((adj_ms.saturating_add(TELEMETRY_SLOT_MS / 2)) / TELEMETRY_SLOT_MS) * TELEMETRY_SLOT_MS;
                let width_ms = row
                    .get("w")
                    .and_then(Value::as_u64)
                    .unwrap_or(30)
                    .saturating_mul(1000);
                let dt_ms = row.get("d").and_then(Value::as_u64).unwrap_or(width_ms).max(1);
                let seq = row.get("q").and_then(Value::as_u64).unwrap_or(idx as u64);
                let epoch = row.get("agentEpoch").and_then(Value::as_str).map(v3_mirror::identifier)
                    .unwrap_or_else(|| format!("e{}", row.get("e").and_then(Value::as_u64).unwrap_or(1)));
                let x = row.get("x").and_then(Value::as_array);
                let cpu = x
                    .and_then(|a| a.first())
                    .and_then(Value::as_f64)
                    .map(|v| v / 10.0);
                let mem = x
                    .and_then(|a| a.get(1))
                    .and_then(Value::as_f64)
                    .map(|v| v / 10.0);
                let disk = x
                    .and_then(|a| a.get(2))
                    .and_then(Value::as_f64)
                    .map(|v| v / 10.0);
                let rx_bps = x
                    .and_then(|a| a.get(3))
                    .and_then(Value::as_u64)
                    .map(|b| (b as f64) * 1000.0 / (dt_ms as f64));
                let tx_bps = x
                    .and_then(|a| a.get(4))
                    .and_then(Value::as_u64)
                    .map(|b| (b as f64) * 1000.0 / (dt_ms as f64));
                let mut mf = MetricFrame::from_point(
                    adj_ms,
                    width_ms,
                    DataSource::Remote,
                    width_ms >= 60_000,
                    cpu,
                    mem,
                    disk,
                    rx_bps,
                    tx_bps,
                );
                mf.iface = row.get("iface").and_then(Value::as_str).map(str::to_owned);
                mf.covered_ms = dt_ms.min(width_ms);
                mf.epoch = epoch;
                mf.seq = seq;
                metrics.push(mf);

                if let Some(k) = row.get("k").and_then(Value::as_array) {
                    let read_u = |i: usize| k.get(i).and_then(Value::as_u64);
                    let ki = KernelInterval {
                        t_ms: adj_ms,
                        width_ms,
                        covered_ms: dt_ms.min(width_ms),
                        out_segs: read_u(0),
                        retrans_segs: read_u(1),
                        rx_packets: read_u(2),
                        rx_drops: read_u(3),
                        tx_packets: read_u(5),
                        tx_drops: read_u(6),
                    };
                    if ki.out_segs.is_some() || ki.rx_packets.is_some() || ki.tx_packets.is_some() {
                        kernels.push(ki);
                    }
                }
            } else {
                // v2 兼容格式 `{"t":sec,"c":cpu,"m":mem,"d":disk,"rx":rxBps,"tx":txBps}`
                let cpu = row.get("c").and_then(Value::as_f64);
                let mem = row.get("m").and_then(Value::as_f64);
                let disk = row.get("d").and_then(Value::as_f64);
                let rx = row.get("rx").and_then(Value::as_f64);
                let tx = row.get("tx").and_then(Value::as_f64);
                let mut mf = MetricFrame::from_point(
                    adj_ms,
                    60_000,
                    DataSource::Remote,
                    true,
                    cpu,
                    mem,
                    disk,
                    rx,
                    tx,
                );
                mf.seq = t_sec;
                mf.iface = row.get("iface").and_then(Value::as_str).map(str::to_owned);
                metrics.push(mf);
            }
        }
        (metrics, kernels)
    }

    fn decode_probe_rows(
        rows: &[Value],
        effective: &Tri<Option<ProbeTarget>>,
        cadence_mode: nodedeck_domain::model::ProbeCadenceMode,
        clock_offset_ms: i64,
    ) -> Vec<ProbeAttempt> {
        let mut out = Vec::new();
        for (idx, row) in rows.iter().enumerate() {
            let Some(t_sec) = row.get("t").and_then(Value::as_u64) else {
                continue;
            };
            let adj_ms = ((t_sec.saturating_mul(1000) as i64) - clock_offset_ms).max(0) as u64;
            let seq = row.get("q").and_then(Value::as_u64).unwrap_or(idx as u64);
            let rev = row
                .get("r")
                .and_then(Value::as_str)
                .unwrap_or("rev-0")
                .to_string();
            let epoch = format!("e{}", row.get("e").and_then(Value::as_u64).unwrap_or(1));
            let Some(cells) = row.get("x").and_then(Value::as_array) else {
                continue;
            };
            for (c_idx, carrier) in Carrier::ALL.iter().copied().enumerate() {
                let Some(cell) = cells.get(c_idx).and_then(Value::as_array) else {
                    continue;
                };
                let Some(code) = cell.first().and_then(Value::as_u64) else {
                    continue;
                };
                let rtt_us = cell.get(1).and_then(Value::as_u64);
                let outcome = match code {
                    0 => AttemptOutcome::Ok,
                    1 => AttemptOutcome::Timeout,
                    2 => AttemptOutcome::Refused,
                    3 => AttemptOutcome::Unreachable,
                    4 => AttemptOutcome::DnsError,
                    5 => AttemptOutcome::Denied,
                    6 => AttemptOutcome::Unsupported,
                    7 => AttemptOutcome::BudgetPaused,
                    8 => AttemptOutcome::Skipped,
                    9 => AttemptOutcome::ParseError,
                    10 => AttemptOutcome::OkSubMs,
                    _ => AttemptOutcome::LocalError,
                };
                let target = effective.get(carrier);
                // The stored revision identifies the target used at collection time.
                // A current configuration cannot relabel historical attempts.
                let t_ver = if rev == "rev-0" {
                    target.as_ref().map(compute_target_version).unwrap_or_else(|| rev.clone())
                } else {
                    rev.clone()
                };
                let proto = match row.get("proto").and_then(|value| value.get(carrier.as_str())).and_then(Value::as_str) {
                    Some("icmp") => ProbeProto::Icmp,
                    Some("tcping") => ProbeProto::Tcping,
                    _ => target.as_ref().map(|t| t.proto).unwrap_or(ProbeProto::Tcping),
                };
                let fam = row.get("family")
                    .and_then(|families| families.get(carrier.as_str()))
                    .and_then(Value::as_str)
                    .filter(|family| matches!(*family, "v4" | "v6" | "unknown"))
                    .unwrap_or_else(|| if target.as_ref().is_some_and(|t| t.host.contains(':')) { "v6" } else { "v4" })
                    .to_owned();
                let interval = row.get("intervalMs").and_then(|value| value.get(carrier.as_str())).and_then(Value::as_u64)
                    .filter(|value| *value >= 1_000)
                    .unwrap_or_else(|| {
                        let mut historical = target.clone().unwrap_or(ProbeTarget {
                            host: String::new(), proto, port: None, timeout_ms: 1000,
                        });
                        historical.proto = proto;
                        effective_interval_ms(&historical, cadence_mode)
                    });
                out.push(ProbeAttempt {
                    carrier,
                    t_ms: adj_ms,
                    seq,
                    carrier_seq: row.get("carrierSeq").or_else(|| row.get("carrier_seq"))
                        .and_then(|v| v.get(carrier.as_str()).or_else(|| v.get(c_idx)))
                        .and_then(Value::as_u64),
                    session_epoch: row.get("sessionEpoch").or_else(|| row.get("session_epoch"))
                        .and_then(Value::as_str).map(v3_mirror::identifier),
                    outcome,
                    rtt_us,
                    target_version: t_ver,
                    endpoint_epoch: row.get("ep").and_then(|v| v.get(carrier.as_str()))
                        .and_then(Value::as_str)
                        .filter(|s| s.len() == 12 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                        .map_or_else(|| epoch.clone(), |s| format!("{epoch}{s}")),
                    effective_proto: proto,
                    family: fam,
                    interval_ms: interval,
                    precision_ms: Some(0.1),
                    is_trial: false,
                });
            }
        }
        out
    }

    fn local_samples_to_frames(samples: &[TelemetrySample], poll_sec: u64) -> Vec<MetricFrame> {
        let width_ms = poll_sec.clamp(5, 30).saturating_mul(1000);
        samples.iter()
            .flat_map(|slot| slot.slot_points.iter().flatten().chain(std::iter::once(slot)))
            .filter(|s| s.time > 0)
            .map(|s| {
            let mut frame = MetricFrame::from_point(s.time, width_ms, DataSource::Local, false,
                s.cpu, s.mem, s.disk, s.rx.map(|v| v as f64), s.tx.map(|v| v as f64));
            frame.iface = s.iface.clone();
            frame.epoch = s.agent_epoch.clone().unwrap_or_else(|| "local-v1".into());
            frame.seq = s.seq.unwrap_or(s.time);
            frame
        }).collect()
    }

    fn parse_caps_value(
        node_id: &str,
        binding_id: &str,
        desired_revision: &str,
        val: &Value,
    ) -> AgentCaps {
        let schema = val.get("schema").and_then(Value::as_u64).map(|v| v as u32);
        let v3_active = val.get("v3Active").and_then(Value::as_bool).unwrap_or(schema == Some(3));
        let v3_installed = val.get("v3Installed").and_then(Value::as_bool).unwrap_or(schema == Some(3));
        let sup = val
            .get("supervisor")
            .and_then(Value::as_str)
            .unwrap_or("none")
            .to_string();
        let status = if v3_installed && v3_active {
            "ready"
        } else if schema.unwrap_or(0) >= 2 {
            "legacy"
        } else if sup == "none" {
            "liveOnly"
        } else {
            "absent"
        };
        let methods = val
            .get("methods")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .filter_map(|s| match s {
                        "tcping" => Some(ProbeProto::Tcping),
                        "icmp" => Some(ProbeProto::Icmp),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_else(|| vec![ProbeProto::Tcping]);
        let features: Vec<String> = val
            .get("features")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        let read_tri = |key: &str| -> Tri<Option<u64>> {
            let obj = val.get(key).and_then(Value::as_object);
            Tri {
                ct: obj.and_then(|m| m.get("ct")).and_then(Value::as_u64),
                cu: obj.and_then(|m| m.get("cu")).and_then(Value::as_u64),
                cm: obj.and_then(|m| m.get("cm")).and_then(Value::as_u64),
            }
        };
        let transport = val.get("transport").and_then(Value::as_str).unwrap_or("pythonRpc");
        let remote_sha = val
            .get("v3sha")
            .and_then(Value::as_str)
            .or_else(|| features.iter().find_map(|feature| feature.strip_prefix("v3sha:")));
        let expected_sha = if transport == "posix" {
            &embedded_v3_sh_b64_and_sha256().1
        } else {
            &embedded_v3_py_b64_and_sha256().1
        };
        let update_available = status == "ready"
            && remote_sha.is_some_and(|sha| {
                let sha = sha.strip_prefix("v3sha:").unwrap_or(sha);
                matches!(sha.len(), 16 | 64)
                    && sha.bytes().all(|byte| byte.is_ascii_hexdigit())
                    && !sha[..16].eq_ignore_ascii_case(&expected_sha[..16])
            });
        AgentCaps {
            node_id: node_id.to_string(),
            binding_id: binding_id.to_string(),
            installation_id: val
                .get("installationId")
                .and_then(Value::as_str)
                .map(String::from),
            status: status.to_string(),
            update_available,
            agent_schema: schema,
            history_schema: schema,
            ledger_format: val.get("ledgerFormat").and_then(Value::as_u64).map(|v| v as u32),
            transport: transport.to_string(),
            supervisor: sup,
            methods,
            physical_interfaces: val["physicalInterfaces"].as_array().into_iter().flatten()
                .filter_map(Value::as_str).filter(|name| crate::v3_mirror::valid_iface(name))
                .map(str::to_owned).collect(),
            features,
            limitations: if status == "legacy" {
                vec!["当前节点为 v2 账本守护，升级 v3 后可启用独立 30s 采集与三网质量探针".into()]
            } else if status == "absent" {
                vec!["尚未安装 v3 独立遥测守护，点击一键部署即可开启 24/7 连续采集与三网探针".into()]
            } else {
                Vec::new()
            },
            last_heartbeat_at_ms: val.get("lastHeartbeatAtMs").and_then(Value::as_u64),
            effective_interval_ms: read_tri("effectiveIntervalMs"),
            next_due_at_ms: read_tri("nextDueAtMs"),
            desired_revision: desired_revision.to_string(),
            applied_revision: val
                .get("appliedRevision")
                .and_then(Value::as_str)
                .map(String::from),
        }
    }

    fn offline_caps(node_id: &str, binding_id: &str, desired_revision: &str, status: &str) -> AgentCaps {
        AgentCaps {
            node_id: node_id.to_string(),
            binding_id: binding_id.to_string(),
            installation_id: None,
            status: status.to_string(),
            update_available: false,
            agent_schema: None,
            history_schema: None,
            ledger_format: None,
            transport: "none".into(),
            supervisor: "none".into(),
            methods: Vec::new(),
            physical_interfaces: Vec::new(),
            features: Vec::new(),
            limitations: Vec::new(),
            last_heartbeat_at_ms: None,
            effective_interval_ms: Tri::default(),
            next_due_at_ms: Tri::default(),
            desired_revision: desired_revision.to_string(),
            applied_revision: None,
        }
    }

    fn storage_v3_from_health(val: Option<&Value>) -> Option<StorageV3> {
        let v = val?;
        Some(StorageV3 {
            requested_days: v
                .get("retentionDays")
                .and_then(Value::as_u64)
                .unwrap_or(7) as u32,
            used_bytes: v.get("usedBytes").and_then(Value::as_u64).unwrap_or(0),
            max_bytes: v
                .get("maxBytes")
                .and_then(Value::as_u64)
                .unwrap_or(REMOTE_V3_MAX_BYTES),
            ledger_bytes: v.get("ledgerBytes").and_then(Value::as_u64).unwrap_or(0),
            metrics_bytes: v.get("metricsBytes").and_then(Value::as_u64).unwrap_or(0),
            probe_bytes: v.get("v3ProbeBytes").or_else(|| v.get("probeBytes")).and_then(Value::as_u64).unwrap_or(0),
            reserved_bytes: 262_144,
            other_bytes: 0,
            allocated_bytes: v.get("usedBytes").and_then(Value::as_u64).unwrap_or(0),
            disk_free_bytes: v.get("diskFreeBytes").and_then(Value::as_u64).unwrap_or(0),
            disk_used_pct: v.get("diskUsedPct").and_then(Value::as_f64),
            guard: v
                .get("guard").or_else(|| v.get("guardStatus"))
                .and_then(Value::as_str)
                .unwrap_or("ok")
                .to_string(),
            ranges: Vec::new(),
            budget: StorageBudget {
                used_bytes: v.get("budgetUsedBytes").and_then(Value::as_u64).unwrap_or(0),
                reserved_bytes: 0,
                limit_bytes: PROBE_MONTHLY_BUDGET_BYTES,
                metering: "estimated".into(),
                reset_at_ms: None,
            },
            problems: Vec::new(),
        })
    }

    fn cache_token(&self) -> (u64, u64) {
        (cache_generation(), self.cache_epoch.load(Ordering::Acquire))
    }

    fn ensure_cache_token(&self, token: (u64, u64)) -> Result<(), CoreError> {
        if self.cache_token() != token {
            return Err(CoreError::new(
                "CACHE_CLEARED",
                "缓存已清空，请等待下一次采集",
                None,
            ));
        }
        Ok(())
    }

    pub(crate) async fn clear_local_cache(
        &self,
        node_id: Option<&str>,
    ) -> Result<TelemetryCacheSnapshot, CoreError> {
        // Keep history acceptance outside the entire generation change and disk barrier.
        let _gate = self.cache_gate.lock().await;
        let result = clear_telemetry_cache_async(node_id.map(str::to_owned)).await;
        self.clear_frames(node_id).await;
        result.map_err(|error| CoreError::new("CACHE_ERR", error, None))
    }

    pub async fn clear_node_caches(&self, node_id: Option<&str>) {
        let _gate = self.cache_gate.lock().await;
        let id = node_id.map(str::to_owned);
        let _ = tokio::task::spawn_blocking(move || {
            v3_mirror::clear(&crate::config_store::resolve_panel_dir(), id.as_deref())
        }).await;
        self.clear_frames(node_id).await;
    }

    async fn clear_frames(&self, node_id: Option<&str>) {
        self.cache_epoch.fetch_add(1, Ordering::AcqRel);
        self.telemetry_frames
            .lock()
            .await
            .retain(|_, f| node_id.is_some_and(|id| f.meta.node_id != id));
        self.probe_frames
            .lock()
            .await
            .retain(|_, f| node_id.is_some_and(|id| f.meta.node_id != id));
        self.remote_metrics_cache
            .lock()
            .await
            .retain(|id, _| node_id.is_some_and(|keep| keep != id));
        self.remote_probes_cache
            .lock()
            .await
            .retain(|id, _| node_id.is_some_and(|keep| keep != id));
        self.remote_kernels_cache
            .lock()
            .await
            .retain(|id, _| node_id.is_some_and(|keep| keep != id));
    }

    pub async fn cached_node_ids(&self) -> HashSet<String> {
        // C6: a page that has not been used in 24h must not keep an
        // unbound node alive forever. Expire all associated frame types.
        let _gate = self.cache_gate.lock().await;
        let cutoff = now_ms().saturating_sub(ORPHAN_CACHE_TTL_MS);
        let mut ids = HashSet::new();
        self.telemetry_frames.lock().await.retain(|_, frame| {
            if frame.meta.as_of_ms <= cutoff { return false; }
            ids.insert(frame.meta.node_id.clone());
            true
        });
        self.probe_frames.lock().await.retain(|_, frame| {
            if frame.meta.as_of_ms <= cutoff { return false; }
            ids.insert(frame.meta.node_id.clone());
            true
        });
        fn prune_pages<T>(pages: &mut HashMap<String, RemoteHistory<T>>, cutoff: u64, ids: &mut HashSet<String>) {
            pages.retain(|node, page| {
                if page.coverage.synced_at_ms <= cutoff && !ids.contains(node) { return false; }
                ids.insert(node.clone());
                true
            });
        }
        prune_pages(&mut *self.remote_metrics_cache.lock().await, cutoff, &mut ids);
        prune_pages(&mut *self.remote_probes_cache.lock().await, cutoff, &mut ids);
        prune_pages(&mut *self.remote_kernels_cache.lock().await, cutoff, &mut ids);
        ids
    }

    fn clock_offset(server_now: Option<u64>, started: u64) -> (i64, u64) {
        let uncertainty = now_ms().saturating_sub(started) / 2;
        (
            server_now.map_or(0, |server| {
                server as i64 - started.saturating_add(uncertainty) as i64
            }),
            uncertainty,
        )
    }

    fn merge_metric_rows(existing: &[MetricFrame], incoming: Vec<MetricFrame>) -> Vec<MetricFrame> {
        let mut rows = BTreeMap::new();
        for frame in existing.iter().cloned().chain(incoming) {
            // Source, epoch and sequence are stable across RTT clock corrections.
            rows.insert((frame.epoch.clone(), frame.seq), frame);
        }
        let mut rows: Vec<_> = rows.into_values().collect();
        rows.sort_by_key(|f| f.t_ms);
        let excess = rows.len().saturating_sub(TELEMETRY_REMOTE_METRIC_CAP);
        rows.drain(..excess);
        rows
    }

    async fn hydrate(
        &self, node: &str, binding: &str, stream: &'static str, token: (u64, u64),
    ) -> Result<Coverage, CoreError> {
        let cached = if stream == "metrics" {
            self.remote_metrics_cache.lock().await.get(node)
                .filter(|page| page.binding_id == binding).map(|page| page.coverage)
        } else {
            self.remote_probes_cache.lock().await.get(node)
                .filter(|page| page.binding_id == binding).map(|page| page.coverage)
        };
        if let Some(coverage) = cached { return Ok(coverage); }
        let Some((coverage, data)) = v3_mirror::read(node, binding, stream).await else {
            return Ok(Coverage::default());
        };
        let _gate = self.cache_gate.lock().await;
        self.ensure_cache_token(token)?;
        fn restore<T>(cache: &mut HashMap<String, RemoteHistory<T>>, node: &str, binding: &str, rows: Arc<Vec<T>>, coverage: Coverage) {
            if cache.get(node).is_none_or(|page| page.binding_id != binding) {
                cache.insert(node.into(), RemoteHistory { binding_id: binding.into(), rows, coverage, storage: None });
            }
        }
        match data {
            Stream::Probes(rows) => restore(&mut *self.remote_probes_cache.lock().await, node, binding, rows, coverage),
            Stream::Metrics(rows, kernels) => {
                restore(&mut *self.remote_metrics_cache.lock().await, node, binding, rows, coverage);
                restore(&mut *self.remote_kernels_cache.lock().await, node, binding, kernels, coverage);
            }
        }
        Ok(coverage)
    }

    fn merge_kernel_rows(existing: &[KernelInterval], incoming: Vec<KernelInterval>) -> Vec<KernelInterval> {
        let by_time: BTreeMap<_, _> = existing.iter().cloned().chain(incoming).map(|k| (k.t_ms, k)).collect();
        let excess = by_time.len().saturating_sub(TELEMETRY_REMOTE_METRIC_CAP);
        by_time.into_values().skip(excess).collect()
    }

    async fn accept_page(
        &self, cfg: &AppConfig, node: &str, binding: &str, stream: &str, page: RemotePage, token: (u64, u64),
    ) -> Result<u64, CoreError> {
        let (offset, uncertainty) = Self::clock_offset(page.server_ms, page.started_ms);
        let health = Self::storage_v3_from_health(page.storage.as_ref());
        let mut coverage = page.coverage;
        fn prior<'a, T>(
            cache: &'a HashMap<String, RemoteHistory<T>>, node: &str, binding: &str, coverage: &mut Coverage,
        ) -> &'a [T] {
            let Some(old) = cache.get(node).filter(|c| c.binding_id == binding) else { return &[]; };
            if old.coverage.from_sec > 0 { coverage.from_sec = coverage.from_sec.min(old.coverage.from_sec); }
            coverage.tip_sec = coverage.tip_sec.max(old.coverage.tip_sec);
            coverage.synced_at_ms = coverage.synced_at_ms.max(old.coverage.synced_at_ms);
            &old.rows
        }
        let _gate = self.cache_gate.lock().await;
        self.ensure_cache_token(token)?;
        let data = if stream == "probe" {
            let effective = resolve_effective_targets(&cfg.probe_policy, node);
            let incoming = Self::decode_probe_rows(&page.rows, &effective, cfg.probe_policy.cadence_mode, offset);
            let mut cache = self.remote_probes_cache.lock().await;
            let old = prior(&cache, node, binding, &mut coverage);
            let mut merged = BTreeMap::new();
            for a in old.iter().cloned().chain(incoming) { merged.insert(Self::probe_key(&a), a); }
            let mut rows: Vec<_> = merged.into_values().collect();
            rows.sort_by_key(|a| a.t_ms);
            rows.drain(..rows.len().saturating_sub(TELEMETRY_REMOTE_PROBE_CAP));
            let rows = Arc::new(rows);
            cache.insert(node.into(), RemoteHistory { binding_id: binding.into(), rows: rows.clone(), coverage, storage: health });
            Stream::Probes(rows)
        } else {
            let (metrics, kernels) = Self::decode_remote_metrics_rows(&page.rows, offset);
            let mut cache = self.remote_metrics_cache.lock().await;
            let mut kernel_cache = self.remote_kernels_cache.lock().await;
            let rows = Arc::new(Self::merge_metric_rows(prior(&cache, node, binding, &mut coverage), metrics));
            let kernels = Arc::new(Self::merge_kernel_rows(prior(&kernel_cache, node, binding, &mut coverage), kernels));
            cache.insert(node.into(), RemoteHistory { binding_id: binding.into(), rows: rows.clone(), coverage, storage: health.clone() });
            kernel_cache.insert(node.into(), RemoteHistory { binding_id: binding.into(), rows: kernels.clone(), coverage, storage: health });
            Stream::Metrics(rows, kernels)
        };
        if page.v3 && !page.rows.is_empty() {
            v3_mirror::persist(node, binding, coverage, data, token.0);
        }
        Ok(uncertainty)
    }

    async fn sync_stream(
        &self, cfg: &AppConfig, query: &TelemetryQuery, binding: &str, stream: &'static str, token: (u64, u64),
    ) -> Result<Option<u64>, CoreError> {
        let coverage = self.hydrate(&query.node_id, binding, stream, token).await?;
        if query.mode != QueryMode::Sync { return Ok(None); }
        let now = now_ms();
        let spec = bucket_spec(query.window, now);
        let from = spec.start_ms.saturating_sub(nodedeck_domain::constants::PROBE_JITTER_MAX_WINDOW_MS) / 1000;
        let page = self.fetch_remote_pages(cfg, &query.node_id, stream, from, now / 1000, coverage).await?;
        self.accept_page(cfg, &query.node_id, binding, stream, page, token).await.map(Some)
    }

    /// Local snapshots and cached remote pages are available without SSH.
    pub async fn fetch_stitched_history(
        &self,
        query: TelemetryQuery,
    ) -> Result<TelemetryFrame, CoreError> {
        Self::validate_query(&query)?;
        let token = self.cache_token();
        let cfg = load_config_async().await;
        let binding_id = Self::binding_id_for(&cfg, &query.node_id);
        if query.mode == QueryMode::Reproject {
            let _gate = self.cache_gate.lock().await;
            self.ensure_cache_token(token)?;
            let mut cache = self.telemetry_frames.lock().await;
            if let Some(existing) = query.frame_id.as_ref().and_then(|id| cache.get_mut(id)) {
                if existing.meta.node_id == query.node_id
                    && existing.meta.binding_id == binding_id
                    && existing.meta.window == query.window
                {
                    for series in &mut existing.series {
                        series.draw_indices = select_render_indices(
                            &series.points,
                            &existing.meta.gaps,
                            query.plot_width_px,
                        );
                    }
                    existing.meta.request_id = query.request_id;
                    return Ok(existing.clone());
                }
            }
            return Err(CoreError::new(
                "FRAME_EXPIRED",
                "图表投影缓存已过期，请重新读取缓存",
                None,
            ));
        }
        let as_of = now_ms();
        let spec = bucket_spec(query.window, as_of);
        let cache = load_telemetry_cache_async().await;
        let cached_node = cache.nodes.get(&query.node_id);
        let mut frames = cached_node
            .map(|n| Self::local_samples_to_frames(&n.samples, cfg.poll_interval_sec))
            .unwrap_or_default();
        let mut warnings = Vec::new();
        let sync = self.sync_stream(&cfg, &query, &binding_id, "metrics", token).await;
        let stale = sync.is_err();
        let uncertainty = sync.unwrap_or_default();
        if stale { warnings.push("REMOTE_UNAVAILABLE".into()); }
        let remote = self
            .remote_metrics_cache
            .lock()
            .await
            .get(&query.node_id)
            .filter(|c| c.binding_id == binding_id)
            .cloned();
        let mut last_sync = cached_node.map(|n| n.updated_at_ms);
        let mut storage =
            Self::storage_v3_from_health(cached_node.and_then(|n| n.storage_health.as_ref()));
        if let Some(remote) = remote {
            frames.extend(remote.rows.iter().cloned());
            last_sync = Some(remote.coverage.synced_at_ms);
            storage = remote.storage.or(storage);
        }
        if frames
            .iter()
            .any(|f| f.source == DataSource::Local && f.iface.is_none())
        {
            warnings.push("iface_mismatch".into());
        }
        let frame_id = self.next_frame_id("tf");
        let frame = aggregate_telemetry(
            &frames,
            &spec,
            &query.node_id,
            &binding_id,
            &query.request_id,
            &frame_id,
            query.plot_width_px,
            &[],
            last_sync,
            uncertainty,
            stale,
            warnings,
            storage,
        );
        let _gate = self.cache_gate.lock().await;
        self.ensure_cache_token(token)?;
        let mut store = self.telemetry_frames.lock().await;
        store.retain(|_, f| f.meta.node_id != query.node_id || f.meta.window != query.window);
        if store.len() >= TELEMETRY_FRAME_CACHE_CAP {
            if let Some(oldest) = store
                .iter()
                .min_by_key(|(_, f)| f.meta.as_of_ms)
                .map(|(id, _)| id.clone())
            {
                store.remove(&oldest);
            }
        }
        store.insert(frame_id, frame.clone());
        Ok(frame)
    }

    fn filter_future_rows(rows: Vec<Value>, server: Option<u64>) -> Vec<Value> {
        let upper = server
            .unwrap_or_else(now_ms)
            .saturating_add(TELEMETRY_REMOTE_FUTURE_MS)
            / 1000;
        rows.into_iter()
            .filter(|r| {
                r.get("t")
                    .and_then(Value::as_u64)
                    .is_some_and(|t| t <= upper)
            })
            .collect()
    }

    /// CacheOnly reuses both probe attempts and kernel intervals from prior syncs.
    pub async fn fetch_probe_history(
        &self,
        query: TelemetryQuery,
    ) -> Result<ProbeFrame, CoreError> {
        let cfg = load_config_async().await;
        let token = self.cache_token();
        let sync_summary = query.mode == QueryMode::Sync && query.window == WindowId::M15;
        let frame = self.fetch_probe_history_with_config(query, &cfg).await?;
        // The 15-minute view already read both streams. Reuse its frame without an extra SSH call.
        if sync_summary && !frame.meta.stale {
            let nid = frame.meta.node_id.clone();
            let binding = &frame.meta.binding_id;
            let cache = load_telemetry_cache_async().await;
            if let Some(caps) = cache.nodes.get(&nid).and_then(|c| c.agent_caps.as_ref())
                .filter(|c| c.status == "ready" && Self::caps_match(c, &nid, binding, &cfg.probe_policy.revision))
            {
                self.ensure_cache_token(token)?;
                let pill = build_fleet_pill(&nid, binding, &frame, caps.clone(), None);
                let _ = tokio::task::spawn_blocking(move || {
                    record_probe_summary_snapshot(&nid, Some(pill), None, token.0);
                }).await;
            }
        }
        Ok(frame)
    }

    fn caps_match(caps: &AgentCaps, node: &str, binding: &str, revision: &str) -> bool {
        caps.node_id == node && caps.binding_id == binding && caps.desired_revision == revision
    }

    async fn fetch_probe_history_with_config(
        &self,
        query: TelemetryQuery,
        cfg: &AppConfig,
    ) -> Result<ProbeFrame, CoreError> {
        Self::validate_query(&query)?;
        let token = self.cache_token();
        let binding_id = Self::binding_id_for(cfg, &query.node_id);
        if query.mode == QueryMode::Reproject {
            let _gate = self.cache_gate.lock().await;
            self.ensure_cache_token(token)?;
            let mut cache = self.probe_frames.lock().await;
            if let Some(existing) = query.frame_id.as_ref().and_then(|id| cache.get_mut(id)) {
                if existing.meta.node_id == query.node_id
                    && existing.meta.binding_id == binding_id
                    && existing.meta.window == query.window
                {
                    existing.meta.request_id = query.request_id;
                    return Ok(existing.clone());
                }
            }
            return Err(CoreError::new("FRAME_EXPIRED", "探针投影缓存已过期", None));
        }
        let as_of = now_ms();
        let spec = bucket_spec(query.window, as_of);
        let mut warnings = Vec::new();
        // An unavailable stream must not cancel a useful sibling response.
        let sync = async |stream| {
            let result = self.sync_stream(cfg, &query, &binding_id, stream, token).await;
            self.ensure_cache_token(token)?;
            Ok::<_, CoreError>(result.is_ok())
        };
        let (probes_ok, metrics_ok) = tokio::try_join!(sync("probe"), sync("metrics"))?;
        let stale = !probes_ok || !metrics_ok;
        if stale { warnings.push("REMOTE_UNAVAILABLE".into()); }
        let probes = self
            .remote_probes_cache
            .lock()
            .await
            .get(&query.node_id)
            .filter(|c| c.binding_id == binding_id)
            .cloned();
        let kernels = self
            .remote_kernels_cache
            .lock()
            .await
            .get(&query.node_id)
            .filter(|c| c.binding_id == binding_id)
            .cloned();
        let frame_id = self.next_frame_id("pf");
        let frame = aggregate_probes(
            probes.as_ref().map_or(&[], |c| c.rows.as_slice()),
            kernels.as_ref().map_or(&[], |c| c.rows.as_slice()),
            &spec,
            &cfg.probe_policy,
            &query.node_id,
            &binding_id,
            &query.request_id,
            &frame_id,
            query.plot_width_px,
            DataSource::Remote,
            &[],
            probes.as_ref().map(|c| c.coverage.synced_at_ms),
            stale,
            warnings,
            probes
                .as_ref()
                .and_then(|c| c.storage.clone())
                .or_else(|| kernels.as_ref().and_then(|c| c.storage.clone())),
        );
        let _gate = self.cache_gate.lock().await;
        self.ensure_cache_token(token)?;
        let mut store = self.probe_frames.lock().await;
        store.retain(|_, f| f.meta.node_id != query.node_id || f.meta.window != query.window);
        if store.len() >= TELEMETRY_FRAME_CACHE_CAP {
            if let Some(oldest) = store
                .iter()
                .min_by_key(|(_, f)| f.meta.as_of_ms)
                .map(|(id, _)| id.clone())
            {
                store.remove(&oldest);
            }
        }
        store.insert(frame_id, frame.clone());
        Ok(frame)
    }

    fn probe_key(a: &ProbeAttempt) -> (String, String, u64) {
        (
            format!("{}:{:?}", a.carrier.as_str(), a.effective_proto),
            a.session_epoch
                .clone()
                .unwrap_or_else(|| a.endpoint_epoch.clone()),
            a.carrier_seq.unwrap_or(a.seq),
        )
    }

    async fn fetch_node_caps_inner(&self, cfg: &AppConfig, node_id: &str) -> Result<AgentCaps, CoreError> {
        Self::fetch_node_caps_with(&self.ssh, cfg, node_id).await
    }

    async fn fetch_node_caps_with(
        ssh: &PersistentSshClient,
        cfg: &AppConfig,
        node_id: &str,
    ) -> Result<AgentCaps, CoreError> {
        let binding_id = Self::binding_id_for(cfg, node_id);
        let desired_rev = &cfg.probe_policy.revision;
        let val = if Self::is_alpine_only(cfg, node_id) {
            let nat = Self::node_as_nat_view(cfg, node_id)?;
            fetch_alpine_telemetry_caps(&nat, &cfg.key_path).await?
        } else {
            let target = Self::resolve_ssh_target(cfg, node_id)?;
            match ssh
                .call_target(&target, "telemetry_caps", json!({}), SSH_DEFAULT_CALL_TIMEOUT_MS)
                .await
            {
                Ok((v, _)) => v,
                Err(e) if e.code == "NO_PYTHON3" => {
                    let nat = Self::node_as_nat_view(cfg, node_id)?;
                    fetch_alpine_telemetry_caps(&nat, &cfg.key_path).await?
                }
                Err(e) => return Err(e),
            }
        };
        Ok(Self::parse_caps_value(node_id, &binding_id, desired_rev, &val))
    }

    /// 3. 批量获取全部节点的 Fleet 三联胶囊摘要（cacheOnly 零网络，sync 受读并发 8 限流）
    pub async fn fetch_fleet_probe_summary(
        self: &Arc<Self>,
        node_ids: Vec<String>,
        mode: &str,
    ) -> Result<Vec<FleetPill>, CoreError> {
        let token = self.cache_token();
        let generation = token.0;
        let cfg = Arc::new(load_config_async().await);
        let pool = normalize_node_pool(&cfg);
        let valid_ids: HashSet<String> = pool.into_iter().map(|n| n.id).collect();
        let mut dedup_ids = Vec::new();
        let mut seen = HashSet::new();
        for id in node_ids {
            if valid_ids.contains(&id) && seen.insert(id.clone()) {
                dedup_ids.push(id);
            }
        }
        if dedup_ids.is_empty() {
            return Ok(Vec::new());
        }
        if mode == "cacheOnly" {
            let cache = load_telemetry_cache_async().await;
            let as_of = now_ms();
            let mut pills = Vec::with_capacity(dedup_ids.len());
            for nid in dedup_ids {
                let binding_id = Self::binding_id_for(&cfg, &nid);
                let valid = |caps: &AgentCaps| Self::caps_match(caps, &nid, &binding_id, &cfg.probe_policy.revision);
                if let Some(mut p) = cache.nodes.get(&nid).and_then(|c| c.probe_summary.as_ref())
                    .filter(|p| p.node_id == nid && p.binding_id == binding_id && valid(&p.caps)).cloned()
                {
                    p.refresh_freshness(as_of);
                    pills.push(p);
                } else {
                    let caps = cache
                        .nodes
                        .get(&nid)
                        .and_then(|c| c.agent_caps.as_ref()).filter(|c| valid(c)).cloned()
                        .unwrap_or_else(|| {
                            Self::offline_caps(&nid, &binding_id, &cfg.probe_policy.revision, "unknown")
                        });
                    let empty_spec = bucket_spec(WindowId::M15, as_of);
                    let empty_pf = aggregate_probes(
                        &[],
                        &[],
                        &empty_spec,
                        &cfg.probe_policy,
                        &nid,
                        &binding_id,
                        "fleet-cache",
                        "pf-cache",
                        180,
                        DataSource::Local,
                        &[],
                        None,
                        true,
                        Vec::new(),
                        None,
                    );
                    pills.push(build_fleet_pill(&nid, &binding_id, &empty_pf, caps, None));
                }
            }
            return Ok(pills);
        }

        // 全节点真正并发读取能力与 15m 三网摘要（受 read_sem=8 限流，消除队头阻塞）
        let mut results: Vec<Option<FleetPill>> = vec![None; dedup_ids.len()];
        let mut join_set = JoinSet::new();
        for (idx, nid) in dedup_ids.into_iter().enumerate() {
            let service = self.clone();
            let cfg = cfg.clone();
            join_set.spawn(async move {
                let binding_id = Self::binding_id_for(&cfg, &nid);
                let caps_res = {
                    let _permit = service.read_sem.acquire().await;
                    service.fetch_node_caps_inner(&cfg, &nid).await
                };
                let (caps, err) = match caps_res {
                    Ok(c) => (c, None),
                    Err(e) => (
                        Self::offline_caps(&nid, &binding_id, &cfg.probe_policy.revision, "offline"),
                        Some(Failure { code: e.code, error: e.error, retryable: true, retry_after_ms: Some(5_000) }),
                    ),
                };
                service.ensure_cache_token(token)?;
                let query = TelemetryQuery {
                    node_id: nid.clone(), window: WindowId::M15, plot_width_px: 260,
                    mode: if caps.status == "ready" { QueryMode::Sync } else { QueryMode::CacheOnly },
                    request_id: format!("fleet-{idx}"), frame_id: None,
                };
                let pf = service.fetch_probe_history_with_config(query, &cfg).await?;
                let pill = build_fleet_pill(&nid, &binding_id, &pf, caps.clone(), err);
                let saved = pill.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    record_probe_summary_snapshot(&nid, Some(saved), Some(caps), generation);
                }).await;
                Ok::<_, CoreError>((idx, pill))
            });
        }
        while let Some(res) = join_set.join_next().await {
            let (idx, pill) = res.map_err(|_| CoreError::new("FLEET_TASK", "三网摘要任务异常", None))??;
            results[idx] = Some(pill);
        }
        self.ensure_cache_token(token)?;
        Ok(results.into_iter().flatten().collect())
    }

    /// 4. 读取单节点探针目标快照（全局策略 + 本机期望生效值 + 远端已确认值 + 能力握手）
    pub async fn get_probe_targets(
        &self,
        node_id: &str,
        refresh: bool,
    ) -> Result<TargetSnapshot, CoreError> {
        let generation = cache_generation();
        let cfg = load_config_async().await;
        let binding_id = Self::binding_id_for(&cfg, node_id);
        let effective = resolve_effective_targets(&cfg.probe_policy, node_id);
        let cache = load_telemetry_cache_async().await;
        let mut caps = cache
            .nodes
            .get(node_id)
            .and_then(|c| c.agent_caps.as_ref())
            .filter(|c| Self::caps_match(c, node_id, &binding_id, &cfg.probe_policy.revision)).cloned()
            .unwrap_or_else(|| Self::offline_caps(node_id, &binding_id, &cfg.probe_policy.revision, "unknown"));
        let mut sync_error = None;
        let mut applied = None;

        if refresh {
            match self.fetch_node_caps_inner(&cfg, node_id).await {
                Ok(fresh_caps) => {
                    caps = fresh_caps.clone();
                    let nid = node_id.to_string();
                    let _ = tokio::task::spawn_blocking(move || {
                        record_probe_summary_snapshot(&nid, None, Some(fresh_caps), generation);
                    })
                    .await;
                    if !Self::is_alpine_only(&cfg, node_id) && caps.status == "ready" {
                        if let Ok(target) = Self::resolve_ssh_target(&cfg, node_id) {
                            if let Ok((v, _)) = self
                                .ssh
                                .call_target(&target, "probe_targets_get", json!({}), SSH_DEFAULT_CALL_TIMEOUT_MS)
                                .await
                            {
                                if let Some(t_obj) = v.get("targets").and_then(|x| x.get("targets")) {
                                    applied = serde_json::from_value::<Tri<Option<ProbeTarget>>>(t_obj.clone()).ok();
                                }
                            }
                        }
                    }
                }
                Err(e) => {
                    sync_error = Some(e.error);
                }
            }
        }

        Ok(TargetSnapshot {
            estimated_monthly_bytes: nodedeck_domain::probe_policy::estimate_policy_monthly_probe_bytes(
                &cfg.probe_policy, node_id,
            ),
            node_id: node_id.to_string(),
            policy: cfg.probe_policy,
            effective,
            applied,
            caps,
            sync_error,
        })
    }

    async fn push_targets_with(
        ssh: &PersistentSshClient,
        cfg: &AppConfig,
        node_id: &str,
        revision: &str,
    ) -> Result<(), CoreError> {
        let effective = resolve_effective_targets(&cfg.probe_policy, node_id);
        let interface = cfg.probe_policy.egress_interfaces.get(node_id);
        if Self::is_alpine_only(cfg, node_id) {
            if cfg.probe_policy.dual_protocol {
                return Err(CoreError::validation("Alpine 探针暂不支持双协议，请使用单协议或 Python 守护"));
            }
            if interface.is_some() {
                return Err(CoreError::validation("Alpine 探针暂不支持指定出口网卡"));
            }
            let nat = Self::node_as_nat_view(cfg, node_id)?;
            let mut lines = Vec::new();
            for carrier in Carrier::ALL {
                if let Some(t) = effective.get(carrier) {
                    let proto = match t.proto {
                        ProbeProto::Tcping => "tcping",
                        ProbeProto::Icmp => "icmp",
                    };
                    let to_s = u64::from(t.timeout_ms).div_ceil(1000).max(1);
                    lines.push(format!("{}\t{}\t{}\t{}", carrier.as_str(), t.host, proto, to_s));
                }
            }
            apply_alpine_probe_targets(&nat, &cfg.key_path, &lines.join("\n")).await?;
            return Ok(());
        }
        let target = Self::resolve_ssh_target(cfg, node_id)?;
        let payload = json!({
            "schema": REMOTE_TELEMETRY_SCHEMA_VERSION,
            "revision": revision,
            "enabled": cfg.probe_policy.enabled,
            "cadenceMode": cfg.probe_policy.cadence_mode,
            "egressInterface": interface,
            "targets": effective,
            "dualProtocol": cfg.probe_policy.dual_protocol,
            "comparisonTargets": resolve_comparison_targets(&cfg.probe_policy, node_id),
        });
        let params = json!({
            "payload": payload,
            "requiredDaemonSha": (interface.is_some() || cfg.probe_policy.dual_protocol).then(|| &embedded_v3_py_b64_and_sha256().1),
        });
        ssh.call_target(&target, "targets_apply", params, SSH_MUTATE_CALL_TIMEOUT_MS)
            .await?;
        Ok(())
    }

    /// 5. 校验、CAS 落盘并并发 ≤4 下发三网探针目标策略
    pub async fn save_probe_targets(
        &self,
        req: SaveTargetsInput,
    ) -> Result<SaveTargetsResult, CoreError> {
        if !matches!(req.scope.as_str(), "global" | "node") {
            return Err(CoreError::validation("scope 仅允许 global 或 node"));
        }
        let current_cfg = load_config_async().await;
        let valid_node_ids: Vec<String> = normalize_node_pool(&current_cfg)
            .into_iter()
            .map(|n| n.id)
            .collect();
        if !current_cfg.probe_policy.includes_node(&req.node_id) {
            return Err(CoreError::validation("此节点未启用三网探测，请选择线路机"));
        }
        let validated = validate_probe_policy(&req.policy, &valid_node_ids, false)?;
        let expected_rev = req.expected_revision.clone();
        let saved_cfg = try_update_config_async(move |cfg| {
            if !expected_rev.is_empty() && cfg.probe_policy.revision != expected_rev {
                return Err(format!(
                    "REVISION_CONFLICT: 配置已被其他操作更新（期望 {expected_rev}，当前 {}）",
                    cfg.probe_policy.revision
                ));
            }
            let mut next_pol = validated;
            // Editing targets cannot expand the set of machines allowed to run probes.
            next_pol.probe_node_ids.clone_from(&cfg.probe_policy.probe_node_ids);
            let node_ids: Vec<_> = normalize_node_pool(cfg).into_iter().map(|node| node.id).collect();
            next_pol.revision = if cfg.probe_policy.revision != "rev-0"
                && effective_probe_targets_equal(&cfg.probe_policy, &next_pol, &node_ids)
            {
                cfg.probe_policy.revision.clone()
            } else {
                format!("rev-{}", &Uuid::new_v4().simple().to_string()[..10])
            };
            cfg.probe_policy = next_pol;
            Ok(())
        })
        .await
        .map_err(|msg| {
            if msg.starts_with("REVISION_CONFLICT:") {
                CoreError::new("REVISION_CONFLICT", msg, None)
            } else {
                CoreError::validation(msg)
            }
        })?;

        let new_rev = saved_cfg.probe_policy.revision.clone();
        let apply_ids: Vec<String> = if req.scope == "node" || req.apply_node_ids.is_empty() {
            vec![req.node_id.clone()]
        } else {
            req.apply_node_ids
                .into_iter()
                .filter(|id| valid_node_ids.contains(id) && saved_cfg.probe_policy.includes_node(id))
                .collect()
        };

        // 并发 ≤4 向全部目标节点下发配置并触发 SIGHUP 秒级首测
        let saved_arc = Arc::new(saved_cfg);
        let mut rows_slot: Vec<Option<SaveTargetRow>> = vec![None; apply_ids.len()];
        let mut push_set: JoinSet<(usize, SaveTargetRow)> = JoinSet::new();
        for (idx, nid) in apply_ids.into_iter().enumerate() {
            let ssh = self.ssh.clone();
            let write_sem = self.write_sem.clone();
            let cfg_c = saved_arc.clone();
            let rev_c = new_rev.clone();
            push_set.spawn(async move {
                let _permit = write_sem.acquire().await;
                let op_id = format!("op-{}", &Uuid::new_v4().simple().to_string()[..8]);
                let row = match Self::push_targets_with(&ssh, &cfg_c, &nid, &rev_c).await {
                    Ok(()) => SaveTargetRow {
                        node_id: nid,
                        state: "applied".into(),
                        operation_id: op_id,
                        applied_revision: Some(rev_c),
                        next_due_at_ms: Tri::default(),
                        error: None,
                    },
                    Err(e) => SaveTargetRow {
                        node_id: nid,
                        state: "pending".into(),
                        operation_id: op_id,
                        applied_revision: None,
                        next_due_at_ms: Tri::default(),
                        error: Some(Failure {
                            code: e.code,
                            error: e.error,
                            retryable: true,
                            retry_after_ms: Some(5_000),
                        }),
                    },
                };
                (idx, row)
            });
        }
        while let Some(res) = push_set.join_next().await {
            if let Ok((idx, row)) = res {
                rows_slot[idx] = Some(row);
            }
        }
        let rows: Vec<SaveTargetRow> = rows_slot.into_iter().flatten().collect();

        let snapshot = self.get_probe_targets(&req.node_id, false).await?;
        Ok(SaveTargetsResult {
            saved_revision: new_rev,
            snapshot,
            rows,
        })
    }

    /// A failed node is a partial result. The other machines still finish their own trial.
    pub async fn run_probe_trial_fleet(self: &Arc<Self>, request: TrialInput) -> Result<Vec<TrialResult>, CoreError> {
        let cfg = Arc::new(load_config_async().await);
        let nodes: Vec<_> = normalize_node_pool(&cfg).into_iter()
            .filter(|n| cfg.probe_policy.includes_node(&n.id)).collect();
        if nodes.is_empty() { return Err(CoreError::validation("请先选择参与三网探测的节点")); }
        let mut tasks = JoinSet::new();
        let started = now_ms();
        for (index, node) in nodes.into_iter().enumerate() {
            let service = self.clone();
            let cfg = cfg.clone();
            let req = TrialInput {
                node_id: node.id.clone(),
                binding_id: Self::binding_id_for(&cfg, &node.id),
                client_request_id: format!("{}:{index}", request.client_request_id),
                ..request.clone()
            };
            tasks.spawn(async move {
                let id = req.client_request_id.clone();
                let result = service.trial_with_config(req, &cfg).await.unwrap_or_else(|err| TrialResult {
                    trial_id: format!("trial-{}", Uuid::new_v4().simple()),
                    node_id: node.id, client_request_id: id, started_at_ms: started,
                    deadline_ms: started.saturating_add(PROBE_TRIAL_DEADLINE_MS),
                    rounds: PROBE_TRIAL_ROUNDS, rows: Vec::new(), partial: true, error: Some(err.error),
                });
                (index, result)
            });
        }
        let mut results = BTreeMap::new();
        while let Some(row) = tasks.join_next().await {
            let (index, value) = row.map_err(|_| CoreError::new("TRIAL_TASK", "即时测速任务异常", None))?;
            results.insert(index, value);
        }
        Ok(results.into_values().collect())
    }

    /// 6. 3 秒硬截止 5 轮即时对比测速（候选与当前旧目标 24h 基线同口径对比，不写入主图）
    pub async fn run_probe_now(&self, req: TrialInput) -> Result<TrialResult, CoreError> {
        let cfg = load_config_async().await;
        self.trial_with_config(req, &cfg).await
    }

    async fn trial_with_config(&self, req: TrialInput, cfg: &AppConfig) -> Result<TrialResult, CoreError> {
        if !cfg.probe_policy.includes_node(&req.node_id) {
            return Err(CoreError::validation("此节点未启用三网探测，请选择线路机"));
        }
        let started = now_ms();
        let deadline_ms = started.saturating_add(PROBE_TRIAL_DEADLINE_MS);
        let trial_id = format!("trial-{}", &Uuid::new_v4().simple().to_string()[..10]);

        let mut validated_candidates: Tri<Option<ProbeTarget>> = Tri::default();
        let mut any_cand = false;
        for carrier in Carrier::ALL {
            if let Some(cand) = req.candidates.get(carrier) {
                let clean = validate_probe_target(cand, &cfg.probe_policy.approved_endpoints, false)?;
                *validated_candidates.get_mut(carrier) = Some(clean);
                any_cand = true;
            }
        }
        if !any_cand {
            return Err(CoreError::validation("请至少提供一个待测候选目标"));
        }

        let target = Self::resolve_ssh_target(cfg, &req.node_id)?;
        let cancel_flag = Arc::new(AtomicBool::new(false));
        self.active_trials
            .lock()
            .await
            .insert(req.client_request_id.clone(), Arc::clone(&cancel_flag));

        let baseline_to_ms = started;
        let baseline_from_ms = started.saturating_sub(WindowId::D1.window_ms());
        let baseline = self.fetch_probe_history_with_config(TelemetryQuery {
            node_id: req.node_id.clone(), window: WindowId::D1, plot_width_px: 240,
            mode: QueryMode::CacheOnly, request_id: format!("base-{trial_id}"), frame_id: None,
        }, cfg);
        let sample = self.ssh.call_target(
            &target, "probe_once",
            json!({
                "candidates": validated_candidates,
                "egressInterface": cfg.probe_policy.egress_interfaces.get(&req.node_id),
                "deadlineMs": PROBE_TRIAL_DEADLINE_MS
            }),
            PROBE_TRIAL_DEADLINE_MS,
        );
        let result = tokio::time::timeout(std::time::Duration::from_millis(PROBE_TRIAL_DEADLINE_MS),
            async { tokio::join!(baseline, sample) }).await;
        self.active_trials.lock().await.remove(&req.client_request_id);
        if cancel_flag.load(Ordering::Acquire) {
            return Err(CoreError::new("CANCELLED", "已取消即时测速", None));
        }
        let (baseline_frame, raw) = result.map_err(|_| CoreError::new("TRIAL_TIMEOUT", "3 秒内未收到测速结果", None))?;
        let baseline_frame = baseline_frame.ok();
        let (val, _) = raw?;
        let results_obj = val.get("results").and_then(Value::as_object);
        let current_eff = resolve_effective_targets(&cfg.probe_policy, &req.node_id);

        let mut rows = Vec::new();
        let mut any_partial = false;
        for carrier in Carrier::ALL {
            let Some(cand_target) = validated_candidates.get(carrier) else {
                continue;
            };
            let entry = results_obj.and_then(|m| m.get(carrier.as_str()));
            let completed = entry
                .and_then(|e| e.get("completed"))
                .and_then(Value::as_u64)
                .unwrap_or(0) as u8;
            let pending = entry
                .and_then(|e| e.get("pending"))
                .and_then(Value::as_u64)
                .unwrap_or(u64::from(PROBE_TRIAL_ROUNDS)) as u8;
            let partial = entry
                .and_then(|e| e.get("partial"))
                .and_then(Value::as_bool)
                .unwrap_or(true);
            if partial {
                any_partial = true;
            }
            let ver = compute_target_version(cand_target);
            let mut att_vec = Vec::new();
            if let Some(arr) = entry
                .and_then(|e| e.get("attempts"))
                .and_then(Value::as_array)
            {
                for a in arr {
                    let code = a.get("code").and_then(Value::as_u64).unwrap_or(11);
                    let outcome = match code {
                        0 => AttemptOutcome::Ok,
                        1 => AttemptOutcome::Timeout,
                        2 => AttemptOutcome::Refused,
                        3 => AttemptOutcome::Unreachable,
                        4 => AttemptOutcome::DnsError,
                        5 => AttemptOutcome::Denied,
                        6 => AttemptOutcome::Unsupported,
                        10 => AttemptOutcome::OkSubMs,
                        _ => AttemptOutcome::LocalError,
                    };
                    att_vec.push(ProbeAttempt {
                        carrier,
                        t_ms: a.get("tMs").and_then(Value::as_u64).unwrap_or(started),
                        seq: a.get("seq").and_then(Value::as_u64).unwrap_or(1),
                        outcome,
                        rtt_us: a.get("rttUs").and_then(Value::as_u64),
                        target_version: ver.clone(),
                        endpoint_epoch: "trial".into(),
                        effective_proto: cand_target.proto,
                        family: a
                            .get("family")
                            .and_then(Value::as_str)
                            .unwrap_or("v4")
                            .to_string(),
                        interval_ms: 300,
                        precision_ms: Some(0.1),
                        carrier_seq: None,
                        session_epoch: None,
                        is_trial: true,
                    });
                }
            }
            let att_refs: Vec<&ProbeAttempt> = att_vec.iter().collect();
            let cand_sample = summarize_attempts(&att_refs, None).unwrap_or_else(|| {
                let dummy = ProbeAttempt {
                    carrier,
                    t_ms: started,
                    seq: 1,
                    outcome: AttemptOutcome::Cancelled,
                    rtt_us: None,
                    target_version: ver.clone(),
                    endpoint_epoch: "trial".into(),
                    effective_proto: cand_target.proto,
                    family: "unknown".into(),
                    interval_ms: 300,
                    precision_ms: None,
                    carrier_seq: None,
                    session_epoch: None,
                    is_trial: true,
                };
                summarize_attempts(&[&dummy], None).expect("non-empty")
            });
            let base_summary = baseline_frame
                .as_ref()
                .map(|bf| bf.carriers.get(carrier));
            let base_sample = base_summary.and_then(|s| s.sample.clone());
            let base_cov = base_summary.and_then(|s| s.coverage_pct);
            let different_target = current_eff
                .get(carrier)
                .as_ref()
                .is_some_and(|old| old.host != cand_target.host || old.port != cand_target.port);
            let row: TrialRow = evaluate_trial_comparison(
                carrier,
                cand_sample,
                base_sample,
                baseline_from_ms,
                baseline_to_ms,
                base_cov,
                different_target,
                completed,
                pending,
                partial,
            );
            rows.push(row);
        }

        Ok(TrialResult {
            trial_id,
            node_id: req.node_id,
            client_request_id: req.client_request_id,
            started_at_ms: started,
            deadline_ms,
            rounds: PROBE_TRIAL_ROUNDS,
            rows,
            partial: any_partial,
            error: None,
        })
    }

    /// 7. 取消进行中的 3 秒试测
    pub async fn cancel_probe_trial(&self, client_request_id: &str) -> bool {
        let map = self.active_trials.lock().await;
        let mut accepted = false;
        for (id, flag) in map.iter() {
            if id == client_request_id || id.strip_prefix(client_request_id)
                .and_then(|suffix| suffix.strip_prefix(':')).is_some_and(|index| index.parse::<usize>().is_ok()) {
                flag.store(true, Ordering::Release);
                accepted = true;
            }
        }
        accepted
    }

    /// 8. 生成全节点嵌入式部署预检计划（并发 ≤4，返回不可变 10 分钟计划与 SHA-256 摘要）
    pub async fn plan_agent_deploy(
        &self,
        node_ids: Vec<String>,
        telemetry_only: bool,
    ) -> Result<DeployPlan, CoreError> {
        let cfg = load_config_async().await;
        let pool = normalize_node_pool(&cfg);
        let valid_ids: HashSet<String> = pool.into_iter().map(|n| n.id).collect();
        let target_ids: Vec<String> = if node_ids.is_empty() {
            valid_ids.iter().cloned().collect()
        } else {
            let mut seen = HashSet::new();
            node_ids
                .into_iter()
                .filter(|id| valid_ids.contains(id) && seen.insert(id.clone()))
                .collect()
        };
        if target_ids.is_empty() {
            return Err(CoreError::validation("未找到任何可预检的托管节点"));
        }

        let (_, py_sha) = embedded_v3_py_b64_and_sha256();
        let (_, sh_sha) = embedded_v3_sh_b64_and_sha256();

        // 并发预检全部节点，并自动比对内嵌 v3 源码 SHA-256（支持已装 v3 节点一键原地升级最新版）
        let cfg_arc = Arc::new(cfg);
        let mut rows_slot: Vec<Option<DeployPlanRow>> = vec![None; target_ids.len()];
        let mut plan_set: JoinSet<(usize, DeployPlanRow)> = JoinSet::new();
        for (idx, nid) in target_ids.iter().cloned().enumerate() {
            let ssh = self.ssh.clone();
            let read_sem = self.read_sem.clone();
            let cfg_c = cfg_arc.clone();
            plan_set.spawn(async move {
                let _permit = read_sem.acquire().await;
                let binding_id = Self::binding_id_for(&cfg_c, &nid);
                let row = match Self::fetch_node_caps_with(&ssh, &cfg_c, &nid).await {
                    Ok(caps) => {
                        let (eligible, action, impact) = if caps.supervisor == "none" {
                            (false, "blocked", vec!["未检测到 systemd 或 OpenRC 服务管理器".into()])
                        } else if caps.update_available {
                            (
                                true,
                                "upgrade",
                                vec![
                                    "更新 v3 守护至最新内嵌版本（三网并发探测 + SIGHUP 秒级唤醒 + 启动预热）".into(),
                                    "保留所有历史与成员账本无损".into(),
                                ],
                            )
                        } else if caps.status == "ready" {
                            (true, "skip", vec!["已运行 v3 独立遥测与三网探针守护".into()])
                        } else if caps.status == "legacy" {
                            (
                                true,
                                "upgrade",
                                vec![
                                    "安装独立 nodedeck-telemetry v3（保留原 nodedeck-ledger 成员账本无损）".into(),
                                    "开启 30s 连续采样 + 4 MiB 分层存储 + 三网探针能力".into(),
                                ],
                            )
                        } else {
                            (
                                true,
                                "install",
                                vec![
                                    "经现有 SSH stdin 原子下发内嵌 v3 守护（不改动 sing-box 配置）".into(),
                                    "开启 30s 连续采样与三网质量探针".into(),
                                ],
                            )
                        };
                        DeployPlanRow {
                            node_id: nid,
                            binding_id,
                            caps,
                            eligible,
                            action: action.into(),
                            required_bytes: 512 * 1024,
                            impact,
                            error: None,
                        }
                    }
                    Err(e) => DeployPlanRow {
                        node_id: nid.clone(),
                        binding_id: binding_id.clone(),
                        caps: Self::offline_caps(&nid, &binding_id, &cfg_c.probe_policy.revision, "offline"),
                        eligible: false,
                        action: "blocked".into(),
                        required_bytes: 0,
                        impact: Vec::new(),
                        error: Some(Failure {
                            code: e.code,
                            error: e.error,
                            retryable: true,
                            retry_after_ms: Some(5_000),
                        }),
                    },
                };
                (idx, row)
            });
        }
        while let Some(res) = plan_set.join_next().await {
            if let Ok((idx, row)) = res {
                rows_slot[idx] = Some(row);
            }
        }
        let rows: Vec<DeployPlanRow> = rows_slot.into_iter().flatten().collect();

        let asset_sha = format!("py:{}|sh:{}", &py_sha[..16], &sh_sha[..16]);
        let plan_id = format!("plan-{}", &Uuid::new_v4().simple().to_string()[..10]);
        let hash_seed = format!(
            "{}|{}|{}|{}|{}",
            plan_id,
            target_ids.join(","),
            telemetry_only,
            cfg_arc.probe_policy.revision,
            asset_sha
        );
        let plan_hash = sha256_hex(hash_seed.as_bytes());
        let plan = DeployPlan {
            plan_id: plan_id.clone(),
            plan_hash,
            expires_at_ms: now_ms().saturating_add(PROBE_DEPLOY_PLAN_TTL_MS),
            concurrency: PROBE_DEPLOY_MAX_CONCURRENCY as u8,
            asset_sha256: asset_sha,
            rows,
        };
        self.deploy_plans.lock().await.insert(
            plan_id,
            CachedDeployPlan {
                plan: plan.clone(),
                telemetry_only,
                expected_revision: cfg_arc.probe_policy.revision.clone(),
                node_ids: target_ids,
            },
        );
        Ok(plan)
    }

    async fn deploy_single_node(
        ssh: Arc<PersistentSshClient>,
        cfg: Arc<AppConfig>,
        node_id: &str,
    ) -> Result<AgentCaps, CoreError> {
        let binding_id = Self::binding_id_for(&cfg, node_id);
        let desired_rev = &cfg.probe_policy.revision;
        if Self::is_alpine_only(&cfg, node_id) {
            let nat = Self::node_as_nat_view(&cfg, node_id)?;
            let (sh_b64, sh_sha) = embedded_v3_sh_b64_and_sha256();
            let res = deploy_alpine_telemetry_v3(&nat, &cfg.key_path, sh_b64, sh_sha).await?;
            let caps_v = res.get("caps").cloned().unwrap_or_else(|| json!({ "schema": 3 }));
            return Ok(Self::parse_caps_value(node_id, &binding_id, desired_rev, &caps_v));
        }
        let target = Self::resolve_ssh_target(&cfg, node_id)?;
        let (py_b64, py_sha) = embedded_v3_py_b64_and_sha256();
        match ssh
            .call_target(
                &target,
                "deploy_v3",
                json!({ "scriptB64": py_b64, "sha256": py_sha }),
                SSH_MUTATE_CALL_TIMEOUT_MS,
            )
            .await
        {
            Ok((val, _)) => {
                let caps_v = val.get("caps").cloned().unwrap_or_else(|| json!({ "schema": 3 }));
                Ok(Self::parse_caps_value(node_id, &binding_id, desired_rev, &caps_v))
            }
            Err(e) if e.code == "NO_PYTHON3" => {
                let nat = Self::node_as_nat_view(&cfg, node_id)?;
                let (sh_b64, sh_sha) = embedded_v3_sh_b64_and_sha256();
                let res = deploy_alpine_telemetry_v3(&nat, &cfg.key_path, sh_b64, sh_sha).await?;
                let caps_v = res.get("caps").cloned().unwrap_or_else(|| json!({ "schema": 3 }));
                Ok(Self::parse_caps_value(node_id, &binding_id, desired_rev, &caps_v))
            }
            Err(e) => Err(e),
        }
    }

    /// 9. 启动并发 ≤4 的全节点嵌入式 v3 原子部署任务（立刻返回 queued 快照并后台推进）
    pub async fn deploy_agents_v3(
        &self,
        req: DeployInput,
        on_progress: Option<DeployProgressCallback>,
    ) -> Result<DeployJob, CoreError> {
        let now = now_ms();
        let cached_plan = {
            let guard = self.deploy_plans.lock().await;
            let Some(cp) = guard.get(&req.plan_id) else {
                return Err(CoreError::new("PLAN_STALE", "部署预检计划不存在或已失效，请重新预检", None));
            };
            if cp.plan.plan_hash != req.plan_hash || now > cp.plan.expires_at_ms {
                return Err(CoreError::new("PLAN_STALE", "部署计划已过期或摘要不匹配，请重新预检", None));
            }
            if cp.telemetry_only != req.telemetry_only
                || (!req.expected_revision.is_empty() && cp.expected_revision != req.expected_revision)
            {
                return Err(CoreError::new("PLAN_STALE", "部署模式或策略版本与预检计划不一致，请重新预检", None));
            }
            if req.node_ids.iter().any(|id| !cp.node_ids.contains(id)) {
                return Err(CoreError::new("PLAN_STALE", "所选节点超出本次预检范围，请重新预检", None));
            }
            cp.plan.clone()
        };

        let allowed: HashSet<String> = cached_plan.rows.iter().map(|r| r.node_id.clone()).collect();
        let selected: Vec<String> = req
            .node_ids
            .into_iter()
            .filter(|id| allowed.contains(id))
            .collect();
        if selected.is_empty() {
            return Err(CoreError::validation("请选择至少一个待部署节点"));
        }

        let job_id = format!("job-{}", &Uuid::new_v4().simple().to_string()[..10]);
        let rows: Vec<DeployRow> = selected
            .iter()
            .map(|nid| {
                let prev = cached_plan
                    .rows
                    .iter()
                    .find(|r| r.node_id == *nid)
                    .and_then(|r| r.caps.agent_schema);
                DeployRow {
                    node_id: nid.clone(),
                    operation_id: format!("op-{}", &Uuid::new_v4().simple().to_string()[..8]),
                    phase: "queued".into(),
                    retryable: false,
                    previous_version: prev,
                    running_version: prev,
                    started_at_ms: None,
                    ended_at_ms: None,
                    first_sample_at_ms: None,
                    error: None,
                    warnings: Vec::new(),
                }
            })
            .collect();

        let job = DeployJob {
            job_id: job_id.clone(),
            revision: 1,
            concurrency: PROBE_DEPLOY_MAX_CONCURRENCY as u8,
            started_at_ms: now,
            ended_at_ms: None,
            total: rows.len(),
            completed: 0,
            succeeded: 0,
            failed: 0,
            cancelled: 0,
            rows,
        };
        let cancel_flag = Arc::new(AtomicBool::new(false));
        self.deploy_jobs.lock().await.insert(
            job_id.clone(),
            StoredDeployJob {
                job: job.clone(),
                cancelled: Arc::clone(&cancel_flag),
                telemetry_only: req.telemetry_only,
            },
        );

        self.spawn_deploy_worker(job_id.clone(), selected, cancel_flag, on_progress);
        Ok(job)
    }

    fn spawn_deploy_worker(
        &self,
        job_id: String,
        node_ids: Vec<String>,
        cancel_flag: Arc<AtomicBool>,
        on_progress: Option<DeployProgressCallback>,
    ) {
        let generation = cache_generation();
        let ssh = Arc::clone(&self.ssh);
        let write_sem = Arc::clone(&self.write_sem);
        let jobs = Arc::clone(&self.deploy_jobs);
        tokio::spawn(async move {
            let cfg = Arc::new(load_config_async().await);
            let rev_counter = Arc::new(AtomicU32::new(2));
            let mut set = JoinSet::new();

            for nid in node_ids {
                let ssh_c = Arc::clone(&ssh);
                let cfg_c = Arc::clone(&cfg);
                let sem_c = Arc::clone(&write_sem);
                let jobs_c = Arc::clone(&jobs);
                let cancel_c = Arc::clone(&cancel_flag);
                let cb_c = on_progress.clone();
                let jid_c = job_id.clone();
                let rev_c = Arc::clone(&rev_counter);

                set.spawn(async move {
                    let Ok(_permit) = sem_c.acquire().await else { return };
                    if cancel_c.load(Ordering::Acquire) {
                        Self::update_job_row(&jobs_c, &jid_c, &nid, &rev_c, &cb_c, |row| {
                            row.phase = "cancelled".into();
                            row.ended_at_ms = Some(now_ms());
                            row.retryable = true;
                        })
                        .await;
                        return;
                    }
                    Self::update_job_row(&jobs_c, &jid_c, &nid, &rev_c, &cb_c, |row| {
                        row.phase = "staging".into();
                        row.started_at_ms = Some(now_ms());
                        row.error = None;
                    })
                    .await;

                    match Self::deploy_single_node(ssh_c, cfg_c, &nid).await {
                        Ok(caps) => {
                            let nid_k = nid.clone();
                            let _ = tokio::task::spawn_blocking(move || {
                                record_probe_summary_snapshot(&nid_k, None, Some(caps), generation);
                            })
                            .await;
                            let done_ts = now_ms();
                            Self::update_job_row(&jobs_c, &jid_c, &nid, &rev_c, &cb_c, |row| {
                                row.phase = "ready".into();
                                row.running_version = Some(REMOTE_TELEMETRY_SCHEMA_VERSION);
                                row.ended_at_ms = Some(done_ts);
                                row.first_sample_at_ms = Some(done_ts);
                                row.retryable = false;
                            })
                            .await;
                        }
                        Err(e) => {
                            Self::update_job_row(&jobs_c, &jid_c, &nid, &rev_c, &cb_c, |row| {
                                row.phase = "failed".into();
                                row.ended_at_ms = Some(now_ms());
                                row.retryable = true;
                                row.error = Some(Failure {
                                    code: e.code.clone(),
                                    error: e.error.clone(),
                                    retryable: true,
                                    retry_after_ms: Some(5_000),
                                });
                            })
                            .await;
                        }
                    }
                });
            }
            while set.join_next().await.is_some() {}
            let mut guard = jobs.lock().await;
            if let Some(st) = guard.get_mut(&job_id) {
                st.job.ended_at_ms = Some(now_ms());
            }
        });
    }

    async fn update_job_row(
        jobs: &Arc<Mutex<HashMap<String, StoredDeployJob>>>,
        job_id: &str,
        node_id: &str,
        rev_counter: &Arc<AtomicU32>,
        cb: &Option<DeployProgressCallback>,
        mutator: impl FnOnce(&mut DeployRow),
    ) {
        let mut emit_info = None;
        {
            let mut guard = jobs.lock().await;
            if let Some(st) = guard.get_mut(job_id) {
                if let Some(row) = st.job.rows.iter_mut().find(|r| r.node_id == node_id) {
                    mutator(row);
                    let updated_row = row.clone();
                    st.job.revision = rev_counter.fetch_add(1, Ordering::Relaxed);
                    st.job.succeeded = st.job.rows.iter().filter(|r| r.phase == "ready").count();
                    st.job.failed = st.job.rows.iter().filter(|r| r.phase == "failed").count();
                    st.job.cancelled = st.job.rows.iter().filter(|r| r.phase == "cancelled").count();
                    st.job.completed = st
                        .job
                        .rows
                        .iter()
                        .filter(|r| {
                            matches!(
                                r.phase.as_str(),
                                "ready" | "degraded" | "failed" | "blocked" | "cancelled" | "skipped"
                            )
                        })
                        .count();
                    emit_info = Some((
                        st.job.revision,
                        updated_row,
                        st.job.completed,
                        st.job.total,
                    ));
                }
            }
        }
        if let (Some(callback), Some((rev, row, completed, total))) = (cb, emit_info) {
            callback(job_id.to_string(), rev, row, completed, total);
        }
    }

    /// 10. 读取部署任务最新快照（弹窗收起/重开或事件丢失时自愈）
    pub async fn get_agent_deploy_job(&self, job_id: &str) -> Result<DeployJob, CoreError> {
        let guard = self.deploy_jobs.lock().await;
        guard
            .get(job_id)
            .map(|st| st.job.clone())
            .ok_or_else(|| CoreError::validation(format!("未找到部署任务: {job_id}")))
    }

    /// 11. 取消尚未开始的排队部署项（在途项安全落点不强杀）
    pub async fn cancel_agent_deploy(&self, job_id: &str) -> Result<DeployJob, CoreError> {
        let mut guard = self.deploy_jobs.lock().await;
        let st = guard
            .get_mut(job_id)
            .ok_or_else(|| CoreError::validation(format!("未找到部署任务: {job_id}")))?;
        st.cancelled.store(true, Ordering::Release);
        for row in &mut st.job.rows {
            if row.phase == "queued" {
                row.phase = "cancelled".into();
                row.retryable = true;
                row.ended_at_ms = Some(now_ms());
            }
        }
        st.job.cancelled = st.job.rows.iter().filter(|r| r.phase == "cancelled").count();
        st.job.completed = st
            .job
            .rows
            .iter()
            .filter(|r| matches!(r.phase.as_str(), "ready" | "failed" | "cancelled" | "skipped"))
            .count();
        st.job.revision += 1;
        Ok(st.job.clone())
    }

    /// 12. 仅对确认失败或已取消的可重试行签发新 operationId 重试
    pub async fn retry_agent_deploy(
        &self,
        job_id: &str,
        node_ids: Vec<String>,
        _client_request_id: &str,
        on_progress: Option<DeployProgressCallback>,
    ) -> Result<DeployJob, CoreError> {
        let (retry_targets, cancel_flag, snapshot) = {
            let mut guard = self.deploy_jobs.lock().await;
            let st = guard
                .get_mut(job_id)
                .ok_or_else(|| CoreError::validation(format!("未找到部署任务: {job_id}")))?;
            let _ = st.telemetry_only;
            let req_set: HashSet<&str> = node_ids.iter().map(String::as_str).collect();
            let mut retry_list = Vec::new();
            for row in &mut st.job.rows {
                if row.retryable && (req_set.is_empty() || req_set.contains(row.node_id.as_str())) {
                    row.operation_id = format!("op-{}", &Uuid::new_v4().simple().to_string()[..8]);
                    row.phase = "queued".into();
                    row.error = None;
                    row.ended_at_ms = None;
                    retry_list.push(row.node_id.clone());
                }
            }
            if retry_list.is_empty() {
                return Err(CoreError::validation("所选节点中没有可重试的失败项"));
            }
            st.cancelled = Arc::new(AtomicBool::new(false));
            st.job.ended_at_ms = None;
            st.job.revision += 1;
            (retry_list, Arc::clone(&st.cancelled), st.job.clone())
        };
        self.spawn_deploy_worker(job_id.to_string(), retry_targets, cancel_flag, on_progress);
        Ok(snapshot)
    }

    /// 13. 更新前端当前订阅节点与页面优先级（不覆盖窗口隐藏与手动轮询设置）
    pub async fn set_telemetry_subscription(
        &self,
        node_id: Option<String>,
        page: String,
        generation: u64,
    ) -> u64 {
        let mut sub = self.subscription.lock().await;
        if generation >= sub.generation {
            sub.node_id = node_id;
            sub.page = page;
            sub.generation = generation;
        }
        sub.generation
    }

    /// 供离线单元测试校验内置资产摘要（不触碰网络）
    pub fn embedded_asset_hashes() -> BTreeMap<&'static str, String> {
        let mut m = BTreeMap::new();
        m.insert("py", embedded_v3_py_b64_and_sha256().1.clone());
        m.insert("sh", embedded_v3_sh_b64_and_sha256().1.clone());
        m
    }
}

#[cfg(test)]
mod v22_tests {
    use super::*;

    #[test]
    fn caps_detect_known_outdated_assets_and_preserve_legacy_json() {
        let (_, py_sha) = embedded_v3_py_b64_and_sha256();
        let (_, sh_sha) = embedded_v3_sh_b64_and_sha256();
        for (transport, current) in [("pythonRpc", py_sha), ("posix", sh_sha)] {
            for supplied in [current.clone(), current[..16].to_uppercase()] {
                let caps = ProbeService::parse_caps_value("node", "binding", "rev", &json!({
                    "schema": 3, "transport": transport, "v3sha": supplied
                }));
                assert!(!caps.update_available);
            }
            let caps = ProbeService::parse_caps_value("node", "binding", "rev", &json!({
                "schema": 3, "transport": transport, "features": ["v3sha:0000000000000000"]
            }));
            assert!(caps.update_available);
            let mut old_json = serde_json::to_value(&caps).unwrap();
            old_json.as_object_mut().unwrap().remove("updateAvailable");
            assert!(!serde_json::from_value::<AgentCaps>(old_json).unwrap().update_available);
        }
        for value in [
            json!({"schema": 3}),
            json!({"schema": 2, "v3sha": "0000000000000000"}),
            json!({"schema": 3, "v3sha": "invalid"}),
            json!({"schema": 3, "v3sha": "00000000000000000"}),
        ] {
            assert!(!ProbeService::parse_caps_value("node", "binding", "rev", &value).update_available);
        }
    }

    #[test]
    fn decoding_preserves_new_and_legacy_probe_sequences() {
        let rows = vec![
            json!({"v":3,"t":1800000000,"q":1,"e":2,"x":[[0,10000],null,null],"carrierSeq":{"ct":1},"sessionEpoch":"s1"}),
            json!({"v":3,"t":1800000060,"q":4,"e":2,"x":[[0,20000],null,null],"carrierSeq":[2,null,null],"sessionEpoch":"s1"}),
        ];
        let probes = ProbeService::decode_probe_rows(&rows, &Tri::default(), Default::default(), 0);
        let refs = probes.iter().collect::<Vec<_>>();
        let summary = summarize_attempts(&refs, None).unwrap();
        assert_eq!(summary.jitter_ms, Some(10.0));
        assert_eq!(summary.pair_source.as_deref(), Some("carrier_seq"));
        assert_eq!(probes[1].carrier_seq, Some(2));
    }

    #[test]
    fn gzip_pages_are_bounded_and_legacy_rows_remain_readable() {
        use std::io::Write;
        fn compressed(data: &[u8]) -> Value {
            let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            gz.write_all(data).unwrap();
            json!({"rowsGzipB64":B64.encode(gz.finish().unwrap())})
        }
        let rows = vec![json!({"v":3,"t":7,"q":5})];
        assert_eq!(unpack_rows(&mut compressed(&serde_json::to_vec(&rows).unwrap())).unwrap(), rows);
        assert_eq!(unpack_rows(&mut json!({"rows":rows})).unwrap(), rows);
        assert!(unpack_rows(&mut compressed(&vec![b' '; V3_PAGE_MAX_BYTES + 1])).is_err());
        assert!(unpack_rows(&mut json!({"rowsGzipB64": "corrupt"})).is_err());
        assert_eq!(cursor_value(&json!(4192)), Some(4192));
        assert_eq!(cursor_value(&json!("4192")), Some(4192));
    }

    #[test]
    fn fleet_short_window_does_not_remove_weekly_kernel_samples() {
        let kernel = |t_ms, out_segs| KernelInterval {
            t_ms, width_ms: 30_000, covered_ms: 30_000, out_segs: Some(out_segs),
            retrans_segs: Some(1), rx_packets: None, rx_drops: None, tx_packets: None, tx_drops: None,
        };
        let previous = [kernel(30_000, 90), kernel(600_000_000, 60)];
        let merged = ProbeService::merge_kernel_rows(&previous, vec![kernel(600_000_000, 100), kernel(600_030_000, 70)]);
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0].t_ms, 30_000);
        assert_eq!(merged[1].out_segs, Some(100));
    }

    #[test]
    fn repeated_remote_pages_deduplicate_across_clock_correction() {
        let rows = vec![
            json!({"v":3,"t":1800000000,"q":9,"e":2,"w":30,"d":30000,"x":[100,200,300,3000,6000],"iface":"eth0","agentEpoch":"epoch"}),
        ];
        let old = ProbeService::decode_remote_metrics_rows(&rows, 20).0;
        let incoming = ProbeService::decode_remote_metrics_rows(&rows, -20).0;
        let merged = ProbeService::merge_metric_rows(&old, incoming);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].t_ms % 30_000, 0);
        assert_eq!(merged[0].iface.as_deref(), Some("eth0"));
        assert_eq!(merged[0].rx_bps, Some(100.0));
    }

    // The generation counter is process-wide. Parallel telemetry_store clears must not
    // invalidate these tests' cache tokens between fetching a frame and checking it.
    fn in_isolated_cache_process(test_name: &str) -> bool {
        const CHILD: &str = "NODEDECK_MIRROR_TEST_CHILD";
        if std::env::var(CHILD).as_deref() == Ok(test_name) {
            return true;
        }
        let root = std::env::temp_dir().join(format!("nd-mirror-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([test_name, "--nocapture"])
            .env(CHILD, test_name)
            .env("NODEDECK_DATA_DIR", &root)
            .output()
            .unwrap();
        std::fs::remove_dir_all(root).unwrap();
        let stdout = String::from_utf8_lossy(&result.stdout);
        println!("{stdout}");
        assert!(result.status.success() && stdout.contains("1 passed"), "{}", String::from_utf8_lossy(&result.stderr));
        false
    }

    #[tokio::test]
    async fn v3_mirror_restart_hydrates_frames_and_clear_rejects_queued_writes() {
        if !in_isolated_cache_process("v3_mirror_restart_hydrates_frames_and_clear_rejects_queued_writes") {
            return;
        }
        let cfg = load_config_async().await;
        let node = MAIN_VPS_NODE_ID;
        let binding = ProbeService::binding_id_for(&cfg, node);
        let now = now_ms() / 30_000 * 30;
        let coverage = Coverage { from_sec: now - 604_800, tip_sec: now, synced_at_ms: now * 1000 };
        let input: Vec<_> = (0..5040).map(|i| json!({
            "v":3, "q":i, "e":1, "w":120, "d":120000, "t":now - (5039-i)*120,
            "iface":"ens3", "x":[i%900,451,227,11111,22222], "k":[99,2,500,1,0,200,1]
        })).collect();
        let (metrics, kernels) = ProbeService::decode_remote_metrics_rows(&input, 0);
        let generation = cache_generation();
        v3_mirror::persist(node, &binding, coverage, Stream::Metrics(Arc::new(metrics), Arc::new(kernels)), generation);
        let probes = ProbeService::decode_probe_rows(&[json!({
            "t":now-60,"q":1,"e":2,"x":[[0,20000],null,null],"sessionEpoch":"fixture.example.com"
        })], &Tri::default(), Default::default(), 0);
        let attempts = Arc::new(probes);
        v3_mirror::persist(node, &binding, coverage, Stream::Probes(attempts.clone()), generation);
        v3_mirror::flush().unwrap();
        let service = ProbeService::new(Arc::new(PersistentSshClient::new()));
        let mut query = TelemetryQuery {
            node_id: node.into(), window: WindowId::D7, plot_width_px: 720,
            mode: QueryMode::CacheOnly, request_id: "mirror".into(), frame_id: None,
        };
        for phase in ["cold", "warm"] {
            let start = std::time::Instant::now();
            let frame = service.fetch_stitched_history(query.clone()).await.unwrap();
            let elapsed = start.elapsed().as_micros();
            assert!(frame.series.iter().any(|s| !s.points.is_empty()));
            println!("mirror {phase} 7d cacheOnly to frame {elapsed} us");
        }
        query.window = WindowId::M15;
        let frame = service.fetch_probe_history_with_config(query, &cfg).await.unwrap();
        assert!(frame.carriers.ct.sample.is_some());
        assert_eq!(service.remote_kernels_cache.lock().await[node].rows.len(), 5040);
        let cleared = service.clear_local_cache(Some(node)).await.unwrap();
        assert!(cleared.generation > generation);
        v3_mirror::persist(node, &binding, coverage, Stream::Probes(attempts), generation);
        v3_mirror::flush().unwrap();
        for stream in ["metrics", "probe"] {
            assert!(v3_mirror::read(node, &binding, stream).await.is_none());
        }
    }

    #[tokio::test]
    async fn expired_remote_pages_do_not_pin_orphan_nodes() {
        let service = ProbeService::new(Arc::new(PersistentSshClient::new()));
        service.remote_metrics_cache.lock().await.insert("removed".into(), RemoteHistory {
            binding_id: "expired".into(), rows: Arc::default(), coverage: Coverage { synced_at_ms: 1, ..Default::default() }, storage: None,
        });
        assert!(service.cached_node_ids().await.is_empty());
        assert!(service.remote_metrics_cache.lock().await.is_empty());
    }

    #[tokio::test]
    async fn cache_only_reuses_probes_and_clear_rejects_inflight_tokens() {
        if !in_isolated_cache_process("cache_only_reuses_probes_and_clear_rejects_inflight_tokens") {
            return;
        }
        let service = ProbeService::new(Arc::new(PersistentSshClient::new()));
        let cfg = AppConfig::default();
        let node = MAIN_VPS_NODE_ID;
        let binding = ProbeService::binding_id_for(&cfg, node);
        let time = now_ms() / 30_000 * 30_000 - 60_000;
        let rows = vec![
            json!({"v":3,"t":time/1000,"q":1,"e":2,"x":[[0,10000],null,null]}),
            json!({"v":3,"t":time/1000+30,"q":4,"e":2,"x":[[0,20000],null,null]}),
        ];
        let probes = ProbeService::decode_probe_rows(&rows, &Tri::default(), Default::default(), 0);
        service.remote_probes_cache.lock().await.insert(
            node.into(),
            RemoteHistory {
                binding_id: binding,
                rows: Arc::new(probes),
                coverage: Coverage { synced_at_ms: now_ms(), ..Default::default() },
                storage: None,
            },
        );
        let query = TelemetryQuery {
            node_id: node.into(),
            window: WindowId::M15,
            plot_width_px: 500,
            mode: QueryMode::CacheOnly,
            request_id: "cache-test".into(),
            frame_id: None,
        };
        let frame = service
            .fetch_probe_history_with_config(query.clone(), &cfg)
            .await
            .unwrap();
        assert_eq!(
            frame.carriers.ct.sample.as_ref().unwrap().jitter_ms,
            Some(10.0)
        );
        assert!(frame.carriers.ct.score.is_some());
        let token = service.cache_token();
        service.clear_node_caches(Some(node)).await;
        assert!(service.ensure_cache_token(token).is_err());
        assert!(service.cached_node_ids().await.is_empty());
        let empty = service
            .fetch_probe_history_with_config(query, &cfg)
            .await
            .unwrap();
        assert!(empty.carriers.ct.sample.is_none());
    }
    #[tokio::test]
    async fn summary_cache_checks_age_binding_revision_and_write_order() {
        if !in_isolated_cache_process("summary_cache_checks_age_binding_revision_and_write_order") {
            return;
        }
        let service = Arc::new(ProbeService::new(Arc::new(PersistentSshClient::new())));
        let cfg = crate::config_store::update_config(|c| c.host = "192.0.2.1".into()).unwrap();
        let node = MAIN_VPS_NODE_ID;
        let binding = ProbeService::binding_id_for(&cfg, node);
        let revision = &cfg.probe_policy.revision;
        let caps = ProbeService::offline_caps(node, &binding, revision, "ready");
        let now = now_ms();
        let spec = bucket_spec(WindowId::M15, now);
        let frame = aggregate_probes(&[], &[], &spec, &cfg.probe_policy, node, &binding, "req", "pf",
            180, DataSource::Local, &[], None, false, vec![], None);
        let mut pill = build_fleet_pill(node, &binding, &frame, caps, None);
        pill.carriers.ct.stale = false;
        pill.carriers.ct.last_at_ms = Some(now);
        pill.carriers.ct.loss_pct = Some(50.0);
        pill.tcp_retrans_peak_pct = Some(8.0);
        let read = async || service.fetch_fleet_probe_summary(vec![node.into()], "cacheOnly")
            .await.unwrap().remove(0);
        let save = |p: FleetPill| record_probe_summary_snapshot(node, Some(p.clone()), Some(p.caps), cache_generation());
        let mut expired = pill.clone();
        expired.as_of_ms -= nodedeck_domain::constants::PROBE_SUMMARY_MAX_AGE_MS;
        save(expired.clone());
        let old = read().await;
        assert!(old.stale && old.carriers.ct.stale);
        assert_eq!(old.as_of_ms, expired.as_of_ms);
        assert!(old.max_loss_pct.is_none() && old.tcp_retrans_peak_pct.is_none());
        save(pill.clone());
        save(expired);
        let latest = read().await;
        assert_eq!(latest.as_of_ms, now);
        assert_eq!(latest.max_loss_pct, Some(50.0));
        let mut future = pill.clone();
        future.as_of_ms = now + 600_000;
        future.refresh_freshness(now);
        assert!(future.stale && future.max_loss_pct.is_none());
        let mut invalid = pill.clone();
        invalid.caps.desired_revision = "unrelated".into();
        save(invalid);
        assert_eq!(read().await.caps.status, "unknown");
        pill.binding_id = "foreign".into();
        pill.caps.binding_id = pill.binding_id.clone();
        save(pill);
        let foreign = read().await;
        assert_eq!(foreign.binding_id, binding);
        assert!(foreign.stale && foreign.max_loss_pct.is_none());
    }

    #[test]
    fn per_carrier_endpoint_epochs_keep_legacy_rows_and_break_cross_address_jitter() {
        let rows = [json!({"t":100,"e":9,"ep":{"ct":"111111111111","cu":"not-a-token"},
                           "x":[[0,12000],[0,1000],null]}),
                    json!({"t":160,"e":9,"ep":{"ct":"222222222222"},"x":[[0,85000],null,null]})];
        let decoded = ProbeService::decode_probe_rows(&rows, &Tri::default(), Default::default(), 0);
        assert_eq!(decoded[1].endpoint_epoch, "e9");
        assert_ne!(decoded[0].endpoint_epoch, decoded[2].endpoint_epoch);
        assert!(summarize_attempts(&[&decoded[0], &decoded[2]], None).unwrap().jitter_ms.is_none());
    }

    #[test]
    fn decoding_preserves_recorded_protocol_and_interval() {
        let rows = vec![json!({"t":1800000000,"q":1,"r":"r1","x":[[0,10000],null,null],
            "proto":{"ct":"icmp"},"intervalMs":{"ct":60000},"carrierSeq":{"ct":1}}),
            json!({"t":1800000000,"q":2,"r":"r1","x":[[0,30000],null,null],
            "proto":{"ct":"tcping"},"family":{"ct":"v6"},"intervalMs":{"ct":300000},"carrierSeq":{"ct":1}})];
        let decoded = ProbeService::decode_probe_rows(&rows, &Tri::default(),
            nodedeck_domain::model::ProbeCadenceMode::Budget20m, 0);
        assert_eq!(decoded.len(), 2);
        assert_eq!(decoded[0].effective_proto, ProbeProto::Icmp);
        assert_eq!(decoded[0].interval_ms, 60_000);
        assert_eq!(decoded[1].effective_proto, ProbeProto::Tcping);
        assert_eq!(decoded[1].family, "v6");
        assert_eq!(decoded[1].interval_ms, 300_000);
        assert_ne!(ProbeService::probe_key(&decoded[0]), ProbeService::probe_key(&decoded[1]));
    }

}
