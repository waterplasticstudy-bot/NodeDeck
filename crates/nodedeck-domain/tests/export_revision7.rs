use nodedeck_domain::client_export::*;
use nodedeck_domain::constants::{
    EXPORT_DUAL_STACK_TUN_LAYOUT, GROUP_DUAL_STACK_MEDIA, GROUP_LANDING, GROUP_SELF_FALLBACK,
    GROUP_SELF_FAST,
};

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

fn proxy_group<'a>(yaml: &'a str, name: &str) -> &'a str {
    yaml.split_once("proxy-groups:\n")
        .unwrap()
        .1
        .split("\n\n")
        .find(|group| group.starts_with(&format!("  - name: \"{name}\"\n")))
        .unwrap_or_else(|| panic!("missing group {name}"))
}

fn dual_stack_nodes(with_ipv6: bool) -> Vec<ExportNodeCtx> {
    use base64::Engine as _;
    let mut primary = node("主入口", "203.0.113.10");
    primary.proto = "vless".into();
    primary.credential = "11111111-2222-4333-8444-555555555555".into();
    primary.sni = "entry.example.com".into();
    primary.flow = "xtls-rprx-vision".into();
    primary.public_key = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([7u8; 32]);
    primary.short_id = "0a1b2c3d".into();
    if with_ipv6 {
        primary.public_ipv6 = "2001:db8:1::10".into();
    }
    let mut backup = node("备入口", "198.51.100.20");
    backup.password = "synthetic-secret-do-not-log".into();
    vec![primary, backup]
}

fn experiment() -> ExportOptions {
    ExportOptions {
        standalone_layout: EXPORT_DUAL_STACK_TUN_LAYOUT.into(),
        test_url: "https://example.com/check".into(),
        ..Default::default()
    }
}

#[test]
fn dual_stack_tun_experiment_orders_v4_v4_v6_and_enforces_leakproof_rules() {
    let options = experiment();
    let nodes = dual_stack_nodes(true);
    let preview = build_export_preview(&nodes, &options).unwrap();
    assert!(preview.validation.ok && preview.validation.warnings.is_empty());
    assert_eq!(preview.validation.node_count, 3);
    assert!(preview.lint.as_ref().unwrap().ok);
    let yaml = &preview.content;
    for expected in [
        "\nipv6: true\n",
        "\n  ipv6: true\n",
        "\n  fake-ip-range6: fdfe:dcba:9876::/64\n",
        "    packet-encoding: \"xudp\"\n",
        "  strict-route: true",
        "  auto-route: true",
        "  auto-detect-interface: true",
        "  dns-hijack:\n    - \"0.0.0.0:53\"\n    - \"[::]:53\"",
        "  inet6-address:\n    - \"fdfe:dcba:9877::1/126\"",
        "server: \"2001:db8:1::10\"",
    ] {
        assert!(yaml.contains(expected), "missing {expected}");
    }
    assert!(!yaml.contains("IP-CIDR6,::/0,REJECT,no-resolve"));
    assert_eq!(yaml.matches("udp: true").count(), 3);
    for (name, interval) in [(GROUP_SELF_FALLBACK, 60), (GROUP_SELF_FAST, 300)] {
        let group = proxy_group(yaml, name);
        assert!(group
            .contains("      - \"Entry-A-v4\"\n      - \"Entry-B-v4\"\n      - \"Entry-A-v6\"\n"));
        assert!(group.contains(&format!("    interval: {interval}\n    timeout: 2000")));
    }
    assert!(proxy_group(yaml, GROUP_SELF_FAST).contains("    tolerance: 250\n"));
    assert!(proxy_group(yaml, GROUP_SELF_FALLBACK).contains("    lazy: false"));
    let mut rules = yaml
        .split_once("\nrules:\n")
        .unwrap()
        .1
        .split_once("\n\n")
        .unwrap()
        .0;
    for pattern in [
        "IP-CIDR,203.0.113.10/32,DIRECT,no-resolve",
        "IP-CIDR,198.51.100.20/32,DIRECT,no-resolve",
        "IP-CIDR6,2001:db8:1::10/128,DIRECT,no-resolve",
        "IP-CIDR,192.168.0.0/16,DIRECT,no-resolve",
        "IP-CIDR6,::1/128,DIRECT,no-resolve",
        "IP-CIDR6,fc00::/7,DIRECT,no-resolve",
        "IP-CIDR6,fe80::/10,DIRECT,no-resolve",
        "IP-CIDR6,ff00::/8,DIRECT,no-resolve",
        "DOMAIN-SUFFIX,qq.com,DIRECT",
        "DOMAIN-SUFFIX,wechat.com,DIRECT",
        "DOMAIN-SUFFIX,stun.l.google.com,REJECT",
        "DOMAIN-SUFFIX,stun.cloudflare.com,REJECT",
        "RULE-SET,cn_domain,DIRECT",
        "RULE-SET,cn_ip,DIRECT,no-resolve",
        "MATCH,",
    ] {
        rules = rules
            .split_once(pattern)
            .unwrap_or_else(|| panic!("missing or out of order: {pattern}"))
            .1;
    }
    for port in ["3478", "3479", "5349", "19302-19309"] {
        let rule = yaml
            .lines()
            .find(|line| line.contains(&format!("(DST-PORT,{port})")))
            .unwrap();
        assert!(rule.contains("(NETWORK,UDP)") && rule.ends_with(",REJECT\""));
        assert!(rule.contains("(NOT,((OR,((RULE-SET,cn_domain),(RULE-SET,cn_ip,no-resolve)"));
    }
}

#[test]
fn dual_stack_uses_matching_ip_preferences_and_only_referenced_providers() {
    use nodedeck_domain::constants::{EXPORT_AI_RULE_PROVIDERS, EXPORT_SHARED_RULE_PROVIDERS};
    for with_ipv6 in [true, false] {
        let nodes = dual_stack_nodes(with_ipv6);
        let yaml = build_standalone_yaml(&nodes, &experiment());
        let proxies = yaml
            .split_once("\nproxies:\n")
            .unwrap()
            .1
            .split_once("\nproxy-groups:\n")
            .unwrap()
            .0;
        let entries: Vec<_> = proxies.split("  - name: ").skip(1).collect();
        assert_eq!(entries.len(), if with_ipv6 { 3 } else { 2 });
        for entry in &entries[..2] {
            assert!(entry.contains("    ip-version: \"ipv4-prefer\""));
        }
        if with_ipv6 {
            assert!(entries[2].starts_with("\"Entry-A-v6\""));
            assert!(entries[2].contains("    ip-version: \"ipv6-prefer\""));
            assert!(!entries[2].contains("ipv4-prefer"));
        }
        let (providers, rules) = yaml
            .split_once("\nrule-providers:\n")
            .unwrap()
            .1
            .split_once("\nrules:\n")
            .unwrap();
        assert_eq!(
            providers.matches("    type: http\n").count(),
            EXPORT_SHARED_RULE_PROVIDERS.len()
        );
        for (key, _, _) in EXPORT_SHARED_RULE_PROVIDERS {
            assert!(providers.contains(&format!("  {key}:\n")));
            assert!(rules.contains(&format!("RULE-SET,{key},")));
        }
        let standard = build_standalone_yaml(&nodes, &ExportOptions::default());
        for (key, _) in EXPORT_AI_RULE_PROVIDERS {
            assert!(!providers.contains(&format!("  {key}:\n")));
            assert!(standard.contains(&format!("  {key}:\n")));
        }
        assert!(lint_generated_export(&yaml, "standalone_yaml").ok);
    }
}

#[test]
fn dual_stack_preview_masks_credentials_and_batch_preserves_reality() {
    let nodes = dual_stack_nodes(true);
    let mut options = experiment();
    options.test_url = "https://example.com/check?token=synthetic-query".into();
    let preview = build_export_preview(&nodes, &options).unwrap();
    let serialized = serde_json::to_string(&preview).unwrap();
    for secret in [
        &nodes[0].credential,
        &nodes[0].public_key,
        &nodes[0].short_id,
        &nodes[1].password,
        &options.test_url,
    ] {
        assert!(!serialized.contains(secret));
    }
    let item = ExportBatchItem {
        filename: "synthetic.yaml".into(),
        nodes: nodes.clone(),
        options,
    };
    let yaml = render_export_item(&item).unwrap();
    assert_eq!(preview.size_bytes, yaml.len());
    assert!(!yaml.contains("[redacted]"));
    for field in [
        &nodes[0].credential,
        &nodes[0].public_key,
        &nodes[0].short_id,
        &nodes[0].sni,
        &nodes[0].flow,
    ] {
        assert_eq!(yaml.matches(field).count(), 2);
    }
    assert_eq!(yaml.matches(&nodes[1].password).count(), 1);
    let results = save_export_batch(vec![item], |_, content| {
        assert!(content == yaml);
        Ok("synthetic.yaml".into())
    });
    assert!(results[0].error.is_none());
}

#[test]
fn dual_stack_lint_fails_closed_without_echoing_sensitive_fields() {
    let nodes = dual_stack_nodes(true);
    let yaml = build_standalone_yaml(&nodes, &experiment());
    for (from, to) in [
        ("    udp: true", "    udp: false"),
        ("    udp: true", ""),
        ("  enable: true", "  enable: false"),
        ("  strict-route: true", "  strict-route: false"),
        ("  auto-route: true", ""),
        ("  auto-detect-interface: true", ""),
        ("  dns-hijack:", "  other:"),
        ("    - \"[::]:53\"", "  other:\n    - \"[::]:53\""),
        ("    - \"0.0.0.0:53\"", ""),
        ("  inet6-address:", "  other:"),
        ("\nipv6: true", "\nipv6: false"),
        ("  ipv6: true", "  ipv6: false"),
        ("  fake-ip-range6: fdfe:dcba:9876::/64", "  fake-ip-range6: \"\""),
        (
            "IP-CIDR6,2001:db8:1::10/128,DIRECT,no-resolve",
            "IP-CIDR6,::/0,REJECT,no-resolve",
        ),
        (
            "  - \"RULE-SET,cn_ip,DIRECT,no-resolve\"\n  - \"MATCH,",
            "  - \"RULE-SET,cn_ip,DIRECT,no-resolve\"\n  - \"IP-CIDR6,::/0,REJECT,no-resolve\"\n  - \"MATCH,",
        ),
        ("server: \"2001:db8:1::10\"", "server: \"[2001:db8:1::10]\""),
        (
            "      - \"Entry-A-v6\"",
            "      - \"synthetic-secret-do-not-log\"",
        ),
    ] {
        let broken = yaml.replacen(from, to, 1);
        let result = lint_generated_export(&broken, "standalone_yaml");
        assert!(!result.ok, "missed {from}");
        let messages = result.errors.join(" ");
        assert!(!messages.contains(&nodes[1].password));
        assert!(!messages.contains(&nodes[0].credential));
    }
}

#[test]
fn dual_stack_tun_without_ipv6_warns_and_keeps_only_two_v4_members() {
    for invalid in [
        "",
        "invalid",
        "::1",
        "fe80::1",
        "fd00::1",
        "ff02::1",
        "::ffff:192.0.2.2",
    ] {
        let mut nodes = dual_stack_nodes(false);
        nodes[0].public_ipv6 = invalid.into();
        nodes[1].public_ipv6 = "2001:db8:2::20".into();
        let preview = build_export_preview(&nodes, &experiment()).unwrap();
        assert!(preview.validation.ok);
        assert_eq!(preview.validation.node_count, 2);
        assert!(preview
            .validation
            .warnings
            .iter()
            .any(|w| w.contains("退回双入口 IPv4")));
        assert!(preview.lint.unwrap().ok);
        assert!(!preview.content.contains("Entry-A-v6"));
        for name in [GROUP_SELF_FALLBACK, GROUP_SELF_FAST] {
            assert_eq!(
                proxy_group(&preview.content, name)
                    .matches("      -")
                    .count(),
                2
            );
        }
    }
}

#[test]
fn dual_stack_rejects_ambiguous_pairs_and_pins_websocket_transport() {
    let mut nodes = dual_stack_nodes(true);
    let mut options = experiment();
    assert!(!validate_export_draft(&nodes[..1], &options).ok);
    let mut extra = nodes.clone();
    extra.push(node("extra", "192.0.2.1"));
    assert!(!validate_export_draft(&extra, &options).ok);
    options.front_ctxs.push(node("front", "192.0.2.2"));
    assert!(!validate_export_draft(&nodes, &options).ok);
    options.front_ctxs.clear();
    options.landing_access_mode = "chained".into();
    assert!(!validate_export_draft(&nodes, &options).ok);
    options.landing_access_mode = "direct".into();
    let mut bad = nodes.clone();
    for host in [
        "203.0.113.10",
        "entry.example.com",
        "2001:db8::2",
        "127.0.0.1",
    ] {
        bad[1].host = host.into();
        assert!(!validate_export_draft(&bad, &options).ok);
        assert!(build_standalone_yaml(&bad, &options).is_empty());
    }
    nodes[0].proto = "vmess".into();
    nodes[0].transport = "ws".into();
    nodes[0].ws_path = "/synthetic-private-path".into();
    options.custom_direct_domains = "direct.example.com".into();
    options.custom_reject_domains = "reject.example.com".into();
    options.custom_exit_domains = "exit.example.com".into();
    let preview = build_export_preview(&nodes, &options).unwrap();
    assert!(preview.lint.unwrap().ok);
    for host in ["203.0.113.10", "198.51.100.20", "2001:db8:1::10"] {
        assert!(preview.content.contains(&format!("server: \"{host}\"")));
    }
    assert!(!preview.content.contains("synthetic-private-path"));
    assert!(preview
        .content
        .contains("DOMAIN-SUFFIX,direct.example.com,DIRECT"));
    assert!(preview
        .content
        .contains("DOMAIN-SUFFIX,reject.example.com,REJECT"));
    assert!(preview
        .content
        .contains(&format!("DOMAIN-SUFFIX,exit.example.com,{GROUP_LANDING}")));
}

#[test]
fn dual_stack_tun_yaml_parses_with_local_mihomo_v11935_when_available() {
    use base64::Engine as _;
    use std::process::Command;

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/health-mihomo");
    let binary = root.join("mihomo-windows-amd64-compatible.exe");
    if !binary.is_file() {
        eprintln!("skip: standalone Mihomo v1.19.35 unavailable");
        return;
    }
    let version = Command::new(&binary).arg("-v").output().unwrap();
    assert!(version.status.success());
    assert!(String::from_utf8_lossy(&version.stdout).contains("Mihomo Meta v1.19.35 "));
    let dir = root.join("dual-stack-tun");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("synthetic.yaml");
    let yaml = render_export_item(&ExportBatchItem {
        filename: "synthetic.yaml".into(),
        nodes: dual_stack_nodes(true),
        options: experiment(),
    })
    .unwrap();
    std::fs::write(&file, &yaml).unwrap();
    let check = || {
        let mut cmd = Command::new(&binary);
        cmd.arg("-t").arg("-d").arg(&dir);
        cmd
    };
    let valid = check().arg("-f").arg(&file).output().unwrap();
    assert!(valid.status.success(), "Mihomo rejected synthetic.yaml");
    let valid_v6 = check()
        .env("SKIP_SYSTEM_IPV6_CHECK", "true")
        .arg("-f")
        .arg(&file)
        .output()
        .unwrap();
    assert!(
        valid_v6.status.success(),
        "Mihomo rejected synthetic.yaml with SKIP_SYSTEM_IPV6_CHECK=true"
    );
    let scalar = yaml.replace("inet6-address:\n    - ", "inet6-address: ");
    let encoded = base64::engine::general_purpose::STANDARD.encode(scalar);
    let invalid = check().arg("-config").arg(encoded).output().unwrap();
    assert!(
        !invalid.status.success(),
        "scalar inet6-address was accepted"
    );
    assert!([invalid.stdout, invalid.stderr]
        .iter()
        .any(|stream| String::from_utf8_lossy(stream).contains("into []netip.Prefix")));
}

#[test]
fn default_exports_keep_their_ipv4_only_guardrails() {
    let nodes = dual_stack_nodes(true);
    let templates: Vec<_> = EXPORT_SCENARIO_TEMPLATES
        .iter()
        .map(|template| template.id)
        .collect();
    assert_eq!(
        templates,
        [
            "standalone_minimal",
            "standalone_dual_landing",
            "hybrid_dual_direct",
            "hybrid_8020",
            "experimental_dual_stack_tun"
        ]
    );
    let options = ExportOptions {
        front_sub_url: "https://example.com/sub".into(),
        ..Default::default()
    };
    let all_platform = build_all_platform_yaml(&nodes, &options);
    assert!(!all_platform.contains(nodedeck_domain::constants::EXPORT_DUAL_STACK_TUN_MARKER));
    assert!(lint_generated_export(&all_platform, "all_platform_yaml").ok);
    for layout in ["minimal", "standard", "dual_landing"] {
        let yaml = build_standalone_yaml(
            &nodes,
            &ExportOptions {
                standalone_layout: layout.into(),
                ..options.clone()
            },
        );
        assert!(!yaml.contains(nodedeck_domain::constants::EXPORT_DUAL_STACK_TUN_MARKER));
        assert!(yaml.lines().any(|line| line == "ipv6: false"));
        assert!(lint_generated_export(&yaml, "standalone_yaml").ok);
    }
    let js = build_bettbox_universal_js(&nodes, &options);
    assert!(!js.contains(nodedeck_domain::constants::EXPORT_DUAL_STACK_TUN_MARKER));
    assert!(lint_generated_export(&js, "bettbox_js").ok);
    for (format, expected) in [("all_platform_yaml", all_platform), ("bettbox_js", js)] {
        let stale = ExportOptions {
            format: format.into(),
            standalone_layout: EXPORT_DUAL_STACK_TUN_LAYOUT.into(),
            ..options.clone()
        };
        let preview = build_export_preview(&nodes, &stale).unwrap();
        assert!(preview.content == expected);
        assert!(preview.validation.warnings.is_empty());
    }
    let mut legacy = nodes.clone();
    legacy[0].public_ipv6.clear();
    for device in ["universal", "desktop_ops", "desktop_daily", "mobile_cn"] {
        let opts = ExportOptions {
            device_preset: device.into(),
            ..Default::default()
        };
        assert!(build_standalone_yaml(&legacy, &opts) == build_standalone_yaml(&nodes, &opts));
    }
}

#[test]
fn direct_pair_preserves_priority_and_probes_slow_links_in_preview_and_batch() {
    let mut primary = node("Z", "192.0.2.1");
    primary.direct_landing = false; // The UI defaults to inheriting direct access.
    let nodes = vec![primary, node("A", "backup.example.com")];
    for layout in ["minimal", "standard", "dual_landing"] {
        let options = ExportOptions {
            standalone_layout: layout.into(),
            test_url: "https://example.com/check".into(),
            ..Default::default()
        };
        let preview = build_export_preview(&nodes, &options).unwrap();
        assert!(preview.validation.ok && preview.lint.unwrap().ok);
        let yaml = preview.content;
        assert!(yaml.contains("  store-selected: true\n"));
        let members = "      - \"落地-Z(直连)\"\n      - \"落地-A(直连)\"";
        assert_eq!(
            proxy_group(&yaml, GROUP_LANDING),
            format!("  - name: \"{GROUP_LANDING}\"\n    type: select\n    proxies:\n      - \"{GROUP_SELF_FALLBACK}\"\n      - \"{GROUP_SELF_FAST}\"\n{members}")
        );
        for (name, kind, lazy) in [
            (GROUP_SELF_FALLBACK, "fallback", false),
            (GROUP_SELF_FAST, "url-test", true),
        ] {
            let group = proxy_group(&yaml, name);
            assert!(group.contains(&format!("    type: {kind}\n    proxies:\n{members}\n")));
            for field in [
                "url: \"https://example.com/check\"",
                "interval: 60",
                "timeout: 2000",
            ] {
                assert!(group.lines().any(|line| line.trim() == field), "{group}");
            }
            assert!(group.contains(&format!("    lazy: {lazy}")));
            if kind == "url-test" {
                assert!(group.contains("    tolerance: 250\n"));
            } else {
                assert!(!group.contains("tolerance:"));
            }
        }
        let item = ExportBatchItem {
            filename: "pair.yaml".into(),
            nodes: nodes.clone(),
            options,
        };
        assert_eq!(render_export_item(&item).unwrap(), yaml);
    }
}

#[test]
fn unrelated_exports_keep_existing_health_checks() {
    let pair = [node("A", "192.0.2.1"), node("B", "192.0.2.2")];
    let mut chain = pair[1].clone();
    chain.direct_landing = false;
    chain.dialer_proxy = "落地-A(直连)".into();
    let mut same_server = pair.clone();
    for entry in &mut same_server {
        entry.proto = "vmess".into();
        entry.transport = "ws".into();
        entry.sni = "same.example.com".into();
    }
    let with_front = ExportOptions {
        front_ctxs: vec![node("Front", "192.0.2.3")],
        ..Default::default()
    };
    let defaults = ExportOptions::default();
    for (nodes, opts) in [
        (&pair[..], &with_front),
        (&[pair[0].clone(), chain], &defaults),
        (
            &[
                node("A", "Entry.example.com."),
                node("B", "entry.example.com"),
            ],
            &defaults,
        ),
        (
            &[node("A", "2001:db8::1"), node("B", "2001:0db8:0::1")],
            &defaults,
        ),
        (&same_server, &defaults),
        (
            &[pair[0].clone(), pair[1].clone(), node("C", "192.0.2.3")],
            &defaults,
        ),
    ] {
        let yaml = build_standalone_yaml(nodes, opts);
        for name in [GROUP_SELF_FALLBACK, GROUP_SELF_FAST] {
            let group = proxy_group(&yaml, name);
            assert!(
                group.ends_with(
                    "    interval: 300\n    tolerance: 80\n    timeout: 3000\n    lazy: true"
                ),
                "{group}"
            );
        }
        assert!(lint_generated_export(&yaml, "standalone_yaml").ok);
    }
    let single = build_standalone_yaml(&pair[..1], &defaults);
    assert!(!single.contains(GROUP_SELF_FALLBACK) && !single.contains(GROUP_SELF_FAST));
    let hybrid = build_all_platform_yaml(&pair, &defaults);
    assert!(!hybrid.contains("    lazy: false") && !hybrid.contains("    timeout: 2000"));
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

#[test]
fn dual_stack_tun_accepts_ddns_aaaa_domain_and_rejects_local_tlds() {
    let mut nodes = dual_stack_nodes(false);
    nodes[0].public_ipv6 = "v6-entry.example.com".into();
    let preview = build_export_preview(&nodes, &experiment()).unwrap();
    assert!(preview.validation.ok && preview.validation.warnings.is_empty());
    assert_eq!(preview.validation.node_count, 3);
    assert!(preview.lint.as_ref().unwrap().ok);
    let yaml = &preview.content;
    assert!(yaml.contains("server: \"v6-entry.example.com\""));
    assert!(yaml.contains("    ip-version: \"ipv6-prefer\""));
    assert!(yaml.contains("  - \"DOMAIN,v6-entry.example.com,DIRECT\""));
    assert!(yaml.contains("    - \"+.v6-entry.example.com\""));

    for bad in ["entry.local", "entry.lan", "entry.localhost", "[2001:db8::1]"] {
        let mut rejected = dual_stack_nodes(false);
        rejected[0].public_ipv6 = bad.into();
        let fallback = build_export_preview(&rejected, &experiment()).unwrap();
        assert_eq!(fallback.validation.node_count, 2, "accepted invalid {bad}");
        assert!(!fallback.content.contains("Entry-A-v6"));
    }
}

#[test]
fn dual_stack_tun_optional_media_to_backup_routes_video_to_entry_b() {
    let nodes = dual_stack_nodes(true);
    let mut opts = experiment();
    opts.route_media_to_backup = true;
    let preview = build_export_preview(&nodes, &opts).unwrap();
    assert!(preview.validation.ok && preview.lint.as_ref().unwrap().ok);
    let yaml = &preview.content;
    let media_group = proxy_group(yaml, GROUP_DUAL_STACK_MEDIA);
    assert!(media_group.contains(&format!(
        "    proxies:\n      - \"Entry-B-v4\"\n      - \"{GROUP_LANDING}\""
    )));
    for rule in [
        format!("DOMAIN-SUFFIX,googlevideo.com,{GROUP_DUAL_STACK_MEDIA}"),
        format!("DOMAIN-SUFFIX,youtube.com,{GROUP_DUAL_STACK_MEDIA}"),
        format!("RULE-SET,youtube_domain,{GROUP_DUAL_STACK_MEDIA}"),
        format!("RULE-SET,netflix_domain,{GROUP_DUAL_STACK_MEDIA}"),
    ] {
        assert!(yaml.contains(&rule), "missing {rule}");
    }
    let providers = yaml
        .split_once("\nrule-providers:\n")
        .unwrap()
        .1
        .split_once("\nrules:\n")
        .unwrap()
        .0;
    assert!(providers.contains("  youtube_domain:\n"));
    assert!(providers.contains("  netflix_domain:\n"));
    assert!(!providers.contains("  openai_domain:\n"));

    // Verify Mihomo v1.19.35 parses the media-split YAML cleanly when installed locally.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/health-mihomo");
    let binary = root.join("mihomo-windows-amd64-compatible.exe");
    if binary.is_file() {
        let dir = root.join("dual-stack-tun");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("synthetic-media.yaml");
        let full = render_export_item(&ExportBatchItem {
            filename: "synthetic-media.yaml".into(),
            nodes,
            options: opts,
        })
        .unwrap();
        std::fs::write(&file, &full).unwrap();
        let out = std::process::Command::new(&binary)
            .arg("-t")
            .arg("-d")
            .arg(&dir)
            .arg("-f")
            .arg(&file)
            .output()
            .unwrap();
        let _ = std::fs::remove_file(&file);
        assert!(
            out.status.success(),
            "Mihomo rejected media-split dual-stack YAML: {}",
            String::from_utf8_lossy(&out.stdout)
        );
    }
}
