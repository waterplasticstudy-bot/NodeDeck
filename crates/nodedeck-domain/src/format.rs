//! 纯函数格式化、到期计算、多协议标准分享链接（11 协议）、端口/规则语义标注与流量文本解析

use crate::constants::{
    DEFAULT_DIALER_PROXY, DEFAULT_SNI, DEFAULT_VLESS_FLOW, DEFAULT_VLESS_FP,
    DEFAULT_WG_CLIENT_ADDRESS, EXPIRY_DANGER_DAYS, EXPIRY_WARN_DAYS, SS2022_DEFAULT_METHOD,
    EXPORT_ANTI_LOCATION_DOMAINS, P2P_DOMAIN_SUFFIXES, TRAFFIC_RESET_DAY_MAX, TRAFFIC_RESET_DAY_MIN,
};
use crate::model::{ManagedNode, TrafficSnapshot};
use base64::engine::general_purpose::{STANDARD as B64, STANDARD_NO_PAD as B64_NO_PAD, URL_SAFE_NO_PAD as B64_URL};
use base64::Engine as _;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fmt::Write as _;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn fmt_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut idx = 0;
    while val >= 1024.0 && idx < UNITS.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    if val >= 100.0 {
        format!("{val:.0} {}", UNITS[idx])
    } else if val >= 10.0 {
        format!("{val:.1} {}", UNITS[idx])
    } else {
        format!("{val:.2} {}", UNITS[idx])
    }
}

pub fn fmt_mbps_num(bps: u64) -> f64 {
    (bps as f64 * 8.0) / 1e6
}

pub fn fmt_mbps(bps: u64) -> String {
    let val = fmt_mbps_num(bps);
    if val >= 10.0 {
        format!("{val:.1} Mbps")
    } else {
        format!("{val:.2} Mbps")
    }
}

pub fn fmt_rate(bytes_per_sec: u64) -> String {
    if bytes_per_sec == 0 {
        "0 B/s".to_string()
    } else {
        format!("{}/s", fmt_bytes(bytes_per_sec))
    }
}

pub fn fmt_ping_ms(ms: f64) -> String {
    if ms < 1.0 {
        "<1 ms".to_string()
    } else if ms >= 10.0 {
        format!("{} ms", ms.round() as u64)
    } else {
        format!("{ms:.1} ms")
    }
}

pub fn fmt_uptime(sec: u64) -> String {
    let days = sec / 86_400;
    let hours = (sec % 86_400) / 3_600;
    let mins = (sec % 3_600) / 60;
    if days > 0 {
        format!("{days}天 {hours}小时")
    } else {
        format!("{hours}小时 {mins}分")
    }
}

pub fn count_subnets_24(ips: &[String]) -> usize {
    let mut set = HashSet::new();
    for ip in ips {
        let parts: Vec<&str> = ip.split('.').collect();
        if parts.len() == 4 {
            set.insert(format!("{}.{}.{}", parts[0], parts[1], parts[2]));
        } else if !ip.is_empty() {
            set.insert(ip.clone());
        }
    }
    set.len()
}

pub fn country_flag(code: &str) -> &'static str {
    match code.trim().to_ascii_uppercase().as_str() {
        "US" => "🇺🇸", "JP" => "🇯🇵", "HK" => "🇭🇰", "SG" => "🇸🇬",
        "TW" => "🇹🇼", "KR" => "🇰🇷", "GB" | "UK" => "🇬🇧", "DE" => "🇩🇪",
        "FR" => "🇫🇷", "NL" => "🇳🇱", "CA" => "🇨🇦", "AU" => "🇦🇺",
        "MO" => "🇲🇴", "MY" => "🇲🇾", "CN" => "🇨🇳", "PH" => "🇵🇭",
        "TH" => "🇹🇭", "VN" => "🇻🇳", "IN" => "🇮🇳", "TR" => "🇹🇷",
        _ => "🌐",
    }
}

pub fn billing_cycle_label(cycle: &str) -> &'static str {
    match cycle {
        "quarterly" => "季付",
        "yearly" => "年付",
        "onetime" => "按量/不限时",
        _ => "月付",
    }
}

pub fn calc_monthly_cost(price_cny: f64, billing_cycle: &str) -> f64 {
    if price_cny <= 0.0 || !price_cny.is_finite() {
        return 0.0;
    }
    match billing_cycle {
        "quarterly" => price_cny / 3.0,
        "yearly" => price_cny / 12.0,
        "onetime" => 0.0,
        _ => price_cny,
    }
}

/// Unix epoch 秒转 YYYY-MM-DD（Howard Hinnant 历法算法，零外部依赖）
pub fn unix_to_ymd(unix_sec: u64) -> String {
    let z = (unix_sec / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

fn ymd_to_days(date_str: &str) -> Option<i64> {
    let s = date_str.trim();
    if s.len() < 10 {
        return None;
    }
    let y: i64 = s[0..4].parse().ok()?;
    let m: i64 = s[5..7].parse().ok()?;
    let d: i64 = s[8..10].parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = (y_adj - era * 400) as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) as u64 + 2) / 5 + d as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe as i64 - 719_468)
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpiryMeta {
    pub days: Option<i64>,
    pub text: String,
    pub tone: &'static str,
    pub urgent: bool,
}

/// 从节点显式账单日、资产重置日或到期日推算有效每月账单重置日（1–31，缺省回退 1 号）
pub fn derive_effective_reset_day(explicit: Option<u8>, reset_date: Option<&str>, expires_at: &str) -> u8 {
    if let Some(day) = explicit {
        if (TRAFFIC_RESET_DAY_MIN..=TRAFFIC_RESET_DAY_MAX).contains(&day) {
            return day;
        }
    }
    for candidate in [reset_date.unwrap_or(""), expires_at] {
        let trimmed = candidate.trim();
        if trimmed.len() >= 10 {
            if let Ok(day) = trimmed[8..10].parse::<u8>() {
                if (TRAFFIC_RESET_DAY_MIN..=TRAFFIC_RESET_DAY_MAX).contains(&day) {
                    return day;
                }
            }
        }
    }
    TRAFFIC_RESET_DAY_MIN
}

pub fn get_expiry_meta(date_str: &str, auto_renew: bool) -> ExpiryMeta {
    let Some(target_days) = ymd_to_days(date_str) else {
        return ExpiryMeta { days: None, text: "未设到期日".into(), tone: "gray", urgent: false };
    };
    let now_days = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| (d.as_secs() / 86_400) as i64)
        .unwrap_or(0);
    let diff = target_days - now_days;
    let suffix = if auto_renew { " · 自动续费" } else { "" };
    if diff < 0 {
        ExpiryMeta { days: Some(diff), text: format!("已过期 {} 天", diff.abs()), tone: "red", urgent: true }
    } else if diff == 0 {
        ExpiryMeta { days: Some(0), text: format!("今日到期{suffix}"), tone: "red", urgent: true }
    } else if diff <= EXPIRY_DANGER_DAYS {
        ExpiryMeta { days: Some(diff), text: format!("{diff} 天后到期{suffix}"), tone: "red", urgent: true }
    } else if diff <= EXPIRY_WARN_DAYS {
        ExpiryMeta { days: Some(diff), text: format!("{diff} 天后到期{suffix}"), tone: "orange", urgent: true }
    } else {
        ExpiryMeta { days: Some(diff), text: format!("剩 {diff} 天{suffix}"), tone: "green", urgent: false }
    }
}

/// RFC 3986 严格百分号编码（空格编码为 %20，绝不转为 '+'）
pub fn percent_encode_uri(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() * 2);
    for &b in raw.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

pub fn extract_root_domain(raw_host: &str) -> String {
    let cleaned = raw_host
        .trim()
        .to_ascii_lowercase();
    let no_scheme = cleaned
        .strip_prefix("https://")
        .or_else(|| cleaned.strip_prefix("http://"))
        .unwrap_or(&cleaned);
    let host_port = no_scheme.split('/').next().unwrap_or("");
    let host = host_port
        .rsplit_once(':')
        .map(|(h, _)| h)
        .unwrap_or(host_port)
        .trim_matches('.');
    if host.is_empty() || !host.contains('.') || host.contains(':') {
        return String::new();
    }
    if host.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return String::new();
    }
    if !host.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.') {
        return String::new();
    }
    let parts: Vec<&str> = host.split('.').filter(|p| !p.is_empty()).collect();
    if parts.len() <= 2 {
        return host.to_string();
    }
    let last2 = format!("{}.{}", parts[parts.len() - 2], parts[parts.len() - 1]);
    const MULTI_TLDS: &[&str] = &[
        "co.uk", "org.uk", "ac.uk", "gov.uk", "co.jp", "ne.jp", "or.jp", "go.jp",
        "com.cn", "net.cn", "org.cn", "gov.cn", "com.hk", "org.hk", "com.tw", "org.tw",
        "com.sg", "com.au", "net.au", "org.au", "co.kr", "or.kr", "com.br", "com.mx",
    ];
    if MULTI_TLDS.contains(&last2.as_str()) && parts.len() >= 3 {
        format!("{}.{last2}", parts[parts.len() - 3])
    } else {
        last2
    }
}

pub fn resolve_single_node_dialer(node: &ManagedNode, default_dialer: &str) -> String {
    let role = node.topology_role.trim().to_ascii_lowercase();
    let d = if default_dialer.is_empty() { DEFAULT_DIALER_PROXY } else { default_dialer };
    match role.as_str() {
        "front" | "standalone" => String::new(),
        "landing" => d.to_string(),
        _ => if node.node_role == "nat" { d.to_string() } else { String::new() },
    }
}

/// 标准分享链接入参（覆盖全部 11 种协议）
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NodeLinkInput {
    pub proto: String,
    pub host: String,
    pub port: u16,
    pub node_name: String,
    pub tag: String,
    pub username: String,
    pub uuid: String,
    pub password: String,
    pub flow: Option<String>,
    pub sni: String,
    pub public_key: String,
    pub short_id: String,
    pub method: String,
    pub transport: String,
    pub ws_path: String,
    pub ws_host: String,
    pub tls_enabled: Option<bool>,
    pub reality: Option<bool>,
    pub client_address: String,
    pub mtu: u16,
}

fn build_remark(node_name: &str, tag: &str, user_name: &str) -> String {
    let base = if !node_name.trim().is_empty() {
        node_name.trim()
    } else if !tag.trim().is_empty() {
        tag.trim()
    } else {
        "node"
    };
    let u = user_name.trim();
    if u.is_empty() || base == u || base.ends_with(u) {
        base.to_string()
    } else {
        format!("{base}-{u}")
    }
}

/// 统一构造 11 协议标准节点分享链接（严格对齐 Mihomo / v2rayN / Shadowrocket）
pub fn build_standard_node_link(inp: &NodeLinkInput) -> String {
    let p = inp.proto.trim().to_ascii_lowercase();
    let sni = if inp.sni.trim().is_empty() { DEFAULT_SNI } else { inp.sni.trim() };
    let remark = build_remark(&inp.node_name, &inp.tag, &inp.username);
    let hash = percent_encode_uri(&remark);
    let host = if p != "vmess" && inp.host.contains(':') && !inp.host.starts_with('[') {
        format!("[{}]", inp.host)
    } else {
        inp.host.clone()
    };
    let port = inp.port;

    match p.as_str() {
        "vless" => {
            let flow = match &inp.flow {
                Some(f) => f.trim(),
                None => DEFAULT_VLESS_FLOW,
            };
            let is_reality = inp.reality != Some(false)
                && (!inp.public_key.is_empty() || !inp.short_id.is_empty() || inp.reality == Some(true));
            let mut q = vec![("encryption".to_string(), "none".to_string())];
            if !flow.is_empty() {
                q.push(("flow".into(), flow.into()));
            }
            if is_reality {
                q.push(("security".into(), "reality".into()));
                q.push(("sni".into(), sni.into()));
                q.push(("fp".into(), DEFAULT_VLESS_FP.into()));
                q.push(("pbk".into(), inp.public_key.clone()));
                q.push(("sid".into(), inp.short_id.clone()));
            } else if inp.tls_enabled != Some(false) {
                q.push(("security".into(), "tls".into()));
                q.push(("sni".into(), sni.into()));
                q.push(("fp".into(), DEFAULT_VLESS_FP.into()));
            } else {
                q.push(("security".into(), "none".into()));
            }
            let tr = if inp.transport.is_empty() { "tcp" } else { &inp.transport };
            q.push(("type".into(), tr.into()));
            let qs: String = url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs(q)
                .finish();
            format!("vless://{}@{host}:{port}?{qs}#{hash}", inp.uuid)
        }
        "vmess" => {
            let add = if inp.transport == "ws" && !inp.sni.is_empty() { &inp.sni } else { &inp.host };
            let ws_host = if !inp.ws_host.is_empty() { &inp.ws_host } else { sni };
            let ws_path = if !inp.ws_path.is_empty() { &inp.ws_path } else { "/" };
            let payload = json!({
                "v": "2",
                "ps": remark,
                "add": add,
                "port": port.to_string(),
                "id": inp.uuid,
                "aid": "0",
                "scy": "auto",
                "net": if inp.transport.is_empty() { "ws" } else { &inp.transport },
                "type": "none",
                "host": ws_host,
                "path": ws_path,
                "tls": if inp.tls_enabled == Some(false) { "" } else { "tls" },
                "sni": sni,
            });
            format!("vmess://{}", B64.encode(payload.to_string().as_bytes()))
        }
        "trojan" => {
            let qs = url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs([("security", "tls"), ("sni", sni), ("type", "tcp")])
                .finish();
            format!("trojan://{}@{host}:{port}?{qs}#{hash}", percent_encode_uri(&inp.password))
        }
        "hysteria2" => {
            let qs = url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs([("sni", sni), ("insecure", "0")])
                .finish();
            format!("hysteria2://{}@{host}:{port}/?{qs}#{hash}", percent_encode_uri(&inp.password))
        }
        "tuic" => {
            let qs = url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs([
                    ("congestion_control", "bbr"),
                    ("alpn", "h3"),
                    ("sni", sni),
                    ("udp_relay_mode", "native"),
                ])
                .finish();
            format!(
                "tuic://{}:{}@{host}:{port}?{qs}#{hash}",
                percent_encode_uri(&inp.uuid),
                percent_encode_uri(&inp.password)
            )
        }
        "anytls" => {
            let qs = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("sni", sni)
                .finish();
            format!("anytls://{}@{host}:{port}/?{qs}#{hash}", percent_encode_uri(&inp.password))
        }
        "wireguard" => {
            let addr = if inp.client_address.is_empty() { DEFAULT_WG_CLIENT_ADDRESS } else { &inp.client_address };
            let mtu = if inp.mtu == 0 { 1420 } else { inp.mtu }.to_string();
            let qs = url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs([("publickey", inp.public_key.as_str()), ("address", addr), ("mtu", &mtu)])
                .finish();
            format!("wireguard://{}@{host}:{port}/?{qs}#{hash}", percent_encode_uri(&inp.password))
        }
        "shadowsocks" | "ss" => {
            let method = if inp.method.is_empty() { SS2022_DEFAULT_METHOD } else { &inp.method };
            let cred = B64_URL.encode(format!("{method}:{}", inp.password).as_bytes());
            format!("ss://{cred}@{host}:{port}#{hash}")
        }
        "socks" | "socks5" | "mixed" => {
            if inp.username.is_empty() && inp.password.is_empty() {
                format!("socks://{host}:{port}#{hash}")
            } else {
                let cred = B64_NO_PAD.encode(format!("{}:{}", inp.username, inp.password).as_bytes());
                format!("socks://{cred}@{host}:{port}#{hash}")
            }
        }
        "http" => {
            if inp.username.is_empty() && inp.password.is_empty() {
                format!("http://{host}:{port}#{hash}")
            } else {
                format!(
                    "http://{}:{}@{host}:{port}#{hash}",
                    percent_encode_uri(&inp.username),
                    percent_encode_uri(&inp.password)
                )
            }
        }
        _ => format!("{host}:{port}"),
    }
}

/// 语义化标注 UFW 防火墙规则端口
pub fn annotate_port(rule_line: &str, ssh_port: u16, wg_port: u16, service_port: u16) -> (String, &'static str, &'static str) {
    let port = rule_line.split_whitespace().next().unwrap_or(rule_line).to_string();
    let num: u16 = port.split('/').next().and_then(|s| s.parse().ok()).unwrap_or(0);
    if ssh_port > 0 && num == ssh_port {
        return (port, "SSH 管理 · 防爆限速", "blue");
    }
    if wg_port > 0 && num == wg_port {
        return (port, "WireGuard 隧道", "teal");
    }
    if service_port > 0 && num == service_port {
        return (port, "代理主力入站", "green");
    }
    if port.starts_with("22/") {
        (port, "SSH 管理 · 防爆限速", "blue")
    } else if port.starts_with("8443/") {
        (port, "VLESS 主力节点", "green")
    } else if port.starts_with("443/") {
        (port, "HTTPS / TLS 端口", "gray")
    } else {
        (port, "自定义放行", "orange")
    }
}

/// 识别常见 AI / 开发服务域名标签
pub fn annotate_host(host: &str, port: u16) -> Option<(&'static str, &'static str)> {
    if port == 22 {
        return Some(("本机面板 SSH", "gray"));
    }
    let h = host.to_ascii_lowercase();
    if h.contains("googleapis.com") || h.contains("gemini.google") || h.contains("deepmind") || h.contains("aistudio") || h.contains("generativelanguage") || h.contains("cloudcode") {
        Some(("Google / Gemini", "blue"))
    } else if h.contains("openai.com") || h.contains("chatgpt.com") || h.contains("oaistatic") {
        Some(("OpenAI / GPT", "green"))
    } else if h.contains("anthropic.com") || h.contains("claude.ai") || h.contains("claude.com") {
        Some(("Claude", "orange"))
    } else if h.contains("x.ai") || h.contains("grok.com") || h.contains("x.com") {
        Some(("Grok / X", "purple"))
    } else if h.contains("notion.com") {
        Some(("Notion", "gray"))
    } else if h.contains("github.com") || h.contains("githubusercontent.com") {
        Some(("GitHub", "gray"))
    } else {
        None
    }
}

/// 语义化描述 sing-box 路由规则
pub fn describe_singbox_rule(rule: &Value) -> (String, String, &'static str) {
    if rule.get("action").and_then(Value::as_str) == Some("sniff") {
        return ("协议流量嗅探 (sniff)".into(), "自动识别 HTTPS/QUIC 域名".into(), "blue");
    }
    if rule.get("action").and_then(Value::as_str) == Some("resolve") {
        let strategy = rule.get("strategy").and_then(Value::as_str).unwrap_or("默认策略");
        return ("DNS 解析策略 (resolve)".into(), format!("解析策略：{strategy}"), "blue");
    }
    let outbound = rule.get("outbound").and_then(Value::as_str);
    let fallback = if outbound == Some("block") { "reject" } else { "route" };
    let action = rule.get("action").and_then(Value::as_str).unwrap_or(fallback);
    let blocks = action == "reject" || outbound == Some("block")
        || (rule.get("action").is_none() && outbound.is_none());
    if blocks && (rule_contains(rule, "protocol", &json!("quic"))
        || (rule_contains(rule, "network", &json!("udp")) && rule_contains(rule, "port", &json!(443)))) {
        return ("禁用 QUIC / UDP 443 (reject)".into(), "强制回退 TCP 443，防止 UDP 断流".into(), "green");
    }
    if blocks && rule_contains(rule, "protocol", &json!("bittorrent")) {
        return ("阻断 BitTorrent / P2P (reject)".into(), "保护家宽与线路 IP".into(), "green");
    }
    if blocks {
        let matched = EXPORT_ANTI_LOCATION_DOMAINS.iter()
            .filter(|domain| rule_contains(rule, "domain_suffix", &json!(domain)))
            .count();
        if matched >= 2 || rule_contains(rule, "domain_suffix", &json!(EXPORT_ANTI_LOCATION_DOMAINS[0])) {
            return ("13 域防定位泄露拦截 (reject)".into(), format!("屏蔽 {matched} 个定位上报域名"), "green");
        }
        if P2P_DOMAIN_SUFFIXES.iter().any(|domain| rule_contains(rule, "domain_suffix", &json!(domain))) {
            return ("阻断迅雷 / P2P 域名 (reject)".into(), "拦截迅雷及 P2P 下载域名".into(), "green");
        }
        if rule.get("ip_is_private").and_then(Value::as_bool) == Some(true) {
            return ("拦截内网私有 IP (reject)".into(), "防止内网探测与 SSRF 越权".into(), "green");
        }
    }
    if let Some(users) = rule.get("auth_user") {
        let names: Vec<&str> = match users {
            Value::Array(users) => users.iter().filter_map(Value::as_str).collect(),
            Value::String(user) => vec![user],
            _ => Vec::new(),
        };
        let ob = rule.get("outbound").and_then(Value::as_str).unwrap_or("direct");
        return (format!("成员归属 · {}", names.join(", ")), format!("命中后走 {ob}"), "purple");
    }
    let matches: Vec<String> = rule.as_object().into_iter().flat_map(|obj| obj.iter())
        .filter(|(key, _)| !matches!(key.as_str(), "action" | "outbound"))
        .map(|(key, value)| {
            let count = match value {
                Value::Array(values) => values.len(),
                Value::Object(values) => values.len(),
                Value::Null => 0,
                _ => 1,
            };
            format!("{key} × {count}")
        })
        .collect();
    let conditions = if matches.is_empty() { "无匹配条件".into() } else { matches.join("，") };
    (format!("自定义规则 ({action})"), format!("动作 {action} · {conditions}"), "gray")
}

fn rule_contains(rule: &Value, key: &str, expected: &Value) -> bool {
    match rule.get(key) {
        Some(Value::Array(values)) => values.contains(expected),
        Some(value) => value == expected,
        None => false,
    }
}

/// 从剪贴板/控制台粘贴的页面文本一次性解析流量配额与到期日（纯 Rust 替代 350 行 WebView2 DOM 抓取）
pub fn parse_traffic_text(raw: &str) -> Option<TrafficSnapshot> {
    static PAIR_RE: OnceLock<Regex> = OnceLock::new();
    static DATE_RE: OnceLock<Regex> = OnceLock::new();
    let pair_re = PAIR_RE.get_or_init(|| {
        Regex::new(r"(?i)(\d+(?:[.,]\d+)?)\s*(B|KB|KiB|MB|MiB|GB|GiB|TB|TiB)\s*/\s*(\d+(?:[.,]\d+)?)\s*(B|KB|KiB|MB|MiB|GB|GiB|TB|TiB)")
            .expect("pair regex")
    });
    let date_re = DATE_RE.get_or_init(|| {
        Regex::new(r"(20\d{2})[-/.](\d{1,2})[-/.](\d{1,2})").expect("date regex")
    });

    fn to_bytes(num: &str, unit: &str) -> u64 {
        let n: f64 = num.replace(',', "").parse().unwrap_or(0.0);
        let mult = match unit.to_ascii_lowercase().as_str() {
            "kb" | "kib" => 1024.0,
            "mb" | "mib" => 1_048_576.0,
            "gb" | "gib" => 1_073_741_824.0,
            "tb" | "tib" => 1_099_511_627_776.0,
            _ => 1.0,
        };
        (n * mult).round() as u64
    }

    let caps = pair_re.captures(raw)?;
    let used = to_bytes(&caps[1], &caps[2]);
    let total = to_bytes(&caps[3], &caps[4]);
    if total < 104_857_600 || used > (total as f64 * 1.15) as u64 {
        return None;
    }
    let pct = (((used as f64 * 100.0) / total as f64) * 10.0).round() / 10.0;
    let expires_at = date_re
        .captures(raw)
        .map(|c| format!("{}-{:02}-{:02}", &c[1], c[2].parse::<u32>().unwrap_or(1), c[3].parse::<u32>().unwrap_or(1)))
        .unwrap_or_default();
    let now_ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_default();
    Some(TrafficSnapshot {
        used_bytes: used,
        total_bytes: total,
        used_text: fmt_bytes(used),
        total_text: fmt_bytes(total),
        percent: pct.min(100.0),
        cycle_text: String::new(),
        expires_at,
        synced_at: now_ts,
        source: "clipboard".into(),
    })
}

#[cfg(test)]
mod rule_description_tests {
    use super::*;

    #[test]
    fn describes_modern_and_legacy_protection_rules() {
        let cases = [
            (json!({ "action": "sniff" }), "协议流量嗅探 (sniff)"),
            (json!({ "protocol": "quic", "action": "reject" }), "禁用 QUIC / UDP 443 (reject)"),
            (json!({ "protocol": ["quic"], "outbound": "block" }), "禁用 QUIC / UDP 443 (reject)"),
            (json!({ "network": "udp", "port": 443, "action": "reject" }), "禁用 QUIC / UDP 443 (reject)"),
            (json!({ "network": ["udp"], "port": [443], "outbound": "block" }), "禁用 QUIC / UDP 443 (reject)"),
            (json!({ "protocol": "bittorrent", "action": "reject" }), "阻断 BitTorrent / P2P (reject)"),
            (json!({ "domain_suffix": ["xunlei.com", "sandai.net", "xycdn.com"], "action": "reject" }), "阻断迅雷 / P2P 域名 (reject)"),
            (json!({ "domain_suffix": ["footprints-pa.googleapis.com", "timeline.google.com"], "action": "reject" }), "13 域防定位泄露拦截 (reject)"),
            (json!({ "domain_suffix": "locationhistory-pa.googleapis.com", "outbound": "block" }), "13 域防定位泄露拦截 (reject)"),
            (json!({ "ip_is_private": true, "action": "reject" }), "拦截内网私有 IP (reject)"),
        ];
        for (rule, title) in cases { assert_eq!(describe_singbox_rule(&rule).0, title); }
        assert!(describe_singbox_rule(&json!({ "ip_is_private": true, "action": "reject" })).1.contains("SSRF"));
    }

    #[test]
    fn expiry_today_and_reset_day_derivation() {
        let now_sec = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        let today = unix_to_ymd(now_sec);
        let meta = get_expiry_meta(&today, false);
        assert_eq!(meta.days, Some(0));
        assert_eq!(meta.text, "今日到期");
        assert_eq!(meta.tone, "red");
        assert!(meta.urgent);

        let auto = get_expiry_meta(&today, true);
        assert_eq!(auto.text, "今日到期 · 自动续费");

        assert_eq!(derive_effective_reset_day(Some(15), Some("2027-01-04"), "2027-01-05"), 15);
        assert_eq!(derive_effective_reset_day(Some(0), Some("2027-01-04"), "2027-01-05"), 4);
        assert_eq!(derive_effective_reset_day(None, None, "2027-01-20"), 20);
        assert_eq!(derive_effective_reset_day(None, Some(""), ""), 1);
    }

    #[test]
    fn resolve_members_and_custom_rules_never_expose_raw_json() {
        let resolve = describe_singbox_rule(&json!({ "action": "resolve", "strategy": "ipv4_only" }));
        assert_eq!(resolve.0, "DNS 解析策略 (resolve)");
        assert!(resolve.1.contains("ipv4_only"));
        let member = describe_singbox_rule(&json!({ "auth_user": ["Alice", "Bob"], "outbound": "direct" }));
        assert!(member.0.contains("成员归属"));
        assert!(member.0.contains("Alice, Bob"));
        let raw = json!({ "action": "route", "domain_suffix": ["private.example.com", "secret.example.com"], "outbound": "private-exit", "custom": { "token": "do-not-expose" } });
        let (title, detail, _) = describe_singbox_rule(&raw);
        assert_eq!(title, "自定义规则 (route)");
        assert!(detail.contains("domain_suffix × 2"));
        assert!(detail.contains("custom × 1"));
        assert!(!detail.contains("private.example.com"));
        assert!(!detail.contains("do-not-expose"));
        assert!(!detail.contains('{'));
        assert_eq!(describe_singbox_rule(&Value::Null).1, "动作 route · 无匹配条件");
        assert!(describe_singbox_rule(&json!({ "protocol": "quic", "outbound": "direct" })).0.contains("自定义"));
    }
}
