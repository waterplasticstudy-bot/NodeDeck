//! 纯内存 RFC-5737 演示数据生成器（替代 1,734 行 demo-mock.js，供离线预览与自动视觉/交互验证）

use crate::constants::{
    DEFAULT_VPS_SINGBOX_CONFIG, DEMO_VERSION, EXPORT_ANTI_LOCATION_DOMAINS, MAIN_VPS_NODE_ID,
    REMOTE_HISTORY_DEFAULT_RETENTION_DAYS, REMOTE_HISTORY_MAX_BYTES, REMOTE_LEDGER_SCHEMA_VERSION,
};
use crate::model::{
    AppConfig, EngineProfileConfig, ExitAdapterConfig, NatNodeConfig, ProviderAccountConfig,
    TrafficSnapshot,
};
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};

fn now_epoch_sec() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1_765_900_000)
}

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
        member_quotas_gb: std::collections::HashMap::from([
            (format!("{MAIN_VPS_NODE_ID}:Me"), 200.0),
            (format!("{MAIN_VPS_NODE_ID}:Alice"), 100.0),
        ]),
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
        "memberLive": if is_main {
            json!({
                "uploadTotal": 14_280_000_000u64,
                "downloadTotal": 68_940_000_000u64,
                "totalConnections": 5,
                "members": {
                    "Alice": {
                        "activeConnections": 2,
                        "upload": 11_540_000u64,
                        "download": 60_820_000u64,
                        "sourceIPs": ["192.0.2.15", "198.51.100.77"],
                        "suspiciousHosts": []
                    },
                    "Me": {
                        "activeConnections": 2,
                        "upload": 6_420_000u64,
                        "download": 48_900_000u64,
                        "sourceIPs": ["198.18.66.245", "198.18.70.233"],
                        "suspiciousHosts": []
                    },
                    "Bob": {
                        "activeConnections": 1,
                        "upload": 1_240_000u64,
                        "download": 9_510_000u64,
                        "sourceIPs": ["192.0.2.28", "2001:db8:1:2::9"],
                        "suspiciousHosts": []
                    }
                }
            })
        } else {
            json!({
                "uploadTotal": 3_120_000_000u64,
                "downloadTotal": 18_400_000_000u64,
                "totalConnections": 1,
                "members": {
                    "Bob": {
                        "activeConnections": 1,
                        "upload": 960_000u64,
                        "download": 6_420_000u64,
                        "sourceIPs": ["192.0.2.28"],
                        "suspiciousHosts": []
                    }
                }
            })
        },
        "storageHealth": demo_storage_health(is_nat, REMOTE_HISTORY_DEFAULT_RETENTION_DAYS),
        "rttMs": if is_main { 46 } else { 118 }
    })
}

pub fn demo_storage_health(is_nat: bool, retention_days: u32) -> Value {
    let now = now_epoch_sec();
    let sample_count = (retention_days as u64).min(7) * 240;
    let metrics_bytes = sample_count * 78;
    let ledger_bytes = 6_420u64;
    json!({
        "schemaVersion": REMOTE_LEDGER_SCHEMA_VERSION,
        "ledgerInstalled": true,
        "ledgerActive": true,
        "updatedAt": now.saturating_sub(12),
        "staleSec": 12,
        "usedBytes": metrics_bytes + ledger_bytes,
        "metricsBytes": metrics_bytes,
        "ledgerBytes": ledger_bytes,
        "maxBytes": REMOTE_HISTORY_MAX_BYTES,
        "retentionDays": retention_days,
        "sampleCount": sample_count,
        "oldestTs": now.saturating_sub(u64::from(retention_days) * 86_400),
        "newestTs": now.saturating_sub(12),
        "diskFreeBytes": if is_nat { 2_400_000_000u64 } else { 18_600_000_000u64 },
        "diskTotalBytes": if is_nat { 4_000_000_000u64 } else { 42_000_000_000u64 },
        "diskUsedPct": if is_nat { 40.0 } else { 24.5 },
        "guardStatus": "ok",
        "guardMessage": "VPS 硬盘时序与防共用守护运行正常",
        "problems": [],
        "lastPruneAt": now.saturating_sub(1800)
    })
}

pub fn demo_metrics_history(node_id: &str, hours: u32) -> Value {
    let now = now_epoch_sec();
    let is_main = node_id == MAIN_VPS_NODE_ID;
    let step_sec: u64 = if hours <= 1 {
        60
    } else if hours <= 6 {
        300
    } else if hours <= 24 {
        600
    } else {
        1800
    };
    let total_points = ((u64::from(hours) * 3600) / step_sec).clamp(12, 180) as usize;
    let mut samples = Vec::with_capacity(total_points);
    for idx in 0..total_points {
        // Leave a realistic brief sampling gap around 1/3 mark when hours >= 6 to demonstrate gap rendering cleanly
        if hours >= 6 && idx >= total_points / 3 && idx < total_points / 3 + 3 {
            continue;
        }
        let ts = now.saturating_sub((total_points - 1 - idx) as u64 * step_sec);
        let phase = idx as f64 * 0.35;
        let cpu_base = if is_main { 14.0 } else { 8.5 };
        let mem_base = if is_main { 24.0 } else { 31.0 };
        let rx_base = if is_main { 3_600_000.0 } else { 1_500_000.0 };
        let tx_base = if is_main { 3_100_000.0 } else { 1_250_000.0 };
        let cpu = ((cpu_base + phase.sin() * 5.2 + (phase * 0.4).cos() * 2.1).clamp(1.0, 95.0) * 10.0).round() / 10.0;
        let mem = ((mem_base + (phase * 0.25).sin() * 2.4).clamp(5.0, 92.0) * 10.0).round() / 10.0;
        let rx = (rx_base * (0.65 + 0.55 * (phase * 0.6).sin().abs())).round() as u64;
        let tx = (tx_base * (0.58 + 0.48 * (phase * 0.5).cos().abs())).round() as u64;
        samples.push(json!({
            "time": ts * 1000,
            "cpu": cpu,
            "mem": mem,
            "disk": if is_main { 24.5 } else { 31.0 },
            "rx": rx,
            "tx": tx
        }));
    }
    json!(samples)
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
                    { "name": "Me", "uuid": "11111111-4444-4aaa-8bbb-000000000000", "flow": "xtls-rprx-vision", "enabled": true },
                    { "name": "Alice", "uuid": "11111111-4444-4aaa-8bbb-000000000001", "flow": "xtls-rprx-vision", "enabled": true },
                    { "name": "Bob", "uuid": "11111111-4444-4aaa-8bbb-000000000002", "flow": "xtls-rprx-vision", "enabled": true },
                    { "name": "Carol", "uuid": "11111111-4444-4aaa-8bbb-000000000003", "flow": "xtls-rprx-vision", "enabled": true },
                    { "name": "Dave", "uuid": "11111111-4444-4aaa-8bbb-000000000004", "flow": "xtls-rprx-vision", "enabled": true }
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
    let now = now_epoch_sec();
    json!({
        "installed": true,
        "enabled": true,
        "configuredUsers": ["Me", "Alice", "Bob", "Carol", "Dave"],
        "uploadTotal": 14_280_000_000u64,
        "downloadTotal": 68_940_000_000u64,
        "totalActiveConnections": 5,
        "truncated": false,
        "connections": [
            { "id": "c1", "user": "Alice", "host": "ai.example.com", "sourceIP": "192.0.2.15", "destIP": "198.51.100.44", "port": 443, "network": "tcp", "upload": 8_420_000, "download": 42_180_000, "inboundTag": "vless-reality-in" },
            { "id": "c2", "user": "Alice", "host": "api.example.com", "sourceIP": "198.51.100.77", "destIP": "203.0.113.88", "port": 443, "network": "tcp", "upload": 3_120_000, "download": 18_640_000, "inboundTag": "vless-reality-in" },
            { "id": "c4", "user": "Me", "host": "cdn.example.com", "sourceIP": "198.18.66.245", "destIP": "203.0.113.12", "port": 443, "network": "tcp", "upload": 4_120_000, "download": 31_400_000, "inboundTag": "vless-reality-in" },
            { "id": "c5", "user": "Me", "host": "docs.example.com", "sourceIP": "198.18.70.233", "destIP": "203.0.113.14", "port": 443, "network": "tcp", "upload": 2_300_000, "download": 17_500_000, "inboundTag": "vless-reality-in" },
            { "id": "c3", "user": "Bob", "host": "git.example.com", "sourceIP": "192.0.2.28", "destIP": "203.0.113.99", "port": 443, "network": "tcp", "upload": 1_240_000, "download": 9_510_000, "inboundTag": "vless-reality-in" }
        ],
        "userSummary": {
            "Me": {
                "activeConnections": 2,
                "upload": 6_420_000u64,
                "download": 48_900_000u64,
                "sourceIPs": ["198.18.66.245", "198.18.70.233"],
                "suspiciousHosts": []
            },
            "Alice": {
                "activeConnections": 2,
                "upload": 11_540_000u64,
                "download": 60_820_000u64,
                "sourceIPs": ["192.0.2.15", "198.51.100.77"],
                "suspiciousHosts": []
            },
            "Bob": {
                "activeConnections": 1,
                "upload": 1_240_000u64,
                "download": 9_510_000u64,
                "sourceIPs": ["192.0.2.28", "2001:db8:1:2::9"],
                "suspiciousHosts": []
            },
            "Carol": {
                "activeConnections": 0,
                "upload": 0u64,
                "download": 0u64,
                "sourceIPs": [],
                "suspiciousHosts": []
            },
            "Dave": {
                "activeConnections": 0,
                "upload": 0u64,
                "download": 0u64,
                "sourceIPs": [],
                "suspiciousHosts": []
            }
        },
        "ledger": {
            "version": REMOTE_LEDGER_SCHEMA_VERSION,
            "installed": true,
            "active": true,
            "month": "2026-12",
            "updatedAt": now.saturating_sub(10),
            "users": {
                "Me": {
                    "upload": 14_200_000_000u64,
                    "download": 139_800_000_000u64,
                    "todayUp": 620_000_000u64,
                    "todayDown": 6_320_000_000u64,
                    "monthUp": 14_200_000_000u64,
                    "monthDown": 139_800_000_000u64,
                    "peakConcurrentSubnets24h": 2,
                    "lastConcurrentAt": now.saturating_sub(10),
                    "lastConcurrentIps": ["198.18.66.245", "198.18.70.233"],
                    "recentIps": [
                        { "ip": "198.18.66.245", "subnet": "198.18.66.0/24", "isIpv6": false, "firstSeen": now.saturating_sub(21600), "lastSeen": now.saturating_sub(10), "hits": 142 },
                        { "ip": "198.18.70.233", "subnet": "198.18.70.0/24", "isIpv6": false, "firstSeen": now.saturating_sub(7200), "lastSeen": now.saturating_sub(10), "hits": 58 }
                    ]
                },
                "Alice": {
                    "upload": 12_500_000_000u64,
                    "download": 54_800_000_000u64,
                    "todayUp": 1_200_000_000u64,
                    "todayDown": 5_900_000_000u64,
                    "monthUp": 12_500_000_000u64,
                    "monthDown": 54_800_000_000u64,
                    "peakConcurrentSubnets24h": 2,
                    "lastConcurrentAt": now.saturating_sub(10),
                    "lastConcurrentIps": ["192.0.2.15", "198.51.100.77"],
                    "recentIps": [
                        { "ip": "192.0.2.15", "subnet": "192.0.2.0/24", "isIpv6": false, "firstSeen": now.saturating_sub(14400), "lastSeen": now.saturating_sub(10), "hits": 86 },
                        { "ip": "198.51.100.77", "subnet": "198.51.100.0/24", "isIpv6": false, "firstSeen": now.saturating_sub(1800), "lastSeen": now.saturating_sub(10), "hits": 24 }
                    ]
                },
                "Bob": {
                    "upload": 1_780_000_000u64,
                    "download": 14_140_000_000u64,
                    "todayUp": 310_000_000u64,
                    "todayDown": 2_450_000_000u64,
                    "monthUp": 1_780_000_000u64,
                    "monthDown": 14_140_000_000u64,
                    "peakConcurrentSubnets24h": 1,
                    "recentIps": [
                        { "ip": "192.0.2.28", "subnet": "192.0.2.0/24", "isIpv6": false, "firstSeen": now.saturating_sub(28800), "lastSeen": now.saturating_sub(10), "hits": 112 },
                        { "ip": "2001:db8:1:2::9", "subnet": "2001:db8:1:2::/64", "isIpv6": true, "firstSeen": now.saturating_sub(14400), "lastSeen": now.saturating_sub(10), "hits": 64 }
                    ]
                },
                "Carol": {
                    "upload": 420_000_000u64,
                    "download": 3_180_000_000u64,
                    "todayUp": 95_000_000u64,
                    "todayDown": 740_000_000u64,
                    "monthUp": 420_000_000u64,
                    "monthDown": 3_180_000_000u64,
                    "peakConcurrentSubnets24h": 1,
                    "recentIps": [
                        { "ip": "192.0.2.41", "subnet": "192.0.2.0/24", "isIpv6": false, "firstSeen": now.saturating_sub(18000), "lastSeen": now.saturating_sub(10800), "hits": 19 },
                        { "ip": "203.0.113.62", "subnet": "203.0.113.0/24", "isIpv6": false, "firstSeen": now.saturating_sub(5400), "lastSeen": now.saturating_sub(2400), "hits": 14 }
                    ]
                },
                "Dave": {
                    "upload": 18_000_000u64,
                    "download": 174_000_000u64,
                    "todayUp": 0u64,
                    "todayDown": 0u64,
                    "monthUp": 18_000_000u64,
                    "monthDown": 174_000_000u64,
                    "peakConcurrentSubnets24h": 0,
                    "recentIps": []
                }
            }
        },
        "storageHealth": demo_storage_health(false, REMOTE_HISTORY_DEFAULT_RETENTION_DAYS)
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
