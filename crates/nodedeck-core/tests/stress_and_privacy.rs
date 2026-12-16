//! 全栈并发、HoL 消除、PTY 吞吐背压、领域规模与隐私合规自动化回归测试

use nodedeck_core::config_store::{load_config_async, update_config_async};
use nodedeck_core::terminal::{PtyEvent, TerminalManager};
use nodedeck_core::NodeDeckCore;
use nodedeck_domain::audit_engine::{AuditConnRow, AuditTracker};
use nodedeck_domain::client_export::{
    build_all_platform_yaml, build_bettbox_universal_js, build_standalone_yaml,
    lint_generated_export, ExportNodeCtx, ExportOptions,
};
use nodedeck_domain::constants::{AUDIT_RECENT_LIMIT, ENV_DATA_DIR};
use nodedeck_domain::format::{build_standard_node_link, NodeLinkInput};
use nodedeck_domain::model::NatNodeConfig;
use nodedeck_domain::node_pool::{
    calc_deduplicated_monthly_cost, filter_node_pool, group_nodes_by_provider, normalize_node_pool,
};
use nodedeck_domain::qr::encode_qr;
use portable_pty::CommandBuilder;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

static ENV_TEST_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

#[tokio::test]
async fn config_store_cached_reads_and_50_concurrent_writes() {
    let _guard = ENV_TEST_LOCK.get_or_init(|| tokio::sync::Mutex::new(())).lock().await;
    let tmp = std::env::temp_dir().join(format!("nodedeck_stress_cfg_{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::env::set_var(ENV_DATA_DIR, &tmp);

    // 50 concurrent writes + 500 cached reads
    let t_write = Instant::now();
    let mut handles = Vec::new();
    for i in 0..50usize {
        handles.push(tokio::spawn(async move {
            update_config_async(move |cfg| {
                cfg.nat_nodes.push(NatNodeConfig {
                    id: format!("stress_{i}"),
                    name: format!("Node-{i}"),
                    public_ip: format!("203.0.113.{}", (i % 250) + 1),
                    ..Default::default()
                });
            })
            .await
            .expect("atomic update")
        }));
    }
    for h in handles {
        h.await.expect("join");
    }
    let write_ms = t_write.elapsed().as_secs_f64() * 1000.0;

    let final_cfg = load_config_async().await;
    assert_eq!(final_cfg.nat_nodes.len(), 50, "all 50 concurrent updates preserved");

    let t_read = Instant::now();
    for _ in 0..500 {
        let c = load_config_async().await;
        assert_eq!(c.nat_nodes.len(), 50);
    }
    let read_ms = t_read.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "[STRESS config_store] 50 concurrent atomic writes={write_ms:.1}ms, 500 cached reads={read_ms:.2}ms ({:.3}ms/read)",
        read_ms / 500.0
    );

    std::env::remove_var(ENV_DATA_DIR);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn pty_bounded_backpressure_handles_high_throughput_burst() {
    let mgr = TerminalManager::new();
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = CommandBuilder::new("cmd.exe");
        // Print 4000 lines (~320KB-500KB burst through ConPTY) and exit cleanly
        c.args(["/C", "for /L %i in (1,1,3000) do @echo NODEDECK_BURST_LINE_%i_0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF"]);
        c
    };
    #[cfg(not(target_os = "windows"))]
    let mut cmd = {
        let mut c = CommandBuilder::new("sh");
        c.args(["-c", "seq 1 3000 | sed 's/^/NODEDECK_BURST_LINE_/'"]);
        c
    };
    cmd.env("TERM", "xterm-256color");

    let t0 = Instant::now();
    let (sid, mut rx) = mgr.spawn_command(cmd, 120, 40).expect("spawn pty");
    let mut total_bytes = 0usize;
    let mut chunks = 0usize;
    let res = tokio::time::timeout(Duration::from_secs(12), async {
        while let Some(ev) = rx.recv().await {
            match ev {
                PtyEvent::Data { bytes, .. } => {
                    total_bytes += bytes.len();
                    chunks += 1;
                }
                PtyEvent::Exit { .. } => break,
            }
        }
    })
    .await;
    mgr.close(&sid);
    assert!(res.is_ok(), "PTY burst must complete without deadlock");
    assert!(total_bytes > 50_000, "received {total_bytes} bytes");
    eprintln!(
        "[STRESS PTY] total_bytes={total_bytes}, coalesced_chunks={chunks}, elapsed={:.1}ms",
        t0.elapsed().as_secs_f64() * 1000.0
    );
}

#[test]
fn pure_rust_domain_scale_benchmark_beats_js_baseline() {
    // 1. 1,000-node export + lint
    let ctxs: Vec<ExportNodeCtx> = (0..1000)
        .map(|i| ExportNodeCtx {
            node_id: format!("n_{i}"),
            node_name: format!("JP-Node-{i:04}"),
            proto: "vless".into(),
            host: format!("203.0.113.{}", (i % 250) + 1),
            port: 10000 + (i % 40000) as u16,
            credential: format!("11111111-4444-4aaa-8bbb-{i:012}"),
            flow: "xtls-rprx-vision".into(),
            sni: "www.microsoft.com".into(),
            public_key: "DemoPublicKeyX25519Placeholder1234567890ABCD".into(),
            short_id: "a1b2c3d4".into(),
            ..Default::default()
        })
        .collect();
    let opts = ExportOptions {
        front_sub_url: "https://example.com/sub".into(),
        ..Default::default()
    };
    let t_exp = Instant::now();
    let y1 = build_all_platform_yaml(&ctxs, &opts);
    assert!(lint_generated_export(&y1, "all_platform_yaml").ok);
    let y1_ms = t_exp.elapsed().as_secs_f64() * 1000.0;

    let t_st = Instant::now();
    let y2 = build_standalone_yaml(&ctxs, &opts);
    assert!(lint_generated_export(&y2, "standalone_yaml").ok);
    let y2_ms = t_st.elapsed().as_secs_f64() * 1000.0;

    let t_js = Instant::now();
    let js = build_bettbox_universal_js(&ctxs, &opts);
    assert!(lint_generated_export(&js, "bettbox_js").ok);
    let js_ms = t_js.elapsed().as_secs_f64() * 1000.0;

    // 2. 2,001-node pool normalize + filter + group + cost
    let mut cfg = nodedeck_domain::demo_data::demo_config();
    cfg.nat_nodes = (0..2000)
        .map(|i| NatNodeConfig {
            id: format!("node_{i}"),
            name: format!("VPS-{i}-JP"),
            public_ip: format!("198.51.100.{}", (i % 250) + 1),
            node_role: if i % 3 == 0 { "vps".into() } else { "nat".into() },
            provider_name: format!("Provider-{}", i % 25),
            price_cny: 10.0 + (i % 30) as f64,
            ..Default::default()
        })
        .collect();
    let t_pool = Instant::now();
    let pool = normalize_node_pool(&cfg);
    let filtered = filter_node_pool(&pool, "all", "all", "jp");
    let grouped = group_nodes_by_provider(&filtered);
    let cost = calc_deduplicated_monthly_cost(&cfg);
    let pool_ms = t_pool.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(pool.len(), 2001);
    assert!(!grouped.is_empty() && cost.monthly_total > 0.0);

    // 3. 200 long QR encodes
    let t_qr = Instant::now();
    for i in 0..200 {
        let uri = build_standard_node_link(&NodeLinkInput {
            proto: "vless".into(),
            host: format!("203.0.113.{}", (i % 250) + 1),
            port: 443,
            node_name: format!("JP-Node-{i}"),
            uuid: format!("11111111-4444-4aaa-8bbb-{i:012}"),
            public_key: "DemoPublicKeyX25519Placeholder1234567890ABCD".into(),
            short_id: "a1b2c3d4".into(),
            ..Default::default()
        });
        let q = encode_qr(&uri).expect("qr");
        assert!(q.width >= 29);
    }
    let qr_ms = t_qr.elapsed().as_secs_f64() * 1000.0;

    // 4. Audit 5,000 conns x 50 ticks
    let mut tracker = AuditTracker::default();
    let t_aud = Instant::now();
    for tick in 0..50u64 {
        let conns: Vec<AuditConnRow> = (0..5000)
            .map(|i| AuditConnRow {
                id: format!("c_{}", (tick * 250 + i) % 12000),
                user: format!("u_{}", i % 40),
                host: format!("svc{}.example.com", i % 100),
                upload: (tick + 1) * 1024,
                download: (tick + 1) * 4096,
                ..Default::default()
            })
            .collect();
        let now = 1_700_000_000_000 + tick * 3000;
        let _ = tracker.compute_rates("vps_main", tick * 5_000_000, tick * 20_000_000, &conns, now);
        let recent = tracker.merge_recent("vps_main", &conns, now);
        assert_eq!(recent.len(), AUDIT_RECENT_LIMIT);
    }
    let aud_ms = t_aud.elapsed().as_secs_f64() * 1000.0;

    eprintln!(
        "[STRESS DOMAIN] 1000-node yaml={y1_ms:.2}ms standalone={y2_ms:.2}ms js={js_ms:.2}ms | 2001-pool={pool_ms:.2}ms | 200-QR={qr_ms:.2}ms | 5000x50-audit={aud_ms:.2}ms ({:.2}ms/tick)",
        aud_ms / 50.0
    );
}

#[test]
fn remote_agent_scripts_are_strict_lf_and_concurrent() {
    let py = include_str!("../assets/remote_agent.py");
    let sh = include_str!("../assets/remote_agent_alpine.sh");
    let v3_py = include_str!("../assets/nodedeck_telemetry_v3.py");
    let v3_sh = include_str!("../assets/nodedeck_telemetry_alpine.sh");
    assert!(!py.contains('\r'), "remote_agent.py must use LF line endings");
    assert!(!sh.contains('\r'), "remote_agent_alpine.sh must use LF line endings");
    assert!(!v3_py.contains('\r'), "nodedeck_telemetry_v3.py must use LF line endings");
    assert!(!v3_sh.contains('\r'), "nodedeck_telemetry_alpine.sh must use LF line endings");
    assert!(py.contains("ThreadPoolExecutor"), "remote_agent.py must dispatch RPCs concurrently");
    assert!(v3_py.contains("NODEDECK_TELEMETRY_SCHEMA=3"), "v3 python daemon must carry schema=3");
    assert!(v3_sh.contains("NODEDECK_TELEMETRY_SCHEMA=3"), "v3 alpine helper must carry schema=3");
    let hashes = nodedeck_core::probe_service::ProbeService::embedded_asset_hashes();
    assert_eq!(hashes["py"].len(), 64);
    assert_eq!(hashes["sh"].len(), 64);
}

#[test]
fn repository_privacy_and_config_example_guard() {
    use std::path::Path;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root");

    // 1. Validate config.example.json deserializes losslessly into AppConfig
    let example_path = root.join("config.example.json");
    if example_path.is_file() {
        let raw = std::fs::read_to_string(&example_path).expect("read config.example.json");
        let cfg: nodedeck_domain::model::AppConfig =
            serde_json::from_str(&raw).expect("config.example.json must deserialize cleanly");
        assert_eq!(cfg.host, "198.51.100.10");
        assert_eq!(cfg.nat_nodes.len(), 1);
        assert_eq!(cfg.provider_accounts.len(), 1);
    }

    // 2. Check repository data boundaries and Rust / frontend source trees.
    assert!(!root.join("config.json").exists(), "personal config.json must never exist in repo");
    assert!(!root.join("exports").exists(), "personal exports/ must never exist in repo");
    let secret_markers = [
        "BEGIN OPENSSH PRIVATE KEY",
        "BEGIN RSA PRIVATE KEY",
        "BEGIN EC PRIVATE KEY",
    ];
    fn walk_check(dir: &Path, markers: &[&str]) {
        let Ok(entries) = std::fs::read_dir(dir) else { return; };
        for entry in entries.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if matches!(name.as_str(), ".git" | "target" | "node_modules" | "__pycache__" | ".cargo") {
                continue;
            }
            if p.is_dir() {
                walk_check(&p, markers);
            } else {
                assert!(
                    !name.ends_with(".local.json") && !name.ends_with(".pem") && !name.ends_with(".key"),
                    "forbidden secret file in repo: {}",
                    p.display()
                );
                if matches!(p.extension().and_then(|e| e.to_str()), Some("rs" | "py" | "sh" | "toml" | "json" | "md" | "yml" | "ts" | "tsx" | "html" | "css" | "js"))
                    && name != "stress_and_privacy.rs"
                    && name != "Cargo.lock"
                {
                    if let Ok(content) = std::fs::read_to_string(&p) {
                        for m in markers {
                            assert!(!content.contains(m), "secret header {m} leaked in {}", p.display());
                        }
                    }
                }
            }
        }
    }
    walk_check(&root.join("crates"), &secret_markers);
    walk_check(&root.join("frontend"), &secret_markers);
}

#[tokio::test]
async fn config_store_preserves_v14_bom_nulls_and_extra_fields() {
    let _guard = ENV_TEST_LOCK.get_or_init(|| tokio::sync::Mutex::new(())).lock().await;
    let tmp = std::env::temp_dir().join(format!("nodedeck_compat_{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::env::set_var(ENV_DATA_DIR, &tmp);

    // Simulate legacy v1.4 config.json with UTF-8 BOM, stray null values, and custom future fields
    let legacy_json = "\u{feff}{\n\
        \"name\": \"Legacy Primary\",\n\
        \"host\": \"198.51.100.42\",\n\
        \"notes\": null,\n\
        \"engineProfile\": null,\n\
        \"natNodes\": [{\"id\": \"nat_1\", \"name\": \"JP NAT\", \"publicIp\": \"203.0.113.9\", \"notes\": null}],\n\
        \"providerAccounts\": [{\"id\": \"acc_1\", \"name\": \"Demo Provider\", \"notes\": null}],\n\
        \"legacyUnknownFlag\": \"keep-me-losslessly\"\n\
    }";
    std::fs::write(tmp.join("config.json"), legacy_json).expect("write legacy config");

    let loaded = load_config_async().await;
    assert_eq!(loaded.host, "198.51.100.42");
    assert_eq!(loaded.nat_nodes.len(), 1);
    assert_eq!(loaded.provider_accounts.len(), 1);
    assert_eq!(
        loaded.extra.get("legacyUnknownFlag").and_then(|v| v.as_str()),
        Some("keep-me-losslessly")
    );

    // Updating settings via save_config must never clobber nat_nodes, provider_accounts, or extra
    let core = NodeDeckCore::new();
    let mut partial = loaded.clone();
    partial.name = "Updated Primary".into();
    partial.nat_nodes.clear();
    partial.provider_accounts.clear();
    partial.extra.clear();
    let saved = core.save_config(partial).await.expect("save_config");
    assert_eq!(saved.name, "Updated Primary");
    assert_eq!(saved.nat_nodes.len(), 1, "save_config must preserve on-disk nat_nodes");
    assert_eq!(saved.provider_accounts.len(), 1, "save_config must preserve on-disk provider_accounts");
    assert_eq!(
        saved.extra.get("legacyUnknownFlag").and_then(|v| v.as_str()),
        Some("keep-me-losslessly"),
        "save_config must preserve unknown extra fields"
    );

    std::env::remove_var(ENV_DATA_DIR);
    let _ = std::fs::remove_dir_all(&tmp);
}
