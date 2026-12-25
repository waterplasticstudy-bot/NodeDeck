use crate::{commands, single_instance, state::DesktopState, window_title, wire::AuditView};
use nodedeck_domain::{
    audit_engine::AuditTracker,
    constants::{
        AUDIT_RECENT_TTL_MS, CONFIG_FILE_NAME, DEMO_DATA_DIR, ENV_DATA_DIR, MAIN_VPS_NODE_ID,
        MAIN_WINDOW, PTY_EVENT,
    },
    model::AppConfig,
};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
};
use tauri::{
    ipc::{CallbackFn, InvokeBody},
    test::{get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY},
    webview::InvokeRequest,
    Listener, Manager, WebviewWindow, WebviewWindowBuilder,
};

fn invoke(window: &WebviewWindow<MockRuntime>, cmd: &str, args: Value) -> Result<Value, Value> {
    get_ipc_response(
        window,
        InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "http://tauri.localhost".parse().unwrap(),
            body: InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.into(),
        },
    )
    .map(|body| body.deserialize().unwrap())
}

#[test]
fn launch_policy_and_legacy_tray_preference() {
    assert!(single_instance(false, false));
    for (demo, isolated) in [(true, false), (true, true), (false, true)] {
        assert!(!single_instance(demo, isolated));
    }
    assert_eq!(window_title(true), concat!("NodeDeck v", env!("CARGO_PKG_VERSION"), " (Demo)"));
    let old: AppConfig = serde_json::from_value(json!({"closeToTray":false})).unwrap();
    assert!(!old.close_to_tray);
    assert_eq!(json!(old)["minimizeToTray"], false);
}

#[test]
fn audit_retains_ended_rows_reports_rates_and_clears_by_node() {
    let mut tracker = AuditTracker::default();
    let mut raw = json!({"uploadTotal":10, "downloadTotal":20, "connections":[
        {"id":"a","host":"timeline.google.com","user":"Alice","upload":10,"port":"443"},
        {"id":"b","host":"example.cn","user":"Bob","download":20}
    ]});
    let cfg = AppConfig::default();
    let sample = |t: &mut AuditTracker, id, raw, now| {
        json!(AuditView::sample(t, id, raw, now, &cfg, true).unwrap())
    };
    let first = sample(&mut tracker, "one", raw.clone(), 1000);
    assert_eq!(first["connections"][0]["suspiciousLocation"], true);
    assert_eq!(first["connections"][0]["port"], 443);
    assert_eq!(first["connections"][1]["domesticLeak"], true);
    for now in [1100, 1250, 1300] {
        sample(&mut tracker, "one", raw.clone(), now);
    }
    raw["uploadTotal"] = json!(110);
    raw["connections"][0]["upload"] = json!(110);
    let second = sample(&mut tracker, "one", raw.clone(), 2000);
    assert_eq!(second["rates"]["totalUpBps"], 100);
    assert_eq!(second["rates"]["users"]["Alice"]["upBps"], 100);
    raw["connections"] = json!([]);
    assert_eq!(
        sample(&mut tracker, "two", raw.clone(), 2100)["recent"],
        json!([])
    );
    assert_eq!(
        sample(&mut tracker, "one", raw.clone(), 2100)["recent"][0]["ended"],
        true
    );
    assert_eq!(
        sample(&mut tracker, "one", raw, 2001 + AUDIT_RECENT_TTL_MS)["recent"],
        json!([])
    );
}

#[test]
fn every_typescript_command_roundtrips_through_demo_ipc() {
    let app = mock_builder()
        .manage(DesktopState::new(true))
        .invoke_handler(commands::handler())
        .build(mock_context(noop_assets()))
        .unwrap();
    let window = WebviewWindowBuilder::new(&app, MAIN_WINDOW, Default::default())
        .build()
        .unwrap();
    let events = Arc::new(Mutex::new(Vec::<Value>::new()));
    let sink = events.clone();
    app.listen(PTY_EVENT, move |event| {
        sink.lock()
            .unwrap()
            .push(serde_json::from_str(event.payload()).unwrap());
    });
    let mut seen = BTreeSet::new();
    let mut call = |name: &'static str, args: Value| {
        seen.insert(name);
        invoke(&window, name, args).unwrap_or_else(|err| panic!("{name}: {err}"))
    };
    let empty = json!({});
    let node = json!({"nodeId":MAIN_VPS_NODE_ID});
    let meta = call("get_app_meta", empty.clone());
    assert_eq!(meta["dataDir"], DEMO_DATA_DIR);
    assert_eq!(meta["demoLocked"], true);
    assert_eq!(
        call("set_demo_mode", json!({"enabled":true}))["demoMode"],
        true
    );
    assert!(invoke(&window, "set_demo_mode", json!({"enabled":false})).is_err());
    let mut cfg = call("load_config", empty.clone());
    cfg["minimizeToTray"] = json!(false);
    cfg["providerAccounts"] = json!([]);
    call("save_config", json!({"config":cfg}));
    assert!(!app.state::<DesktopState>().should_hide());
    assert_eq!(
        call("load_config", empty.clone())["providerAccounts"],
        json!([])
    );

    let monitoring = call(
        "set_monitoring_config",
        json!({"monitoring": {"backgroundEnabled":false,"idleIntervalSec":1,"maxMonitoredNodes":99}}),
    );
    assert_eq!(monitoring["monitoring"]["backgroundEnabled"], false);
    assert_eq!(monitoring["monitoring"]["idleIntervalSec"], 15);
    assert_eq!(monitoring["monitoring"]["maxMonitoredNodes"], 16);
    let latency = call(
        "get_local_link_latency",
        json!({"nodeId":MAIN_VPS_NODE_ID,"includeTcp":true}),
    );
    assert!(latency["sshRttMs"].is_number());
    assert!(latency["tcpHandshakeMs"].is_number());
    assert!(latency["measuredAtSec"].is_number());
    assert_eq!(latency["directBypassVerified"], true);
    for carrier in ["ct", "cu", "cm"] {
        let trace = call("run_bidirectional_route_trace", json!({"nodeId":MAIN_VPS_NODE_ID, "carrier":carrier}));
        assert_eq!(trace["carrier"], carrier);
        assert!(trace["inbound"]["hops"][0]["ip"].is_string());
        assert!(trace["outbound"]["hops"][0]["rttMs"].is_number());
        let count = if carrier == "ct" { 10 } else { 20 };
        let report = call("run_fleet_packet_loss_test", json!({"carrier":carrier, "count":count}));
        assert_eq!(report["carrier"], carrier);
        assert_eq!(report["count"], count);
        assert_eq!(report["bestNodeId"], MAIN_VPS_NODE_ID);
        assert!(report["testedAtMs"].is_u64());
        let rows = report["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["endpoint"], "198.51.100.10:443");
        assert_eq!(rows[0]["outbound"]["bypassVerified"], true);
        for leg in ["outbound", "inbound", "wireguard"] {
            let buckets = rows[0][leg]["buckets"].as_array().unwrap();
            let large = if leg == "wireguard" { 1292 } else { 1400 };
            assert_eq!(buckets.iter().map(|b| b["sizeBytes"].as_u64().unwrap()).collect::<Vec<_>>(), [56, 512, large]);
            assert!(buckets.iter().all(|bucket| bucket["sent"] == count));
            assert!(buckets[0]["p95Ms"].is_number() && buckets[0]["jitterMs"].is_number());
        }
        assert_eq!(rows[1]["inbound"]["buckets"][1]["received"], count - 1);
        assert!(rows[2]["error"].is_string() && rows[2]["inbound"].is_null());
        assert!(rows[2]["outbound"]["buckets"][0]["avgMs"].is_number());
        let messages = report["diagnostics"].to_string();
        assert!(messages.contains("TUN"));
        assert_eq!(messages.contains("目标自身限速"), carrier == "cu");
        assert_eq!(messages.contains("MTU"), carrier == "cm");
    }
    for count in [0, 5, 11, 21] {
        let error = invoke(&window, "run_fleet_packet_loss_test", json!({"carrier":"ct", "count":count})).unwrap_err();
        assert_eq!(error["code"], "VALIDATION_ERROR");
    }
    let relay = call("inspect_relay_health", json!({"nodeId":MAIN_VPS_NODE_ID,"landingId":MAIN_VPS_NODE_ID}));
    assert_eq!(relay["status"], "listening");
    assert!(relay["checkedAt"].is_u64());
    assert_eq!(relay.as_object().unwrap().len(), 2);
    let mesh = call("inspect_wireguard_mesh", empty.clone());
    assert_eq!(mesh[0]["checks"].as_array().unwrap().len(), 6);
    assert!(mesh[0]["interfaces"][0]["peers"][0]["linkedNodeId"].is_string());
    assert!(mesh[0]["dfResult"].is_null());
    for forbidden in ["privateKey", "presharedKey", "uuid", "usersDetail"] {
        assert!(!mesh.to_string().contains(forbidden));
    }
    let tested = call("inspect_wireguard_mesh", json!({"testNodeId": MAIN_VPS_NODE_ID}));
    assert_eq!(tested[0]["dfResult"], "passed");
    assert!(tested[1]["dfResult"].is_null());
    assert!(!call("get_health_events", empty.clone()).as_array().unwrap().is_empty());
    call("clear_health_events", empty.clone());
    assert_eq!(call("get_health_events", empty.clone()), json!([]));
    let cycle_sync = call(
        "sync_node_cycle_traffic",
        json!({"request":{"nodeId":MAIN_VPS_NODE_ID,"resetDay":5,"tzOffsetMin":480,"rxBytes":100_000,"txBytes":200_000}}),
    );
    assert_eq!(cycle_sync["applied"], true);
    assert_eq!(cycle_sync["resetDay"], 5);
    assert_eq!(cycle_sync["rxBytes"], 100_000);
    assert_eq!(cycle_sync["txBytes"], 200_000);
    assert!(invoke(
        &window,
        "sync_node_cycle_traffic",
        json!({"request":{"nodeId":MAIN_VPS_NODE_ID,"resetDay":0}})
    ).is_err());
    assert!(invoke(
        &window,
        "sync_node_cycle_traffic",
        json!({"request":{"nodeId":MAIN_VPS_NODE_ID,"resetDay":5,"rxBytes":100}})
    ).is_err());
    let constants = call("domain_get_constants", empty.clone());
    assert_eq!(
        constants["antiLocationDomains"].as_array().unwrap().len(),
        13
    );
    let pool = call("domain_normalize_pool", json!({"config":cfg}));
    assert!(pool["relayGroups"].is_array());
    assert!(pool["nodes"][0]["expiry"]["text"].is_string());
    assert_eq!(pool["cost"]["yearlyTotal"], 1536.0);
    assert_eq!(
        call(
            "domain_parse_quick_import",
            json!({"text":"ssh user@192.0.2.11"})
        )["matched"],
        true
    );
    assert!(
        call("domain_parse_traffic_text", json!({"text":"1 GB / 2 GB"}))["percent"].is_number()
    );
    let link = json!({"proto":"vless","host":"192.0.2.18","port":443,"uuid":"11111111-4444-4aaa-8bbb-000000000001"});
    let share = call("domain_build_share_link_and_qr", json!({"input":link}));
    let width = share["qr"]["width"].as_u64().unwrap() as usize;
    assert_eq!(
        share["qr"]["modules"].as_array().unwrap().len(),
        width * width
    );
    let invalid = call(
        "domain_build_export_preview",
        json!({"nodes":[],"options":{"format":"standalone_yaml"}}),
    );
    assert_eq!(invalid["validation"]["ok"], false);
    assert_eq!(invalid["sizeBytes"], 0);
    let experiment = json!({
        "nodes": [
            {"proto":"trojan","host":"203.0.113.10","publicIpv6":"2001:db8:1::10","port":443,"password":"synthetic-main"},
            {"proto":"trojan","host":"198.51.100.20","port":443,"password":"synthetic-backup"}
        ],
        "options":{"format":"standalone_yaml","standaloneLayout":"dual_stack_tun"}
    });
    let masked = call("domain_build_export_preview", experiment.clone());
    assert_eq!(masked["lint"]["ok"], true);
    assert!(!masked.to_string().contains("synthetic-"));
    let mut item = experiment;
    item["filename"] = json!("dual-stack-tun.yaml");
    let rendered = call("domain_render_export_item", json!({"item":item}));
    let yaml = rendered.as_str().unwrap();
    assert_eq!(yaml.matches("synthetic-main").count(), 2);
    assert_eq!(yaml.matches("synthetic-backup").count(), 1);
    assert_eq!(masked["sizeBytes"], yaml.len());
    let export = call(
        "domain_build_export_preview",
        json!({"nodes":[{"proto":"socks","host":"192.0.2.1","port":1080,"nodeName":"演示"}],"options":{"format":"standalone_yaml"}}),
    );
    assert_eq!(export["lint"]["ok"], true);
    assert_eq!(
        export["sizeBytes"],
        export["content"].as_str().unwrap().len()
    );
    for command in ["save_export_file", "save_export_as"] {
        let saved = call(
            command,
            json!({"filename":"demo.yaml","content":export["content"]}),
        );
        assert!(saved.as_str().unwrap().starts_with(DEMO_DATA_DIR));
    }
    let presets = call("save_export_presets", json!({"presets":[{"id":"demo-export", "name":"手机方案", "devicePreset":"mobile_cn", "futureField":true}]}));
    assert_eq!(presets["exportPresets"][0]["name"], "手机方案");
    assert_eq!(presets["exportPresets"][0]["futureField"], true);
    let batch = call("save_export_batch", json!({"items":[
        {"filename":"自用电脑(含运维).yaml", "nodes":[{"proto":"socks","host":"192.0.2.1","port":1080}],"options":{"format":"standalone_yaml"}},
        {"filename":"CON.yaml", "nodes":[{"proto":"socks","host":"192.0.2.1","port":1080}],"options":{"format":"standalone_yaml"}}
    ]}));
    assert!(batch[0]["path"].as_str().unwrap().starts_with(DEMO_DATA_DIR));
    assert!(batch[1]["error"].is_string());
    call("open_exports_dir", empty.clone());

    let nat = &cfg["natNodes"][1]["id"];
    let cached = call("load_telemetry_cache", empty.clone());
    assert!(cached["nodes"][MAIN_VPS_NODE_ID]["samples"]
        .as_array()
        .is_some_and(|arr| !arr.is_empty()));
    let scanned = call("scan_all_nodes_overview", empty.clone());
    assert_eq!(scanned.as_array().unwrap().len(), 3);
    assert_eq!(scanned[0]["sharing"]["highRiskMembers"], 1);
    let hist = call(
        "fetch_node_history",
        json!({"nodeId":MAIN_VPS_NODE_ID,"hours":24}),
    );
    assert!(!hist["samples"].as_array().unwrap().is_empty());

    // v3 stitched telemetry, tri-carrier probes, 3s trial comparison & batch deploy roundtrip
    let stitched = call(
        "fetch_stitched_history",
        json!({"query":{"nodeId":MAIN_VPS_NODE_ID,"window":"15m","plotWidthPx":506,"mode":"sync","requestId":"r-tf-1"}}),
    );
    assert_eq!(stitched["windowMs"], 900_000);
    assert_eq!(stitched["bucketMs"], 30_000);
    assert_eq!(stitched["gaps"].as_array().unwrap().len(), 0);
    let probe_frame = call(
        "fetch_probe_history",
        json!({"query":{"nodeId":MAIN_VPS_NODE_ID,"window":"1h","plotWidthPx":506,"mode":"sync","requestId":"r-pf-1"}}),
    );
    assert_eq!(probe_frame["buckets"].as_array().unwrap().len(), 60);
    assert!(probe_frame["scores"]["ct"].is_number());
    assert!(!probe_frame["events"].as_array().unwrap().is_empty());
    let fleet_pills = call(
        "fetch_fleet_probe_summary",
        json!({"nodeIds":[MAIN_VPS_NODE_ID, nat],"mode":"sync"}),
    );
    assert_eq!(fleet_pills.as_array().unwrap().len(), 2);
    let targets = call(
        "get_probe_targets",
        json!({"nodeId":MAIN_VPS_NODE_ID,"refresh":true}),
    );
    let rev = targets["policy"]["revision"].as_str().unwrap().to_string();
    let saved_targets = call(
        "save_probe_targets",
        json!({
            "request": {
                "nodeId": MAIN_VPS_NODE_ID,
                "expectedRevision": rev,
                "clientRequestId": "save-t-1",
                "scope": "global",
                "policy": targets["policy"],
                "applyNodeIds": [MAIN_VPS_NODE_ID]
            }
        }),
    );
    assert!(saved_targets["savedRevision"].is_string());
    let trial = call(
        "run_probe_now",
        json!({
            "request": {
                "nodeId": MAIN_VPS_NODE_ID,
                "bindingId": "bind-vps_main",
                "expectedRevision": saved_targets["savedRevision"],
                "clientRequestId": "trial-1",
                "candidates": {
                    "ct": {"host":"192.0.2.111","proto":"tcping","port":443,"timeoutMs":1000},
                    "cu": null,
                    "cm": null
                }
            }
        }),
    );
    assert_eq!(trial["rows"].as_array().unwrap().len(), 1);
    let trials = call("run_probe_trial_fleet", json!({"request": {
        "nodeId": MAIN_VPS_NODE_ID, "bindingId": "bind-vps_main",
        "expectedRevision": saved_targets["savedRevision"], "clientRequestId": "trial-fleet",
        "candidates": {"ct":{"host":"192.0.2.111","proto":"tcping","port":443,"timeoutMs":2000},"cu":null,"cm":null}
    }}));
    let results = trials.as_array().unwrap();
    assert!(results.len() > 1);
    assert!(results.iter().all(|r| r["rows"].as_array().is_some_and(|rows| rows.len() == 1)));
    assert!(targets["caps"]["physicalInterfaces"].is_array());
    let light_config = call("fetch_singbox_config", json!({"nodeId": MAIN_VPS_NODE_ID, "includeRaw": false}));
    assert_eq!(light_config["rawJson"], "");
    let latency = call("get_local_link_latency", json!({"nodeId": MAIN_VPS_NODE_ID, "forceRefresh":true,"includeTcp":true}));
    assert_eq!(latency["tcpSamples"], 3);
    let reuse = call("run_bidirectional_route_trace", json!({"nodeId":MAIN_VPS_NODE_ID,"carrier":"cu","skipLocalOutbound":true}));
    assert!(reuse["outbound"]["hops"].is_array());
    let cancelled = call("cancel_probe_trial", json!({"clientRequestId":"trial-1"}));
    assert_eq!(cancelled["accepted"], true);
    let plan = call(
        "plan_agent_deploy",
        json!({"nodeIds":[MAIN_VPS_NODE_ID, nat],"telemetryOnly":true}),
    );
    assert_eq!(plan["concurrency"], 4);
    let job = call(
        "deploy_agents_v3",
        json!({
            "request": {
                "planId": plan["planId"],
                "planHash": plan["planHash"],
                "clientRequestId": "dep-1",
                "nodeIds": [nat],
                "expectedRevision": saved_targets["savedRevision"],
                "telemetryOnly": true
            }
        }),
    );
    assert_eq!(job["succeeded"], 1);
    let job_id = job["jobId"].as_str().unwrap().to_string();
    call("get_agent_deploy_job", json!({"jobId": job_id}));
    call("cancel_agent_deploy", json!({"jobId": job_id}));
    call(
        "retry_agent_deploy",
        json!({"jobId": job_id, "nodeIds": [nat], "clientRequestId": "retry-1"}),
    );
    let sub = call(
        "set_telemetry_subscription",
        json!({"nodeId":MAIN_VPS_NODE_ID,"page":"probe","generation":1}),
    );
    assert_eq!(sub["generation"], 1);

    let pruned = call(
        "prune_remote_history",
        json!({"nodeId":MAIN_VPS_NODE_ID,"scope":"probes"}),
    );
    assert_eq!(pruned["applied"], true);
    assert_eq!(pruned["storageHealth"]["v3ProbeBytes"], 0);
    assert!(invoke(
        &window,
        "prune_remote_history",
        json!({"nodeId":MAIN_VPS_NODE_ID,"scope":"invalid"})
    )
    .is_err());
    let cleared = call("clear_telemetry_cache", json!({"nodeId":MAIN_VPS_NODE_ID}));
    assert_eq!(cleared["generation"], 1);
    assert!(cleared["nodes"].get(MAIN_VPS_NODE_ID).is_none());
    let legacy_overview = call("fetch_overview", node.clone());
    let light_overview = call("fetch_overview", json!({"nodeId":MAIN_VPS_NODE_ID,"light":true,"force":true}));
    assert_eq!(legacy_overview["light"], false);
    assert_eq!(light_overview["light"], true);
    assert_eq!(light_overview["generation"], cleared["generation"]);
    assert!(light_overview["rpcMs"].is_number());
    call("run_ipcheck", node.clone());
    call("switch_nat_exit", json!({"nodeId":nat,"code":"us"}));
    assert_eq!(
        call("fetch_nat_exits", json!({"nodeId":nat}))["current"],
        "us"
    );
    call("test_nat_exit_latency", json!({"nodeId":nat}));
    let sb = call("fetch_singbox_config", node.clone());
    let rules = call("domain_describe_rules", json!({"rules":sb["rules"]}));
    assert!(rules[0]["title"].as_str().unwrap().contains("sniff"));
    call(
        "mutate_inbound",
        json!({"nodeId":MAIN_VPS_NODE_ID,"request":{"op":"add","proto":"mixed","tag":"mixed-new"}}),
    );
    call(
        "service_action",
        json!({"nodeId":MAIN_VPS_NODE_ID,"action":"check"}),
    );
    assert_eq!(
        call(
            "toggle_antichina",
            json!({"nodeId":MAIN_VPS_NODE_ID,"enable":false})
        )["antichina"],
        false
    );
    call(
        "mutate_user",
        json!({"nodeId":MAIN_VPS_NODE_ID,"op":"add","name":"Charlie"}),
    );
    assert!(call("scan_all_nodes_users", empty.clone())[0]["inbounds"][0]["usersDetail"]
        .as_array()
        .unwrap()
        .iter()
        .any(|u| u["name"] == "Charlie"));
    call(
        "save_member_quota",
        json!({"nodeId":MAIN_VPS_NODE_ID,"member":"Alice","quotaGb":150.0,"unlimited":false}),
    );
    call(
        "save_member_policy",
        json!({"nodeId":MAIN_VPS_NODE_ID,"member":"Me","trustMultiExit":false,"trustedCidrs":[{"network":"198.51.100.0/24","note":"home"}]}),
    );
    call(
        "configure_audit",
        json!({"nodeId":MAIN_VPS_NODE_ID,"enable":true}),
    );
    call(
        "manage_ledger",
        json!({"nodeId":MAIN_VPS_NODE_ID,"action":"install"}),
    );
    call(
        "manage_ledger",
        json!({"nodeId":MAIN_VPS_NODE_ID,"action":"restart"}),
    );
    call(
        "manage_ledger",
        json!({"nodeId":MAIN_VPS_NODE_ID,"action":"set_policy","retentionDays":3}),
    );
    let audit_before = call("fetch_audit", node.clone());
    assert_eq!(audit_before["memberSharing"]["Alice"]["riskLevel"], "high");
    assert_eq!(audit_before["memberSharing"]["Bob"]["riskLevel"], "dual_stack");
    assert_eq!(audit_before["sharingSummary"]["highRiskMembers"], 1);
    call(
        "manage_ledger",
        json!({"nodeId":MAIN_VPS_NODE_ID,"action":"reset_member_month","username":"Alice"}),
    );
    call(
        "manage_ledger",
        json!({"nodeId":MAIN_VPS_NODE_ID,"action":"clear_ip_history"}),
    );
    call(
        "manage_ledger",
        json!({"nodeId":MAIN_VPS_NODE_ID,"action":"prune_metrics"}),
    );
    call(
        "manage_ledger",
        json!({"nodeId":MAIN_VPS_NODE_ID,"action":"purge_history"}),
    );
    call(
        "kill_audit_connection",
        json!({"nodeId":MAIN_VPS_NODE_ID,"connId":"c1"}),
    );
    let killed = call(
        "kill_member_connections",
        json!({"nodeId":MAIN_VPS_NODE_ID,"member":"Bob"}),
    );
    assert_eq!(killed["ok"], true);
    let audit = call("fetch_audit", node.clone());
    assert!(audit["recent"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["id"] == "c1" && row["ended"] == true));
    call(
        "probe_tcp_hop",
        json!({"fromNodeId":MAIN_VPS_NODE_ID,"toNodeId":nat}),
    );
    let status = call("fetch_mihomo_status", empty.clone());
    let group = &status["groups"][0];
    let proxy = &group["nodes"][1]["name"];
    call(
        "mihomo_switch_proxy",
        json!({"group":group["name"],"node":proxy}),
    );
    call("mihomo_test_delay", json!({"node":proxy}));
    call("mihomo_test_group_delay", json!({"group":group["name"]}));
    call("mihomo_set_mode", json!({"mode":"direct"}));
    call("mihomo_close_connection", json!({"connId":"m1"}));
    call("mihomo_run_probes", empty.clone());
    call("fetch_logs", json!({"nodeId":MAIN_VPS_NODE_ID,"lines":20}));
    call(
        "open_isolated_browser",
        json!({"profileId":"demo","url":"https://example.com"}),
    );
    call("clear_isolated_session", json!({"profileId":"demo"}));
    call(
        "fetch_subscription_snapshot",
        json!({"subUrl":"https://example.com","useProxy":false}),
    );
    call("tcp_ping_node", json!({"host":"192.0.2.1","port":443}));
    let target = json!({"nodeId":MAIN_VPS_NODE_ID,"host":"192.0.2.1","sshPort":22,"user":"demo","keyPath":"demo"});
    call("probe_ssh_quick_fill", json!({"target":target}));
    call("launch_ssh_key_wizard", json!({"target":target}));
    call("preflight_machine", node.clone());
    call(
        "verify_domain_dns",
        json!({"domain":"example.com","expectedIp":"192.0.2.1","requireGrayCloud":true,"checkPorts":[443]}),
    );
    call(
        "install_singbox_official",
        json!({"nodeId":MAIN_VPS_NODE_ID,"request":{"upgrade":true}}),
    );
    let inspected = call("inspect_server_tuning", json!({"nodeId":MAIN_VPS_NODE_ID}));
    assert_eq!(inspected["supported"], true);
    assert_eq!(inspected["items"].as_array().unwrap().len(), 6);
    let applied = call(
        "apply_server_tuning",
        json!({"nodeId":MAIN_VPS_NODE_ID,"request":{"role":"front","disableLinkLocalIpv6":true}}),
    );
    assert_eq!(applied["ok"], true);
    assert!(applied["restoreScript"].as_str().unwrap().ends_with("RESTORE.sh"));
    assert!(applied["inspection"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["status"] == "ok"));
    call("start_remote_panel", node.clone());
    call(
        "poll_remote_panel",
        json!({"nodeId":MAIN_VPS_NODE_ID,"includeRules":true}),
    );
    call("stop_remote_panel", node);
    let pty = call(
        "pty_spawn",
        json!({"nodeId":MAIN_VPS_NODE_ID,"cols":80,"rows":24}),
    );
    let sid = &pty["sessionId"];
    call("pty_resize", json!({"sessionId":sid,"cols":100,"rows":30}));
    call("pty_write", json!({"sessionId":sid,"data":"stty size\r"}));
    call("pty_kill", json!({"sessionId":sid}));
    let received = events.lock().unwrap();
    assert_eq!(received[0]["type"], "data");
    assert_eq!(received[2]["type"], "exit");
    assert_eq!(received[2]["sessionId"], *sid);
    call(
        "promote_primary_node",
        json!({"nodeId":cfg["natNodes"][0]["id"]}),
    );
    call("unbind_primary_node", empty);
    let schema = include_str!("../../../frontend/src/types/ipc.ts");
    let api = include_str!("../../../frontend/src/services/api.ts");
    let declared: BTreeSet<_> = schema
        .lines()
        .filter_map(|line| line.trim().split_once(": Command<").map(|(name, _)| name))
        .collect();
    assert_eq!(seen, declared);
    assert_eq!(seen.len(), 92);
    for name in seen {
        assert!(api.contains(&format!("bind(\"{name}\")")));
    }
}

// Run data-directory overrides in a child process so parallel tests cannot observe them.
#[test]
fn mode_switch_keeps_live_and_memory_snapshots_separate() {
    const CHILD: &str = "NODEDECK_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let dir = std::env::temp_dir().join(format!("nodedeck-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::mode_switch_keeps_live_and_memory_snapshots_separate",
            ])
            .env(CHILD, "1")
            .env(ENV_DATA_DIR, &dir)
            .output()
            .unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(
            result.status.success(),
            "{} {}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        return;
    }
    let dir = std::path::PathBuf::from(std::env::var_os(ENV_DATA_DIR).unwrap());
    assert!(dir.starts_with(std::env::temp_dir()));
    let app = mock_builder()
        .manage(DesktopState::new(false))
        .invoke_handler(commands::handler())
        .build(mock_context(noop_assets()))
        .unwrap();
    let window = WebviewWindowBuilder::new(&app, MAIN_WINDOW, Default::default())
        .build()
        .unwrap();
    let config = json!({"name":"isolated","providerAccounts":[{"id":"offline"}],"extension":42});
    invoke(&window, "save_config", json!({"config":config})).unwrap();
    let before = std::fs::read(dir.join(CONFIG_FILE_NAME)).unwrap();
    invoke(&window, "set_demo_mode", json!({"enabled":true})).unwrap();
    invoke(
        &window,
        "save_config",
        json!({"config":{"name":"demo-only"}}),
    )
    .unwrap();
    invoke(
        &window,
        "save_export_as",
        json!({"filename":"test.yaml","content":"demo"}),
    )
    .unwrap();
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    assert_eq!(before, std::fs::read(dir.join(CONFIG_FILE_NAME)).unwrap());
    invoke(&window, "set_demo_mode", json!({"enabled":false})).unwrap();
    let restored = invoke(&window, "load_config", json!({})).unwrap();
    assert_eq!(restored["name"], "isolated");
    assert_eq!(restored["extension"], 42);
    assert_eq!(restored["providerAccounts"][0]["id"], "offline");
}


#[test]
fn overview_reuses_processed_audit_and_light_poll_avoids_sampling() {
    let app = mock_builder()
        .manage(DesktopState::new(true))
        .invoke_handler(commands::handler())
        .build(mock_context(noop_assets()))
        .unwrap();
    let window = WebviewWindowBuilder::new(&app, MAIN_WINDOW, Default::default())
        .build()
        .unwrap();
    let full = invoke(&window, "fetch_overview", json!({"nodeId":MAIN_VPS_NODE_ID})).unwrap();
    let audit = &full["auditSnapshot"];
    assert!(audit["rates"]["users"].is_object());
    assert!(audit["recent"].is_array());
    assert!(audit["memberSharing"].is_object());
    assert!(!audit["connections"].as_array().unwrap().is_empty());
    let light = invoke(&window, "fetch_overview", json!({"nodeId":MAIN_VPS_NODE_ID,"light":true})).unwrap();
    assert!(light["auditSnapshot"].is_null());
    let standalone = invoke(&window, "fetch_audit", json!({"nodeId":MAIN_VPS_NODE_ID})).unwrap();
    assert!(standalone["uploadTotal"].as_u64().unwrap() > audit["uploadTotal"].as_u64().unwrap());
}
