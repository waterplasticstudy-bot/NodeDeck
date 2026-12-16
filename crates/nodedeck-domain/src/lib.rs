//! NodeDeck 纯 Rust 领域层（零 I/O、零 Tauri、零 UI，编译器硬拒死代码与未使用导入）

#![deny(dead_code, unused_imports)]

pub mod audit_engine;
pub mod client_export;
pub mod constants;
pub mod demo_data;
pub mod format;
pub mod model;
pub mod node_pool;
pub mod probe_policy;
pub mod qr;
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
