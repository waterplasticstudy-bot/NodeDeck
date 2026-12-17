//! Overview RPC arbitration, sampling and bounded fleet scans.
use super::*;

type OverviewResult = Result<Value, CoreError>;
type Receiver = watch::Receiver<Option<OverviewResult>>;

#[derive(Default)]
struct NodeFlight {
    epoch: u64,
    current: Option<(bool, u64, Receiver)>,
}

#[derive(Default)]
pub(super) struct OverviewPipeline {
    flights: Mutex<HashMap<String, Arc<Mutex<NodeFlight>>>>,
    prev_net: Mutex<HashMap<String, NetSample>>,
    subscription: Mutex<(Option<String>, String)>,
    light_limit: OnceLock<Semaphore>,
}

impl OverviewPipeline {
    pub(super) fn set_active(&self, node: Option<String>, page: String) {
        *self.subscription.lock().unwrap() = (node, page);
    }

    fn protected_nodes(&self, cfg: &AppConfig) -> HashSet<String> {
        let (active, page) = self.subscription.lock().unwrap().clone();
        let mut keep = HashSet::from([MAIN_VPS_NODE_ID.to_owned()]);
        keep.extend(active);
        let monitoring = &cfg.monitoring;
        if monitoring.background_enabled || page == "fleet" {
            let configured = &monitoring.background_node_ids;
            let ids = scan_nodes(cfg)
                .into_iter()
                .filter(|node| !node.host.trim().is_empty())
                .filter(|node| {
                    page == "fleet" || configured.is_empty() || configured.contains(&node.node_id)
                })
                .take(
                    monitoring
                        .max_monitored_nodes
                        .clamp(1, nodedeck_domain::constants::MONITOR_MAX_NODES),
                );
            keep.extend(ids.map(|node| node.node_id));
        }
        keep
    }

    // C1: the sender lives only in the leader future. Cancellation closes
    // the channel, so waiters never hang and a subsequent call can retry.
    async fn single_flight<F, Fut>(
        &self,
        node_id: &str,
        light: bool,
        force: bool,
        generation: u64,
        fetch: F,
    ) -> OverviewResult
    where
        F: FnOnce(Arc<Mutex<NodeFlight>>, u64) -> Fut,
        Fut: std::future::Future<Output = OverviewResult>,
    {
        let slot = self
            .flights
            .lock()
            .unwrap()
            .entry(node_id.to_owned())
            .or_default()
            .clone();
        let (sender, mut receiver, epoch) = {
            let mut node = slot.lock().unwrap();
            let existing = node.current.as_ref().filter(|(was_light, ticket, rx)| {
                !force && *ticket == generation && (light || !was_light) && rx.has_changed().is_ok()
            });
            if let Some((_, _, rx)) = existing {
                (None, rx.clone(), node.epoch)
            } else {
                let (tx, rx) = watch::channel(None);
                node.epoch += 1;
                node.current = Some((light, generation, rx.clone()));
                (Some(tx), rx, node.epoch)
            }
        };
        if let Some(tx) = sender {
            let result = fetch(Arc::clone(&slot), epoch).await;
            let mut node = slot.lock().unwrap();
            if node.epoch == epoch {
                node.current = None;
            }
            let _ = tx.send(Some(result.clone()));
            result
        } else {
            receiver
                .changed()
                .await
                .map_err(|_| CoreError::new("CANCELLED", "采集已取消", None))?;
            let result = receiver.borrow_and_update().clone();
            result.expect("leader publishes exactly once")
        }
    }

    async fn request(
        self: &Arc<Self>,
        ssh: Arc<PersistentSshClient>,
        cfg: Arc<AppConfig>,
        node_id: String,
        light: bool,
        force: bool,
        generation: u64,
    ) -> OverviewResult {
        let key = node_id.clone();
        self.single_flight(&key, light, force, generation, |slot, epoch| async move {
            let _permit = if light {
                Some(
                    self.light_limit
                        .get_or_init(|| Semaphore::new(MONITOR_CONCURRENCY))
                        .acquire()
                        .await
                        .expect("overview pool remains open"),
                )
            } else {
                None
            };
            let response = fetch_remote(&ssh, &cfg, &node_id, light).await;
            let pipeline = Arc::clone(self);
            tokio::task::spawn_blocking(move || {
                // Serialize check + commit only for this node. No global lock
                // spans I/O or an await. The disk writer rechecks generation.
                let flight = slot.lock().unwrap();
                if flight.epoch != epoch || generation != cache_generation() {
                    return Err(CoreError::new("STALE_OVERVIEW", "采集结果已过期", None));
                }
                match response {
                    Ok(mut value) => {
                        value["requestEpoch"] = json!(epoch);
                        value["generation"] = json!(generation);
                        Ok(pipeline.apply_net_deltas_and_record(&cfg, &node_id, value, generation))
                    }
                    Err(error) => {
                        record_overview_error(&node_id, &error.error, generation);
                        Err(error)
                    }
                }
            })
            .await
            .map_err(|e| CoreError::new("OVERVIEW_TASK", e.to_string(), None))?
        })
        .await
    }

    fn apply_net_deltas_and_record(
        &self,
        cfg: &AppConfig,
        node_id: &str,
        mut data: Value,
        generation: u64,
    ) -> Value {
        if let Some(net) = data.get_mut("network").and_then(Value::as_object_mut) {
            let wg_rx = net
                .get("wireguard")
                .and_then(|w| w.get("rxBytes"))
                .and_then(Value::as_u64);
            let wg_tx = net
                .get("wireguard")
                .and_then(|w| w.get("txBytes"))
                .and_then(Value::as_u64);
            let nic_drops = net.get("nicDrops").and_then(Value::as_object);
            let read_nic = |key: &str| {
                net.get(key)
                    .and_then(Value::as_u64)
                    .or_else(|| nic_drops.and_then(|d| d.get(key)).and_then(Value::as_u64))
                    .unwrap_or(0)
            };
            let curr = NetSample {
                iface: net
                    .get("iface")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .into(),
                rx_bytes: net.get("rxBytes").and_then(Value::as_u64).unwrap_or(0),
                tx_bytes: net.get("txBytes").and_then(Value::as_u64).unwrap_or(0),
                rx_packets: read_nic("rxPackets"),
                tx_packets: read_nic("txPackets"),
                rx_drops: read_nic("rxDrops"),
                tx_drops: read_nic("txDrops"),
                rx_errs: read_nic("rxErrs"),
                tx_errs: read_nic("txErrs"),
                wg_rx_bytes: wg_rx,
                wg_tx_bytes: wg_tx,
                monotonic_sec: net.get("monotonicSec").and_then(Value::as_f64),
                agent_epoch: net
                    .get("agentEpoch")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                local_instant: Instant::now(),
            };
            let delta = {
                let mut prev = self.prev_net.lock().unwrap();
                if generation != cache_generation() {
                    return data;
                }
                advance_baseline(&mut prev, node_id, curr)
            };
            if let Some(v) = delta.rx_bps {
                net.insert("rxBps".into(), json!(v));
            } else {
                net.remove("rxBps");
            }
            if let Some(v) = delta.tx_bps {
                net.insert("txBps".into(), json!(v));
            } else {
                net.remove("txBps");
            }
            if let Some(v) = delta.rx_drop_delta {
                net.insert("rxDropDelta".into(), json!(v));
            }
            if let Some(v) = delta.tx_drop_delta {
                net.insert("txDropDelta".into(), json!(v));
            }
            if let Some(v) = delta.rx_drop_pct {
                net.insert("rxDropPct".into(), json!(v));
            }
            if let Some(v) = delta.tx_drop_pct {
                net.insert("txDropPct".into(), json!(v));
            }
            if let Some(v) = delta.wg_rx_bps {
                if let Some(wg) = net.get_mut("wireguard").and_then(Value::as_object_mut) {
                    wg.insert("rxBps".into(), json!(v));
                }
            }
            if let Some(v) = delta.wg_tx_bps {
                if let Some(wg) = net.get_mut("wireguard").and_then(Value::as_object_mut) {
                    wg.insert("txBps".into(), json!(v));
                }
            }
        }
        if let Some(obj) = data.as_object_mut() {
            obj.insert("nodeId".into(), json!(node_id));
        }
        let sharing = NodeDeckCore::assess_overview_sharing(cfg, node_id, &data);
        if let (Some(obj), Some(summary)) = (data.as_object_mut(), sharing.as_ref()) {
            obj.insert("sharingSummary".into(), json!(summary));
        }
        record_overview_snapshot(node_id, &data, sharing, generation);
        data
    }
}

async fn fetch_remote(
    ssh: &PersistentSshClient,
    cfg: &AppConfig,
    node_id: &str,
    light: bool,
) -> OverviewResult {
    let node = NodeDeckCore::vps_as_nat_view(cfg, node_id)?;
    let mut value = if node.node_role != "vps" {
        fetch_alpine_overview(&node, &cfg.key_path).await?
    } else {
        let (target, ..) = NodeDeckCore::resolve_vps_target(cfg, node_id)?;
        match ssh
            .call_target(
                &target,
                "overview",
                json!({"light": light}),
                SSH_DEFAULT_CALL_TIMEOUT_MS,
            )
            .await
        {
            Ok((mut data, elapsed)) => {
                data["rpcMs"] = json!(elapsed);
                data["rttMs"] = json!(elapsed);
                data
            }
            Err(e) if e.code == "NO_PYTHON3" => fetch_alpine_overview(&node, &cfg.key_path).await?,
            Err(e) => return Err(e),
        }
    };
    value["light"] = json!(light);
    value["serverName"] = json!(node.name);
    value["monthlyQuotaGB"] = json!(node.monthly_quota_gb);
    value["trafficBillingMode"] = json!(node.traffic_billing_mode);
    value["portBandwidthMbps"] = json!(node.port_bandwidth_mbps);
    Ok(value)
}

impl NodeDeckCore {
    pub async fn get_overview(&self, node_id: &str) -> OverviewResult {
        self.get_overview_with_options(node_id, false, false).await
    }

    pub async fn get_overview_with_options(
        &self,
        node_id: &str,
        light: bool,
        force: bool,
    ) -> OverviewResult {
        let generation = cache_generation();
        let cfg = Arc::new(load_config_async().await);
        let node_id = if node_id.is_empty() {
            MAIN_VPS_NODE_ID
        } else {
            node_id
        };
        if !light {
            self.overview.subscription.lock().unwrap().0 = Some(node_id.to_owned());
        }
        let result = self
            .overview
            .request(
                self.ssh.clone(),
                cfg.clone(),
                node_id.to_owned(),
                light,
                force,
                generation,
            )
            .await;
        if !light {
            self.ssh
                .reap_idle_sessions(&self.overview.protected_nodes(&cfg))
                .await;
        }
        result
    }

    pub async fn load_telemetry_cache(&self) -> TelemetryCacheSnapshot {
        load_telemetry_cache_async().await
    }

    pub async fn clear_telemetry_cache(
        &self,
        node_id: Option<String>,
    ) -> Result<TelemetryCacheSnapshot, CoreError> {
        let node_id = node_id
            .map(|id| id.trim().to_owned())
            .filter(|id| !id.is_empty());
        let snapshot = clear_telemetry_cache_async(node_id.clone())
            .await
            .map_err(|e| CoreError::new("CACHE_ERR", e, None))?;
        self.overview
            .prev_net
            .lock()
            .unwrap()
            .retain(|key, _| node_id.as_ref().is_some_and(|id| id != key));
        self.probe.clear_node_caches(node_id.as_deref()).await;
        Ok(snapshot)
    }

    pub async fn scan_all_nodes_overview(&self) -> Result<Vec<NodeOverviewScanResult>, CoreError> {
        let generation = cache_generation();
        let cfg = Arc::new(load_config_async().await);
        let mut pending = scan_nodes(&cfg).into_iter().enumerate();
        let mut tasks = JoinSet::new();
        let mut completed = Vec::new();
        loop {
            while tasks.len() < MONITOR_CONCURRENCY {
                let Some((index, base)) = pending.next() else {
                    break;
                };
                let pipeline = self.overview.clone();
                let ssh = self.ssh.clone();
                let cfg = cfg.clone();
                tasks.spawn(async move {
                    let response = if base.host.trim().is_empty() {
                        Err(CoreError::validation("节点尚未配置主机地址"))
                    } else {
                        pipeline
                            .request(ssh, cfg, base.node_id.clone(), true, false, generation)
                            .await
                    };
                    let (overview, error) = match response {
                        Ok(value) => (Some(value), None),
                        Err(error) => (None, Some(error.error)),
                    };
                    let row = NodeOverviewScanResult {
                        node_id: base.node_id,
                        node_name: base.node_name,
                        node_role: base.node_role,
                        host: base.host,
                        is_primary: base.is_primary,
                        ok: overview.is_some(),
                        error,
                        checked_at_ms: now_ms(),
                        storage_health: overview
                            .as_ref()
                            .and_then(|v| v.get("storageHealth"))
                            .cloned(),
                        sharing: overview
                            .as_ref()
                            .and_then(|v| v.get("sharingSummary"))
                            .and_then(|v| serde_json::from_value(v.clone()).ok()),
                        overview,
                    };
                    (index, row)
                });
            }
            let Some(result) = tasks.join_next().await else {
                break;
            };
            completed
                .push(result.map_err(|e| CoreError::new("SCAN_TASK_FAILED", e.to_string(), None))?);
        }
        self.ssh
            .reap_idle_sessions(&self.overview.protected_nodes(&cfg))
            .await;
        completed.sort_by_key(|(index, _)| *index);
        Ok(completed.into_iter().map(|(_, row)| row).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::sync::Notify;

    #[tokio::test]
    async fn t1_eight_overlapping_requests_share_one_collection_and_timeout() {
        for fail in [false, true] {
            let pipe = Arc::new(OverviewPipeline::default());
            let calls = Arc::new(AtomicUsize::new(0));
            let gate = Arc::new(Notify::new());
            let mut tasks = JoinSet::new();
            for i in 0..8 {
                let pipe = pipe.clone();
                let gate = gate.clone();
                let calls = calls.clone();
                tasks.spawn(async move {
                    pipe.single_flight("demo", i % 2 != 0, false, 0, |_, _| async move {
                        calls.fetch_add(1, Ordering::SeqCst);
                        gate.notified().await;
                        if fail {
                            Err(CoreError::new("SSH_TIMEOUT", "timeout", None))
                        } else {
                            Ok(json!({"cpu":{"percent":12.0}}))
                        }
                    })
                    .await
                });
                tokio::task::yield_now().await;
            }
            gate.notify_waiters();
            while let Some(result) = tasks.join_next().await {
                let response = result.unwrap();
                if fail {
                    assert_eq!(response.unwrap_err().code, "SSH_TIMEOUT");
                } else {
                    assert_eq!(response.unwrap()["cpu"]["percent"], 12.0);
                }
            }
            assert_eq!(calls.load(Ordering::SeqCst), 1);
        }
    }

    #[tokio::test]
    async fn force_bypasses_light_and_supersedes_inflight_epoch() {
        let pipe = OverviewPipeline::default();
        let pending = pipe.single_flight("a", true, false, 1, |slot, epoch| async move {
            tokio::task::yield_now().await;
            let current = slot.lock().unwrap().epoch;
            Ok(json!([epoch, current]))
        });
        let forced = pipe.single_flight(
            "a",
            false,
            true,
            1,
            |_, epoch| async move { Ok(json!(epoch)) },
        );
        let (old, new) = tokio::join!(biased; pending, forced);
        assert_eq!(old.unwrap(), json!([1, 2]));
        assert_eq!(new.unwrap(), 2);
    }

    #[test]
    fn session_protection_respects_active_and_monitoring_set() {
        let pipe = OverviewPipeline::default();
        pipe.set_active(Some("active".into()), "detail".into());
        let mut cfg = AppConfig::default();
        for id in ["idle", "extra"] {
            cfg.nat_nodes.push(NatNodeConfig {
                id: id.into(),
                public_ip: "192.0.2.1".into(),
                ..Default::default()
            });
        }
        cfg.monitoring.background_node_ids = vec!["idle".into()];
        let keep = pipe.protected_nodes(&cfg);
        assert!(
            keep.contains(MAIN_VPS_NODE_ID) && keep.contains("active") && keep.contains("idle")
        );
        assert!(!keep.contains("extra"));
    }
}
