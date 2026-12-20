use nodedeck_domain::client_export::*;

fn node(name: &str, host: &str) -> ExportNodeCtx {
    ExportNodeCtx {
        node_name: name.into(),
        host: host.into(),
        proto: "trojan".into(),
        port: 443,
        password: "demo-value".into(),
        direct_landing: true,
        ..Default::default()
    }
}

#[test]
fn unicode_filename_validation_preserves_names_and_rejects_windows_paths() {
    for name in ["纯自建三线-自用电脑(含运维).yaml", "工作 手机.js"] {
        assert!(validate_export_filename(name).is_ok());
    }
    for name in [
        "CON.yaml",
        "com1.js",
        "a/b.yaml",
        "a\\b.yaml",
        "x..yaml",
        "x:y.yaml",
        "a?.yaml",
        " a. ",
        "x\n.yaml",
    ] {
        assert!(validate_export_filename(name).is_err(), "{name}");
    }
}

#[test]
fn multiroute_has_ordered_failover_and_urltest_even_with_front_and_dual_layout() {
    let nodes = [node("A", "192.0.2.1"), node("B", "192.0.2.2")];
    let options = ExportOptions {
        standalone_layout: "dual_landing".into(),
        front_ctxs: vec![node("Front", "front.example.com")],
        ..Default::default()
    };
    let yaml = build_standalone_yaml(&nodes, &options);
    assert!(yaml.contains("🔄 故障转移"));
    assert!(yaml.contains("⚡ 自动测速"));
    assert!(yaml.contains("type: url-test"));
    assert!(yaml.find("落地-A(直连)").unwrap() < yaml.find("落地-B(直连)").unwrap());
    assert!(lint_generated_export(&yaml, "standalone_yaml").ok);
}

#[test]
fn mobile_and_direct_domains_are_coherent_across_rules_dns_and_sniffing() {
    let options = ExportOptions {
        device_preset: "mobile_cn".into(),
        custom_direct_domains: "private.example.com".into(),
        ..Default::default()
    };
    let yaml = build_standalone_yaml(&[node("A", "entry.example.com")], &options);
    for text in [
        "DOMAIN,entry.example.com,DIRECT",
        "IP-CIDR,10.0.0.0/8,DIRECT,no-resolve",
        "captive.apple.com",
        "+.private.example.com",
        "skip-domain",
        "find-process-mode: \"off\"",
    ] {
        assert!(yaml.contains(text), "missing {text}");
    }
    assert!(!yaml.contains("name: \"🛠 运维通道"));
    assert!(lint_generated_export(&yaml, "standalone_yaml").ok);
}

#[test]
fn static_provider_graph_rejects_proxy_and_override_backedges() {
    let options = ExportOptions {
        format: "all_platform_yaml".into(),
        front_sub_url: "https://example.com/sub".into(),
        ..Default::default()
    };
    let yaml = build_all_platform_yaml(&[node("A", "192.0.2.1")], &options);
    assert!(lint_generated_export(&yaml, "all_platform_yaml").ok);
    let provider_cycle = yaml.replace("    proxy: DIRECT", "    proxy: \"⚡ 前置测速\"");
    assert!(!lint_generated_export(&provider_cycle, "all_platform_yaml").ok);
    let override_cycle = yaml.replace(
        "    override:",
        "    override:\n      dialer-proxy: \"⚡ 前置测速\"",
    );
    assert!(!lint_generated_export(&override_cycle, "all_platform_yaml").ok);
}

#[test]
fn mixed_per_node_access_survives_global_chaining() {
    let mut chain = node("Chain", "192.0.2.2");
    chain.direct_landing = false;
    chain.dialer_proxy = "__front__".into();
    let options = ExportOptions {
        front_ctxs: vec![node("Front", "192.0.2.3")],
        landing_access_mode: "chained".into(),
        ..Default::default()
    };
    let yaml = build_standalone_yaml(&[node("Direct", "entry.example.com"), chain], &options);
    assert!(yaml.contains("落地-Direct(直连)"));
    assert!(yaml.contains("落地-Chain(链式)"));
    assert!(lint_generated_export(&yaml, "standalone_yaml").ok);
}

#[test]
fn explicit_direct_dns_is_unique_and_shared_by_yaml_and_bettbox() {
    let options = ExportOptions {
        custom_direct_domains: "fenbi.com\ngoogleapis.cn".into(),
        ..Default::default()
    };
    let yaml = build_standalone_yaml(&[node("A", "entry.example.com")], &options);
    for key in ["+.fenbi.com", "+.googleapis.cn"] {
        assert_eq!(yaml.matches(&format!("    \"{key}\":")).count(), 1);
    }
    assert!(lint_generated_export(&yaml, "standalone_yaml").ok);
    let script = build_bettbox_universal_js(&[node("A", "entry.example.com")], &options);
    assert!(lint_generated_export(&script, "bettbox_js").ok);
    let repeated = yaml.replace(
        "  nameserver-policy:",
        "  nameserver-policy:\n    \"+.fenbi.com\": [\"https://example.com/dns-query\"]",
    );
    assert!(!lint_generated_export(&repeated, "standalone_yaml").ok);
}

#[test]
fn standalone_inherited_access_obeys_global_mode() {
    let mut landing = node("A", "192.0.2.1");
    landing.direct_landing = false;
    for (mode, direct, chained) in [
        ("direct", true, false),
        ("chained", false, true),
        ("direct_with_chain_backup", true, true),
    ] {
        let options = ExportOptions {
            landing_access_mode: mode.into(),
            front_ctxs: vec![node("F", "192.0.2.2")],
            ..Default::default()
        };
        let yaml = build_standalone_yaml(&[landing.clone()], &options);
        assert_eq!(yaml.contains("落地-A(直连)"), direct);
        assert_eq!(yaml.contains("落地-A(链式)"), chained);
        assert!(lint_generated_export(&yaml, "standalone_yaml").ok, "{mode}");
    }
}

#[test]
fn preset_reference_scan_accepts_legacy_and_json_endpoint_keys() {
    use nodedeck_domain::{
        model::{AppConfig, ExportPresetConfig},
        node_pool::find_presets_referencing_node,
    };
    let cfg = AppConfig {
        export_presets: vec![
            ExportPresetConfig {
                name: "json".into(),
                node_keys: vec![r#"["node-a","tls","trojan",443]"#.into()],
                ..Default::default()
            },
            ExportPresetConfig {
                name: "legacy".into(),
                front_node_keys: vec!["node-a::tls::Alice".into()],
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    assert_eq!(
        find_presets_referencing_node(&cfg, "node-a"),
        vec!["json", "legacy"]
    );
    assert!(find_presets_referencing_node(&cfg, "node").is_empty());
}

#[test]
fn batch_rejects_both_case_collisions_and_saves_remaining_valid_items() {
    let items = ["自用-A.yaml", "自用-a.yaml", "NUL.yaml", "手机 (日常).yaml"].map(|name| {
        ExportBatchItem {
            filename: name.into(),
            nodes: vec![node("A", "192.0.2.1")],
            options: ExportOptions {
                format: "standalone_yaml".into(),
                ..Default::default()
            },
        }
    });
    let mut written = Vec::new();
    let results = save_export_batch(items.into(), |filename, output| {
        assert!(lint_generated_export(output, "standalone_yaml").ok);
        written.push(filename.to_string());
        Ok(filename.into())
    });
    assert_eq!(written, ["手机 (日常).yaml"]);
    assert!(results[..3]
        .iter()
        .all(|row| row.error.is_some() && row.path.is_none()));
    assert!(results[3].error.is_none());
}
