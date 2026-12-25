//! NodeDeck 纯 Rust 领域层（零 I/O、零 Tauri、零 UI，编译器硬拒死代码与未使用导入）

#![deny(dead_code, unused_imports)]

pub mod audit_engine;
pub mod client_export;
pub mod constants;
pub mod demo_data;
pub mod format;
pub mod model;
pub mod mobile_probe;
pub mod node_pool;
pub mod packet_loss;
pub mod probe_policy;
pub mod qr;
pub mod route_classify;
pub mod telemetry_agg;

#[cfg(test)]
mod tests {
    use super::*;
    use client_export::{
        build_all_platform_yaml, build_bettbox_universal_js, build_standalone_yaml,
        lint_generated_export, render_single_proxy_yaml, validate_export_draft, ExportNodeCtx,
        ExportOptions,
    };
    use format::{build_standard_node_link, extract_root_domain, parse_traffic_text, NodeLinkInput};
    use node_pool::{calc_deduplicated_monthly_cost, normalize_node_pool, parse_quick_import_text};

    #[test]
    fn app_config_lossless_roundtrip_preserves_unknown_fields() {
        let raw = r#"{
            "name": "My-VPS",
            "host": "198.51.100.1",
            "monthlyQuotaGB": 3000,
            "futureCustomFlag": "keep_me",
            "natNodes": [{ "id": "n1", "name": "JP", "publicIp": "203.0.113.5", "futureNodeField": 42 }]
        }"#;
        let cfg: model::AppConfig = serde_json::from_str(raw).expect("deserialize");
        assert_eq!(cfg.monthly_quota_gb, 3000);
        assert_eq!(cfg.extra.get("futureCustomFlag").and_then(|v| v.as_str()), Some("keep_me"));
        assert_eq!(cfg.nat_nodes[0].extra.get("futureNodeField").and_then(|v| v.as_i64()), Some(42));
        let back = serde_json::to_string(&cfg).expect("serialize");
        assert!(back.contains("futureCustomFlag"));
        assert!(back.contains("futureNodeField"));
    }

    #[test]
    fn normalized_assets_preserve_metadata_and_legacy_fallback() {
        let mut cfg: model::AppConfig = serde_json::from_value(serde_json::json!({
            "host": "198.51.100.10",
            "assetDetails": { "cpuCores": 2, "futureDetail": true },
            "primaryNodeMetadata": { "assetDetails": { "cpuCores": 1 } },
            "natNodes": [{
                "id": "secondary", "publicIp": "203.0.113.10",
                "assetDetails": { "cpuCores": 4, "quotaUnit": "GB" }
            }]
        })).expect("asset config");
        let pool = normalize_node_pool(&cfg);
        assert_eq!(pool[0].asset_details.as_ref().unwrap()["cpuCores"], 2);
        assert_eq!(pool[1].asset_details.as_ref().unwrap()["cpuCores"], 4);
        let saved = serde_json::to_value(&cfg).expect("asset config roundtrip");
        assert_eq!(saved["assetDetails"]["futureDetail"], true);
        let rendered = serde_json::to_value(&pool).expect("asset IPC");
        assert_eq!(rendered[1]["assetDetails"]["quotaUnit"], "GB");

        cfg.extra.remove("assetDetails");
        assert_eq!(normalize_node_pool(&cfg)[0].asset_details.as_ref().unwrap()["cpuCores"], 1);
        cfg.primary_node_metadata = None;
        assert!(normalize_node_pool(&cfg)[0].asset_details.is_none());
        cfg.nat_nodes[0].extra.insert("assetDetails".into(), serde_json::json!("invalid"));
        assert!(normalize_node_pool(&cfg)[1].asset_details.is_none());
    }

    #[test]
    fn share_links_and_qr_encode_all_protocols() {
        let vless = build_standard_node_link(&NodeLinkInput {
            proto: "vless".into(),
            host: "198.51.100.10".into(),
            port: 443,
            node_name: "JP Node".into(),
            username: "Alice".into(),
            uuid: "11111111-4444-4aaa-8bbb-000000000001".into(),
            public_key: "DemoPbk1234567890".into(),
            short_id: "abcd".into(),
            ..Default::default()
        });
        assert!(vless.starts_with("vless://11111111-4444-4aaa-8bbb-000000000001@198.51.100.10:443?"));
        assert!(vless.contains("#JP%20Node-Alice"));
        let mat = qr::encode_qr(&vless).expect("qr encode");
        assert!(mat.width >= 21);

        let vmess = build_standard_node_link(&NodeLinkInput {
            proto: "vmess".into(),
            host: "203.0.113.21".into(),
            port: 443,
            sni: "cdn.example.com".into(),
            transport: "ws".into(),
            ws_path: "/nodedeck".into(),
            uuid: "11111111-4444-4aaa-8bbb-000000000002".into(),
            ..Default::default()
        });
        assert!(vmess.starts_with("vmess://"));
    }

    #[test]
    fn three_export_formats_pass_lint_and_guards() {
        let landing = ExportNodeCtx {
            node_id: "n1".into(),
            node_name: "US-Home".into(),
            proto: "vless".into(),
            host: "203.0.113.21".into(),
            port: 443,
            credential: "11111111-4444-4aaa-8bbb-000000000001".into(),
            flow: "xtls-rprx-vision".into(),
            sni: "www.microsoft.com".into(),
            public_key: "DemoPbk".into(),
            short_id: "a1b2".into(),
            ..Default::default()
        };
        let opts = ExportOptions {
            front_sub_url: "https://example.com/sub".into(),
            ..Default::default()
        };
        assert!(validate_export_draft(std::slice::from_ref(&landing), &opts).ok);
        let y1 = build_all_platform_yaml(std::slice::from_ref(&landing), &opts);
        assert!(lint_generated_export(&y1, "all_platform_yaml").ok);
        let y2 = build_standalone_yaml(std::slice::from_ref(&landing), &opts);
        assert!(lint_generated_export(&y2, "standalone_yaml").ok);
        let js = build_bettbox_universal_js(std::slice::from_ref(&landing), &opts);
        assert!(lint_generated_export(&js, "bettbox_js").ok);
        let single = render_single_proxy_yaml(&landing);
        assert!(single.contains("reality-opts:"));
    }

    fn export_samples() -> Vec<(&'static str, String)> {
        let nodes = ["198.51.100.10", "203.0.113.21"].map(|host| ExportNodeCtx {
            node_name: host.into(),
            host: host.into(),
            proto: "trojan".into(),
            port: 443,
            credential: "demo-only".into(),
            ..Default::default()
        });
        let mut opts = ExportOptions {
            front_sub_url: "https://example.com/sub".into(),
            front_ctxs: vec![ExportNodeCtx { host: "192.0.2.1".into(), ..nodes[0].clone() }],
            include_all_managed_ips: true,
            extra_managed_ips: vec!["192.0.2.1".into(), "203.0.113.21".into(), "192.0.2.77".into()],
            custom_reject_domains: "deny.example.com".into(),
            custom_direct_domains: "deny.example.com,local.example.com".into(),
            custom_exit_domains: "exit.example.com".into(),
            app_routes: vec![model::AppRouteRuleConfig {
                domains: vec!["app.example.com".into()],
                keywords: vec!["example-app".into()],
                processes: vec!["example.exe".into()],
                target_mode: "direct".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut samples = vec![
            ("all_platform_yaml", build_all_platform_yaml(&nodes, &opts)),
            ("bettbox_js", build_bettbox_universal_js(&nodes, &opts)),
        ];
        for layout in ["minimal", "standard", "dual_landing"] {
            opts.standalone_layout = layout.into();
            samples.push(("standalone_yaml", build_standalone_yaml(&nodes, &opts)));
        }
        samples
    }

    #[test]
    fn all_export_layouts_share_precise_routes_and_node_exclusions() {
        for (format, content) in export_samples() {
            let lint = lint_generated_export(&content, format);
            assert!(lint.ok, "{format}: {:?}", lint.errors);
            for vendor in ["apple", "microsoft"] {
                assert!(content.contains(&format!("geosite/{vendor}@cn.mrs")));
                assert!(content.contains(&format!("./ruleset/{vendor}_cn_domain.mrs")));
            }
            for cidr in ["192.0.2.1/32", "198.51.100.10/32", "203.0.113.21/32", "192.0.2.77/32"] {
                // 一次 IP 规则、一次 sniffer 例外。重复前置和运维地址不能重复注入。
                assert_eq!(content.matches(cidr).count(), 2, "{format}: {cidr}");
            }
            assert!(content.contains("skip-dst-address"));
            assert!(content.contains("geosite/github.mrs"));
            assert!(!content.contains("deny.example.com,DIRECT"));
            let mut tail = content.as_str();
            for expected in [
                "IP-CIDR,192.0.2.1/32,DIRECT,no-resolve",
                "IP-CIDR,198.51.100.10/32,DIRECT,no-resolve",
                "RULE-SET,private_domain,DIRECT",
                "RULE-SET,private_ip,DIRECT,no-resolve",
                "deny.example.com,REJECT",
                "local.example.com,DIRECT",
                "exit.example.com,落地出口",
                "PROCESS-NAME,example.exe,DIRECT",
                "DOMAIN-KEYWORD,example-app,DIRECT",
                "DOMAIN-SUFFIX,app.example.com,DIRECT",
                "gs-loc.apple.com,REJECT",
                "stun.qq.com,REJECT",
                "stun.l.google.com,落地出口",
                constants::EXPORT_QUIC_BLOCK_RULE,
                "iplark.com,落地出口",
                "googleapis.cn,落地出口",
                "challenges.cloudflare.com,落地出口",
                "proactivebackend-pa.googleapis.com,",
                "robinfrontend-pa.googleapis.com,",
                "RULE-SET,openai_domain,",
                "RULE-SET,anthropic_domain,",
                "RULE-SET,gemini_domain,",
                "RULE-SET,ai_domain,",
                "RULE-SET,github_domain,",
                "zoom.com.cn,DIRECT",
                "amazon.cn,DIRECT",
                "amazonaws.com.cn,DIRECT",
                "RULE-SET,apple_cn_domain,DIRECT",
                "RULE-SET,microsoft_cn_domain,DIRECT",
                "fenbi.com,DIRECT",
                "RULE-SET,proxy_domain,",
                "RULE-SET,cn_domain,DIRECT",
                "RULE-SET,cn_ip,DIRECT",
                "MATCH,",
            ] {
                tail = tail.split_once(expected).unwrap_or_else(|| panic!("{format}: {expected}")).1;
            }
            if content.contains("· minimal") {
                assert!(content.contains("RULE-SET,github_domain,落地出口"));
                assert!(!content.contains("RULE-SET,google_domain,"));
            } else {
                assert!(content.contains("RULE-SET,google_domain,🔍 Google 服务"));
                assert!(content.contains("RULE-SET,telegram_ip,"));
                assert!(content.contains("RULE-SET,youtube_domain,"));
            }
        }
    }

    #[test]
    fn standalone_falls_back_to_available_groups_without_a_front_or_ops_channel() {
        let node = ExportNodeCtx {
            host: "192.0.2.2".into(),
            proto: "trojan".into(),
            credential: "offline-example".into(),
            port: 443,
            ..Default::default()
        };
        let mut opts = ExportOptions {
            include_ops_channel: false,
            include_cn_fallback_direct: false,
            app_routes: vec![model::AppRouteRuleConfig {
                domains: vec!["app.example.com".into()],
                target_mode: "airport".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        for (layout, target) in [("minimal", "落地出口"), ("standard", "🌐 日常代理")] {
            opts.standalone_layout = layout.into();
            let yaml = build_standalone_yaml(std::slice::from_ref(&node), &opts);
            assert!(lint_generated_export(&yaml.replace('\n', "\r\n"), "standalone_yaml").ok);
            assert!(yaml.contains("IP-CIDR,192.0.2.2/32,DIRECT,no-resolve"));
            assert!(yaml.contains(&format!("DOMAIN-SUFFIX,app.example.com,{target}")));
            assert!(!yaml.contains("DOMAIN-SUFFIX,fenbi.com,DIRECT"));
            assert!(!yaml.contains("🔧 运维通道"));
        }
    }

    fn assert_rejected(format: &str, content: &str, reason: &str) {
        let lint = lint_generated_export(content, format);
        assert!(
            !lint.ok && lint.errors.iter().any(|e| e.contains(reason)),
            "{format}: expected {reason}, got {:?}",
            lint.errors
        );
    }

    #[test]
    fn lint_scopes_retired_names_to_rule_providers_and_rule_set_keys() {
        let nodes = [ExportNodeCtx {
            node_name: "backup-apple_domain.mrs \"geosite/apple.mrs\"".into(),
            host: "192.0.2.7".into(),
            proto: "trojan".into(),
            port: 443,
            credential: "demo-only".into(),
            ..Default::default()
        }];
        let opts = ExportOptions {
            front_sub_url: "https://example.com/geosite/apple.mrs?backup=microsoft_domain.mrs".into(),
            ..Default::default()
        };
        for (format, content) in [
            ("all_platform_yaml", build_all_platform_yaml(&nodes, &opts)),
            ("standalone_yaml", build_standalone_yaml(&nodes, &opts)),
            ("bettbox_js", build_bettbox_universal_js(&nodes, &opts)),
        ] {
            assert!(content.contains("backup-apple_domain.mrs"));
            let lint = lint_generated_export(&content, format);
            assert!(lint.ok, "{format}: {:?}", lint.errors);
            for vendor in ["apple", "microsoft"] {
                let retired = format!("{vendor}_domain");
                let bad = content.replace("github_domain", &retired)
                    .replace(&format!("{retired}.mrs"), "shared.mrs");
                assert_rejected(format, &bad, &format!("旧规则集或缓存 {retired}"));
                let nested = content.replace("(RULE-SET,private_ip,", &format!("(RULE-SET,{retired},"));
                assert_rejected(format, &nested, &format!("旧规则集或缓存 {retired}"));
                let url = format!("geosite/{vendor}.mrs");
                assert_rejected(format, &content.replace("geosite/github.mrs", &url), &url);
                let cache = format!("{retired}.mrs");
                assert_rejected(format, &content.replace("github_domain.mrs", &cache), &cache);
            }
        }
    }

    #[test]
    fn lint_rejects_dangling_dialers_members_and_rule_targets() {
        let nodes = [ExportNodeCtx {
            node_name: "Exit".into(), proto: "trojan".into(), host: "203.0.113.7".into(),
            port: 443, credential: "demo-only".into(), ..Default::default()
        }];
        let opts = ExportOptions {
            landing_access_mode: "chained".into(),
            front_ctxs: vec![ExportNodeCtx {
                node_name: "Entry".into(), host: "192.0.2.1".into(), ..nodes[0].clone()
            }],
            ..Default::default()
        };
        for (format, content) in [
            ("all_platform_yaml", build_all_platform_yaml(&nodes, &opts)),
            ("standalone_yaml", build_standalone_yaml(&nodes, &opts)),
            ("bettbox_js", build_bettbox_universal_js(&nodes, &opts)),
        ] {
            let lint = lint_generated_export(&content, format);
            assert!(lint.ok, "{format}: {:?}", lint.errors);
            let js = format == "bettbox_js";
            let dialer = if js { r#""dialer-proxy": "前置代理""# } else { r#"dialer-proxy: "前置代理""# };
            let member = if js { "\n        \"前置-Entry\"" } else { "      - \"前置-Entry\"" };
            for (from, to, reason) in [
                (member, member.replace("前置-Entry", "落地出口"), "代理循环依赖"),
                (member, member.replace("前置-Entry", "前置代理"), "代理循环依赖"),
                (dialer, dialer.replace("前置代理", "MISSING"), "dialer-proxy 引用无效：MISSING"),
                (member, member.replace("前置-Entry", "MISSING"), "静态成员引用无效：MISSING"),
                ("private_ip,DIRECT,no-resolve", "private_ip,MISSING,no-resolve".into(), "规则目标未定义：MISSING"),
                ("private_domain,DIRECT", "private_domain,前置-Entry".into(), "规则目标未定义：前置-Entry"),
            ] {
                assert!(content.contains(from), "{format}: {from}");
                assert_rejected(format, &content.replacen(from, &to, 1), reason);
            }
            for target in ["REJECT-DROP", "PASS", "COMPATIBLE"] {
                let valid = content.replacen(member, &member.replace("前置-Entry", target), 1)
                    .replace("private_domain,DIRECT", &format!("private_domain,{target}"));
                let lint = lint_generated_export(&valid, format);
                assert!(lint.ok, "{format} {target}: {:?}", lint.errors);
            }
        }
    }

    #[test]
    fn lint_checks_proxy_provider_namespace_and_windows_cache_paths() {
        for (format, content) in export_samples() {
            let windows_path = if format == "bettbox_js" {
                r#".\\ruleset\\apple_domain.mrs"#
            } else {
                r#".\ruleset\apple_domain.mrs"#
            };
            let retired = content.replace("./ruleset/github_domain.mrs", windows_path);
            assert_rejected(format, &retired, "旧规则集或缓存 apple_domain.mrs");
            if format == "bettbox_js" {
                let bad = content.replacen(
                    "\"proxy-groups\": [\n    {",
                    "\"proxy-groups\": [\n    {\"use\": [\"MISSING\"],", 1,
                );
                assert_rejected(format, &bad, "MISSING 未在 proxy-providers");
                let bypass = content.replace("!isRetiredProvider(key, provider)", "true");
                assert_rejected(format, &bypass, "rule-providers");
            } else if format == "all_platform_yaml" {
                for field in ["use:\n      - MISSING", "use: [MISSING]", "use: MISSING"] {
                    let bad = content.replacen("use:\n      - front_airport", field, 1);
                    assert_rejected(format, &bad, "MISSING 未在 proxy-providers");
                }
                let missing = content.replace("  front_airport:\n", "  other:\n");
                assert_rejected(format, &missing, "front_airport 未在 proxy-providers");
                let extra = content.replace("proxy-providers:\n", "proxy-providers:\n  'Backup':\n    type: inline\n    payload: []\n")
                    .replacen("      - front_airport", "      - Backup", 1);
                assert!(lint_generated_export(&extra, format).ok);
            }
        }
    }

    #[test]
    fn app_routes_clean_entries_before_selecting_process_mode_and_deduplicating() {
        let mut opts = ExportOptions {
            custom_direct_domains: "shared.example.com".into(),
            app_routes: vec![model::AppRouteRuleConfig {
                processes: vec!["   ".into(), "bad,exe".into(), "\nbad.exe".into(), "bad\rname".into()],
                keywords: vec!["  Kit  ".into(), "kit".into(), "bad,word".into(), " ".into()],
                domains: vec![" .SHARED.example.com ".into(), ".Mixed.Example.com".into(),
                              "MIXED.example.com".into(), "bad,\n.example.com".into()],
                ..Default::default()
            }],
            ..Default::default()
        };
        for mode in ["off", "strict"] {
            if mode == "strict" {
                opts.app_routes[0].processes.push("  demo.exe  ".into());
            }
            for (format, content) in [
                ("all_platform_yaml", build_all_platform_yaml(&[], &opts)),
                ("standalone_yaml", build_standalone_yaml(&[], &opts)),
                ("bettbox_js", build_bettbox_universal_js(&[], &opts)),
            ] {
                let expected = if format == "bettbox_js" {
                    format!("\"processMode\": \"{mode}\"")
                } else {
                    format!("\nfind-process-mode: \"{mode}\"\n")
                };
                assert!(content.contains(&expected), "{format}: {mode}");
                assert_eq!(content.matches("PROCESS-NAME,").count(), usize::from(mode == "strict"));
                assert_eq!(content.contains("PROCESS-NAME,demo.exe,"), mode == "strict");
                assert_eq!(content.matches("DOMAIN-KEYWORD,").count(), 1);
                assert!(content.contains("DOMAIN-KEYWORD,Kit,"));
                assert!(!content.contains("bad,"));
                assert_eq!(content.to_ascii_lowercase().matches("shared.example.com,").count(), 1);
                assert!(content.contains("DOMAIN-SUFFIX,shared.example.com,DIRECT"));
                assert_eq!(content.matches("DOMAIN-SUFFIX,mixed.example.com,").count(), 1);
            }
        }
    }

    #[test]
    fn lint_rejects_retired_providers_and_nested_dangling_references() {
        for (format, content) in export_samples() {
            for vendor in ["apple", "microsoft"] {
                for (good, bad) in [
                    (format!("geosite/{vendor}@cn.mrs"), format!("geosite/{vendor}.mrs")),
                    (format!("{vendor}_cn_domain.mrs"), format!("{vendor}_domain.mrs")),
                ] {
                    assert_rejected(format, &content.replace(&good, &bad), &bad);
                }
            }
            assert_rejected(
                format,
                &content.replace("./ruleset/apple_cn_domain.mrs", "./ruleset/shared.mrs"),
                "apple_cn_domain 必须使用独立缓存路径",
            );
            for original in ["RULE-SET,private_domain,DIRECT", "(RULE-SET,private_ip,no-resolve)"] {
                let bad = original.replace("private_domain", "missing").replace("private_ip", "missing");
                assert_rejected(format, &content.replace(original, &bad), "RULE-SET,missing 未在");
            }
            let bad = if format == "bettbox_js" {
                content.replace("\"github_domain\": {", "\"unused\": {")
            } else {
                content.replace("  github_domain:\n", "  unused:\n")
            };
            assert_rejected(format, &bad, "RULE-SET,github_domain 未在");
        }
    }

    #[test]
    fn lint_rejects_inverted_top_level_rules_in_every_layout() {
        for (format, content) in export_samples() {
            for (early, late, reason) in [
                (
                    "DOMAIN-SUFFIX,gs-loc.apple.com,",
                    "RULE-SET,apple_cn_domain,",
                    "gs-loc.apple.com 必须先于 apple_cn_domain",
                ),
                ("DOMAIN-SUFFIX,googleapis.cn,", "RULE-SET,cn_domain,", "googleapis.cn 必须先于 cn_domain"),
                (
                    "RULE-SET,github_domain,",
                    "RULE-SET,microsoft_cn_domain,",
                    "github_domain 必须先于 microsoft_cn_domain",
                ),
                ("RULE-SET,proxy_domain,", "RULE-SET,cn_domain,", "proxy_domain 必须先于 cn_domain"),
                (
                    "DOMAIN-SUFFIX,aliyuncs.com,",
                    "RULE-SET,proxy_domain,",
                    "aliyuncs.com 必须先于 proxy_domain",
                ),
            ] {
                // 交换整个顶层规则，保持嵌套 QUIC 引用和 JS 数组标点不变。
                let rule = |prefix: &str| {
                    let start = content.find(&format!("\"{prefix}")).unwrap() + 1;
                    content[start..].split('"').next().unwrap()
                };
                let (first, second) = (rule(early), rule(late));
                let bad =
                    content.replace(first, "__swap__").replace(second, first).replace("__swap__", second);
                assert_rejected(format, &bad, reason);
            }
        }
    }

    #[test]
    fn lint_rejects_bettbox_dns_passthrough_and_tampered_whitelist() {
        let script = build_bettbox_universal_js(&[], &ExportOptions::default());
        let blind_merge = script.replace(
            "Object.assign(preservedDns, member.dns,",
            "Object.assign({}, config.dns || {}, member.dns,",
        );
        assert_rejected("bettbox_js", &blind_merge, "按白名单重建");
        let second_merge = script.replace(
            "return config;",
            "config.dns = Object.assign({}, sourceDns, config.dns);\n  return config;",
        );
        assert_rejected("bettbox_js", &second_merge, "按白名单重建");
        let bypass = script.replace("of member.preservedDnsKeys", "of Object.keys(sourceDns)");
        assert_rejected("bettbox_js", &bypass, "按白名单重建");
        let tampered = script.replace("\"cache-max-size\"", "\"fallback\"");
        assert_rejected("bettbox_js", &tampered, "preservedDnsKeys");
    }

    #[test]
    fn lint_rejects_dns_drift_in_every_layout() {
        for (format, content) in export_samples() {
            let js = format == "bettbox_js";
            let settings = if js {
                [
                    "config.ipv6 = false",
                    "\"ipv6\": false",
                    "\"respect-rules\": true",
                    "\"fake-ip-filter-mode\": \"blacklist\"",
                ]
            } else {
                [
                    "\nipv6: false",
                    "  ipv6: false",
                    "  respect-rules: true",
                    "  fake-ip-filter-mode: blacklist",
                ]
            };
            for (field, reason) in settings.iter().zip(["ipv6", "ipv6", "respect-rules", "blacklist"]) {
                let bad = content.replacen(
                    field,
                    &field
                        .replace("false", "true")
                        .replace("blacklist", "whitelist")
                        .replace("respect-rules", "disabled"),
                    1,
                );
                assert_rejected(format, &bad, reason);
            }
            let bad = content.replace(constants::EXPORT_DNS_OVERSEAS[0], constants::EXPORT_DNS_DOMESTIC[0]);
            assert_rejected(format, &bad, "+.googleapis.cn");
        }
    }

    #[test]
    fn node_pool_quick_import_and_cost_dedup() {
        let cfg = demo_data::demo_config();
        let pool = normalize_node_pool(&cfg);
        assert_eq!(pool.len(), 3);
        let cost = calc_deduplicated_monthly_cost(&cfg);
        assert!((cost.monthly_total - (42.0 + 68.0 + 18.0 + 28.0)).abs() < 0.01);

        let ssh = parse_quick_import_text("ssh -p 2222 admin@198.51.100.9");
        assert!(ssh.matched);
        assert_eq!(ssh.ssh_port, Some(2222));
        assert_eq!(ssh.ssh_user.as_deref(), Some("admin"));

        assert_eq!(extract_root_domain("https://sub.api.example.co.jp:8443/x"), "example.co.jp");
        let snap = parse_traffic_text("已用 81.9 GB / 300 GB，到期 2027-01-12").expect("parse");
        assert_eq!(snap.expires_at, "2027-01-12");
        assert!(snap.percent > 27.0 && snap.percent < 28.0);
    }

    #[test]
    fn audit_tracker_is_bounded_and_detects_leaks() {
        let mut tracker = audit_engine::AuditTracker::default();
        let conns: Vec<audit_engine::AuditConnRow> = (0..500)
            .map(|i| audit_engine::AuditConnRow {
                id: format!("c_{i}"),
                user: format!("u_{}", i % 10),
                host: "example.com".into(),
                upload: 1000,
                download: 4000,
                ..Default::default()
            })
            .collect();
        let rows = tracker.merge_recent("vps_main", &conns, 10_000);
        assert_eq!(rows.len(), constants::AUDIT_RECENT_LIMIT);
        assert!(audit_engine::is_domestic_leak_domain("www.baidu.com"));
        assert!(!audit_engine::is_domestic_leak_domain("www.google.cn"));
        assert!(audit_engine::is_suspicious_location_domain("timeline.google.com"));
    }
}
