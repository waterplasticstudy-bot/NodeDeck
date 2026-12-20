use super::*;
use nodedeck_domain::model::{NatNodeConfig, ProviderAccountConfig};

#[test]
fn configuration_mutations_are_instance_local_and_preserve_extensions() {
    let mut first = DemoState::default();
    let second = DemoState::default();
    let original = second.get_config();
    let mut next = first.get_config();
    next.name = "Changed Demo".into();
    next.extra
        .insert("futureField".into(), json!({"value":true}));
    next.provider_accounts.push(ProviderAccountConfig {
        id: "new-account".into(),
        name: "Account".into(),
        ..Default::default()
    });
    next.nat_nodes.push(NatNodeConfig {
        id: "new-node".into(),
        name: "New Node".into(),
        node_role: "vps".into(),
        public_ip: "192.0.2.70".into(),
        ..Default::default()
    });
    first.save_config(next).unwrap();
    assert_eq!(first.get_config().extra["futureField"]["value"], true);
    assert_eq!(
        first.get_config().provider_accounts.len(),
        original.provider_accounts.len() + 1
    );
    assert_eq!(
        first.get_config().nat_nodes.len(),
        original.nat_nodes.len() + 1
    );
    assert!(first.get_singbox_config("new-node").is_ok());
    assert_eq!(second.get_config().name, original.name);
    let mut reduced = first.get_config();
    reduced.provider_accounts.clear();
    reduced.nat_nodes.clear();
    first.save_config(reduced).unwrap();
    assert!(first.get_config().provider_accounts.is_empty());
    assert!(first.get_singbox_config("new-node").is_err());
}

#[test]
fn primary_promotion_preserves_per_machine_state() {
    let mut state = DemoState::default();
    let landing = state
        .get_config()
        .nat_nodes
        .iter()
        .find(|node| node.node_role == "vps")
        .unwrap()
        .id
        .clone();
    state.toggle_antichina(&landing, false).unwrap();
    let original_host = state.get_config().host;
    let config = state.promote_node_to_primary(landing).unwrap();
    assert_ne!(config.host, original_host);
    assert_eq!(
        state.get_singbox_config(MAIN_VPS_NODE_ID).unwrap()["antichina"],
        false
    );
    assert!(config
        .nat_nodes
        .iter()
        .any(|node| node.public_ip == original_host));
    state.unbind_primary_vps().unwrap();
    assert!(state.get_config().host.is_empty());
    assert!(state.get_singbox_config(MAIN_VPS_NODE_ID).is_err());
}

#[test]
fn overview_member_status_follows_audit_switch() {
    let mut demo = DemoState::default();
    demo.configure_audit(MAIN_VPS_NODE_ID, false).unwrap();
    let off = demo.get_overview(MAIN_VPS_NODE_ID).unwrap();
    assert!(off["memberLive"].is_null());
    assert!(off["sharingSummary"].is_null());
    demo.configure_audit(MAIN_VPS_NODE_ID, true).unwrap();
    let on = demo.get_overview(MAIN_VPS_NODE_ID).unwrap();
    assert_eq!(on["memberLive"]["members"]["Carol"]["activeConnections"], 0);
    assert_eq!(on["sharingSummary"]["onlineMembers"], 3);
}

#[test]
fn service_and_antichina_switches_change_reads() {
    let mut state = DemoState::default();
    state.toggle_antichina(MAIN_VPS_NODE_ID, false).unwrap();
    assert_eq!(
        state.get_singbox_config(MAIN_VPS_NODE_ID).unwrap()["antichina"],
        false
    );
    state.toggle_antichina(MAIN_VPS_NODE_ID, true).unwrap();
    state.toggle_antichina(MAIN_VPS_NODE_ID, true).unwrap();
    let config = state.get_singbox_config(MAIN_VPS_NODE_ID).unwrap();
    assert_eq!(
        config["routeRules"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|rule| rule["domain_suffix"]
                .as_array()
                .is_some_and(|domains| domains.len() == EXPORT_ANTI_LOCATION_DOMAINS.len()))
            .count(),
        1
    );
    state.run_service_action(MAIN_VPS_NODE_ID, "stop").unwrap();
    assert_eq!(
        state.get_overview(MAIN_VPS_NODE_ID).unwrap()["service"]["status"],
        "inactive"
    );
    state.run_service_action(MAIN_VPS_NODE_ID, "start").unwrap();
    assert_eq!(
        state.get_overview(MAIN_VPS_NODE_ID).unwrap()["service"]["status"],
        "active"
    );
    assert!(state
        .run_service_action(MAIN_VPS_NODE_ID, "invalid")
        .is_err());
    assert!(!state.get_logs(MAIN_VPS_NODE_ID, 1).unwrap()["logs"]
        .as_str()
        .unwrap()
        .is_empty());
}

#[test]
fn inbound_add_edit_member_upsert_and_delete_are_observable() {
    let mut state = DemoState::default();
    let add = InboundMutateInput {
        op: "add".into(),
        tag: Some("demo-http".into()),
        proto: Some("http".into()),
        port: Some(25001),
        username: Some("Chris".into()),
        ..Default::default()
    };
    state
        .mutate_node_inbound(MAIN_VPS_NODE_ID, add.clone())
        .unwrap();
    assert!(state.mutate_node_inbound(MAIN_VPS_NODE_ID, add).is_err());
    state
        .mutate_node_inbound(
            MAIN_VPS_NODE_ID,
            InboundMutateInput {
                op: "edit".into(),
                orig_tag: Some("demo-http".into()),
                port: Some(25002),
                ..Default::default()
            },
        )
        .unwrap();
    state
        .mutate_node_inbound(
            MAIN_VPS_NODE_ID,
            InboundMutateInput {
                op: "upsert_user".into(),
                tag: Some("demo-http".into()),
                username: Some("Dana".into()),
                ..Default::default()
            },
        )
        .unwrap();
    let config = state.get_singbox_config(MAIN_VPS_NODE_ID).unwrap();
    let inbound = config["inbounds"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["tag"] == "demo-http")
        .unwrap();
    assert_eq!(inbound["listenPort"], 25002);
    assert_eq!(inbound["usersDetail"].as_array().unwrap().len(), 2);
    state
        .mutate_node_inbound(
            MAIN_VPS_NODE_ID,
            InboundMutateInput {
                op: "delete_user".into(),
                tag: Some("demo-http".into()),
                username: Some("Dana".into()),
                ..Default::default()
            },
        )
        .unwrap();
    state
        .mutate_node_inbound(
            MAIN_VPS_NODE_ID,
            InboundMutateInput {
                op: "delete".into(),
                tag: Some("demo-http".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(
        !state.get_singbox_config(MAIN_VPS_NODE_ID).unwrap()["inbounds"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["tag"] == "demo-http")
    );
}

#[test]
fn member_lifecycle_and_invalid_input_do_not_leak_between_nodes() {
    let mut state = DemoState::default();
    let landing = state.get_config().nat_nodes[0].id.clone();
    let original = state.get_singbox_config(&landing).unwrap();
    state
        .mutate_vps_user(MAIN_VPS_NODE_ID, "add", "Chris", None, None, None)
        .unwrap();
    assert!(state
        .mutate_vps_user(MAIN_VPS_NODE_ID, "add", "Chris", None, None, None)
        .is_err());
    assert!(state
        .mutate_vps_user(MAIN_VPS_NODE_ID, "add", "bad;name", None, None, None)
        .is_err());
    state
        .mutate_vps_user(MAIN_VPS_NODE_ID, "pause", "Chris", None, None, None)
        .unwrap();
    let config = state.get_singbox_config(MAIN_VPS_NODE_ID).unwrap();
    let users = config["inbounds"][0]["usersDetail"].as_array().unwrap();
    assert_eq!(
        users.iter().find(|row| row["name"] == "Chris").unwrap()["enabled"],
        false
    );
    state
        .mutate_vps_user(MAIN_VPS_NODE_ID, "resume", "Chris", None, None, None)
        .unwrap();
    state
        .mutate_vps_user(MAIN_VPS_NODE_ID, "edit", "Chris", None, None, Some("Dana"))
        .unwrap();
    state
        .mutate_vps_user(MAIN_VPS_NODE_ID, "delete", "Dana", None, None, None)
        .unwrap();
    assert_eq!(state.get_singbox_config(&landing).unwrap(), original);
    assert_eq!(state.scan_all_nodes_users().unwrap().len(), 3);
}

#[test]
fn scan_exposes_missing_host_and_missing_config_errors() {
    let mut state = DemoState::default();
    let landing = state.get_config().nat_nodes[0].id.clone();
    state.nodes.get_mut(&landing).unwrap().singbox["installed"] = json!(false);
    let rows = state.scan_all_nodes_users().unwrap();
    let row = rows.iter().find(|row| row.node_id == landing).unwrap();
    assert!(!row.ok);
    assert!(row.error.as_deref().unwrap().contains("配置文件"));
    state.unbind_primary_vps().unwrap();
    let rows = state.scan_all_nodes_users().unwrap();
    assert!(rows[0].is_primary);
    assert!(!rows[0].ok);
    assert!(rows[0].error.as_deref().unwrap().contains("主机地址"));
}

#[test]
fn member_upsert_without_credentials_preserves_previous_secrets() {
    let mut state = DemoState::default();
    let before = state.get_singbox_config(MAIN_VPS_NODE_ID).unwrap();
    let tag = before["inbounds"][1]["tag"].as_str().unwrap();
    let password = before["inbounds"][1]["usersDetail"][0]["password"].clone();
    state
        .mutate_node_inbound(
            MAIN_VPS_NODE_ID,
            InboundMutateInput {
                op: "upsert_user".into(),
                tag: Some(tag.into()),
                orig_name: Some("Alice".into()),
                username: Some("Dana".into()),
                ..Default::default()
            },
        )
        .unwrap();
    let after = state.get_singbox_config(MAIN_VPS_NODE_ID).unwrap();
    assert!(after["inbounds"][1]["usersDetail"].as_array().unwrap().iter().any(|u| u["name"] == "Dana"));
    assert_eq!(
        after["inbounds"][1]["usersDetail"]
            .as_array()
            .unwrap()
            .iter()
            .find(|u| u["name"] == "Dana")
            .unwrap()["password"],
        password
    );
}

#[test]
fn audit_connections_and_ledger_are_mutable() {
    let mut state = DemoState::default();
    let before = state.get_audit(MAIN_VPS_NODE_ID).unwrap();
    state.close_vps_conn(MAIN_VPS_NODE_ID, "c1").unwrap();
    assert!(state.close_vps_conn(MAIN_VPS_NODE_ID, "__ALL__").is_err());
    assert!(state.close_vps_conn(MAIN_VPS_NODE_ID, "missing").is_err());
    let after = state.get_audit(MAIN_VPS_NODE_ID).unwrap();
    assert_eq!(
        after["connections"].as_array().unwrap().len() + 1,
        before["connections"].as_array().unwrap().len()
    );
    assert!(after["uploadTotal"].as_u64().unwrap() > before["uploadTotal"].as_u64().unwrap());
    let killed = state
        .kill_member_connections(MAIN_VPS_NODE_ID, "Bob", None)
        .unwrap();
    assert_eq!(killed["ok"], true);
    assert!(state
        .kill_member_connections(MAIN_VPS_NODE_ID, "__ALL__", None)
        .is_err());
    state.configure_audit(MAIN_VPS_NODE_ID, false).unwrap();
    assert!(state.get_audit(MAIN_VPS_NODE_ID).unwrap()["connections"]
        .as_array()
        .unwrap()
        .is_empty());
    state.configure_audit(MAIN_VPS_NODE_ID, true).unwrap();
    assert!(state
        .manage_node_ledger(MAIN_VPS_NODE_ID, "reset_member_month", Some("__ALL__"), None, None)
        .is_err());
    let alice_today_before = state.get_audit(MAIN_VPS_NODE_ID).unwrap()["ledger"]["users"]["Alice"]["todayUp"]
        .as_u64()
        .unwrap_or(0);
    state
        .manage_node_ledger(
            MAIN_VPS_NODE_ID,
            "reset_member_month",
            Some("Alice"),
            None,
            None,
        )
        .unwrap();
    let alice_after_rm = state.get_audit(MAIN_VPS_NODE_ID).unwrap()["ledger"]["users"]["Alice"].clone();
    assert_eq!(alice_after_rm["monthUp"], 0);
    assert_eq!(alice_after_rm["monthDown"], 0);
    assert_eq!(alice_after_rm["todayUp"].as_u64().unwrap_or(0), alice_today_before);
    state
        .manage_node_ledger(
            MAIN_VPS_NODE_ID,
            "reset_user",
            Some("Alice"),
            Some("month"),
            None,
        )
        .unwrap();
    assert_eq!(
        state.get_audit(MAIN_VPS_NODE_ID).unwrap()["ledger"]["users"]["Alice"]["upload"],
        0
    );
    state
        .manage_node_ledger(MAIN_VPS_NODE_ID, "restart", None, None, None)
        .unwrap();
    assert_eq!(
        state.get_audit(MAIN_VPS_NODE_ID).unwrap()["ledger"]["active"],
        true
    );
    state
        .manage_node_ledger(MAIN_VPS_NODE_ID, "set_policy", None, None, Some(14))
        .unwrap();
    assert_eq!(
        state.get_audit(MAIN_VPS_NODE_ID).unwrap()["storageHealth"]["retentionDays"],
        14
    );
    state
        .manage_node_ledger(MAIN_VPS_NODE_ID, "prune_metrics", None, None, None)
        .unwrap();
    assert!(
        state
            .fetch_node_history(MAIN_VPS_NODE_ID, 24)
            .unwrap()
            .samples
            .is_empty()
    );
    state
        .manage_node_ledger(MAIN_VPS_NODE_ID, "disable", None, None, None)
        .unwrap();
    assert_eq!(
        state.get_audit(MAIN_VPS_NODE_ID).unwrap()["ledger"]["active"],
        false
    );
}

#[test]
fn nat_and_mihomo_actions_update_followup_reads() {
    let mut state = DemoState::default();
    let nat = state
        .get_config()
        .nat_nodes
        .iter()
        .find(|node| node.node_role == "nat")
        .unwrap()
        .id
        .clone();
    assert!(state.switch_nat_exit(&nat, "missing").is_err());
    state.switch_nat_exit(&nat, "us").unwrap();
    assert_eq!(state.get_nat_exit_status(&nat).unwrap()["current"], "us");
    state.get_nat_exit_latency(&nat).unwrap();
    assert_eq!(
        state.get_nat_exit_status(&nat).unwrap()["exits"][0]["latencyMs"],
        DEMO_LATENCY_MS
    );
    let status = state.get_mihomo_status();
    let group = status["groups"][0]["name"].as_str().unwrap();
    let proxy = status["groups"][0]["all"][1]["name"].as_str().unwrap();
    state.select_mihomo_node(group, proxy).unwrap();
    state.set_mihomo_mode("global").unwrap();
    state.test_mihomo_delay(proxy, None, None).unwrap();
    state.test_mihomo_group_delay(group, None, None).unwrap();
    state.close_mihomo_conn("m1").unwrap();
    let after = state.get_mihomo_status();
    assert_eq!(after["mode"], "global");
    assert_eq!(after["groups"][0]["now"], proxy);
    assert!(after["connections"].as_array().unwrap().is_empty());
    assert_eq!(state.probe_connectivity()["ok"], true);
}

#[test]
fn sandbox_helpers_keep_exports_profiles_panels_and_terminal_in_memory() {
    let mut state = DemoState::default();
    let export = state.save_export_file("demo.yaml", "demo: true").unwrap();
    assert!(export.to_string_lossy().starts_with(DEMO_EXPORT_ROOT));
    assert_eq!(state.exports["demo.yaml"], "demo: true");
    assert!(state.save_export_file("../escape.yaml", "bad").is_err());
    state.open_export_folder().unwrap();
    state
        .open_account_browser("account", "https://example.com")
        .unwrap();
    assert_eq!(state.profiles["account"], "https://example.com");
    state.clear_account_session("account").unwrap();
    assert!(!state.profiles.contains_key("account"));
    state.open_remote_panel(MAIN_VPS_NODE_ID).unwrap();
    assert_eq!(
        state.poll_remote_panel(MAIN_VPS_NODE_ID, true).unwrap()["ok"],
        true
    );
    state.close_remote_panel(MAIN_VPS_NODE_ID);
    assert!(state.poll_remote_panel(MAIN_VPS_NODE_ID, false).is_err());
    let (info, events) = state.open_pty(MAIN_VPS_NODE_ID, 80, 24).unwrap();
    assert!(matches!(&events[0], PtyEvent::Data { .. }));
    state.resize_pty(&info.session_id, 120, 30).unwrap();
    assert_eq!(state.terminals[&info.session_id].cols, 120);
    let events = state.write_pty(&info.session_id, b"echo hello\r").unwrap();
    match &events[0] {
        PtyEvent::Data { bytes, .. } => assert!(String::from_utf8_lossy(bytes).contains("hello")),
        _ => panic!("expected output"),
    }
    let events = state.write_pty(&info.session_id, b"exit\r").unwrap();
    assert!(events
        .iter()
        .any(|event| matches!(event, PtyEvent::Exit { .. })));
    assert!(state.write_pty(&info.session_id, b"ls\r").is_err());
    let (info, _) = state.open_pty(MAIN_VPS_NODE_ID, 80, 24).unwrap();
    assert!(matches!(
        state.kill_pty(&info.session_id).unwrap()[0],
        PtyEvent::Exit { .. }
    ));
}

#[test]
fn wizard_and_probe_helpers_produce_offline_reports() {
    let mut state = DemoState::default();
    assert!(
        state
            .preflight_setup_node(MAIN_VPS_NODE_ID)
            .unwrap()
            .supports_anytls
    );
    assert!(
        !state
            .install_singbox_node(MAIN_VPS_NODE_ID, InstallSingboxRequest { upgrade: true })
            .unwrap()
            .skipped
    );
    let report = state
        .verify_domain_dns("node.example.com", "192.0.2.42", false, &[443])
        .unwrap();
    assert!(report.matches && report.ports[0].reachable);
    assert!(state
        .verify_domain_dns("node.example.com", "invalid", false, &[])
        .is_err());
    let target = SshTarget {
        node_id: MAIN_VPS_NODE_ID.into(),
        host: "192.0.2.42".into(),
        ssh_port: 22,
        user: "demo".into(),
        key_path: String::new(),
    };
    assert_eq!(state.probe_ssh_quick_fill(&target).unwrap()["demo"], true);
    assert_eq!(state.launch_ssh_wizard(&target).unwrap()["demo"], true);
    assert_eq!(
        state.tcp_ping_host("192.0.2.42", 443).unwrap()["reachable"],
        true
    );
    let landing = state.get_config().nat_nodes[0].id.clone();
    assert_eq!(
        state.probe_hop_latency(MAIN_VPS_NODE_ID, &landing).unwrap()["avgMs"],
        DEMO_LATENCY_MS
    );
    assert!(
        state
            .sync_subscription_traffic("https://example.com/sub", false)
            .unwrap()
            .0
            .total_bytes
            > 0
    );
    assert_eq!(state.check_vps_ip(MAIN_VPS_NODE_ID).unwrap()["demo"], true);
}

#[test]
fn v22_cache_generation_and_remote_pruning_are_independent() {
    let mut state = DemoState::default();
    let sibling = state.get_config().nat_nodes[0].id.clone();
    let before = state.get_audit(MAIN_VPS_NODE_ID).unwrap()["ledger"].clone();
    let snapshot = state
        .clear_telemetry_cache(Some(MAIN_VPS_NODE_ID.into()))
        .unwrap();
    assert_eq!(snapshot.generation, 1);
    assert!(!snapshot.nodes.contains_key(MAIN_VPS_NODE_ID));
    assert!(snapshot.nodes.contains_key(&sibling));
    assert!(state
        .get_local_link_latency(MAIN_VPS_NODE_ID, Some(false))
        .unwrap()
        .tcp_handshake_ms
        .is_none());
    let sampled = state
        .get_overview_with_options(MAIN_VPS_NODE_ID, true, true)
        .unwrap();
    assert_eq!(sampled["generation"], 1);
    assert_eq!(sampled["light"], true);
    assert!(state
        .load_telemetry_cache()
        .nodes
        .contains_key(MAIN_VPS_NODE_ID));
    state
        .prune_remote_history(MAIN_VPS_NODE_ID, "probes")
        .unwrap();
    assert_eq!(
        state.get_overview(MAIN_VPS_NODE_ID).unwrap()["storageHealth"]["v3ProbeBytes"],
        0
    );
    assert!(!state
        .fetch_node_history(MAIN_VPS_NODE_ID, 1)
        .unwrap()
        .samples
        .is_empty());
    assert_eq!(state.nodes[MAIN_VPS_NODE_ID].audit["ledger"], before);
    state.prune_remote_history(MAIN_VPS_NODE_ID, "all").unwrap();
    assert!(state
        .fetch_node_history(MAIN_VPS_NODE_ID, 1)
        .unwrap()
        .samples
        .is_empty());
    let after = &state.nodes[MAIN_VPS_NODE_ID].audit["ledger"];
    for (name, user) in before["users"].as_object().unwrap() {
        for key in ["monthUp", "monthDown", "todayUp", "todayDown", "totalUp", "totalDown"] {
            assert_eq!(after["users"][name][key], user[key]);
        }
    }
    assert!(state.clear_telemetry_cache(Some("missing".into())).is_err());
    assert_eq!(state.load_telemetry_cache().generation, 1);
}

#[test]
fn v221_probe_saves_keep_history_revision_until_an_effective_endpoint_changes() {
    let mut state = DemoState::default();
    let request = |policy: nodedeck_domain::model::ProbePolicy, revision: &str| SaveTargetsInput {
        node_id: MAIN_VPS_NODE_ID.into(),
        expected_revision: revision.into(),
        client_request_id: "v221-save".into(),
        scope: "global".into(),
        policy,
        apply_node_ids: vec![MAIN_VPS_NODE_ID.into()],
    };
    let query = || TelemetryQuery {
        node_id: MAIN_VPS_NODE_ID.into(),
        window: WindowId::M15,
        plot_width_px: 640,
        mode: QueryMode::Sync,
        request_id: "v221-history".into(),
        frame_id: None,
    };
    let original = state.get_probe_targets(MAIN_VPS_NODE_ID, false).unwrap();
    let before = state.fetch_probe_history(query()).unwrap();
    let initial_count = before.carriers.ct.sample.as_ref().unwrap().sent;
    assert!(initial_count > 1);
    let mut edited = original.policy.clone();
    edited.preset = "preset:sh:icmp".into();
    edited.baseline_rtt_ms += 1;
    edited.cadence_mode = nodedeck_domain::model::ProbeCadenceMode::HighFreq60s;
    let saved = state.save_probe_targets(request(edited.clone(), &original.policy.revision)).unwrap();
    assert_eq!(saved.saved_revision, original.policy.revision);
    assert_eq!(saved.snapshot.policy.preset, "preset:sh:icmp");
    assert_eq!(saved.rows[0].applied_revision.as_deref(), Some(original.policy.revision.as_str()));
    let repeated = state.save_probe_targets(request(edited.clone(), &saved.saved_revision)).unwrap();
    assert_eq!(repeated.saved_revision, original.policy.revision);
    let after = state.fetch_probe_history(query()).unwrap();
    assert!(after.carriers.ct.sample.as_ref().unwrap().sent > 1);
    assert_eq!(before.carriers.ct.sample.as_ref().unwrap().target_version,
        after.carriers.ct.sample.as_ref().unwrap().target_version);

    edited.catalog[0].target.host = "192.0.2.111".into();
    let changed = state.save_probe_targets(request(edited, &saved.saved_revision)).unwrap();
    assert_ne!(changed.saved_revision, saved.saved_revision);
    let reopened = state.get_probe_targets(MAIN_VPS_NODE_ID, false).unwrap();
    assert_eq!(reopened.policy.revision, changed.saved_revision);
    assert_eq!(reopened.effective.ct.as_ref().unwrap().host, "192.0.2.111");
    assert_eq!(state.save_probe_targets(request(original.policy, &saved.saved_revision)).unwrap_err().code,
        "REVISION_CONFLICT");

    state.config.probe_policy.revision = "rev-0".into();
    let policy = state.config.probe_policy.clone();
    let initialized = state.save_probe_targets(request(policy, "rev-0")).unwrap();
    assert_ne!(initialized.saved_revision, "rev-0");
}
