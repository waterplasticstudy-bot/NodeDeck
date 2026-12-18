//! 纯本地三形态离线客户端配置生成器与结构护栏（替代 2,448 行 JS，支持 11 协议、3 格式、4 场景模板与完整自检）

use crate::constants::{
    CORE_CN_FALLBACK_DOMAINS, DEFAULT_SNI, DEFAULT_WG_CLIENT_IP, EXPORT_AI_CORE_DOMAINS,
    EXPORT_AI_RULE_PROVIDERS, EXPORT_ANTI_LOCATION_DOMAINS, EXPORT_APAC_FILTER_RE2,
    EXPORT_APPLE_LOCATION_DOMAIN, EXPORT_BETTBOX_PRESERVED_DNS_KEYS, EXPORT_BUILTIN_TARGETS,
    EXPORT_CN_EXTRA_DIRECT_DOMAINS, EXPORT_KEEP_ALIVE_IDLE_SEC, EXPORT_KEEP_ALIVE_INTERVAL_SEC,
    EXPORT_CN_ONLY_VENDORS, EXPORT_CN_STUN_DOMAINS, EXPORT_DNS_BOOTSTRAP, EXPORT_DNS_DOMESTIC,
    EXPORT_DNS_OVERSEAS, EXPORT_DOMESTIC_DNS_POLICIES, EXPORT_FAKE_IP_FILTER_ENTRIES, EXPORT_FAKE_IP_RANGE,
    EXPORT_FALLBACK_INTERVAL_SEC, EXPORT_FALLBACK_TIMEOUT_MS, EXPORT_GOOGLE_CN_DOMAIN, EXPORT_MEDIA_DOMAINS,
    EXPORT_OVERSEAS_STUN_DOMAINS, EXPORT_PROXY_EXIT_DOMAINS, EXPORT_QUIC_BLOCK_RULE, EXPORT_RULE_CACHE_DIR,
    EXPORT_RULE_INTERVAL_SEC, EXPORT_SERVICE_RULE_PROVIDERS, EXPORT_SHARED_RULE_PROVIDERS,
    EXPORT_SNIFFER_FORCE_DOMAINS, EXPORT_SNIFFER_HTTP_PORTS, EXPORT_SNIFFER_SKIP_CIDRS,
    EXPORT_SNIFFER_SKIP_DOMAINS, EXPORT_SNIFFER_TLS_PORTS, EXPORT_VENDOR_DIRECT_DOMAINS,
    EXPORT_FRONT_CACHE_PATH, EXPORT_FRONT_HEALTH_SEC, EXPORT_FRONT_PROVIDER, EXPORT_FRONT_REFRESH_SEC,
    EXPORT_FRONT_USER_AGENT, EXPORT_URL_TEST_INTERVAL_SEC, EXPORT_URL_TEST_TOLERANCE_MS,
    GROUP_AI, GROUP_AIRPORT, GROUP_DAILY, GROUP_DEFAULT, GROUP_FAST, GROUP_FRONT, GROUP_FRONT_FALLBACK,
    GROUP_GITHUB, GROUP_GOOGLE, GROUP_HOME_FALLBACK, GROUP_LANDING, GROUP_MEDIA, GROUP_OPS, GROUP_SOCIAL,
    GROUP_STABLE, MIHOMO_DELAY_TEST_URL, MRS_MIRRORS, SS2022_DEFAULT_METHOD,
};
use crate::model::AppRouteRuleConfig;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::net::IpAddr;

pub use crate::constants::{HIGH_MULT_RE2, INFO_FILTER_RE2};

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

fn normalize_domain(raw: &str) -> Option<String> {
    let domain = raw.trim().trim_start_matches('.').to_ascii_lowercase();
    (domain.contains('.') && !domain.contains(char::is_whitespace)).then_some(domain)
}

fn normalize_domain_lines(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for d in raw.lines().flat_map(|l| l.split(',')).filter_map(normalize_domain) {
        if seen.insert(d.clone()) {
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
        let value = parts[1];
        if matches!(kind.as_str(), "DOMAIN" | "DOMAIN-SUFFIX" | "DOMAIN-KEYWORD") {
            format!("{kind},{}", value.to_ascii_lowercase())
        } else {
            format!("{kind},{value}")
        }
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

#[derive(Clone, Copy, PartialEq)]
enum Layout {
    AllPlatform,
    Minimal,
    Standalone,
    Bettbox,
}

fn suffix_rules(rules: &mut Vec<String>, domains: &[&str], target: &str) {
    rules.extend(domains.iter().map(|d| format!("DOMAIN-SUFFIX,{d},{target}")));
}

fn clean_route_entries(entries: &[String]) -> impl Iterator<Item = &str> {
    entries.iter()
        .filter(|entry| !entry.contains([',', '\r', '\n']))
        .map(|entry| entry.trim())
        .filter(|entry| !entry.is_empty())
}

fn process_mode(opts: &ExportOptions) -> &'static str {
    if opts.app_routes.iter().any(|route| clean_route_entries(&route.processes).next().is_some()) {
        "strict"
    } else {
        "off"
    }
}

/// 三种输出共用首条命中顺序。布局只决定可用分组和选配服务。
fn export_rules(
    opts: &ExportOptions,
    layout: Layout,
    direct_ips: &[IpAddr],
    managed_ips: &[IpAddr],
    ops_target: &str,
) -> Vec<String> {
    let minimal = layout == Layout::Minimal;
    let standalone = matches!(layout, Layout::Minimal | Layout::Standalone);
    let proxy = match layout {
        Layout::Minimal => GROUP_LANDING,
        Layout::Standalone => GROUP_DAILY,
        _ => GROUP_DEFAULT,
    };
    let airport = match layout {
        Layout::AllPlatform => GROUP_AIRPORT,
        Layout::Bettbox => GROUP_FRONT,
        _ if !opts.front_ctxs.is_empty() => GROUP_FRONT,
        _ => proxy,
    };
    let ai = if minimal { GROUP_LANDING } else { GROUP_AI };
    let github = if standalone { proxy } else { GROUP_GITHUB };

    // 1. 入口先于运维地址，防止代理回环。
    let mut rules = Vec::new();
    for (ips, target) in [(direct_ips, "DIRECT"), (managed_ips, ops_target)] {
        for ip in ips {
            let kind = if ip.is_ipv4() { "IP-CIDR" } else { "IP-CIDR6" };
            rules.push(format!("{kind},{},{target},no-resolve", host_cidr(ip)));
        }
    }
    rules.push("RULE-SET,private_domain,DIRECT".into());
    rules.push("RULE-SET,private_ip,DIRECT,no-resolve".into());

    // 2. 显式覆写优先，去重时保留第一次匹配。
    for (raw, target) in [
        (&opts.custom_reject_domains, "REJECT"),
        (&opts.custom_direct_domains, "DIRECT"),
        (&opts.custom_exit_domains, GROUP_LANDING),
    ] {
        for domain in normalize_domain_lines(raw) {
            rules.push(format!("DOMAIN-SUFFIX,{domain},{target}"));
        }
    }
    for route in &opts.app_routes {
        let target = match route.target_mode.as_str() {
            "airport" => airport,
            "direct" => "DIRECT",
            _ => GROUP_LANDING,
        };
        for (kind, entries) in [
            ("PROCESS-NAME", &route.processes),
            ("DOMAIN-KEYWORD", &route.keywords),
        ] {
            for entry in clean_route_entries(entries) {
                rules.push(format!("{kind},{entry},{target}"));
            }
        }
        for domain in clean_route_entries(&route.domains).filter_map(normalize_domain) {
            rules.push(format!("DOMAIN-SUFFIX,{domain},{target}"));
        }
    }

    // 3. 定位上报必须在 Apple 国内子集之前拦截。
    suffix_rules(&mut rules, EXPORT_ANTI_LOCATION_DOMAINS, "REJECT");
    suffix_rules(&mut rules, EXPORT_CN_STUN_DOMAINS, "REJECT");
    suffix_rules(&mut rules, EXPORT_OVERSEAS_STUN_DOMAINS, GROUP_LANDING);
    rules.push(EXPORT_QUIC_BLOCK_RULE.into());

    // 4. 海外小域、AI 和 GitHub 在全部布局中前置。
    suffix_rules(&mut rules, EXPORT_PROXY_EXIT_DOMAINS, GROUP_LANDING);
    suffix_rules(&mut rules, EXPORT_AI_CORE_DOMAINS, ai);
    for (key, _) in EXPORT_AI_RULE_PROVIDERS {
        rules.push(format!("RULE-SET,{key},{ai}"));
    }
    rules.push(format!("RULE-SET,github_domain,{github}"));
    if !minimal {
        let media = if standalone { proxy } else { GROUP_MEDIA };
        let social = if standalone { proxy } else { GROUP_SOCIAL };
        suffix_rules(&mut rules, EXPORT_MEDIA_DOMAINS, media);
        rules.push(format!("RULE-SET,youtube_domain,{media}"));
        rules.push(format!("RULE-SET,netflix_domain,{media}"));
        rules.push(format!("RULE-SET,google_domain,{GROUP_GOOGLE}"));
        rules.push(format!("RULE-SET,telegram_domain,{social}"));
        rules.push(format!("RULE-SET,telegram_ip,{social},no-resolve"));
    }

    // 5–7. 受限直连、海外大集、国内大集，最后兜底。
    suffix_rules(&mut rules, EXPORT_VENDOR_DIRECT_DOMAINS, "DIRECT");
    rules.push("RULE-SET,apple_cn_domain,DIRECT".into());
    rules.push("RULE-SET,microsoft_cn_domain,DIRECT".into());
    if opts.include_cn_fallback_direct {
        suffix_rules(&mut rules, CORE_CN_FALLBACK_DOMAINS, "DIRECT");
    }
    rules.push(format!("RULE-SET,proxy_domain,{proxy}"));
    rules.push("RULE-SET,cn_domain,DIRECT".into());
    rules.push("RULE-SET,cn_ip,DIRECT".into());
    rules.push(format!("MATCH,{}", if minimal { GROUP_LANDING } else { GROUP_DEFAULT }));
    dedupe_rules(rules)
}

fn host_cidr(ip: &IpAddr) -> String {
    let prefix = if ip.is_ipv4() { 32 } else { 128 };
    format!("{ip}/{prefix}")
}

fn dns_settings() -> Value {
    let mut filter: Vec<String> = EXPORT_FAKE_IP_FILTER_ENTRIES.iter().map(|s| s.to_string()).collect();
    filter.extend(EXPORT_CN_EXTRA_DIRECT_DOMAINS.iter().map(|d| format!("+.{d}")));
    json!({
        "enable": true, "ipv6": false, "respect-rules": true,
        "enhanced-mode": "fake-ip", "fake-ip-range": EXPORT_FAKE_IP_RANGE,
        "fake-ip-filter-mode": "blacklist", "fake-ip-filter": filter,
        "default-nameserver": EXPORT_DNS_BOOTSTRAP,
        "proxy-server-nameserver": EXPORT_DNS_DOMESTIC,
        "direct-nameserver": EXPORT_DNS_DOMESTIC,
        "nameserver": EXPORT_DNS_OVERSEAS,
    })
}

/// 显式保留顺序，避免 JSON 对象按键排序将 cn 通配提前。
fn dns_policies() -> Vec<(String, &'static [&'static str])> {
    let mut policies = vec![(format!("+.{EXPORT_GOOGLE_CN_DOMAIN}"), EXPORT_DNS_OVERSEAS)];
    for key in EXPORT_DOMESTIC_DNS_POLICIES {
        policies.push((key.to_string(), EXPORT_DNS_DOMESTIC));
    }
    for domain in EXPORT_CN_EXTRA_DIRECT_DOMAINS {
        policies.push((format!("+.{domain}"), EXPORT_DNS_DOMESTIC));
    }
    policies
}

fn sniffer_settings(direct_ips: &[IpAddr], managed_ips: &[IpAddr]) -> Value {
    let mut skip: Vec<_> = direct_ips.iter().chain(managed_ips).map(host_cidr).collect();
    skip.extend(EXPORT_SNIFFER_SKIP_CIDRS.iter().map(|cidr| cidr.to_string()));
    json!({
        "enable": true, "force-dns-mapping": true, "parse-pure-ip": true,
        "override-destination": false, "force-domain": EXPORT_SNIFFER_FORCE_DOMAINS,
        "skip-domain": EXPORT_SNIFFER_SKIP_DOMAINS, "skip-dst-address": skip,
        "sniff": {
            "HTTP": {"ports": EXPORT_SNIFFER_HTTP_PORTS, "override-destination": true},
            "TLS": {"ports": EXPORT_SNIFFER_TLS_PORTS},
            "QUIC": {"ports": EXPORT_SNIFFER_TLS_PORTS},
        }
    })
}

fn render_dns_and_sniffer_yaml(direct_ips: &[IpAddr], managed_ips: &[IpAddr]) -> String {
    let mut out = String::from("ipv6: false\n\ndns:\n");
    let dns = dns_settings();
    for (key, value) in dns.as_object().expect("DNS settings") {
        if value.is_array() {
            let _ = writeln!(out, "  {key}:");
            out.push_str(&render_yaml_value(value, 4));
        } else if let Some(s) = value.as_str() {
            let _ = writeln!(out, "  {key}: {s}");
        } else {
            let _ = writeln!(out, "  {key}: {value}");
        }
    }
    out.push_str("  nameserver-policy:\n");
    for (key, servers) in dns_policies() {
        let _ = writeln!(out, "    {}: {}", json_str(&key), json!(servers));
    }
    out.push_str("\nsniffer:\n");
    out.push_str(&render_yaml_value(&sniffer_settings(direct_ips, managed_ips), 2));
    out
}

#[derive(Serialize)]
struct RuleProvider {
    #[serde(rename = "type")]
    kind: &'static str,
    behavior: &'static str,
    format: &'static str,
    url: String,
    path: String,
    interval: u64,
}

fn rule_providers(opts: &ExportOptions, layout: Layout) -> BTreeMap<&'static str, RuleProvider> {
    let mirror = resolve_mrs_mirror(&opts.mrs_mirror_id);
    let mut specs = EXPORT_SHARED_RULE_PROVIDERS.to_vec();
    specs.extend(EXPORT_AI_RULE_PROVIDERS.iter().map(|&(key, path)| (key, path, "domain")));
    if layout != Layout::Minimal {
        specs.extend_from_slice(EXPORT_SERVICE_RULE_PROVIDERS);
    }
    specs
        .into_iter()
        .map(|(key, path, behavior)| {
            let provider = RuleProvider {
                kind: "http",
                behavior,
                format: "mrs",
                url: format!("{mirror}/{path}"),
                path: format!("{EXPORT_RULE_CACHE_DIR}/{key}.mrs"),
                interval: EXPORT_RULE_INTERVAL_SEC,
            };
            (key, provider)
        })
        .collect()
}

fn append_yaml_policy(
    out: &mut String,
    opts: &ExportOptions,
    layout: Layout,
    direct_ips: &[IpAddr],
    managed_ips: &[IpAddr],
    ops_target: &str,
) {
    out.push_str("rule-providers:\n");
    for (key, provider) in rule_providers(opts, layout) {
        let _ = writeln!(out,
            "  {key}:\n    type: {}\n    behavior: {}\n    format: {}\n    url: {}\n    path: {}\n    interval: {}",
            provider.kind, provider.behavior, provider.format, json_str(&provider.url), provider.path, provider.interval);
    }
    out.push_str("\nrules:\n");
    for rule in export_rules(opts, layout, direct_ips, managed_ips, ops_target) {
        let _ = writeln!(out, "  - {}", json_str(&rule));
    }
    out.push('\n');
    out.push_str(&render_dns_and_sniffer_yaml(direct_ips, managed_ips));
}

fn collect_proxies(
    ctxs: &[ExportNodeCtx],
    opts: &ExportOptions,
    is_standalone: bool,
) -> (Vec<Value>, Vec<Value>, Vec<IpAddr>, Vec<IpAddr>) {
    let mut front_proxies = Vec::new();
    let mut direct_ips = Vec::new();
    let mut seen_ip = HashSet::new();
    let mut collect_ip = |host: &str, ips: &mut Vec<IpAddr>| {
        if let Ok(ip) = host.trim().parse::<IpAddr>() {
            if seen_ip.insert(ip) {
                ips.push(ip);
            }
        }
    };
    let mut used_names = HashSet::new();

    let mut next_suffix = BTreeMap::new();
    let mut unique_name = |base: String| -> String {
        if used_names.insert(base.clone()) {
            return base;
        }
        let suffix = next_suffix.entry(base.clone()).or_insert(2);
        loop {
            let candidate = format!("{base}-{suffix}");
            *suffix += 1;
            if used_names.insert(candidate.clone()) {
                return candidate;
            }
        }
    };

    for f in &opts.front_ctxs {
        let name = unique_name(format!("前置-{}", if f.node_name.is_empty() { "Node" } else { &f.node_name }));
        front_proxies.push(build_proxy_object(f, &name, None));
        collect_ip(&f.host, &mut direct_ips);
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
            let dialer = if has_front { Some(GROUP_FRONT) } else { None };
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
            landing_proxies.push(build_proxy_object(l, &name_c, Some(GROUP_FRONT)));
        } else {
            let name = unique_name(format!("落地-{base_label}(链式)"));
            landing_proxies.push(build_proxy_object(l, &name, Some(GROUP_FRONT)));
        }
        collect_ip(&l.host, &mut managed_ips);
    }
    if opts.include_ops_channel && opts.include_all_managed_ips {
        for ip in &opts.extra_managed_ips {
            collect_ip(ip, &mut managed_ips);
        }
    }
    (front_proxies, landing_proxies, direct_ips, managed_ips)
}

fn append_select(out: &mut String, name: &str, members: &[&str], use_airport: bool) {
    let _ = writeln!(out, "  - name: {}\n    type: select\n    proxies:", json_str(name));
    for member in members {
        let _ = writeln!(out, "      - {}", json_str(member));
    }
    if use_airport {
        let _ = writeln!(out, "    use:\n      - {EXPORT_FRONT_PROVIDER}");
    }
    out.push('\n');
}

fn append_landing_group(out: &mut String, names: &[String], auto_switch: bool, fallback: &str) {
    let mut members: Vec<_> = names.iter().map(String::as_str).collect();
    if auto_switch {
        members.insert(0, GROUP_HOME_FALLBACK);
    }
    if members.is_empty() {
        members.push(fallback);
    }
    append_select(out, GROUP_LANDING, &members, false);
}

/// 1. 生成全平台单文件离线配置（含机场订阅 + 可选直连前置 + 链式/直连落地）
pub fn build_all_platform_yaml(ctxs: &[ExportNodeCtx], opts: &ExportOptions) -> String {
    let (front_list, landing_list, direct_ips, managed_ips) = collect_proxies(ctxs, opts, false);
    let process_mode = json_str(process_mode(opts));
    let test_url = if opts.test_url.trim().is_empty() { MIHOMO_DELAY_TEST_URL } else { opts.test_url.trim() };
    let front_url = if opts.front_sub_url.trim().is_empty() { "REPLACE_WITH_FRONT_AIRPORT_SUB_URL" } else { opts.front_sub_url.trim() };
    let emit_ops = opts.include_ops_channel && !managed_ips.is_empty();
    let ops_target = if emit_ops { GROUP_OPS } else { GROUP_FRONT };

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

    let mut out = String::with_capacity(16_384);
    let _ = write!(out, "# NodeDeck 纯 Rust 离线全平台配置\nmode: rule\nallow-lan: false\nlog-level: error\nunified-delay: true\ntcp-concurrent: true\nfind-process-mode: {process_mode}\nkeep-alive-interval: {EXPORT_KEEP_ALIVE_INTERVAL_SEC}\nkeep-alive-idle: {EXPORT_KEEP_ALIVE_IDLE_SEC}\ngeodata-mode: false\ngeodata-loader: memconservative\n\nprofile:\n  store-selected: true\n  store-fake-ip: true\n\nproxies:\n");
    for p in front_list.iter().chain(landing_list.iter()) {
        out.push_str(&render_proxy_yaml_block(p));
        out.push_str("\n\n");
    }
    let _ = writeln!(out, "proxy-providers:
  {EXPORT_FRONT_PROVIDER}:
    type: http
    url: {}
    path: {EXPORT_FRONT_CACHE_PATH}
    interval: {EXPORT_FRONT_REFRESH_SEC}
    proxy: DIRECT
    header:
      User-Agent:
        - {}
    exclude-filter: {}
    override:
      ip-version: ipv4-prefer
    health-check:
      enable: true
      url: {}
      interval: {EXPORT_FRONT_HEALTH_SEC}
      lazy: true\n",
        json_str(front_url), json_str(EXPORT_FRONT_USER_AGENT),
        json_str(&format!("(?i)(?:{INFO_FILTER_RE2})")), json_str(test_url));

    out.push_str("proxy-groups:\n");
    let mut fronts: Vec<_> = front_names.iter().map(String::as_str).collect();
    fronts.extend([GROUP_STABLE, GROUP_FAST]);
    append_select(&mut out, GROUP_FRONT, &fronts, true);

    let apac_line = if opts.prefer_apac { format!("\n    filter: {}", json_str(EXPORT_APAC_FILTER_RE2)) } else { String::new() };
    let excl_line = if !exclude_filter.is_empty() { format!("\n    exclude-filter: {}", json_str(&exclude_filter)) } else { String::new() };
    let _ = writeln!(out, "  - name: \"{GROUP_STABLE}\"\n    type: fallback\n    url: {}\n    interval: {EXPORT_FALLBACK_INTERVAL_SEC}\n    timeout: {EXPORT_FALLBACK_TIMEOUT_MS}\n    lazy: true\n    use:\n      - {EXPORT_FRONT_PROVIDER}{apac_line}{excl_line}\n", json_str(test_url));
    let _ = writeln!(out, "  - name: \"{GROUP_FAST}\"\n    type: url-test\n    url: {}\n    interval: {EXPORT_URL_TEST_INTERVAL_SEC}\n    tolerance: {EXPORT_URL_TEST_TOLERANCE_MS}\n    lazy: true\n    use:\n      - {EXPORT_FRONT_PROVIDER}{apac_line}{excl_line}\n", json_str(test_url));

    if has_direct_fb {
        let _ = write!(out, "  - name: \"{GROUP_HOME_FALLBACK}\"\n    type: fallback\n    proxies:\n");
        for n in &direct_landings { let _ = writeln!(out, "      - {}", json_str(n)); }
        let _ = writeln!(out, "    url: {}\n    interval: {EXPORT_FALLBACK_INTERVAL_SEC}\n    timeout: {EXPORT_FALLBACK_TIMEOUT_MS}\n    lazy: true\n", json_str(test_url));
    }

    append_landing_group(&mut out, &landing_names, has_direct_fb, GROUP_FRONT);

    if emit_ops {
        append_select(&mut out, GROUP_OPS, &["DIRECT", GROUP_FRONT], false);
    }

    let gen_order = if opts.default_outbound_mode == "airport" {
        [GROUP_AIRPORT, GROUP_LANDING, GROUP_FRONT, "DIRECT"]
    } else {
        [GROUP_LANDING, GROUP_AIRPORT, GROUP_FRONT, "DIRECT"]
    };
    for (gname, proxies) in [
        (GROUP_AI, &[GROUP_LANDING, GROUP_AIRPORT, GROUP_FRONT][..]),
        (GROUP_GOOGLE, &[GROUP_LANDING, GROUP_AIRPORT, GROUP_FRONT][..]),
        (GROUP_MEDIA, &gen_order[..]),
        (GROUP_SOCIAL, &gen_order[..]),
        (GROUP_GITHUB, &gen_order[..]),
        (GROUP_DEFAULT, &gen_order[..]),
    ] {
        append_select(&mut out, gname, proxies, opts.allow_group_airport_select);
    }
    append_select(&mut out, GROUP_AIRPORT, &[GROUP_STABLE, GROUP_FAST, GROUP_LANDING, "DIRECT"], true);

    append_yaml_policy(&mut out, opts, Layout::AllPlatform, &direct_ips, &managed_ips, ops_target);
    out
}

/// 2. 生成纯自建无订阅独立配置（minimal / standard / dual_landing）
pub fn build_standalone_yaml(ctxs: &[ExportNodeCtx], opts: &ExportOptions) -> String {
    let (front_list, landing_list, direct_ips, managed_ips) = collect_proxies(ctxs, opts, true);
    let process_mode = json_str(process_mode(opts));
    let test_url = if opts.test_url.trim().is_empty() { MIHOMO_DELAY_TEST_URL } else { opts.test_url.trim() };
    let minimal = opts.standalone_layout == "minimal";
    let has_front = !front_list.is_empty();
    let emit_ops = opts.include_ops_channel && !managed_ips.is_empty();
    let ops_target = if emit_ops { GROUP_OPS } else if has_front { GROUP_FRONT } else { "DIRECT" };

    let front_names: Vec<String> = front_list.iter().filter_map(|p| p.get("name").and_then(Value::as_str).map(String::from)).collect();
    let landing_names: Vec<String> = landing_list.iter().filter_map(|p| p.get("name").and_then(Value::as_str).map(String::from)).collect();
    let dual = opts.standalone_layout == "dual_landing" && landing_names.len() >= 2;
    let has_direct_fb = !has_front && !dual && landing_names.len() >= 2;

    let mut out = String::with_capacity(12_288);
    let _ = writeln!(out, "# NodeDeck 纯自建无订阅配置 · {}\nmode: rule\nallow-lan: false\nlog-level: warning\nunified-delay: true\ntcp-concurrent: true\nfind-process-mode: {process_mode}\nkeep-alive-interval: {EXPORT_KEEP_ALIVE_INTERVAL_SEC}\nkeep-alive-idle: {EXPORT_KEEP_ALIVE_IDLE_SEC}\ngeodata-mode: false\ngeodata-loader: memconservative\n\nprofile:\n  store-selected: true\n  store-fake-ip: true\n\nproxies:", opts.standalone_layout);
    for p in front_list.iter().chain(landing_list.iter()) {
        out.push_str(&render_proxy_yaml_block(p));
        out.push_str("\n\n");
    }

    out.push_str("proxy-groups:\n");
    if has_front {
        if front_names.len() >= 2 {
            let _ = write!(out, "  - name: \"{GROUP_FRONT_FALLBACK}\"\n    type: fallback\n    proxies:\n");
            for n in &front_names { let _ = writeln!(out, "      - {}", json_str(n)); }
            let _ = writeln!(out, "    url: {}\n    interval: {EXPORT_FALLBACK_INTERVAL_SEC}\n    timeout: {EXPORT_FALLBACK_TIMEOUT_MS}\n    lazy: true\n", json_str(test_url));
        }
        let mut fronts: Vec<_> = front_names.iter().map(String::as_str).collect();
        if front_names.len() >= 2 {
            fronts.insert(0, GROUP_FRONT_FALLBACK);
        }
        append_select(&mut out, GROUP_FRONT, &fronts, false);
    }
    if has_direct_fb {
        let _ = write!(out, "  - name: \"{GROUP_HOME_FALLBACK}\"\n    type: fallback\n    proxies:\n");
        for n in &landing_names { let _ = writeln!(out, "      - {}", json_str(n)); }
        let _ = writeln!(out, "    url: {}\n    interval: {EXPORT_FALLBACK_INTERVAL_SEC}\n    timeout: {EXPORT_FALLBACK_TIMEOUT_MS}\n    lazy: true\n", json_str(test_url));
    }
    let fallback = if has_front { GROUP_FRONT } else { "DIRECT" };
    append_landing_group(&mut out, &landing_names, has_direct_fb, fallback);

    if !minimal {
        for name in [GROUP_AI, GROUP_GOOGLE] {
            append_select(&mut out, name, &[GROUP_LANDING, fallback], false);
        }
        let mut daily = vec![GROUP_LANDING, fallback];
        if dual {
            daily.insert(0, &landing_names[1]);
        }
        append_select(&mut out, GROUP_DAILY, &daily, false);
        append_select(&mut out, GROUP_DEFAULT, &[GROUP_DAILY, GROUP_LANDING, fallback], false);
    }
    if emit_ops {
        let alt = if has_front { GROUP_FRONT } else { GROUP_LANDING };
        append_select(&mut out, GROUP_OPS, &["DIRECT", alt], false);
    }

    append_yaml_policy(&mut out, opts, if minimal { Layout::Minimal } else { Layout::Standalone }, &direct_ips, &managed_ips, ops_target);
    out
}

// 成品门禁核对整段覆写，避免在白名单复制与最终赋值之间混入旧订阅字段。
const BETTBOX_DNS_OVERRIDE: &str = r#"  const policy = {};
  for (const [key, servers] of member.dnsPolicies) policy[key] = servers;
  const preservedDns = {};
  const sourceDns = config.dns;
  if (sourceDns && typeof sourceDns === "object" &&
      Object.prototype.toString.call(sourceDns) === "[object Object]") {
    for (const key of member.preservedDnsKeys) {
      if (Object.prototype.hasOwnProperty.call(sourceDns, key) && sourceDns[key] !== undefined) {
        preservedDns[key] = sourceDns[key];
      }
    }
  }
  config.dns = Object.assign(preservedDns, member.dns, { "nameserver-policy": policy });
"#;

// 静态成员随配置序列化，脚本只需补入原订阅的节点、provider 和拨号依赖。
fn bettbox_groups(fronts: &[Value], landings: &[Value], airport_first: bool, ops: bool) -> Vec<Value> {
    let names = |nodes: &[Value]| nodes.iter().map(|p| p["name"].clone()).collect::<Vec<_>>();
    let mut exits = names(landings);
    if exits.is_empty() {
        exits.push(json!(GROUP_FRONT));
    }
    let mut groups = vec![
        json!({"name": GROUP_FRONT, "type": "select", "proxies": names(fronts)}),
        json!({"name": GROUP_LANDING, "type": "select", "proxies": exits}),
    ];
    for name in [GROUP_AI, GROUP_GOOGLE] {
        groups.push(json!({"name": name, "type": "select", "proxies": [GROUP_LANDING, GROUP_FRONT]}));
    }
    let general = if airport_first {
        [GROUP_FRONT, GROUP_LANDING, "DIRECT"]
    } else {
        [GROUP_LANDING, GROUP_FRONT, "DIRECT"]
    };
    for name in [GROUP_MEDIA, GROUP_SOCIAL, GROUP_GITHUB, GROUP_DEFAULT] {
        groups.push(json!({"name": name, "type": "select", "proxies": general}));
    }
    if ops {
        groups.push(json!({"name": GROUP_OPS, "type": "select", "proxies": ["DIRECT", GROUP_FRONT]}));
    }
    groups
}

const BETTBOX_RULE_PROVIDER_OVERRIDE: &str = r#"  function isRetiredProvider(key, provider) {
    const paths = [provider?.url, provider?.path]
      .filter(value => typeof value === "string")
      .map(value => "/" + value.split(/[?#]/, 1)[0].replace(/\\/g, "/").replace(/\/+$/, ""));
    return member.cnOnlyVendors.some(vendor =>
      key === vendor + "_domain" || paths.some(path =>
        path.endsWith("/geosite/" + vendor + ".mrs") || path.endsWith("/" + vendor + "_domain.mrs")));
  }
  const retainedRules = Object.entries(config["rule-providers"] || {})
    .filter(([key, provider]) => !isRetiredProvider(key, provider));
  config["rule-providers"] = { ...Object.fromEntries(retainedRules), ...member["rule-providers"] };
"#;

const BETTBOX_PROXY_OVERRIDE: &str = r#"  const injected = [...member.frontNodes, ...member.landingNodes];
  const groups = member["proxy-groups"].map(g => ({ ...g, proxies: g.proxies.slice() }));
  const occupied = new Set([...groups, ...injected].map(item => item.name));
  for (const name of member.builtinTargets) occupied.add(name);
  const nextSuffix = new Map();
  function allocate(name, prefix) {
    let candidate = name;
    if (occupied.has(name)) {
      const base = prefix + name;
      let suffix = nextSuffix.get(base) || 1;
      do {
        candidate = suffix === 1 ? base : base + "-" + suffix;
        suffix++;
      } while (occupied.has(candidate));
      nextSuffix.set(base, suffix);
    }
    occupied.add(candidate);
    return candidate;
  }

  // 忽略对象键顺序，数组顺序和所有可序列化字段均参与比较。
  function signature(node) {
    return JSON.stringify(node, (_, value) => {
      if (!value || typeof value !== "object" || Array.isArray(value)) return value;
      const sorted = Object.create(null);
      for (const key of Object.keys(value).sort()) sorted[key] = value[key];
      return sorted;
    });
  }
  // 仅完整产物允许剥离前缀，单个等价节点也可能承载原订阅的拨号链。
  const inputProxies = Array.isArray(config.proxies) ? config.proxies : [];
  const inputGroups = Array.isArray(config["proxy-groups"]) ? config["proxy-groups"] : [];
  const isReentry = inputProxies.length >= injected.length &&
    injected.every((p, i) => signature(inputProxies[i]) === signature(p)) &&
    inputGroups.length >= groups.length &&
    groups.every((g, i) => inputGroups[i]?.name === g.name &&
      (i === 0 || signature(inputGroups[i]) === signature(g))) &&
    Array.isArray(config.rules) && signature(config.rules) === signature(member.rules);
  const rawExisting = isReentry ? inputProxies.slice(injected.length) : inputProxies.filter(p => p && p.name);
  const originalGroupList = isReentry ? inputGroups.slice(groups.length) : inputGroups;
  const proxyRenameMap = new Map();
  const existing = rawExisting.map(p => {
    const name = allocate(p.name, "原订阅-");
    // 重名节点均保留，按名引用指向首个定义。
    if (!proxyRenameMap.has(p.name)) proxyRenameMap.set(p.name, name);
    return { ...p, name };
  });

  const providers = config["proxy-providers"];
  const hasProviders = Object.prototype.toString.call(providers) === "[object Object]";
  const nextProviders = { ...(hasProviders ? providers : {}), ...member["proxy-providers"] };
  const providerNames = Object.keys(nextProviders);
  for (const key of providerNames) {
    const copy = { ...nextProviders[key] };
    if (copy.override) copy.override = { ...copy.override };
    nextProviders[key] = copy;
  }
  if (hasProviders || providerNames.length) config["proxy-providers"] = nextProviders;
  const front = groups[0];
  const fronts = [...front.proxies, ...existing.map(p => p.name)];
  if (providerNames.length) front.use = providerNames;
  if (fronts.length) front.proxies = fronts;
  else if (providerNames.length) delete front.proxies;
  else front.proxies = ["DIRECT"];

  const originals = new Map();
  for (const g of originalGroupList) {
    if (g && g.name && !originals.has(g.name)) originals.set(g.name, g);
  }
  const groupRenameMap = new Map();
  const dependencies = [];
  function enqueue(name) {
    if (!originals.has(name) || groupRenameMap.has(name)) return;
    groupRenameMap.set(name, allocate(name, "原订阅组-"));
    dependencies.push(originals.get(name));
  }
  // 记录副本上的引用位置，闭包完成后再统一消歧。
  const references = [];
  function track(owner, key) {
    const name = owner?.[key];
    if (typeof name !== "string" || !name) return;
    enqueue(name);
    references.push([owner, key]);
  }
  for (const p of existing) track(p, "dialer-proxy");
  for (const provider of Object.values(nextProviders)) {
    track(provider, "proxy");
    track(provider.override, "dialer-proxy");
  }
  // 每个原组最多入队一次，遍历上界为原组数。
  for (let i = 0; i < dependencies.length; i++) {
    const members = dependencies[i].proxies;
    if (Array.isArray(members)) members.forEach(enqueue);
  }
  function resolve(name) {
    return groupRenameMap.get(name) || proxyRenameMap.get(name) || name;
  }
  for (const [owner, key] of references) {
    const target = resolve(owner[key]);
    if (!occupied.has(target)) throw new Error("无效的 " + key + ": " + target);
    owner[key] = target;
  }
  for (const g of dependencies) {
    const copy = { ...g, name: groupRenameMap.get(g.name) };
    if (Array.isArray(g.proxies)) {
      copy.proxies = g.proxies.map(name => {
        const target = resolve(name);
        // 原组与自己的成员节点同名时，避免改写为组自身。
        return target === copy.name && proxyRenameMap.has(name) ? proxyRenameMap.get(name) : target;
      });
    }
    groups.push(copy);
  }
  config.proxies = [...injected, ...existing];
  config["proxy-groups"] = groups;

  // 以对象为顶点，provider 与节点可同名。内置目标没有出边。
  const nodes = new Map([...config.proxies, ...groups].map(item => [item.name, item]));
  const graph = new Map();
  function targets(names) {
    const edges = [];
    for (const name of names) {
      if (!name || member.builtinTargets.includes(name)) continue;
      if (!nodes.has(name)) throw new Error("无效的代理目标: " + name);
      edges.push(nodes.get(name));
    }
    return edges;
  }
  for (const p of config.proxies) graph.set(p, targets([p["dialer-proxy"]]));
  for (const provider of Object.values(nextProviders)) {
    graph.set(provider, targets([provider.proxy, provider.override?.["dialer-proxy"]]));
  }
  for (const g of groups) {
    const edges = targets(g.proxies || []);
    for (const key of g.use || []) {
      if (!Object.prototype.hasOwnProperty.call(nextProviders, key)) {
        throw new Error("无效的 proxy-provider: " + key);
      }
      edges.push(nextProviders[key]);
    }
    graph.set(g, edges);
  }
  // 闭包外的组没有来自输出图的入边，仍须拒绝它们之间自带的环。
  for (const [name, group] of originals) {
    if (groupRenameMap.has(name)) continue;
    const edges = [];
    for (const target of group.proxies || []) {
      if (target === name && proxyRenameMap.has(target)) continue;
      if (originals.has(target) && !groupRenameMap.has(target)) edges.push(originals.get(target));
    }
    graph.set(group, edges);
  }
  // 显式栈避免长链耗尽宿主调用栈。未着色为 0，栈中为 1，完成为 2。
  const colors = new Map();
  for (const root of graph.keys()) {
    if (colors.has(root)) continue;
    const stack = [{ node: root, index: 0 }];
    colors.set(root, 1);
    while (stack.length) {
      const frame = stack[stack.length - 1];
      const edges = graph.get(frame.node);
      if (frame.index === edges.length) {
        colors.set(frame.node, 2);
        stack.pop();
        continue;
      }
      const next = edges[frame.index++];
      if (colors.get(next) === 1) throw new Error("检测到代理循环依赖");
      if (!colors.has(next)) {
        colors.set(next, 1);
        stack.push({ node: next, index: 0 });
      }
    }
  }
"#;

/// 3. 生成 Bettbox / Clash Verge Rev 万能覆写脚本 (.js)
pub fn build_bettbox_universal_js(ctxs: &[ExportNodeCtx], opts: &ExportOptions) -> String {
    let (front_list, landing_list, direct_ips, managed_ips) = collect_proxies(ctxs, opts, false);
    let emit_ops = opts.include_ops_channel && !managed_ips.is_empty();
    let ops_target = if emit_ops { GROUP_OPS } else { GROUP_FRONT };
    let groups = bettbox_groups(&front_list, &landing_list, opts.default_outbound_mode == "airport", emit_ops);
    let member_cfg = json!({
        "frontNodes": front_list,
        "landingNodes": landing_list,
        "proxy-groups": groups,
        "builtinTargets": EXPORT_BUILTIN_TARGETS,
        "cnOnlyVendors": EXPORT_CN_ONLY_VENDORS,
        "processMode": process_mode(opts),
        "rule-providers": rule_providers(opts, Layout::Bettbox),
        "rules": export_rules(opts, Layout::Bettbox, &direct_ips, &managed_ips, ops_target),
        "dns": dns_settings(),
        "preservedDnsKeys": EXPORT_BETTBOX_PRESERVED_DNS_KEYS,
        "dnsPolicies": dns_policies(),
        "sniffer": sniffer_settings(&direct_ips, &managed_ips),
    });
    let mut out = String::from(
        "// NodeDeck 万能覆写脚本（Bettbox / Clash Verge Rev / FlClash）\nconst MEMBER_CONFIG = ",
    );
    out.push_str(&serde_json::to_string_pretty(&member_cfg).expect("JSON configuration"));
    out.push_str(
        r#";

function main(config) {
  config = { ...config };
  const member = MEMBER_CONFIG;
  config.ipv6 = false;
  config["find-process-mode"] = member.processMode;
"#,
    );
    out.push_str(BETTBOX_RULE_PROVIDER_OVERRIDE);
    out.push_str(BETTBOX_DNS_OVERRIDE);
    out.push_str("  config.sniffer = member.sniffer;\n");
    out.push_str(BETTBOX_PROXY_OVERRIDE);
    out.push_str(
        r#"  config.rules = member.rules.slice();
  return config;
}
"#,
    );
    out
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

/// 仅解析本生成器的顶层 YAML 段，避免节点名称、注释或 DNS 文本冒充规则。
fn yaml_section<'a>(content: &'a str, header: &str) -> impl Iterator<Item = &'a str> {
    content
        .split_once(header)
        .map_or("", |(_, rest)| rest)
        .lines()
        .take_while(|line| line.is_empty() || line.starts_with(' '))
        .filter(|line| !line.trim().is_empty())
}

fn lint_rule_order(rules: &[String], errors: &mut Vec<String>) {
    // 顺序只看顶层匹配项，QUIC 的 NOT/OR 中也会引用同名国内集。
    let mut positions = BTreeMap::new();
    for (index, rule) in rules.iter().enumerate() {
        let mut fields = rule.split(',');
        if let (Some(kind @ ("DOMAIN-SUFFIX" | "RULE-SET")), Some(key)) = (fields.next(), fields.next()) {
            positions.entry((kind, key)).or_insert(index);
        }
    }
    let mut require = |kind, key| {
        let pos = positions.get(&(kind, key)).copied();
        if pos.is_none() {
            errors.push(format!("缺少关键规则 {kind},{key}"));
        }
        pos
    };
    let location = require("DOMAIN-SUFFIX", EXPORT_APPLE_LOCATION_DOMAIN);
    let google = require("DOMAIN-SUFFIX", EXPORT_GOOGLE_CN_DOMAIN);
    let github = require("RULE-SET", "github_domain");
    let proxy = require("RULE-SET", "proxy_domain");
    let apple = require("RULE-SET", "apple_cn_domain");
    let microsoft = require("RULE-SET", "microsoft_cn_domain");
    let cn = require("RULE-SET", "cn_domain");
    let cn_ip = require("RULE-SET", "cn_ip");
    let mut before = |first: Option<usize>, name: &str, second: Option<usize>, other: &str| {
        if matches!((first, second), (Some(a), Some(b)) if a >= b) {
            errors.push(format!("规则顺序错误：{name} 必须先于 {other}"));
        }
    };
    before(location, EXPORT_APPLE_LOCATION_DOMAIN, apple, "apple_cn_domain");
    for (pos, key) in [(apple, "apple_cn_domain"), (microsoft, "microsoft_cn_domain"), (cn, "cn_domain")] {
        before(google, EXPORT_GOOGLE_CN_DOMAIN, pos, key);
        before(github, "github_domain", pos, key);
    }
    before(proxy, "proxy_domain", cn, "cn_domain");
    before(proxy, "proxy_domain", cn_ip, "cn_ip");
    for domain in CORE_CN_FALLBACK_DOMAINS {
        let pos = positions.get(&("DOMAIN-SUFFIX", domain)).copied();
        before(pos, domain, proxy, "proxy_domain");
    }
}

#[derive(Default, Deserialize)]
struct ExportRefs {
    name: String,
    #[serde(rename = "dialer-proxy")]
    dialer: Option<String>,
    #[serde(default)]
    proxies: Vec<String>,
    #[serde(default, rename = "use")]
    uses: Vec<String>,
}

fn yaml_string(raw: &str) -> String {
    let raw = raw.trim();
    serde_json::from_str(raw).unwrap_or_else(|_| raw.trim_matches('\'').to_owned())
}

// 生成器使用块列表，兼容单项和行内静态列表。
fn yaml_members(raw: &str) -> Vec<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Vec::new();
    }
    if let Some(items) = raw.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return serde_json::from_str(raw).unwrap_or_else(|_| {
            items.split(',').filter(|s| !s.trim().is_empty()).map(yaml_string).collect()
        });
    }
    vec![yaml_string(raw)]
}

fn yaml_refs(content: &str, section: &str) -> Vec<ExportRefs> {
    let mut entries = Vec::new();
    let mut list = "";
    for line in yaml_section(content, section) {
        if let Some(name) = line.strip_prefix("  - name: ") {
            entries.push(ExportRefs { name: yaml_string(name), ..Default::default() });
            list = "";
        } else if let Some(entry) = entries.last_mut() {
            if let Some(member) = line.strip_prefix("      - ") {
                match list {
                    "proxies" => entry.proxies.push(yaml_string(member)),
                    "use" => entry.uses.push(yaml_string(member)),
                    _ => {}
                }
            } else if let Some((field, value)) = line.strip_prefix("    ").and_then(|s| s.split_once(':')) {
                list = field;
                match field {
                    "dialer-proxy" => entry.dialer = Some(yaml_string(value)),
                    "proxies" => entry.proxies.extend(yaml_members(value)),
                    "use" => entry.uses.extend(yaml_members(value)),
                    _ => {}
                }
            }
        }
    }
    entries
}

// 显式栈三色 DFS，按出边下标续遍，长链也只占用堆内存。
fn has_proxy_cycle(graph: &[Vec<usize>]) -> bool {
    let mut colors = vec![0u8; graph.len()];
    let mut stack = Vec::new();
    for root in 0..graph.len() {
        if colors[root] != 0 {
            continue;
        }
        colors[root] = 1;
        stack.push((root, 0));
        while let Some((node, index)) = stack.last_mut() {
            let Some(&next) = graph[*node].get(*index) else {
                colors[*node] = 2;
                stack.pop();
                continue;
            };
            *index += 1;
            match colors[next] {
                1 => return true,
                0 => {
                    colors[next] = 1;
                    stack.push((next, 0));
                }
                _ => {}
            }
        }
    }
    false
}

fn lint_references(
    proxies: &[ExportRefs],
    groups: &[ExportRefs],
    rules: &[String],
    providers: &HashSet<&str>,
    proxy_providers: &HashSet<String>,
    errors: &mut Vec<String>,
) {
    let mut names = HashMap::new();
    let mut graph = vec![Vec::new(); proxies.len() + groups.len()];
    for (i, item) in proxies.iter().chain(groups).enumerate() {
        if item.name.is_empty() || names.insert(item.name.as_str(), i).is_some() {
            errors.push(format!("节点或策略组名称为空或重复：{}", item.name));
        }
    }
    for (i, proxy) in proxies.iter().enumerate() {
        if let Some(target) = &proxy.dialer {
            if let Some(&next) = names.get(target.as_str()) {
                graph[i].push(next);
            } else if !EXPORT_BUILTIN_TARGETS.contains(&target.as_str()) {
                errors.push(format!("节点 {} 的 dialer-proxy 引用无效：{target}", proxy.name));
            }
        }
    }
    let group_names: HashSet<_> = groups.iter().map(|g| g.name.as_str()).collect();
    for (i, group) in groups.iter().enumerate() {
        for member in &group.proxies {
            if let Some(&next) = names.get(member.as_str()) {
                graph[proxies.len() + i].push(next);
            } else if !EXPORT_BUILTIN_TARGETS.contains(&member.as_str()) {
                errors.push(format!("策略组 {} 的静态成员引用无效：{member}", group.name));
            }
        }
        for key in &group.uses {
            if !proxy_providers.contains(key) {
                errors.push(format!("策略组 {} 的 use 引用 {key} 未在 proxy-providers 中定义", group.name));
            }
        }
    }
    if has_proxy_cycle(&graph) {
        errors.push("检测到代理循环依赖".into());
    }
    let mut missing = HashSet::new();
    for rule in rules {
        let body = rule.strip_suffix(",no-resolve").unwrap_or(rule);
        let target = body.rsplit_once(',').map_or("", |(_, name)| name.trim());
        if !EXPORT_BUILTIN_TARGETS.contains(&target) && !group_names.contains(target) {
            errors.push(format!("规则目标未定义：{target}"));
        }
        // 逐一读取每个子表达式的首个字段，兼容任意深度的 AND / OR / NOT。
        for part in rule.split('(') {
            if let Some(rest) = part.trim_start().strip_prefix("RULE-SET,") {
                let key = rest.split([',', ')']).next().unwrap_or_default().trim();
                lint_retired_provider(key, errors);
                if !providers.contains(key) && missing.insert(key) {
                    errors.push(format!("RULE-SET,{key} 未在 rule-providers 中定义"));
                }
            }
        }
    }
    lint_rule_order(rules, errors);
}

fn lint_retired_provider(value: &str, errors: &mut Vec<String>) {
    let normalized = value.replace('\\', "/");
    let path = normalized.split(['?', '#']).next().unwrap_or_default().trim_end_matches('/');
    let file = path.rsplit('/').next().unwrap_or_default();
    for vendor in EXPORT_CN_ONLY_VENDORS {
        let full = format!("geosite/{vendor}.mrs");
        if path == full || path.ends_with(&format!("/{full}")) {
            errors.push(format!("禁止使用旧全量规则集 {full}"));
        }
        if file.strip_suffix(".mrs").unwrap_or(file) == format!("{vendor}_domain") {
            errors.push(format!("禁止使用旧规则集或缓存 {file}"));
        }
    }
}

/// 防止子集改名后意外指向另一份缓存，或只修改了缓存文件名。
fn lint_vendor_provider(key: &str, url: &str, path: &str, errors: &mut Vec<String>) {
    for value in [key, url, path] {
        lint_retired_provider(value, errors);
    }
    let Some(vendor) = key.strip_suffix("_cn_domain") else { return };
    if !EXPORT_CN_ONLY_VENDORS.contains(&vendor) {
        return;
    }
    if !url.ends_with(&format!("/geosite/{vendor}@cn.mrs")) {
        errors.push(format!("{key} 必须使用 {vendor}@cn.mrs 国内子集"));
    }
    let wanted = format!("{EXPORT_RULE_CACHE_DIR}/{key}.mrs");
    if path != wanted {
        errors.push(format!("{key} 必须使用独立缓存路径 {wanted}"));
    }
}

fn lint_yaml(content: &str, errors: &mut Vec<String>) {
    if content.contains('\t') {
        errors.push("YAML 包含非法 Tab 缩进".into());
    }
    let mut providers = HashSet::new();
    let mut lines = yaml_section(content, "\nrule-providers:\n").peekable();
    while let Some(line) = lines.next() {
        let Some(key) = line.strip_prefix("  ").and_then(|s| s.strip_suffix(':')) else { continue };
        let key = key.trim_matches(['\'', '"']);
        let mut url = String::new();
        let mut path = String::new();
        while let Some(field) = lines.next_if(|s| s.starts_with("    ")) {
            if let Some(value) = field.strip_prefix("    url: ") {
                url = yaml_string(value);
            } else if let Some(value) = field.strip_prefix("    path: ") {
                path = yaml_string(value);
            }
        }
        lint_vendor_provider(key, &url, &path, errors);
        if !url.is_empty() && !path.is_empty() {
            providers.insert(key);
        }
    }
    let mut rules = Vec::new();
    for line in yaml_section(content, "\nrules:\n") {
        let raw = line.trim_start().strip_prefix("- ").unwrap_or_default();
        if raw.starts_with('"') {
            match serde_json::from_str::<String>(raw) {
                Ok(rule) => rules.push(rule),
                Err(_) => errors.push("YAML 规则字符串无效".into()),
            }
        } else {
            rules.push(raw.trim_matches('\'').to_string());
        }
    }
    let proxies = yaml_refs(content, "\nproxies:\n");
    let groups = yaml_refs(content, "\nproxy-groups:\n");
    let proxy_providers = yaml_section(content, "\nproxy-providers:\n")
        .filter_map(|line| line.strip_prefix("  ").filter(|key| !key.starts_with(' ')))
        .filter_map(|line| line.strip_suffix(':').or_else(|| line.split_once(": ").map(|(key, _)| key)))
        .map(yaml_string)
        .collect();
    lint_references(&proxies, &groups, &rules, &providers, &proxy_providers, errors);
    let dns: Vec<_> = yaml_section(content, "\ndns:\n").collect();
    if !content.lines().any(|line| line == "ipv6: false") || !dns.contains(&"  ipv6: false") {
        errors.push("缺少顶层/DNS 双层 ipv6: false 护栏".into());
    }
    if !dns.contains(&"  respect-rules: true") {
        errors.push("DNS 缺少 respect-rules: true".into());
    }
    if !dns.contains(&"  fake-ip-filter-mode: blacklist") {
        errors.push("缺少 fake-ip-filter-mode: blacklist".into());
    }
    let actual = dns.iter().skip_while(|line| **line != "  nameserver-policy:").skip(1);
    let expected = dns_policies()
        .into_iter()
        .map(|(key, servers)| format!("    {}: {}", json_str(&key), json!(servers)));
    if !actual.copied().eq(expected) {
        errors.push(format!("DNS +.{EXPORT_GOOGLE_CN_DOMAIN} 海外 DoH 或国内策略顺序错误"));
    }
    if dns.iter().any(|line| matches!(line.trim(), "- \"*.cn\"" | "- \"+.cn\"")) {
        errors.push("fake-ip-filter 禁止通配整个 cn 后缀".into());
    }
}

fn lint_bettbox(content: &str, errors: &mut Vec<String>) {
    let Some((_, body)) = content.split_once("\nconst MEMBER_CONFIG = ") else {
        errors.push("Bettbox 缺少 MEMBER_CONFIG".into());
        return;
    };
    let Some((raw, script)) = body.split_once(";\n\nfunction main(config)") else {
        errors.push("Bettbox 缺少 main(config)".into());
        return;
    };
    let Ok(member) = serde_json::from_str::<Value>(raw) else {
        errors.push("Bettbox 配置 JSON 无效".into());
        return;
    };
    let mut providers = HashSet::new();
    if let Some(definitions) = member["rule-providers"].as_object() {
        for (key, provider) in definitions {
            let url = provider["url"].as_str().unwrap_or_default();
            let path = provider["path"].as_str().unwrap_or_default();
            lint_vendor_provider(key, url, path, errors);
            if !url.is_empty() && !path.is_empty() {
                providers.insert(key.as_str());
            }
        }
    }
    if !script.contains(BETTBOX_RULE_PROVIDER_OVERRIDE)
        || script.matches(r#"config["rule-providers"] ="#).count() != 1
        || member["cnOnlyVendors"] != json!(EXPORT_CN_ONLY_VENDORS)
        || !script.contains("config.rules = member.rules.slice()") {
        errors.push("Bettbox 缺少 rule-providers 旧厂商过滤、合并或 rules 注入".into());
    }
    if !script.contains(BETTBOX_PROXY_OVERRIDE) || member["builtinTargets"] != json!(EXPORT_BUILTIN_TARGETS) {
        errors.push("Bettbox 节点或策略组覆写逻辑不完整".into());
    }
    let proxy_providers = member["proxy-providers"].as_object()
        .map(|definitions| definitions.keys().cloned().collect())
        .unwrap_or_default();
    let parse_refs = |key: &str| Vec::<ExportRefs>::deserialize(&member[key]);
    match (parse_refs("frontNodes"), parse_refs("landingNodes"), parse_refs("proxy-groups")) {
        (Ok(mut proxies), Ok(landings), Ok(groups)) => {
            proxies.extend(landings);
            if groups.first().is_none_or(|g| g.name != GROUP_FRONT) {
                errors.push("Bettbox 缺少首位前置策略组".into());
            }
            match Vec::<String>::deserialize(&member["rules"]) {
                Ok(rules) => lint_references(&proxies, &groups, &rules, &providers, &proxy_providers, errors),
                Err(_) => errors.push("Bettbox 缺少有效规则列表".into()),
            }
        }
        _ => errors.push("Bettbox 节点或策略组引用格式无效".into()),
    }
    let dns = &member["dns"];
    if !script.contains("config.ipv6 = false;") || dns["ipv6"] != false {
        errors.push("缺少顶层/DNS 双层 ipv6: false 护栏".into());
    }
    if dns["respect-rules"] != true {
        errors.push("DNS 缺少 respect-rules: true".into());
    }
    if dns["fake-ip-filter-mode"] != "blacklist" {
        errors.push("缺少 fake-ip-filter-mode: blacklist".into());
    }
    if member["dnsPolicies"] != json!(dns_policies()) {
        errors.push(format!("DNS +.{EXPORT_GOOGLE_CN_DOMAIN} 海外 DoH 或国内策略顺序错误"));
    }
    if member["preservedDnsKeys"] != json!(EXPORT_BETTBOX_PRESERVED_DNS_KEYS) {
        errors.push("Bettbox DNS 宿主键白名单 preservedDnsKeys 不匹配".into());
    }
    if !script.contains(BETTBOX_DNS_OVERRIDE) || script.matches("config.dns =").count() != 1 {
        errors.push("Bettbox DNS 必须按白名单重建，禁止透传订阅 DNS".into());
    }
    if dns["fake-ip-filter"]
        .as_array()
        .is_some_and(|filter| filter.iter().any(|v| v == "*.cn" || v == "+.cn"))
    {
        errors.push("fake-ip-filter 禁止通配整个 cn 后缀".into());
    }
}

/// 在导出预览处阻断旧缓存、悬空规则、优先级倒置与 DNS 漂移。
pub fn lint_generated_export(content: &str, format: &str) -> ExportValidation {
    let normalized;
    let content = if content.contains("\r\n") {
        normalized = content.replace("\r\n", "\n");
        &normalized
    } else {
        content
    };
    let mut errors = Vec::new();
    if content.trim().is_empty() {
        errors.push("导出内容为空".into());
    } else if format == "bettbox_js" {
        lint_bettbox(content, &mut errors);
    } else {
        lint_yaml(content, &mut errors);
    }
    ExportValidation { ok: errors.is_empty(), errors, ..Default::default() }
}
