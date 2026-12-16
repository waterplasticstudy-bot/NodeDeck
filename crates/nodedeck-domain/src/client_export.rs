//! 纯本地三形态离线客户端配置生成器与结构护栏（替代 2,448 行 JS，支持 11 协议、3 格式、5 场景模板与完整自检）

use crate::constants::{
    CORE_CN_FALLBACK_DOMAINS, DEFAULT_DIALER_PROXY, DEFAULT_SNI, DEFAULT_WG_CLIENT_IP,
    EXPORT_AI_RULE_PROVIDERS, EXPORT_ANTI_LOCATION_DOMAINS, EXPORT_APAC_FILTER_RE2,
    EXPORT_CN_EXTRA_DIRECT_DOMAINS, EXPORT_DNS_BOOTSTRAP, EXPORT_DNS_DOMESTIC,
    EXPORT_DNS_OVERSEAS, EXPORT_FALLBACK_INTERVAL_SEC, EXPORT_FALLBACK_TIMEOUT_MS,
    EXPORT_QUIC_BLOCK_RULE, EXPORT_SNIFFER_SKIP_CIDRS, MIHOMO_DELAY_TEST_URL, MRS_MIRRORS,
    SS2022_DEFAULT_METHOD,
};
use crate::model::AppRouteRuleConfig;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::fmt::Write as _;

pub const INFO_FILTER_RE2: &str = "剩余|到期|重置|官网|套餐|流量|订阅|续费|更新|公告|网址|群组|客服|故障|说明|过期|邀请|返利|工单|Expire|Traffic|Reset|Website";
pub const HIGH_MULT_RE2: &str = r"(?:^|[^0-9.])(?:1\.0*[1-9]\d*|(?:[2-9]|[1-9]\d+)(?:\.\d+)?)\s*(?:[xX×]|倍)|(?:倍率\s*[:：=]?\s*|×\s*)(?:1\.0*[1-9]\d*|(?:[2-9]|[1-9]\d+)(?:\.\d+)?)(?:$|[^a-zA-Z0-9.])|(?:^|[^a-zA-Z0-9.])[xX](?:1\.0*[1-9]\d*|(?:[2-9]|[1-579]\d|6[0-35-9]|8[0-57-9]|[1-9]\d{2,})(?:\.\d+)?)(?:$|[^a-zA-Z0-9.])";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ExportNodeCtx {
    pub node_id: String,
    pub node_name: String,
    pub landing_name: String,
    pub proto: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub credential: String,
    pub password: String,
    pub flow: String,
    pub sni: String,
    pub public_key: String,
    pub short_id: String,
    pub method: String,
    pub transport: String,
    pub ws_path: String,
    pub ws_host: String,
    pub client_ip: String,
    pub dialer_proxy: String,
    pub direct_landing: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExportOptions {
    pub format: String,
    pub standalone_layout: String,
    pub landing_access_mode: String,
    pub allow_group_airport_select: bool,
    pub media_google_region_mode: String,
    pub mrs_mirror_id: String,
    pub include_cn_fallback_direct: bool,
    pub front_sub_url: String,
    pub front_ctxs: Vec<ExportNodeCtx>,
    pub exclude_high_mult: bool,
    pub prefer_apac: bool,
    pub custom_exclude: String,
    pub include_ops_channel: bool,
    pub include_all_managed_ips: bool,
    pub extra_managed_ips: Vec<String>,
    pub default_outbound_mode: String,
    pub test_url: String,
    pub custom_exit_domains: String,
    pub custom_direct_domains: String,
    pub custom_reject_domains: String,
    pub app_routes: Vec<AppRouteRuleConfig>,
    pub device_preset: String,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            format: "standalone_yaml".into(),
            standalone_layout: "minimal".into(),
            landing_access_mode: "direct".into(),
            allow_group_airport_select: false,
            media_google_region_mode: "default".into(),
            mrs_mirror_id: "testingcf".into(),
            include_cn_fallback_direct: true,
            front_sub_url: String::new(),
            front_ctxs: Vec::new(),
            exclude_high_mult: true,
            prefer_apac: true,
            custom_exclude: String::new(),
            include_ops_channel: true,
            include_all_managed_ips: false,
            extra_managed_ips: Vec::new(),
            default_outbound_mode: "landing".into(),
            test_url: MIHOMO_DELAY_TEST_URL.into(),
            custom_exit_domains: String::new(),
            custom_direct_domains: String::new(),
            custom_reject_domains: String::new(),
            app_routes: Vec::new(),
            device_preset: "universal".into(),
        }
    }
}

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportValidation {
    pub ok: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub node_count: usize,
}

#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScenarioTemplate {
    pub id: &'static str,
    pub label: &'static str,
    pub format: &'static str,
    pub standalone_layout: &'static str,
    pub landing_access_mode: &'static str,
    pub default_outbound_mode: &'static str,
    pub allow_group_airport_select: bool,
}

pub const EXPORT_SCENARIO_TEMPLATES: &[ScenarioTemplate] = &[
    ScenarioTemplate { id: "standalone_minimal", label: "纯自建极简包", format: "standalone_yaml", standalone_layout: "minimal", landing_access_mode: "direct", default_outbound_mode: "landing", allow_group_airport_select: false },
    ScenarioTemplate { id: "standalone_dual_landing", label: "纯自建双落地分流包", format: "standalone_yaml", standalone_layout: "dual_landing", landing_access_mode: "direct", default_outbound_mode: "landing", allow_group_airport_select: false },
    ScenarioTemplate { id: "hybrid_dual_direct", label: "双直连家宽 + 机场分流主力版", format: "all_platform_yaml", standalone_layout: "standard", landing_access_mode: "direct_with_chain_backup", default_outbound_mode: "airport", allow_group_airport_select: true },
    ScenarioTemplate { id: "hybrid_8020", label: "80/20 机场 + 自建主力版 (.js)", format: "bettbox_js", standalone_layout: "standard", landing_access_mode: "chained", default_outbound_mode: "airport", allow_group_airport_select: false },
];

pub fn resolve_mrs_mirror(id: &str) -> &'static str {
    MRS_MIRRORS
        .iter()
        .find(|(k, _, _)| *k == id)
        .map(|(_, _, u)| *u)
        .unwrap_or(MRS_MIRRORS[0].2)
}

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\""))
}

fn is_valid_ip(host: &str) -> bool {
    host.trim().parse::<std::net::IpAddr>().is_ok()
}

fn normalize_domain_lines(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for line in raw.lines().flat_map(|l| l.split(',')) {
        let d = line.trim().trim_start_matches('.').to_ascii_lowercase();
        if d.contains('.') && !d.contains(' ') && seen.insert(d.clone()) {
            out.push(d);
        }
    }
    out
}

/// 将单节点上下文构建为标准 Mihomo Proxy 对象（唯一真源）
pub fn build_proxy_object(ctx: &ExportNodeCtx, display_name: &str, dialer: Option<&str>) -> Value {
    let proto = ctx.proto.trim().to_ascii_lowercase();
    let mut obj = Map::new();
    obj.insert("name".into(), json!(display_name));
    let server = if proto == "vmess" && ctx.transport == "ws" && !ctx.sni.is_empty() {
        ctx.sni.as_str()
    } else {
        ctx.host.as_str()
    };
    obj.insert("server".into(), json!(server));
    obj.insert("port".into(), json!(ctx.port));
    obj.insert("udp".into(), json!(true));
    obj.insert("ip-version".into(), json!("ipv4-prefer"));

    let sni = if ctx.sni.is_empty() { DEFAULT_SNI } else { ctx.sni.as_str() };
    let cred = if !ctx.credential.is_empty() { &ctx.credential } else { &ctx.password };

    match proto.as_str() {
        "vless" => {
            obj.insert("type".into(), json!("vless"));
            obj.insert("uuid".into(), json!(cred));
            obj.insert("tls".into(), json!(true));
            if !ctx.flow.trim().is_empty() {
                obj.insert("flow".into(), json!(ctx.flow.trim()));
            }
            obj.insert("servername".into(), json!(sni));
            obj.insert("client-fingerprint".into(), json!("chrome"));
            if !ctx.public_key.is_empty() || !ctx.short_id.is_empty() {
                obj.insert("reality-opts".into(), json!({
                    "public-key": ctx.public_key,
                    "short-id": ctx.short_id,
                }));
            }
        }
        "vmess" => {
            obj.insert("type".into(), json!("vmess"));
            obj.insert("uuid".into(), json!(cred));
            obj.insert("alterId".into(), json!(0));
            obj.insert("cipher".into(), json!("auto"));
            obj.insert("tls".into(), json!(true));
            obj.insert("servername".into(), json!(sni));
            if ctx.transport == "ws" || !ctx.ws_path.is_empty() {
                obj.insert("network".into(), json!("ws"));
                obj.insert("ws-opts".into(), json!({
                    "path": if ctx.ws_path.is_empty() { "/" } else { &ctx.ws_path },
                    "headers": { "Host": if ctx.ws_host.is_empty() { sni } else { &ctx.ws_host } },
                }));
            }
        }
        "trojan" => {
            obj.insert("type".into(), json!("trojan"));
            obj.insert("password".into(), json!(cred));
            obj.insert("sni".into(), json!(sni));
        }
        "shadowsocks" | "ss" => {
            obj.insert("type".into(), json!("ss"));
            obj.insert("cipher".into(), json!(if ctx.method.is_empty() { SS2022_DEFAULT_METHOD } else { &ctx.method }));
            obj.insert("password".into(), json!(cred));
        }
        "hysteria2" => {
            obj.insert("type".into(), json!("hysteria2"));
            obj.insert("password".into(), json!(cred));
            obj.insert("sni".into(), json!(sni));
        }
        "tuic" => {
            obj.insert("type".into(), json!("tuic"));
            obj.insert("uuid".into(), json!(cred));
            obj.insert("password".into(), json!(ctx.password));
            obj.insert("sni".into(), json!(sni));
            obj.insert("congestion-controller".into(), json!("bbr"));
            obj.insert("udp-relay-mode".into(), json!("native"));
            obj.insert("alpn".into(), json!(["h3"]));
        }
        "anytls" => {
            obj.insert("type".into(), json!("anytls"));
            obj.insert("password".into(), json!(cred));
            obj.insert("sni".into(), json!(sni));
            obj.insert("client-fingerprint".into(), json!("chrome"));
        }
        "socks" | "socks5" | "mixed" => {
            obj.insert("type".into(), json!("socks5"));
            if !ctx.username.is_empty() {
                obj.insert("username".into(), json!(ctx.username));
            }
            if !cred.is_empty() {
                obj.insert("password".into(), json!(cred));
            }
        }
        "http" => {
            obj.insert("type".into(), json!("http"));
            if !ctx.username.is_empty() {
                obj.insert("username".into(), json!(ctx.username));
            }
            if !cred.is_empty() {
                obj.insert("password".into(), json!(cred));
            }
        }
        "wireguard" => {
            obj.insert("type".into(), json!("wireguard"));
            obj.insert("private-key".into(), json!(cred));
            obj.insert("public-key".into(), json!(ctx.public_key));
            obj.insert("ip".into(), json!(if ctx.client_ip.is_empty() { DEFAULT_WG_CLIENT_IP } else { &ctx.client_ip }));
        }
        _ => {
            obj.insert("type".into(), json!(proto));
        }
    }

    if let Some(dp) = dialer.filter(|s| !s.is_empty()) {
        obj.insert("dialer-proxy".into(), json!(dp));
    }
    Value::Object(obj)
}

fn render_yaml_value(val: &Value, indent: usize) -> String {
    let pad = " ".repeat(indent);
    match val {
        Value::Object(map) => {
            let mut out = String::new();
            for (k, v) in map {
                match v {
                    Value::Object(_) | Value::Array(_) => {
                        let _ = writeln!(out, "{pad}{k}:");
                        out.push_str(&render_yaml_value(v, indent + 2));
                    }
                    Value::String(s) => {
                        let _ = writeln!(out, "{pad}{k}: {}", json_str(s));
                    }
                    _ => {
                        let _ = writeln!(out, "{pad}{k}: {v}");
                    }
                }
            }
            out
        }
        Value::Array(arr) => {
            let mut out = String::new();
            for item in arr {
                match item {
                    Value::String(s) => {
                        let _ = writeln!(out, "{pad}- {}", json_str(s));
                    }
                    _ => {
                        let _ = writeln!(out, "{pad}- {item}");
                    }
                }
            }
            out
        }
        Value::String(s) => format!("{pad}{}\n", json_str(s)),
        _ => format!("{pad}{val}\n"),
    }
}

fn render_proxy_yaml_block(proxy: &Value) -> String {
    let Some(map) = proxy.as_object() else {
        return String::new();
    };
    let mut out = String::new();
    let order = [
        "name", "type", "server", "port", "uuid", "password", "cipher", "username",
        "tls", "flow", "servername", "sni", "client-fingerprint", "network", "alterId",
        "congestion-controller", "udp-relay-mode", "alpn", "udp", "ip-version", "dialer-proxy",
    ];
    let mut emitted = HashSet::new();
    let mut first = true;
    let mut write_kv = |k: &str, v: &Value| {
        let prefix = if first { "  - " } else { "    " };
        first = false;
        match v {
            Value::Object(_) | Value::Array(_) => {
                let _ = writeln!(out, "{prefix}{k}:");
                out.push_str(&render_yaml_value(v, 6));
            }
            Value::String(s) => {
                let _ = writeln!(out, "{prefix}{k}: {}", json_str(s));
            }
            _ => {
                let _ = writeln!(out, "{prefix}{k}: {v}");
            }
        }
    };
    for &k in &order {
        if let Some(v) = map.get(k) {
            emitted.insert(k);
            write_kv(k, v);
        }
    }
    for (k, v) in map {
        if !emitted.contains(k.as_str()) {
            write_kv(k, v);
        }
    }
    out.trim_end().to_string()
}

pub fn render_single_proxy_yaml(ctx: &ExportNodeCtx) -> String {
    let name = if !ctx.landing_name.is_empty() {
        ctx.landing_name.as_str()
    } else if !ctx.node_name.is_empty() {
        ctx.node_name.as_str()
    } else {
        "Node"
    };
    let dialer = if ctx.direct_landing {
        None
    } else if !ctx.dialer_proxy.is_empty() {
        Some(ctx.dialer_proxy.as_str())
    } else {
        None
    };
    let obj = build_proxy_object(ctx, name, dialer);
    render_proxy_yaml_block(&obj)
}

fn rule_match_key(rule: &str) -> String {
    let t = rule.trim();
    if t.is_empty() {
        return String::new();
    }
    if t.to_ascii_uppercase().starts_with("MATCH,") {
        return "MATCH".to_string();
    }
    let parts: Vec<&str> = t.split(',').collect();
    let kind = parts[0].to_ascii_uppercase();
    if matches!(kind.as_str(), "AND" | "OR" | "NOT") {
        if let Some(pos) = t.rfind(',') {
            return t[..pos].to_string();
        }
        return t.to_string();
    }
    if parts.len() >= 2 {
        format!("{kind},{}", parts[1])
    } else {
        t.to_string()
    }
}

fn dedupe_rules(rules: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(rules.len());
    for r in rules {
        let k = rule_match_key(&r);
        if !k.is_empty() && seen.insert(k) {
            out.push(r);
        }
    }
    out
}

fn shared_compatibility_rules() -> Vec<String> {
    let mut out: Vec<String> = EXPORT_ANTI_LOCATION_DOMAINS
        .iter()
        .map(|d| format!("DOMAIN-SUFFIX,{d},REJECT"))
        .collect();
    for d in ["stun.miwifi.com", "stun.qq.com", "stun.chat.bilibili.com", "stun.hitv.com", "stun.cdnbye.com"] {
        out.push(format!("DOMAIN-SUFFIX,{d},REJECT"));
    }
    for d in ["stun.l.google.com", "stun.cloudflare.com", "global.stun.twilio.com", "stun.stunprotocol.org", "stun.nextcloud.com", "stun.sipgate.net"] {
        out.push(format!("DOMAIN-SUFFIX,{d},落地出口"));
    }
    out
}

fn shared_service_rules(exit_group: &str, ai_group: &str) -> Vec<String> {
    let exit_domains = [
        "ipinfo.io", "ippure.com", "ipure.dev", "scamalytics.com", "ipqualityscore.com",
        "browserleaks.com", "ipleak.net", "whoer.net", "ip.net.coffee", "ip.sb", "ip.skk.moe",
        "ping0.cc", "accounts.google.com", "apis.google.com", "oauth2.googleapis.com",
        "challenges.cloudflare.com",
    ];
    let ai_domains = [
        "aicode.googleapis.com", "generativelanguage.googleapis.com", "aistudio.google.com",
        "makersuite.google.com", "alkalimakersuite-pa.clients6.google.com", "ai.google.dev",
        "deepmind.com", "deepmind.google", "notebooklm.google.com", "labs.google",
        "jules.google.com", "antigravity.google", "gemini.google.com",
        "cloudcode-pa.googleapis.com", "daily-cloudcode-pa.googleapis.com", "aiplatform.googleapis.com",
        "openai.com", "chatgpt.com", "oaistatic.com", "oaiusercontent.com", "sora.com",
        "livekit.cloud", "ai.com", "anthropic.com", "claude.ai", "claude.com",
        "claudeusercontent.com", "clau.de", "x.ai", "grok.com", "perplexity.ai",
        "cursor.sh", "cursor.com",
    ];
    let mut out = Vec::with_capacity(exit_domains.len() + ai_domains.len());
    for d in exit_domains {
        out.push(format!("DOMAIN-SUFFIX,{d},{exit_group}"));
    }
    for d in ai_domains {
        out.push(format!("DOMAIN-SUFFIX,{d},{ai_group}"));
    }
    out
}

fn build_tail_rules(include_cn_fallback: bool, proxy_target: &str, match_target: &str) -> Vec<String> {
    let mut out = vec![
        "DOMAIN-SUFFIX,zoom.com.cn,DIRECT".to_string(),
        "DOMAIN-SUFFIX,amazon.cn,DIRECT".to_string(),
        "DOMAIN-SUFFIX,amazonaws.com.cn,DIRECT".to_string(),
        "RULE-SET,apple_domain,DIRECT".to_string(),
        "RULE-SET,microsoft_domain,DIRECT".to_string(),
    ];
    if include_cn_fallback {
        for d in CORE_CN_FALLBACK_DOMAINS {
            out.push(format!("DOMAIN-SUFFIX,{d},DIRECT"));
        }
    }
    out.push(format!("RULE-SET,proxy_domain,{proxy_target}"));
    out.push("RULE-SET,cn_domain,DIRECT".to_string());
    out.push("RULE-SET,cn_ip,DIRECT".to_string());
    out.push(format!("MATCH,{match_target}"));
    out
}

fn render_dns_and_sniffer_yaml() -> String {
    let mut out = String::new();
    out.push_str("ipv6: false\n\n");
    out.push_str("dns:\n  enable: true\n  ipv6: false\n  enhanced-mode: fake-ip\n");
    out.push_str("  fake-ip-range: 198.18.0.1/16\n  fake-ip-filter-mode: blacklist\n");
    out.push_str("  fake-ip-filter:\n    - \"rule-set:private_domain\"\n    - \"rule-set:cn_domain\"\n    - \"*.cn\"\n    - \"+.cn\"\n");
    for d in EXPORT_CN_EXTRA_DIRECT_DOMAINS {
        let _ = writeln!(out, "    - \"+.{d}\"");
    }
    out.push_str("    - \"+.lan\"\n    - \"+.local\"\n    - \"localhost.ptlogin2.qq.com\"\n");
    out.push_str("  default-nameserver:\n");
    for ip in EXPORT_DNS_BOOTSTRAP {
        let _ = writeln!(out, "    - {ip}");
    }
    out.push_str("  direct-nameserver:\n");
    for ep in EXPORT_DNS_DOMESTIC {
        let _ = writeln!(out, "    - {ep}");
    }
    out.push_str("  nameserver:\n");
    for ep in EXPORT_DNS_OVERSEAS {
        let _ = writeln!(out, "    - {ep}");
    }
    out.push_str("  nameserver-policy:\n");
    out.push_str("    \"rule-set:cn_domain,private_domain\":\n");
    for ep in EXPORT_DNS_DOMESTIC {
        let _ = writeln!(out, "      - {ep}");
    }
    let extra_keys: String = EXPORT_CN_EXTRA_DIRECT_DOMAINS
        .iter()
        .map(|d| format!("+.{d}"))
        .collect::<Vec<_>>()
        .join(",");
    let _ = writeln!(out, "    \"{extra_keys}\":");
    for ep in EXPORT_DNS_DOMESTIC {
        let _ = writeln!(out, "      - {ep}");
    }
    out.push_str("\nsniffer:\n  enable: true\n  parse-pure-ip: true\n  override-destination: true\n");
    out.push_str("  sniff:\n    HTTP:\n      ports: [80, 8080-8880]\n    TLS:\n      ports: [443, 8443]\n    QUIC:\n      ports: [443, 8443]\n");
    out.push_str("  skip-dst-address:\n");
    for cidr in EXPORT_SNIFFER_SKIP_CIDRS {
        let _ = writeln!(out, "    - {cidr}");
    }
    out
}

fn render_rule_provider(key: &str, sub_path: &str, behavior: &str, mirror: &str) -> String {
    format!(
        "  {key}:\n    type: http\n    behavior: {behavior}\n    format: mrs\n    url: {}\n    path: ./ruleset/{key}.mrs\n    interval: 86400",
        json_str(&format!("{mirror}/{sub_path}"))
    )
}

fn collect_proxies(ctxs: &[ExportNodeCtx], opts: &ExportOptions, is_standalone: bool) -> (Vec<Value>, Vec<Value>, Vec<String>, Vec<String>) {
    let mut front_proxies = Vec::new();
    let mut direct_ips = Vec::new();
    let mut seen_ip = HashSet::new();
    let mut used_names = HashSet::new();

    let mut unique_name = |base: String| -> String {
        if used_names.insert(base.clone()) {
            return base;
        }
        for i in 2..999 {
            let c = format!("{base}-{i}");
            if used_names.insert(c.clone()) {
                return c;
            }
        }
        base
    };

    for f in &opts.front_ctxs {
        let name = unique_name(format!("前置-{}", if f.node_name.is_empty() { "Node" } else { &f.node_name }));
        front_proxies.push(build_proxy_object(f, &name, None));
        if is_valid_ip(&f.host) && seen_ip.insert(f.host.clone()) {
            direct_ips.push(f.host.clone());
        }
    }

    let mut landing_proxies = Vec::new();
    let mut managed_ips = Vec::new();
    let has_front = !front_proxies.is_empty();
    let mode = opts.landing_access_mode.as_str();

    for l in ctxs {
        let base_label = if !l.landing_name.is_empty() {
            l.landing_name.clone()
        } else if !l.node_name.is_empty() {
            l.node_name.clone()
        } else {
            "Node".to_string()
        };
        if is_standalone {
            let dialer = if has_front { Some("前置代理") } else { None };
            let suffix = if has_front { "(链式)" } else { "(直连)" };
            let name = unique_name(format!("落地-{base_label}{suffix}"));
            landing_proxies.push(build_proxy_object(l, &name, dialer));
        } else if mode == "direct" {
            let name = unique_name(format!("落地-{base_label}(直连)"));
            landing_proxies.push(build_proxy_object(l, &name, None));
        } else if mode == "direct_with_chain_backup" {
            let name_d = unique_name(format!("落地-{base_label}(直连)"));
            landing_proxies.push(build_proxy_object(l, &name_d, None));
            let name_c = unique_name(format!("落地-{base_label}(链式)"));
            landing_proxies.push(build_proxy_object(l, &name_c, Some(DEFAULT_DIALER_PROXY)));
        } else {
            let name = unique_name(format!("落地-{base_label}(链式)"));
            landing_proxies.push(build_proxy_object(l, &name, Some("前置代理")));
        }
        if is_valid_ip(&l.host) && seen_ip.insert(l.host.clone()) {
            managed_ips.push(l.host.clone());
        }
    }
    if opts.include_ops_channel && opts.include_all_managed_ips {
        for ip in &opts.extra_managed_ips {
            if is_valid_ip(ip) && seen_ip.insert(ip.clone()) {
                managed_ips.push(ip.clone());
            }
        }
    }
    (front_proxies, landing_proxies, direct_ips, managed_ips)
}

/// 1. 生成全平台单文件离线配置（含机场订阅 + 可选直连前置 + 链式/直连落地）
pub fn build_all_platform_yaml(ctxs: &[ExportNodeCtx], opts: &ExportOptions) -> String {
    let (front_list, landing_list, direct_ips, managed_ips) = collect_proxies(ctxs, opts, false);
    let mirror = resolve_mrs_mirror(&opts.mrs_mirror_id);
    let test_url = if opts.test_url.trim().is_empty() { MIHOMO_DELAY_TEST_URL } else { opts.test_url.trim() };
    let front_url = if opts.front_sub_url.trim().is_empty() { "REPLACE_WITH_FRONT_AIRPORT_SUB_URL" } else { opts.front_sub_url.trim() };
    let emit_ops = opts.include_ops_channel && !managed_ips.is_empty();
    let ops_target = if emit_ops { "🔧 运维通道" } else { "前置代理" };

    let mut exclude_parts = Vec::new();
    if opts.exclude_high_mult {
        exclude_parts.push(HIGH_MULT_RE2.to_string());
    }
    if !opts.custom_exclude.trim().is_empty() {
        exclude_parts.push(opts.custom_exclude.trim().to_string());
    }
    let exclude_filter = if exclude_parts.is_empty() { String::new() } else { format!("(?i)(?:{})", exclude_parts.join("|")) };

    let direct_landings: Vec<String> = landing_list
        .iter()
        .filter(|p| p.get("dialer-proxy").is_none())
        .filter_map(|p| p.get("name").and_then(Value::as_str).map(String::from))
        .collect();
    let has_direct_fb = direct_landings.len() >= 2;
    let landing_names: Vec<String> = landing_list.iter().filter_map(|p| p.get("name").and_then(Value::as_str).map(String::from)).collect();
    let front_names: Vec<String> = front_list.iter().filter_map(|p| p.get("name").and_then(Value::as_str).map(String::from)).collect();

    let mut rules = Vec::new();
    for ip in &direct_ips {
        rules.push(format!("IP-CIDR,{ip}/32,DIRECT,no-resolve"));
    }
    for ip in &managed_ips {
        rules.push(format!("IP-CIDR,{ip}/32,{ops_target},no-resolve"));
    }
    rules.push("RULE-SET,private_domain,DIRECT".into());
    rules.push("RULE-SET,private_ip,DIRECT,no-resolve".into());
    for d in normalize_domain_lines(&opts.custom_reject_domains) {
        rules.push(format!("DOMAIN-SUFFIX,{d},REJECT"));
    }
    for d in normalize_domain_lines(&opts.custom_direct_domains) {
        rules.push(format!("DOMAIN-SUFFIX,{d},DIRECT"));
    }
    for d in normalize_domain_lines(&opts.custom_exit_domains) {
        rules.push(format!("DOMAIN-SUFFIX,{d},落地出口"));
    }
    rules.extend(shared_compatibility_rules());
    rules.push(EXPORT_QUIC_BLOCK_RULE.into());
    for r in &opts.app_routes {
        let target = if r.target_mode == "airport" { "🚀 机场直出" } else if r.target_mode == "direct" { "DIRECT" } else { "落地出口" };
        for p in &r.processes { rules.push(format!("PROCESS-NAME,{p},{target}")); }
        for k in &r.keywords { rules.push(format!("DOMAIN-KEYWORD,{k},{target}")); }
        for d in &r.domains { rules.push(format!("DOMAIN-SUFFIX,{d},{target}")); }
    }
    rules.extend(shared_service_rules("落地出口", "🤖 AI 服务"));
    for (k, _) in EXPORT_AI_RULE_PROVIDERS {
        rules.push(format!("RULE-SET,{k},🤖 AI 服务"));
    }
    for d in ["googlevideo.com", "youtube.com", "youtu.be", "ytimg.com", "ggpht.com"] {
        rules.push(format!("DOMAIN-SUFFIX,{d},🎬 YouTube & 流媒体"));
    }
    rules.push("RULE-SET,youtube_domain,🎬 YouTube & 流媒体".into());
    rules.push("RULE-SET,netflix_domain,🎬 YouTube & 流媒体".into());
    rules.push("RULE-SET,google_domain,🔍 Google 服务".into());
    rules.push("RULE-SET,github_domain,💻 GitHub & 开发".into());
    rules.push("RULE-SET,telegram_domain,💬 Telegram & 社交".into());
    rules.push("RULE-SET,telegram_ip,💬 Telegram & 社交,no-resolve".into());
    rules.extend(build_tail_rules(opts.include_cn_fallback_direct, "🐟 漏网之鱼", "🐟 漏网之鱼"));
    let final_rules = dedupe_rules(rules);

    let mut out = String::with_capacity(16_384);
    out.push_str("# NodeDeck 纯 Rust 离线全平台配置\nmode: rule\nallow-lan: false\nlog-level: error\nunified-delay: true\ntcp-concurrent: true\nfind-process-mode: off\nkeep-alive-interval: 30\nkeep-alive-idle: 15\ngeodata-mode: false\ngeodata-loader: memconservative\n\nprofile:\n  store-selected: true\n  store-fake-ip: true\n\nproxies:\n");
    for p in front_list.iter().chain(landing_list.iter()) {
        out.push_str(&render_proxy_yaml_block(p));
        out.push_str("\n\n");
    }
    let _ = writeln!(out, "proxy-providers:\n  front_airport:\n    type: http\n    url: {}\n    path: ./proxies/front_airport.yaml\n    interval: 86400\n    proxy: DIRECT\n    header:\n      User-Agent:\n        - \"clash.meta/v1.19.34\"\n    exclude-filter: {}\n    override:\n      ip-version: ipv4-prefer\n    health-check:\n      enable: true\n      url: {}\n      interval: 600\n      lazy: true\n", json_str(front_url), json_str(&format!("(?i)(?:{INFO_FILTER_RE2})")), json_str(test_url));

    out.push_str("proxy-groups:\n  - name: \"前置代理\"\n    type: select\n    proxies:\n");
    for n in &front_names { let _ = writeln!(out, "      - {}", json_str(n)); }
    out.push_str("      - \"🛡️ 前置稳定\"\n      - \"⚡ 前置测速\"\n    use:\n      - front_airport\n\n");

    let apac_line = if opts.prefer_apac { format!("\n    filter: {}", json_str(EXPORT_APAC_FILTER_RE2)) } else { String::new() };
    let excl_line = if !exclude_filter.is_empty() { format!("\n    exclude-filter: {}", json_str(&exclude_filter)) } else { String::new() };
    let _ = writeln!(out, "  - name: \"🛡️ 前置稳定\"\n    type: fallback\n    url: {}\n    interval: {EXPORT_FALLBACK_INTERVAL_SEC}\n    timeout: {EXPORT_FALLBACK_TIMEOUT_MS}\n    lazy: true\n    use:\n      - front_airport{apac_line}{excl_line}\n", json_str(test_url));
    let _ = writeln!(out, "  - name: \"⚡ 前置测速\"\n    type: url-test\n    url: {}\n    interval: 300\n    tolerance: 80\n    lazy: true\n    use:\n      - front_airport{apac_line}{excl_line}\n", json_str(test_url));

    if has_direct_fb {
        out.push_str("  - name: \"🛡️ 家宽自动切换\"\n    type: fallback\n    proxies:\n");
        for n in &direct_landings { let _ = writeln!(out, "      - {}", json_str(n)); }
        let _ = writeln!(out, "    url: {}\n    interval: {EXPORT_FALLBACK_INTERVAL_SEC}\n    timeout: {EXPORT_FALLBACK_TIMEOUT_MS}\n    lazy: true\n", json_str(test_url));
    }

    out.push_str("  - name: \"落地出口\"\n    type: select\n    proxies:\n");
    if has_direct_fb { out.push_str("      - \"🛡️ 家宽自动切换\"\n"); }
    if landing_names.is_empty() { out.push_str("      - \"前置代理\"\n"); }
    for n in &landing_names { let _ = writeln!(out, "      - {}", json_str(n)); }
    out.push('\n');

    if emit_ops {
        out.push_str("  - name: \"🔧 运维通道\"\n    type: select\n    proxies:\n      - DIRECT\n      - \"前置代理\"\n\n");
    }

    let gen_order = if opts.default_outbound_mode == "airport" {
        ["🚀 机场直出", "落地出口", "前置代理", "DIRECT"]
    } else {
        ["落地出口", "🚀 机场直出", "前置代理", "DIRECT"]
    };
    let use_airport = if opts.allow_group_airport_select { "    use:\n      - front_airport\n" } else { "" };

    for (gname, proxies) in [
        ("🤖 AI 服务", &["落地出口", "🚀 机场直出", "前置代理"][..]),
        ("🔍 Google 服务", &["落地出口", "🚀 机场直出", "前置代理"][..]),
        ("🎬 YouTube & 流媒体", &gen_order[..]),
        ("💬 Telegram & 社交", &gen_order[..]),
        ("💻 GitHub & 开发", &gen_order[..]),
        ("🐟 漏网之鱼", &gen_order[..]),
    ] {
        let _ = writeln!(out, "  - name: {}\n    type: select\n    proxies:", json_str(gname));
        for p in proxies {
            if *p == "DIRECT" { out.push_str("      - DIRECT\n"); } else { let _ = writeln!(out, "      - {}", json_str(p)); }
        }
        out.push_str(use_airport);
        out.push('\n');
    }
    out.push_str("  - name: \"🚀 机场直出\"\n    type: select\n    proxies:\n      - \"🛡️ 前置稳定\"\n      - \"⚡ 前置测速\"\n      - \"落地出口\"\n      - DIRECT\n    use:\n      - front_airport\n\n");

    out.push_str("rule-providers:\n");
    let mut providers: Vec<(&str, &str, &str)> = vec![
        ("private_domain", "geosite/private.mrs", "domain"),
        ("private_ip", "geoip/private.mrs", "ipcidr"),
    ];
    for (k, p) in EXPORT_AI_RULE_PROVIDERS { providers.push((k, p, "domain")); }
    providers.extend([
        ("google_domain", "geosite/google.mrs", "domain"),
        ("youtube_domain", "geosite/youtube.mrs", "domain"),
        ("netflix_domain", "geosite/netflix.mrs", "domain"),
        ("github_domain", "geosite/github.mrs", "domain"),
        ("telegram_domain", "geosite/telegram.mrs", "domain"),
        ("telegram_ip", "geoip/telegram.mrs", "ipcidr"),
        ("apple_domain", "geosite/apple.mrs", "domain"),
        ("microsoft_domain", "geosite/microsoft.mrs", "domain"),
        ("proxy_domain", "geosite/geolocation-!cn.mrs", "domain"),
        ("cn_domain", "geosite/cn.mrs", "domain"),
        ("cn_ip", "geoip/cn.mrs", "ipcidr"),
    ]);
    for (k, p, b) in providers {
        out.push_str(&render_rule_provider(k, p, b, mirror));
        out.push('\n');
    }

    out.push_str("\nrules:\n");
    for r in &final_rules {
        let _ = writeln!(out, "  - {}", json_str(r));
    }
    out.push('\n');
    out.push_str(&render_dns_and_sniffer_yaml());
    out
}

/// 2. 生成纯自建无订阅独立配置（minimal / standard / dual_landing）
pub fn build_standalone_yaml(ctxs: &[ExportNodeCtx], opts: &ExportOptions) -> String {
    let (front_list, landing_list, direct_ips, managed_ips) = collect_proxies(ctxs, opts, true);
    let mirror = resolve_mrs_mirror(&opts.mrs_mirror_id);
    let test_url = if opts.test_url.trim().is_empty() { MIHOMO_DELAY_TEST_URL } else { opts.test_url.trim() };
    let minimal = opts.standalone_layout == "minimal";
    let has_front = !front_list.is_empty();
    let emit_ops = opts.include_ops_channel && !managed_ips.is_empty();
    let ops_target = if emit_ops { "🔧 运维通道" } else if has_front { "前置代理" } else { "DIRECT" };

    let front_names: Vec<String> = front_list.iter().filter_map(|p| p.get("name").and_then(Value::as_str).map(String::from)).collect();
    let landing_names: Vec<String> = landing_list.iter().filter_map(|p| p.get("name").and_then(Value::as_str).map(String::from)).collect();
    let dual = opts.standalone_layout == "dual_landing" && landing_names.len() >= 2;
    let has_direct_fb = !has_front && !dual && landing_names.len() >= 2;

    let ai_target = if minimal { "落地出口" } else { "🤖 AI 服务" };
    let gen_target = if minimal { "落地出口" } else { "🌐 日常代理" };
    let match_target = if minimal { "落地出口" } else { "🐟 漏网之鱼" };

    let mut rules = Vec::new();
    for ip in &direct_ips { rules.push(format!("IP-CIDR,{ip}/32,DIRECT,no-resolve")); }
    for ip in &managed_ips { rules.push(format!("IP-CIDR,{ip}/32,{ops_target},no-resolve")); }
    rules.push("RULE-SET,private_domain,DIRECT".into());
    rules.push("RULE-SET,private_ip,DIRECT,no-resolve".into());
    for d in normalize_domain_lines(&opts.custom_reject_domains) { rules.push(format!("DOMAIN-SUFFIX,{d},REJECT")); }
    for d in normalize_domain_lines(&opts.custom_direct_domains) { rules.push(format!("DOMAIN-SUFFIX,{d},DIRECT")); }
    for d in normalize_domain_lines(&opts.custom_exit_domains) { rules.push(format!("DOMAIN-SUFFIX,{d},落地出口")); }
    rules.extend(shared_compatibility_rules());
    rules.push(EXPORT_QUIC_BLOCK_RULE.into());
    rules.extend(shared_service_rules("落地出口", ai_target));
    for (k, _) in EXPORT_AI_RULE_PROVIDERS { rules.push(format!("RULE-SET,{k},{ai_target}")); }
    if !minimal {
        rules.push("RULE-SET,google_domain,🔍 Google 服务".into());
        rules.push(format!("RULE-SET,youtube_domain,{gen_target}"));
        rules.push(format!("RULE-SET,github_domain,{gen_target}"));
        rules.push(format!("RULE-SET,telegram_domain,{gen_target}"));
        rules.push(format!("RULE-SET,telegram_ip,{gen_target},no-resolve"));
    }
    rules.extend(build_tail_rules(opts.include_cn_fallback_direct, gen_target, match_target));
    let final_rules = dedupe_rules(rules);

    let mut out = String::with_capacity(12_288);
    let _ = writeln!(out, "# NodeDeck 纯自建无订阅配置 · {}\nmode: rule\nallow-lan: false\nlog-level: warning\nunified-delay: true\ntcp-concurrent: true\nfind-process-mode: off\nkeep-alive-interval: 30\nkeep-alive-idle: 15\ngeodata-mode: false\ngeodata-loader: memconservative\n\nprofile:\n  store-selected: true\n  store-fake-ip: true\n\nproxies:", opts.standalone_layout);
    for p in front_list.iter().chain(landing_list.iter()) {
        out.push_str(&render_proxy_yaml_block(p));
        out.push_str("\n\n");
    }

    out.push_str("proxy-groups:\n");
    if has_front {
        if front_names.len() >= 2 {
            out.push_str("  - name: \"🛡️ 自建前置自动切换\"\n    type: fallback\n    proxies:\n");
            for n in &front_names { let _ = writeln!(out, "      - {}", json_str(n)); }
            let _ = writeln!(out, "    url: {}\n    interval: {EXPORT_FALLBACK_INTERVAL_SEC}\n    timeout: {EXPORT_FALLBACK_TIMEOUT_MS}\n    lazy: true\n", json_str(test_url));
        }
        out.push_str("  - name: \"前置代理\"\n    type: select\n    proxies:\n");
        if front_names.len() >= 2 { out.push_str("      - \"🛡️ 自建前置自动切换\"\n"); }
        for n in &front_names { let _ = writeln!(out, "      - {}", json_str(n)); }
        out.push('\n');
    }
    if has_direct_fb {
        out.push_str("  - name: \"🛡️ 家宽自动切换\"\n    type: fallback\n    proxies:\n");
        for n in &landing_names { let _ = writeln!(out, "      - {}", json_str(n)); }
        let _ = writeln!(out, "    url: {}\n    interval: {EXPORT_FALLBACK_INTERVAL_SEC}\n    timeout: {EXPORT_FALLBACK_TIMEOUT_MS}\n    lazy: true\n", json_str(test_url));
    }
    out.push_str("  - name: \"落地出口\"\n    type: select\n    proxies:\n");
    if has_direct_fb { out.push_str("      - \"🛡️ 家宽自动切换\"\n"); }
    if landing_names.is_empty() {
        out.push_str(if has_front { "      - \"前置代理\"\n" } else { "      - DIRECT\n" });
    }
    for n in &landing_names { let _ = writeln!(out, "      - {}", json_str(n)); }
    out.push('\n');

    if !minimal {
        let fb = if has_front { "\"前置代理\"" } else { "DIRECT" };
        let _ = writeln!(out, "  - name: \"🤖 AI 服务\"\n    type: select\n    proxies:\n      - \"落地出口\"\n      - {fb}\n");
        let _ = writeln!(out, "  - name: \"🔍 Google 服务\"\n    type: select\n    proxies:\n      - \"落地出口\"\n      - {fb}\n");
        let _ = writeln!(out, "  - name: \"🌐 日常代理\"\n    type: select\n    proxies:");
        if dual { let _ = writeln!(out, "      - {}", json_str(&landing_names[1])); }
        let _ = writeln!(out, "      - \"落地出口\"\n      - {fb}\n");
        let _ = writeln!(out, "  - name: \"🐟 漏网之鱼\"\n    type: select\n    proxies:\n      - \"🌐 日常代理\"\n      - \"落地出口\"\n      - {fb}\n");
    }
    if emit_ops {
        let alt = if has_front { "\"前置代理\"" } else { "\"落地出口\"" };
        let _ = writeln!(out, "  - name: \"🔧 运维通道\"\n    type: select\n    proxies:\n      - DIRECT\n      - {alt}\n");
    }

    out.push_str("rule-providers:\n");
    let mut providers: Vec<(&str, &str, &str)> = vec![
        ("private_domain", "geosite/private.mrs", "domain"),
        ("private_ip", "geoip/private.mrs", "ipcidr"),
    ];
    for (k, p) in EXPORT_AI_RULE_PROVIDERS { providers.push((k, p, "domain")); }
    providers.extend([
        ("apple_domain", "geosite/apple.mrs", "domain"),
        ("microsoft_domain", "geosite/microsoft.mrs", "domain"),
        ("proxy_domain", "geosite/geolocation-!cn.mrs", "domain"),
        ("cn_domain", "geosite/cn.mrs", "domain"),
        ("cn_ip", "geoip/cn.mrs", "ipcidr"),
    ]);
    if !minimal {
        providers.extend([
            ("google_domain", "geosite/google.mrs", "domain"),
            ("youtube_domain", "geosite/youtube.mrs", "domain"),
            ("github_domain", "geosite/github.mrs", "domain"),
            ("telegram_domain", "geosite/telegram.mrs", "domain"),
            ("telegram_ip", "geoip/telegram.mrs", "ipcidr"),
        ]);
    }
    for (k, p, b) in providers {
        out.push_str(&render_rule_provider(k, p, b, mirror));
        out.push('\n');
    }
    out.push_str("\nrules:\n");
    for r in &final_rules { let _ = writeln!(out, "  - {}", json_str(r)); }
    out.push('\n');
    out.push_str(&render_dns_and_sniffer_yaml());
    out
}

/// 3. 生成 Bettbox / Clash Verge Rev 万能覆写脚本 (.js)
pub fn build_bettbox_universal_js(ctxs: &[ExportNodeCtx], opts: &ExportOptions) -> String {
    let (front_list, landing_list, direct_ips, managed_ips) = collect_proxies(ctxs, opts, false);
    let mirror = resolve_mrs_mirror(&opts.mrs_mirror_id);
    let test_url = if opts.test_url.trim().is_empty() { MIHOMO_DELAY_TEST_URL } else { opts.test_url.trim() };
    let member_cfg = json!({
        "directFrontIps": direct_ips,
        "managedServerIps": managed_ips,
        "frontNodes": front_list,
        "landingNodes": landing_list,
        "excludeHighMult": opts.exclude_high_mult,
        "customExclude": opts.custom_exclude,
        "defaultOutboundMode": opts.default_outbound_mode,
        "testUrl": test_url,
        "mrsMirror": mirror,
        "compatibilityRules": shared_compatibility_rules(),
        "serviceRules": shared_service_rules("落地出口", "🤖 AI 服务"),
        "quicBlockRule": EXPORT_QUIC_BLOCK_RULE,
        "cnFallbackDomains": if opts.include_cn_fallback_direct { CORE_CN_FALLBACK_DOMAINS } else { &[] },
        "extraDirectDomains": EXPORT_CN_EXTRA_DIRECT_DOMAINS,
        "snifferSkipCidrs": EXPORT_SNIFFER_SKIP_CIDRS,
    });
    format!(
        "// NodeDeck 万能覆写脚本（Bettbox / Clash Verge Rev / FlClash）\nconst MEMBER_CONFIG = {};\n\nfunction main(config) {{\n  config = config || {{}};\n  config.ipv6 = false;\n  config.dns = Object.assign({{}}, config.dns || {{}}, {{\n    enable: true, ipv6: false, \"enhanced-mode\": \"fake-ip\", \"fake-ip-filter-mode\": \"blacklist\",\n    \"fake-ip-filter\": [\"rule-set:private_domain\", \"rule-set:cn_domain\", \"*.cn\", \"+.cn\", ...MEMBER_CONFIG.extraDirectDomains.map((d) => \"+.\" + d), \"+.lan\", \"+.local\"],\n  }});\n  const existing = (config.proxies || []).filter((p) => p && p.name);\n  const injectNames = new Set([...MEMBER_CONFIG.frontNodes, ...MEMBER_CONFIG.landingNodes].map((p) => p.name));\n  config.proxies = [...MEMBER_CONFIG.frontNodes, ...MEMBER_CONFIG.landingNodes, ...existing.filter((p) => !injectNames.has(p.name))];\n  const airportNames = existing.filter((p) => !injectNames.has(p.name)).map((p) => p.name);\n  const frontNames = [...MEMBER_CONFIG.frontNodes.map((p) => p.name), ...airportNames];\n  const landingNames = MEMBER_CONFIG.landingNodes.map((p) => p.name);\n  config[\"proxy-groups\"] = [\n    {{ name: \"前置代理\", type: \"select\", proxies: frontNames.length ? frontNames : [\"DIRECT\"] }},\n    {{ name: \"落地出口\", type: \"select\", proxies: landingNames.length ? landingNames : [\"前置代理\"] }},\n    {{ name: \"🤖 AI 服务\", type: \"select\", proxies: [\"落地出口\", \"前置代理\"] }},\n    {{ name: \"🐟 漏网之鱼\", type: \"select\", proxies: MEMBER_CONFIG.defaultOutboundMode === \"airport\" ? [\"前置代理\", \"落地出口\", \"DIRECT\"] : [\"落地出口\", \"前置代理\", \"DIRECT\"] }},\n  ];\n  config.rules = [\n    ...MEMBER_CONFIG.directFrontIps.map((ip) => \"IP-CIDR,\" + ip + \"/32,DIRECT,no-resolve\"),\n    ...MEMBER_CONFIG.managedServerIps.map((ip) => \"IP-CIDR,\" + ip + \"/32,前置代理,no-resolve\"),\n    ...MEMBER_CONFIG.compatibilityRules,\n    MEMBER_CONFIG.quicBlockRule,\n    ...MEMBER_CONFIG.serviceRules,\n    ...MEMBER_CONFIG.cnFallbackDomains.map((d) => \"DOMAIN-SUFFIX,\" + d + \",DIRECT\"),\n    \"RULE-SET,cn_domain,DIRECT\",\n    \"RULE-SET,cn_ip,DIRECT\",\n    \"MATCH,🐟 漏网之鱼\",\n  ];\n  return config;\n}}\n",
        serde_json::to_string_pretty(&member_cfg).unwrap_or_default()
    )
}

/// 导出前草稿校验（正则合法性、Go RE2 禁前瞻、必填字段）
pub fn validate_export_draft(ctxs: &[ExportNodeCtx], opts: &ExportOptions) -> ExportValidation {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    if ctxs.is_empty() {
        errors.push("请至少选择 1 个节点后再生成配置".into());
    }
    if !opts.custom_exclude.trim().is_empty() {
        if opts.custom_exclude.contains("(?=") || opts.custom_exclude.contains("(?!") || opts.custom_exclude.contains("(?<=") || opts.custom_exclude.contains("(?<!") {
            errors.push("自定义排除正则包含 Go RE2 不支持的前瞻/后顾断言".into());
        } else if Regex::new(opts.custom_exclude.trim()).is_err() {
            errors.push("自定义排除正则表达式语法无效".into());
        }
    }
    if opts.format == "all_platform_yaml" && opts.front_sub_url.trim().is_empty() {
        warnings.push("未填写前置机场订阅链接，将生成占位模板".into());
    }
    for c in ctxs {
        if c.host.trim().is_empty() {
            warnings.push(format!("节点 {} 缺少服务器地址", c.node_name));
        }
        if c.proto == "vless" && c.public_key.trim().is_empty() {
            warnings.push(format!("VLESS 节点 {} 未填写 Reality 公钥", c.node_name));
        }
    }
    ExportValidation {
        ok: errors.is_empty(),
        errors,
        warnings,
        node_count: ctxs.len(),
    }
}

/// 生成成品结构自检护栏（拦截 Tab、双层 IPv6 泄漏、国内直连顺序倒置等）
pub fn lint_generated_export(content: &str, format: &str) -> ExportValidation {
    let mut errors = Vec::new();
    let warnings = Vec::new();
    if content.trim().is_empty() {
        errors.push("导出内容为空".into());
    }
    if format != "bettbox_js" {
        if content.contains('\t') {
            errors.push("YAML 包含非法 Tab 缩进".into());
        }
        if !content.contains("ipv6: false") {
            errors.push("缺少顶层/DNS 双层 ipv6: false 护栏".into());
        }
        if !content.contains("fake-ip-filter-mode: blacklist") {
            errors.push("缺少 fake-ip-filter-mode: blacklist".into());
        }
        if let (Some(cn_pos), Some(proxy_pos)) = (content.find("DOMAIN-SUFFIX,fenbi.com,DIRECT"), content.find("RULE-SET,proxy_domain,")) {
            if cn_pos > proxy_pos {
                errors.push("国内直连兜底规则落在了 proxy_domain 之后".into());
            }
        }
    } else if !content.contains("config.ipv6 = false") {
        errors.push("Bettbox 覆写脚本缺少强制关闭 IPv6".into());
    }
    ExportValidation {
        ok: errors.is_empty(),
        errors,
        warnings,
        node_count: 0,
    }
}
