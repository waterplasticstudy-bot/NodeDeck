//! 纯内存 RFC-5737 演示数据生成器（替代 1,734 行 demo-mock.js，供离线预览与自动视觉/交互验证）

use crate::constants::{DEFAULT_VPS_SINGBOX_CONFIG, DEMO_VERSION, EXPORT_ANTI_LOCATION_DOMAINS, MAIN_VPS_NODE_ID};
use crate::model::{
    AppConfig, EngineProfileConfig, ExitAdapterConfig, NatNodeConfig, ProviderAccountConfig,
    TrafficSnapshot,
};
use serde_json::{json, Value};

pub fn demo_config() -> AppConfig {
    AppConfig {
        name: "Tokyo-Front-VPS".into(),
        provider_name: "DemoCloud JP".into(),
        group_name: "亚太前置".into(),
        topology_role: "front".into(),
        provider_profile_id: "democloud_jp".into(),
        price_cny: 42.0,
        expires_at: "2027-01-20".into(),
        auto_renew: true,
        plan: "2C / 2G / 1Gbps".into(),
        service_port: 443,
        billing_cycle: "monthly".into(),
        region: "JP".into(),
        host: "198.51.100.10".into(),
        ssh_port: 22,
        user: "root".into(),
        key_path: "%USERPROFILE%\\.ssh\\id_ed25519".into(),
        reality_public_key: "DemoPublicKeyX25519Placeholder1234567890ABCD".into(),
        monthly_quota_gb: 2000,
        traffic_billing_mode: "bidirectional".into(),
        port_bandwidth_mbps: 1000,
        nat_nodes: vec![
            NatNodeConfig {
                id: "vps_us_home".into(),
                name: "US-Home-WG-Landing".into(),
                node_role: "vps".into(),
                topology_role: "landing".into(),
                provider_name: "DemoHome US".into(),
                group_name: "美西家宽".into(),
                region: "US".into(),
                plan: "ATT Residential 1Gbps".into(),
                provider_profile_id: "demohome_us".into(),
                public_ip: "203.0.113.21".into(),
                service_port: 8443,
                monthly_quota_gb: 4000,
                traffic_billing_mode: "unidirectional".into(),
                port_bandwidth_mbps: 500,
                price_cny: 68.0,
                billing_cycle: "monthly".into(),
                expires_at: "2027-02-15".into(),
                ssh_port: 2222,
                ssh_user: "root".into(),
                engine_profile: EngineProfileConfig {
                    engine_hint: "sing-box".into(),
                    config_path: DEFAULT_VPS_SINGBOX_CONFIG.into(),
                    ..Default::default()
                },
                exit_adapter: ExitAdapterConfig { adapter_type: "none".into(), ..Default::default() },
                ..Default::default()
            },
            NatNodeConfig {
                id: "nat_jp_softbank".into(),
                name: "JP-SoftBank-NAT".into(),
                node_role: "nat".into(),
                topology_role: "landing".into(),
                provider_name: "DemoNAT Studio".into(),
                group_name: "家宽 NAT".into(),
                region: "JP".into(),
                plan: "Alpine LXC 128M".into(),
                provider_profile_id: "demonat".into(),
                public_ip: "192.0.2.55".into(),
                service_port: 25000,
                monthly_quota_gb: 200,
                price_cny: 18.0,
                billing_cycle: "monthly".into(),
                expires_at: "2026-12-21".into(),
                ssh_port: 25022,
                ssh_user: "root".into(),
                exit_adapter: ExitAdapterConfig { adapter_type: "auto_host_api".into(), ..Default::default() },
                ..Default::default()
            },
        ],
        provider_accounts: vec![
            ProviderAccountConfig {
                id: "acc_airport".into(),
                profile_id: "demo_airport".into(),
                name: "DemoLine 专线订阅".into(),
                category: "airport".into(),
                accent_color: "blue".into(),
                account_label: "demo@example.com".into(),
                portal_url: "https://example.com/portal".into(),
                plan_name: "月付 300GB IPLC".into(),
                billing_cycle: "monthly".into(),
                price_cny: 28.0,
                expires_at: "2027-01-12".into(),
                traffic_snapshot: Some(TrafficSnapshot {
                    used_bytes: 88_000_000_000,
                    total_bytes: 322_122_547_200,
                    used_text: "81.9 GB".into(),
                    total_text: "300 GB".into(),
                    percent: 27.3,
                    expires_at: "2027-01-12".into(),
                    source: "subscription".into(),
                    ..Default::default()
                }),
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}

pub fn demo_overview(node_id: &str) -> Value {
    let is_main = node_id == MAIN_VPS_NODE_ID;
    let is_nat = node_id.starts_with("nat_");
    json!({
        "nodeId": node_id,
        "installed": true,
        "service": { "status": "active", "version": DEMO_VERSION, "antichina": true },
        "system": {
            "os": if is_nat { "Alpine Linux 3.21 (LXC)" } else { "Debian GNU/Linux 12 (bookworm)" },
            "uptimeSec": if is_main { 1_482_300 } else { 624_900 },
            "cpuPct": if is_main { 14.2 } else { 8.6 },
            "memUsedMB": if is_nat { 42 } else { 418 },
            "memTotalMB": if is_nat { 128 } else { 2048 },
            "diskPct": if is_nat { 31.0 } else { 24.5 },
            "loadAvg": "0.18, 0.22, 0.19"
        },
        "network": {
            "iface": "eth0",
            "rxBps": if is_main { 4_280_000 } else { 1_850_000 },
            "txBps": if is_main { 4_120_000 } else { 1_790_000 },
            "rxBytes": 284_500_000_000u64,
            "txBytes": 276_100_000_000u64,
            "rxDropDelta": 0,
            "txDropDelta": 0,
            "rxDropPct": 0.0,
            "tcpRetrans": { "totalPct": 0.34, "deltaPct": 0.12 },
            "tcpStates": { "ESTABLISHED": 48, "TIME_WAIT": 12, "SYN_RECV": 1 },
            "conntrack": { "used": 142, "max": 65536, "pct": 0.22 },
            "wireguard": if !is_nat {
                json!({
                    "interface": "wg0",
                    "listenPort": 51820,
                    "rxBps": 3_950_000,
                    "txBps": 3_880_000,
                    "peers": [{ "endpoint": "203.0.113.21:51820", "latestHandshakeSec": 24, "rxBytes": 128_400_000_000u64, "txBytes": 121_900_000_000u64 }]
                })
            } else { Value::Null }
        },
        "security": {
            "sshPasswordAuth": if is_main { "no" } else { "yes" },
            "ufwActive": true,
            "ufwRules": ["22/tcp", "443/tcp", "51820/udp"],
            "fail2banActive": true,
            "bannedCount": 14
        },
        "rttMs": if is_main { 46 } else { 118 }
    })
}

pub fn demo_singbox_config(node_id: &str) -> Value {
    json!({
        "installed": true,
        "configPath": DEFAULT_VPS_SINGBOX_CONFIG,
        "version": DEMO_VERSION,
        "antichina": true,
        "backups": ["config.json.bak.20261215_235012", "config.json.bak.20261214_190005"],
        "inbounds": [
            {
                "tag": "vless-reality-in",
                "type": "vless",
                "listenPort": 443,
                "sni": "www.example.com",
                "shortId": "a1b2c3d4",
                "reality": true,
                "usersDetail": [
                    { "name": "Alice", "uuid": "11111111-4444-4aaa-8bbb-000000000001", "flow": "xtls-rprx-vision", "enabled": true },
                    { "name": "Bob", "uuid": "11111111-4444-4aaa-8bbb-000000000002", "flow": "xtls-rprx-vision", "enabled": true }
                ]
            },
            {
                "tag": if node_id.starts_with("nat_") { "socks-in-25000" } else { "hy2-in" },
                "type": if node_id.starts_with("nat_") { "socks" } else { "hysteria2" },
                "listenPort": if node_id.starts_with("nat_") { 25000 } else { 8443 },
                "sni": "node.example.com",
                "usersDetail": [
                    { "name": "Alice", "username": "Alice", "password": "demo-password-alpha", "enabled": true }
                ]
            }
        ],
        "routeRules": [
            { "action": "sniff" },
            { "protocol": "quic", "action": "reject" },
            { "domain_suffix": EXPORT_ANTI_LOCATION_DOMAINS, "action": "reject" }
        ]
    })
}

pub fn demo_audit() -> Value {
    json!({
        "installed": true,
        "enabled": true,
        "uploadTotal": 14_280_000_000u64,
        "downloadTotal": 68_940_000_000u64,
        "connections": [
            { "id": "c1", "user": "Alice", "host": "ai.example.com", "sourceIP": "192.0.2.15", "destIP": "198.51.100.44", "port": 443, "network": "tcp", "upload": 8_420_000, "download": 42_180_000, "inboundTag": "vless-reality-in" },
            { "id": "c2", "user": "Alice", "host": "api.example.com", "sourceIP": "192.0.2.15", "destIP": "203.0.113.88", "port": 443, "network": "tcp", "upload": 3_120_000, "download": 18_640_000, "inboundTag": "vless-reality-in" },
            { "id": "c3", "user": "Bob", "host": "git.example.com", "sourceIP": "192.0.2.28", "destIP": "203.0.113.99", "port": 443, "network": "tcp", "upload": 1_240_000, "download": 9_510_000, "inboundTag": "vless-reality-in" }
        ],
        "ledger": {
            "active": true,
            "month": "2026-12",
            "users": {
                "Alice": { "upload": 12_500_000_000u64, "download": 54_800_000_000u64 },
                "Bob": { "upload": 1_780_000_000u64, "download": 14_140_000_000u64 }
            }
        }
    })
}

pub fn demo_mihomo_status() -> Value {
    json!({
        "online": true,
        "version": "Mihomo Meta v1.19.34 (Demo)",
        "mode": "rule",
        "mixedPort": 7890,
        "uploadTotal": 4_120_000_000u64,
        "downloadTotal": 28_600_000_000u64,
        "groups": [
            {
                "name": "落地出口",
                "type": "Selector",
                "now": "落地-US-Home-WG(直连)",
                "all": [
                    { "name": "落地-US-Home-WG(直连)", "type": "VLESS", "delay": 118 },
                    { "name": "落地-JP-SoftBank-NAT(链式)", "type": "Socks5", "delay": 64 }
                ]
            },
            {
                "name": "前置代理",
                "type": "Selector",
                "now": "前置-Tokyo-Front-VPS",
                "all": [
                    { "name": "前置-Tokyo-Front-VPS", "type": "VLESS", "delay": 42 },
                    { "name": "香港 IPLC 01", "type": "Shadowsocks", "delay": 29 },
                    { "name": "日本 东京 02", "type": "Trojan", "delay": 51 }
                ]
            }
        ],
        "connections": [
            { "id": "m1", "process": "Antigravity.exe", "host": "ai.example.com", "rule": "DOMAIN-SUFFIX", "chains": ["🤖 AI 服务", "落地出口"], "upload": 420_000, "download": 2_840_000 }
        ]
    })
}

pub fn demo_nat_exits() -> Value {
    json!({
        "current": "jp",
        "exits": [
            { "code": "jp", "label": "日本 SoftBank 家宽", "latencyMs": 48, "active": true },
            { "code": "hk", "label": "香港 HKT 商宽", "latencyMs": 32, "active": false },
            { "code": "us", "label": "美国 AT&T 原生", "latencyMs": 136, "active": false },
            { "code": "sg", "label": "新加坡 ViewQwest", "latencyMs": 68, "active": false }
        ]
    })
}
