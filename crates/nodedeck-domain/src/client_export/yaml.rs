use super::*;
use crate::constants::{
    DOMAIN_NAME_PATTERN, EXPORT_DIRECT_PAIR_INTERVAL_SEC, EXPORT_DIRECT_PAIR_TIMEOUT_MS,
    EXPORT_DIRECT_PAIR_TOLERANCE_MS, EXPORT_DUAL_STACK_CN_IM_DOMAINS, EXPORT_DUAL_STACK_DNS_HIJACK,
    EXPORT_DUAL_STACK_ENTRIES, EXPORT_DUAL_STACK_EXTRA_STUN_DOMAINS,
    EXPORT_DUAL_STACK_OVERSEAS_STUN_PORTS, EXPORT_DUAL_STACK_PRIVATE_CIDRS4,
    EXPORT_DUAL_STACK_PRIVATE_CIDRS6, EXPORT_DUAL_STACK_TUN_INET6_ADDRESS,
    EXPORT_DUAL_STACK_TUN_MARKER, EXPORT_FAKE_IP_RANGE6, GROUP_DUAL_STACK_MEDIA,
    GROUP_SELF_FALLBACK, GROUP_SELF_FAST,
};
use crate::probe_policy::is_globally_routable_ip;
use std::sync::OnceLock;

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

    let sni = if ctx.sni.is_empty() {
        DEFAULT_SNI
    } else {
        ctx.sni.as_str()
    };
    let cred = if !ctx.credential.is_empty() {
        &ctx.credential
    } else {
        &ctx.password
    };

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
            obj.insert("packet-encoding".into(), json!("xudp"));
            if !ctx.public_key.is_empty() || !ctx.short_id.is_empty() {
                obj.insert(
                    "reality-opts".into(),
                    json!({
                        "public-key": ctx.public_key,
                        "short-id": ctx.short_id,
                    }),
                );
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
            obj.insert(
                "cipher".into(),
                json!(if ctx.method.is_empty() {
                    SS2022_DEFAULT_METHOD
                } else {
                    &ctx.method
                }),
            );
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
            obj.insert(
                "ip".into(),
                json!(if ctx.client_ip.is_empty() {
                    DEFAULT_WG_CLIENT_IP
                } else {
                    &ctx.client_ip
                }),
            );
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

pub(super) fn render_yaml_value(val: &Value, indent: usize) -> String {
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

pub(super) fn render_proxy_yaml_block(proxy: &Value) -> String {
    let Some(map) = proxy.as_object() else {
        return String::new();
    };
    let mut out = String::new();
    let order = [
        "name",
        "type",
        "server",
        "port",
        "uuid",
        "password",
        "cipher",
        "username",
        "tls",
        "flow",
        "servername",
        "sni",
        "client-fingerprint",
        "network",
        "alterId",
        "congestion-controller",
        "udp-relay-mode",
        "alpn",
        "udp",
        "packet-encoding",
        "ip-version",
        "dialer-proxy",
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

pub(super) fn rule_match_key(rule: &str) -> String {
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

pub(super) fn dedupe_rules(rules: Vec<String>) -> Vec<String> {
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
pub(super) enum Layout {
    AllPlatform,
    Minimal,
    Standalone,
    Bettbox,
}

pub(super) fn suffix_rules(rules: &mut Vec<String>, domains: &[&str], target: &str) {
    rules.extend(
        domains
            .iter()
            .map(|d| format!("DOMAIN-SUFFIX,{d},{target}")),
    );
}

pub(super) fn clean_route_entries(entries: &[String]) -> impl Iterator<Item = &str> {
    entries
        .iter()
        .filter(|entry| !entry.contains([',', '\r', '\n']))
        .map(|entry| entry.trim())
        .filter(|entry| !entry.is_empty())
}

pub(super) fn process_mode(opts: &ExportOptions) -> &'static str {
    if opts.device_preset == "mobile_cn" {
        return "off";
    }
    if opts
        .app_routes
        .iter()
        .any(|route| clean_route_entries(&route.processes).next().is_some())
    {
        "strict"
    } else {
        "off"
    }
}

pub(super) fn effective_options(opts: &ExportOptions) -> ExportOptions {
    let mut effective = opts.clone();
    match effective.device_preset.as_str() {
        "mobile_cn" | "desktop_daily" => effective.include_ops_channel = false,
        "desktop_ops" => {
            effective.include_ops_channel = true;
            effective.include_all_managed_ips = true;
        }
        _ => {}
    }
    effective
}

pub(super) fn direct_domains(opts: &ExportOptions, domains: &[String]) -> Vec<String> {
    let mut result = normalize_domain_lines(&opts.custom_direct_domains);
    result.extend_from_slice(domains);
    if opts.device_preset == "mobile_cn" {
        result.extend(
            crate::constants::EXPORT_MOBILE_DIRECT_DOMAINS
                .iter()
                .map(|s| s.to_string()),
        );
    }
    let mut seen = HashSet::new();
    result.retain(|domain| seen.insert(domain.clone()));
    result
}

fn append_custom_rules(rules: &mut Vec<String>, opts: &ExportOptions, airport: &str) {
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
}

/// 三种输出共用首条命中顺序。布局只决定可用分组和选配服务。
pub(super) fn export_rules(
    opts: &ExportOptions,
    layout: Layout,
    direct_ips: &[IpAddr],
    entry_domains: &[String],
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
    for domain in entry_domains {
        rules.push(format!("DOMAIN,{domain},DIRECT"));
    }
    if opts.device_preset == "mobile_cn" {
        suffix_rules(
            &mut rules,
            crate::constants::EXPORT_MOBILE_DIRECT_DOMAINS,
            "DIRECT",
        );
    }
    for cidr in crate::constants::EXPORT_PRIVATE_CIDRS {
        rules.push(format!("IP-CIDR,{cidr},DIRECT,no-resolve"));
    }
    rules.push("RULE-SET,private_domain,DIRECT".into());
    rules.push("RULE-SET,private_ip,DIRECT,no-resolve".into());

    // 2. 显式覆写优先，去重时保留第一次匹配。
    append_custom_rules(&mut rules, opts, airport);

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
    rules.push(format!(
        "MATCH,{}",
        if minimal {
            GROUP_LANDING
        } else {
            GROUP_DEFAULT
        }
    ));
    dedupe_rules(rules)
}

pub(super) fn host_cidr(ip: &IpAddr) -> String {
    let prefix = if ip.is_ipv4() { 32 } else { 128 };
    format!("{ip}/{prefix}")
}

pub(super) fn dns_settings(opts: &ExportOptions, entry_domains: &[String]) -> Value {
    dns_settings_with_ipv6(opts, entry_domains, false)
}

pub(super) fn dns_settings_with_ipv6(
    opts: &ExportOptions,
    entry_domains: &[String],
    ipv6: bool,
) -> Value {
    let mut filter: Vec<String> = EXPORT_FAKE_IP_FILTER_ENTRIES
        .iter()
        .map(|s| s.to_string())
        .collect();
    filter.extend(
        EXPORT_CN_EXTRA_DIRECT_DOMAINS
            .iter()
            .map(|d| format!("+.{d}")),
    );
    filter.extend(
        direct_domains(opts, entry_domains)
            .iter()
            .map(|domain| format!("+.{domain}")),
    );
    let mut obj = json!({
        "enable": true, "ipv6": ipv6, "respect-rules": true,
        "enhanced-mode": "fake-ip", "fake-ip-range": EXPORT_FAKE_IP_RANGE,
        "fake-ip-filter-mode": "blacklist", "fake-ip-filter": filter,
        "default-nameserver": EXPORT_DNS_BOOTSTRAP,
        "proxy-server-nameserver": EXPORT_DNS_DOMESTIC,
        "direct-nameserver": EXPORT_DNS_DOMESTIC,
        "nameserver": EXPORT_DNS_OVERSEAS,
    });
    if ipv6 {
        if let Some(map) = obj.as_object_mut() {
            map.insert("fake-ip-range6".into(), json!(EXPORT_FAKE_IP_RANGE6));
        }
    }
    obj
}

/// 显式保留顺序，避免 JSON 对象按键排序将 cn 通配提前。
pub(super) fn dns_policies() -> Vec<(String, &'static [&'static str])> {
    let mut policies = vec![(format!("+.{EXPORT_GOOGLE_CN_DOMAIN}"), EXPORT_DNS_OVERSEAS)];
    for key in EXPORT_DOMESTIC_DNS_POLICIES {
        policies.push((key.to_string(), EXPORT_DNS_DOMESTIC));
    }
    for domain in EXPORT_CN_EXTRA_DIRECT_DOMAINS {
        policies.push((format!("+.{domain}"), EXPORT_DNS_DOMESTIC));
    }
    policies
}

/// Explicit direct routing also directs DNS. Preserve base ordering and replace collisions once.
pub(super) fn merged_dns_policies(
    opts: &ExportOptions,
    domains: &[String],
) -> Vec<(String, &'static [&'static str])> {
    let mut policies = dns_policies();
    for domain in direct_domains(opts, domains) {
        let key = format!("+.{domain}");
        if let Some((_, servers)) = policies.iter_mut().find(|(name, _)| *name == key) {
            *servers = EXPORT_DNS_DOMESTIC;
        } else {
            policies.push((key, EXPORT_DNS_DOMESTIC));
        }
    }
    policies
}

pub(super) fn sniffer_settings(
    direct_ips: &[IpAddr],
    entry_domains: &[String],
    managed_ips: &[IpAddr],
) -> Value {
    let mut skip: Vec<_> = direct_ips
        .iter()
        .chain(managed_ips)
        .map(host_cidr)
        .collect();
    skip.extend(
        EXPORT_SNIFFER_SKIP_CIDRS
            .iter()
            .map(|cidr| cidr.to_string()),
    );
    let mut domains: Vec<String> = EXPORT_SNIFFER_SKIP_DOMAINS
        .iter()
        .map(|s| s.to_string())
        .collect();
    domains.extend_from_slice(entry_domains);
    json!({
        "enable": true, "force-dns-mapping": true, "parse-pure-ip": true,
        "override-destination": false, "force-domain": EXPORT_SNIFFER_FORCE_DOMAINS,
        "skip-domain": domains, "skip-dst-address": skip,
        "sniff": {
            "HTTP": {"ports": EXPORT_SNIFFER_HTTP_PORTS, "override-destination": true},
            "TLS": {"ports": EXPORT_SNIFFER_TLS_PORTS},
            "QUIC": {"ports": EXPORT_SNIFFER_TLS_PORTS},
        }
    })
}

pub(super) fn render_dns_and_sniffer_yaml(
    opts: &ExportOptions,
    direct_ips: &[IpAddr],
    entry_domains: &[String],
    managed_ips: &[IpAddr],
    ipv6: bool,
) -> String {
    let mut out = format!("ipv6: {ipv6}\n\ndns:\n");
    let dns = dns_settings_with_ipv6(opts, entry_domains, ipv6);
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
    for (key, servers) in merged_dns_policies(opts, entry_domains) {
        let _ = writeln!(out, "    {}: {}", json_str(&key), json!(servers));
    }
    out.push_str("\nsniffer:\n");
    out.push_str(&render_yaml_value(
        &sniffer_settings(direct_ips, entry_domains, managed_ips),
        2,
    ));
    out
}

#[derive(Serialize)]
pub(super) struct RuleProvider {
    #[serde(rename = "type")]
    kind: &'static str,
    behavior: &'static str,
    format: &'static str,
    url: String,
    path: String,
    interval: u64,
}

pub(super) fn rule_providers(
    opts: &ExportOptions,
    layout: Layout,
) -> BTreeMap<&'static str, RuleProvider> {
    let mirror = resolve_mrs_mirror(&opts.mrs_mirror_id);
    let mut specs = EXPORT_SHARED_RULE_PROVIDERS.to_vec();
    specs.extend(
        EXPORT_AI_RULE_PROVIDERS
            .iter()
            .map(|&(key, path)| (key, path, "domain")),
    );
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

/// 读取顶层和 AND / OR / NOT 子表达式中的规则集名，生成与自检共用。
pub(super) fn rule_provider_keys(rule: &str) -> impl Iterator<Item = &str> {
    rule.split('(').filter_map(|part| {
        let rest = part.trim_start().strip_prefix("RULE-SET,")?;
        rest.split([',', ')']).next().map(str::trim)
    })
}

fn append_yaml_providers(out: &mut String, providers: BTreeMap<&str, RuleProvider>) {
    out.push_str("rule-providers:\n");
    for (key, provider) in providers {
        let _ = writeln!(out,
            "  {key}:\n    type: {}\n    behavior: {}\n    format: {}\n    url: {}\n    path: {}\n    interval: {}",
            provider.kind, provider.behavior, provider.format, json_str(&provider.url), provider.path, provider.interval);
    }
    out.push_str("\nrules:\n");
}

pub(super) fn append_yaml_policy(
    out: &mut String,
    opts: &ExportOptions,
    layout: Layout,
    direct_ips: &[IpAddr],
    entry_domains: &[String],
    managed_ips: &[IpAddr],
    ops_target: &str,
) {
    append_yaml_providers(out, rule_providers(opts, layout));
    for rule in export_rules(
        opts,
        layout,
        direct_ips,
        entry_domains,
        managed_ips,
        ops_target,
    ) {
        let _ = writeln!(out, "  - {}", json_str(&rule));
    }
    out.push('\n');
    out.push_str(&render_dns_and_sniffer_yaml(
        opts,
        direct_ips,
        entry_domains,
        managed_ips,
        false,
    ));
}

pub(super) struct CollectedProxies {
    pub(super) front_list: Vec<Value>,
    pub(super) landing_list: Vec<Value>,
    pub(super) direct_ips: Vec<IpAddr>,
    pub(super) managed_ips: Vec<IpAddr>,
    pub(super) entry_domains: Vec<String>,
}

pub(super) fn collect_proxies(
    ctxs: &[ExportNodeCtx],
    opts: &ExportOptions,
    is_standalone: bool,
) -> CollectedProxies {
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
        let name = unique_name(format!(
            "前置-{}",
            if f.node_name.is_empty() {
                "Node"
            } else {
                &f.node_name
            }
        ));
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
        if l.direct_landing || !l.dialer_proxy.is_empty() {
            let dialer = (!l.direct_landing).then_some(
                if l.dialer_proxy == crate::constants::EXPORT_CHAIN_FRONT_MARKER {
                    GROUP_FRONT
                } else {
                    l.dialer_proxy.as_str()
                },
            );
            let suffix = if dialer.is_some() {
                "(链式)"
            } else {
                "(直连)"
            };
            let name = unique_name(format!("落地-{base_label}{suffix}"));
            landing_proxies.push(build_proxy_object(l, &name, dialer));
        } else if mode == "direct" || (is_standalone && !has_front) {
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
    let mut entry_domains = Vec::new();
    for proxy in front_proxies.iter().chain(&landing_proxies) {
        if proxy.get("dialer-proxy").is_some() {
            continue;
        }
        if let Some(host) = proxy["server"].as_str() {
            if let Ok(ip) = host.parse::<IpAddr>() {
                if !direct_ips.contains(&ip) {
                    direct_ips.push(ip);
                }
            } else if let Some(domain) = normalize_domain(host) {
                entry_domains.push(domain);
            }
        }
    }
    managed_ips.retain(|ip| !direct_ips.contains(ip));
    CollectedProxies {
        front_list: front_proxies,
        landing_list: landing_proxies,
        direct_ips,
        managed_ips,
        entry_domains,
    }
}

pub(super) fn append_select(out: &mut String, name: &str, members: &[&str], use_airport: bool) {
    let _ = writeln!(
        out,
        "  - name: {}\n    type: select\n    proxies:",
        json_str(name)
    );
    for member in members {
        let _ = writeln!(out, "      - {}", json_str(member));
    }
    if use_airport {
        let _ = writeln!(out, "    use:\n      - {EXPORT_FRONT_PROVIDER}");
    }
    out.push('\n');
}

pub(super) fn append_landing_group(
    out: &mut String,
    names: &[String],
    auto_switch: bool,
    fallback: &str,
) {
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
    let effective = effective_options(opts);
    let opts = &effective;
    let CollectedProxies {
        front_list,
        landing_list,
        direct_ips,
        managed_ips,
        entry_domains,
    } = collect_proxies(ctxs, opts, false);
    let process_mode = json_str(process_mode(opts));
    let test_url = if opts.test_url.trim().is_empty() {
        MIHOMO_DELAY_TEST_URL
    } else {
        opts.test_url.trim()
    };
    let front_url = if opts.front_sub_url.trim().is_empty() {
        "REPLACE_WITH_FRONT_AIRPORT_SUB_URL"
    } else {
        opts.front_sub_url.trim()
    };
    let emit_ops = opts.include_ops_channel && !managed_ips.is_empty();
    let ops_target = if emit_ops { GROUP_OPS } else { "DIRECT" };

    let mut exclude_parts = Vec::new();
    if opts.exclude_high_mult {
        exclude_parts.push(HIGH_MULT_RE2.to_string());
    }
    if !opts.custom_exclude.trim().is_empty() {
        exclude_parts.push(opts.custom_exclude.trim().to_string());
    }
    let exclude_filter = if exclude_parts.is_empty() {
        String::new()
    } else {
        format!("(?i)(?:{})", exclude_parts.join("|"))
    };

    let direct_landings: Vec<String> = landing_list
        .iter()
        .filter(|p| p.get("dialer-proxy").is_none())
        .filter_map(|p| p.get("name").and_then(Value::as_str).map(String::from))
        .collect();
    let has_direct_fb = direct_landings.len() >= 2;
    let landing_names: Vec<String> = landing_list
        .iter()
        .filter_map(|p| p.get("name").and_then(Value::as_str).map(String::from))
        .collect();
    let front_names: Vec<String> = front_list
        .iter()
        .filter_map(|p| p.get("name").and_then(Value::as_str).map(String::from))
        .collect();

    let mut out = String::with_capacity(16_384);
    let _ = write!(out, "# NodeDeck 纯 Rust 离线全平台配置\nmode: rule\nallow-lan: false\nlog-level: error\nunified-delay: true\ntcp-concurrent: true\nfind-process-mode: {process_mode}\nkeep-alive-interval: {EXPORT_KEEP_ALIVE_INTERVAL_SEC}\nkeep-alive-idle: {EXPORT_KEEP_ALIVE_IDLE_SEC}\ngeodata-mode: false\ngeodata-loader: memconservative\n\nprofile:\n  store-selected: true\n  store-fake-ip: true\n\nproxies:\n");
    for p in front_list.iter().chain(landing_list.iter()) {
        out.push_str(&render_proxy_yaml_block(p));
        out.push_str("\n\n");
    }
    let _ = writeln!(
        out,
        "proxy-providers:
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
        json_str(front_url),
        json_str(EXPORT_FRONT_USER_AGENT),
        json_str(&format!("(?i)(?:{INFO_FILTER_RE2})")),
        json_str(test_url)
    );

    out.push_str("proxy-groups:\n");
    let mut fronts: Vec<_> = front_names.iter().map(String::as_str).collect();
    fronts.extend([GROUP_STABLE, GROUP_FAST]);
    append_select(&mut out, GROUP_FRONT, &fronts, true);

    let front_proxy_lines = if front_names.is_empty() {
        String::new()
    } else {
        format!(
            "    proxies:\n{}",
            front_names
                .iter()
                .map(|name| format!("      - {}\n", json_str(name)))
                .collect::<String>()
        )
    };
    let apac_line = if opts.prefer_apac {
        format!("\n    filter: {}", json_str(EXPORT_APAC_FILTER_RE2))
    } else {
        String::new()
    };
    let excl_line = if !exclude_filter.is_empty() {
        format!("\n    exclude-filter: {}", json_str(&exclude_filter))
    } else {
        String::new()
    };
    let _ = writeln!(out, "  - name: \"{GROUP_STABLE}\"\n    type: fallback\n    url: {}\n    interval: {EXPORT_FALLBACK_INTERVAL_SEC}\n    timeout: {EXPORT_FALLBACK_TIMEOUT_MS}\n    lazy: true\n{front_proxy_lines}    use:\n      - {EXPORT_FRONT_PROVIDER}{apac_line}{excl_line}\n", json_str(test_url));
    let _ = writeln!(out, "  - name: \"{GROUP_FAST}\"\n    type: url-test\n    url: {}\n    interval: {EXPORT_URL_TEST_INTERVAL_SEC}\n    tolerance: {EXPORT_URL_TEST_TOLERANCE_MS}\n    lazy: true\n{front_proxy_lines}    use:\n      - {EXPORT_FRONT_PROVIDER}{apac_line}{excl_line}\n", json_str(test_url));

    if has_direct_fb {
        let _ = write!(
            out,
            "  - name: \"{GROUP_HOME_FALLBACK}\"\n    type: fallback\n    proxies:\n"
        );
        for n in &direct_landings {
            let _ = writeln!(out, "      - {}", json_str(n));
        }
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
        (
            GROUP_GOOGLE,
            &[GROUP_LANDING, GROUP_AIRPORT, GROUP_FRONT][..],
        ),
        (GROUP_MEDIA, &gen_order[..]),
        (GROUP_SOCIAL, &gen_order[..]),
        (GROUP_GITHUB, &gen_order[..]),
        (GROUP_DEFAULT, &gen_order[..]),
    ] {
        append_select(&mut out, gname, proxies, opts.allow_group_airport_select);
    }
    append_select(
        &mut out,
        GROUP_AIRPORT,
        &[GROUP_STABLE, GROUP_FAST, GROUP_LANDING, "DIRECT"],
        true,
    );

    append_yaml_policy(
        &mut out,
        opts,
        Layout::AllPlatform,
        &direct_ips,
        &entry_domains,
        &managed_ips,
        ops_target,
    );
    out
}

pub(super) enum DualStackAddr {
    Ip(IpAddr),
    DdnsDomain(String),
}

/// 校验双栈实验第三入口可选 DDNS 域名：须符合合法公网域名格式，拒绝本地保留后缀与裸 IP。
pub(super) fn parse_dual_stack_ddns_domain(raw: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let trimmed = raw.trim().trim_end_matches('.');
    if trimmed.is_empty()
        || trimmed.len() > 253
        || trimmed.parse::<IpAddr>().is_ok()
        || !RE
            .get_or_init(|| Regex::new(DOMAIN_NAME_PATTERN).expect("domain regex"))
            .is_match(trimmed)
    {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let tld = lower.rsplit('.').next().unwrap_or_default();
    if matches!(
        tld,
        "local" | "localhost" | "lan" | "arpa" | "internal" | "invalid"
    ) {
        return None;
    }
    Some(lower)
}

/// 只接受一对直连 IPv4，防止把前置或额外选中的节点当作第三条出口。
pub(super) fn dual_stack_entries<'a>(
    ctxs: &'a [ExportNodeCtx],
    opts: &ExportOptions,
) -> Result<Vec<(&'a ExportNodeCtx, DualStackAddr)>, &'static str> {
    let [main, backup] = ctxs else {
        return Err("双栈 TUN 实验需要且仅需要主、备两个 IPv4 入口");
    };
    if !opts.front_ctxs.is_empty()
        || opts.landing_access_mode != "direct"
        || ctxs.iter().any(|ctx| !ctx.dialer_proxy.is_empty())
    {
        return Err("双栈 TUN 实验只支持直连，请移除前置并将入口接入方式设为直连");
    }
    let ipv4 = |ctx: &ExportNodeCtx| {
        ctx.host
            .trim()
            .parse::<std::net::Ipv4Addr>()
            .map_err(|_| "请为两个入口填写已核实的公网 IPv4 地址")
    };
    let a = ipv4(main)?;
    let b = ipv4(backup)?;
    // 只有两个合成 IPv4 同时属于文档网段时才允许文档 IPv6。
    let synthetic = a.is_documentation() && b.is_documentation();
    if a == b
        || (!main.node_id.is_empty() && main.node_id == backup.node_id)
        || ![a, b]
            .iter()
            .all(|ip| is_globally_routable_ip(IpAddr::V4(*ip), synthetic))
    {
        return Err("请为主、备入口选择两台不同的公网 IPv4 主机");
    }
    let mut entries = vec![
        (main, DualStackAddr::Ip(IpAddr::V4(a))),
        (backup, DualStackAddr::Ip(IpAddr::V4(b))),
    ];
    let raw_v6 = main.public_ipv6.trim();
    if let Ok(address) = raw_v6.parse::<std::net::Ipv6Addr>() {
        let ip = IpAddr::V6(address);
        if is_globally_routable_ip(ip, synthetic) {
            entries.push((main, DualStackAddr::Ip(ip)));
        }
    } else if let Some(domain) = parse_dual_stack_ddns_domain(raw_v6) {
        entries.push((main, DualStackAddr::DdnsDomain(domain)));
    }
    Ok(entries)
}

pub(super) fn dual_stack_stun_rule(port: &str) -> String {
    // 国内域名和字面 IP 在此豁免，交给下方的国内直连规则。
    format!("AND,((NETWORK,UDP),(DST-PORT,{port}),(NOT,((OR,((RULE-SET,cn_domain),(RULE-SET,cn_ip,no-resolve),(RULE-SET,apple_cn_domain),(RULE-SET,microsoft_cn_domain)))))),REJECT")
}

fn dual_stack_tun_rules(
    entry_addrs: &[DualStackAddr],
    opts: &ExportOptions,
) -> Vec<String> {
    let mut rules = Vec::new();
    for addr in entry_addrs {
        match addr {
            DualStackAddr::Ip(ip) => {
                let kind = if ip.is_ipv4() { "IP-CIDR" } else { "IP-CIDR6" };
                rules.push(format!("{kind},{},DIRECT,no-resolve", host_cidr(ip)));
            }
            DualStackAddr::DdnsDomain(domain) => {
                rules.push(format!("DOMAIN,{domain},DIRECT"));
            }
        }
    }
    for cidr in EXPORT_DUAL_STACK_PRIVATE_CIDRS4 {
        rules.push(format!("IP-CIDR,{cidr},DIRECT,no-resolve"));
    }
    for cidr in EXPORT_DUAL_STACK_PRIVATE_CIDRS6 {
        rules.push(format!("IP-CIDR6,{cidr},DIRECT,no-resolve"));
    }
    rules.push("RULE-SET,private_domain,DIRECT".into());
    rules.push("RULE-SET,private_ip,DIRECT,no-resolve".into());

    suffix_rules(&mut rules, EXPORT_DUAL_STACK_CN_IM_DOMAINS, "DIRECT");
    suffix_rules(&mut rules, EXPORT_CN_STUN_DOMAINS, "DIRECT");
    suffix_rules(&mut rules, EXPORT_OVERSEAS_STUN_DOMAINS, "REJECT");
    suffix_rules(&mut rules, EXPORT_DUAL_STACK_EXTRA_STUN_DOMAINS, "REJECT");
    for port in EXPORT_DUAL_STACK_OVERSEAS_STUN_PORTS {
        rules.push(dual_stack_stun_rule(port));
    }

    // 显式分流只能在入口、局域网、国内语音与 STUN 护栏之后生效。
    if opts.device_preset == "mobile_cn" {
        suffix_rules(
            &mut rules,
            crate::constants::EXPORT_MOBILE_DIRECT_DOMAINS,
            "DIRECT",
        );
    }
    append_custom_rules(&mut rules, opts, GROUP_LANDING);
    suffix_rules(&mut rules, EXPORT_ANTI_LOCATION_DOMAINS, "REJECT");
    if opts.include_cn_fallback_direct {
        suffix_rules(&mut rules, CORE_CN_FALLBACK_DOMAINS, "DIRECT");
    }
    rules.push(format!(
        "DOMAIN-SUFFIX,{EXPORT_GOOGLE_CN_DOMAIN},{GROUP_LANDING}"
    ));
    if opts.route_media_to_backup {
        suffix_rules(&mut rules, EXPORT_MEDIA_DOMAINS, GROUP_DUAL_STACK_MEDIA);
        rules.push(format!("RULE-SET,youtube_domain,{GROUP_DUAL_STACK_MEDIA}"));
        rules.push(format!("RULE-SET,netflix_domain,{GROUP_DUAL_STACK_MEDIA}"));
    }
    rules.push(format!("RULE-SET,github_domain,{GROUP_LANDING}"));
    rules.push(format!("RULE-SET,proxy_domain,{GROUP_LANDING}"));
    rules.push("RULE-SET,apple_cn_domain,DIRECT".into());
    rules.push("RULE-SET,microsoft_cn_domain,DIRECT".into());
    rules.push("RULE-SET,cn_domain,DIRECT".into());
    rules.push("RULE-SET,cn_ip,DIRECT,no-resolve".into());
    rules.push(format!("MATCH,{GROUP_LANDING}"));
    dedupe_rules(rules)
}

fn build_dual_stack_tun_yaml(ctxs: &[ExportNodeCtx], opts: &ExportOptions) -> String {
    let Ok(entries) = dual_stack_entries(ctxs, opts) else {
        return String::new();
    };
    let names = &EXPORT_DUAL_STACK_ENTRIES[..entries.len()];
    let mut entry_addrs = Vec::with_capacity(entries.len());
    let mut entry_ips = Vec::with_capacity(entries.len());
    let mut entry_domains = Vec::new();
    let mut out = String::with_capacity(16_384);
    let _ = writeln!(
        out,
        "{EXPORT_DUAL_STACK_TUN_MARKER}\nmode: rule\nallow-lan: false\nlog-level: warning\nunified-delay: true\ntcp-concurrent: true\nfind-process-mode: {}\nkeep-alive-interval: {EXPORT_KEEP_ALIVE_INTERVAL_SEC}\nkeep-alive-idle: {EXPORT_KEEP_ALIVE_IDLE_SEC}\ngeodata-mode: false\ngeodata-loader: memconservative\n\ntun:\n  enable: true\n  stack: mixed\n  strict-route: true\n  auto-route: true\n  auto-detect-interface: true\n  dns-hijack:",
        json_str(process_mode(opts))
    );
    for address in EXPORT_DUAL_STACK_DNS_HIJACK {
        let _ = writeln!(out, "    - {}", json_str(address));
    }
    let _ = writeln!(out, "  inet6-address:\n    - \"{EXPORT_DUAL_STACK_TUN_INET6_ADDRESS}\"\n\nprofile:\n  store-selected: true\n  store-fake-ip: true\n\nproxies:");
    for ((ctx, addr), name) in entries.into_iter().zip(names) {
        let mut proxy = build_proxy_object(ctx, name, None);
        // 固定实际拨号地址，VMess WS 的 SNI 和 Host 仍来自原入站。
        match &addr {
            DualStackAddr::Ip(ip) => {
                proxy["server"] = json!(ip.to_string());
                if ip.is_ipv6() {
                    proxy["ip-version"] = json!("ipv6-prefer");
                }
                entry_ips.push(*ip);
            }
            DualStackAddr::DdnsDomain(domain) => {
                proxy["server"] = json!(domain);
                proxy["ip-version"] = json!("ipv6-prefer");
                entry_domains.push(domain.clone());
            }
        }
        entry_addrs.push(addr);
        out.push_str(&render_proxy_yaml_block(&proxy));
        out.push_str("\n\n");
    }

    let test_url = if opts.test_url.trim().is_empty() {
        MIHOMO_DELAY_TEST_URL
    } else {
        opts.test_url.trim()
    };
    out.push_str("proxy-groups:\n");
    for (name, kind, interval) in [
        (
            GROUP_SELF_FALLBACK,
            "fallback",
            EXPORT_DIRECT_PAIR_INTERVAL_SEC,
        ),
        (GROUP_SELF_FAST, "url-test", EXPORT_URL_TEST_INTERVAL_SEC),
    ] {
        let _ = writeln!(
            out,
            "  - name: {}\n    type: {kind}\n    proxies:",
            json_str(name)
        );
        for member in names {
            let _ = writeln!(out, "      - {}", json_str(member));
        }
        let _ = writeln!(
            out,
            "    url: {}\n    interval: {interval}\n    timeout: {EXPORT_DIRECT_PAIR_TIMEOUT_MS}",
            json_str(test_url)
        );
        if kind == "url-test" {
            let _ = writeln!(
                out,
                "    tolerance: {EXPORT_DIRECT_PAIR_TOLERANCE_MS}\n    lazy: true\n"
            );
        } else {
            out.push_str("    lazy: false\n\n");
        }
    }
    append_select(
        &mut out,
        GROUP_LANDING,
        &[GROUP_SELF_FALLBACK, GROUP_SELF_FAST],
        false,
    );
    if opts.route_media_to_backup {
        append_select(
            &mut out,
            GROUP_DUAL_STACK_MEDIA,
            &[
                EXPORT_DUAL_STACK_ENTRIES[1],
                GROUP_LANDING,
                GROUP_SELF_FALLBACK,
                GROUP_SELF_FAST,
            ],
            false,
        );
    }

    let rules = dual_stack_tun_rules(&entry_addrs, opts);
    let referenced: HashSet<_> = rules
        .iter()
        .flat_map(|rule| rule_provider_keys(rule))
        .collect();
    let mut providers = rule_providers(
        opts,
        if opts.route_media_to_backup {
            Layout::Standalone
        } else {
            Layout::Minimal
        },
    );
    providers.retain(|key, _| referenced.contains(key));
    append_yaml_providers(&mut out, providers);
    for rule in rules {
        let _ = writeln!(out, "  - {}", json_str(&rule));
    }
    out.push('\n');
    let mut domestic: Vec<_> = EXPORT_DUAL_STACK_CN_IM_DOMAINS
        .iter()
        .chain(EXPORT_CN_STUN_DOMAINS)
        .map(|domain| domain.to_string())
        .collect();
    domestic.extend(entry_domains);
    out.push_str(&render_dns_and_sniffer_yaml(
        opts,
        &entry_ips,
        &domestic,
        &[],
        true,
    ));
    out
}

/// 仅处理生成器的结构化字段。保留节点、地址和规则供核对，屏蔽协议凭据与自定义测速 URL。
pub(super) fn redact_dual_stack_preview(content: &str) -> String {
    let Some((header, policy)) = content.split_once("rule-providers:\n") else {
        return String::new();
    };
    let mut out = String::with_capacity(content.len());
    for line in header.lines() {
        if let Some((key, _)) = line.split_once(": ") {
            if matches!(
                key.trim(),
                "uuid"
                    | "password"
                    | "username"
                    | "private-key"
                    | "public-key"
                    | "short-id"
                    | "path"
                    | "Host"
                    | "url"
            ) {
                let _ = writeln!(out, "{key}: \"[redacted]\"");
                continue;
            }
        }
        let _ = writeln!(out, "{line}");
    }
    out.push_str("rule-providers:\n");
    out.push_str(policy);
    out
}

fn distinct_hosts(first: &str, second: &str) -> bool {
    let first = first.trim().trim_end_matches('.');
    let second = second.trim().trim_end_matches('.');
    if first.is_empty() || second.is_empty() {
        return false;
    }
    match (first.parse::<IpAddr>(), second.parse::<IpAddr>()) {
        (Ok(a), Ok(b)) => a.to_canonical() != b.to_canonical(),
        _ => !first.eq_ignore_ascii_case(second),
    }
}

fn is_direct_pair(ctxs: &[ExportNodeCtx], landings: &[Value]) -> bool {
    let ([first, second], [a, b]) = (ctxs, landings) else {
        return false;
    };
    // 按最终拨号方式判定继承直连，VMess WebSocket 的实际 server 还可能由 SNI 指定。
    a.get("dialer-proxy").is_none()
        && b.get("dialer-proxy").is_none()
        && distinct_hosts(&first.host, &second.host)
        && matches!((a["server"].as_str(), b["server"].as_str()), (Some(x), Some(y)) if distinct_hosts(x, y))
}

/// 2. 纯自建无订阅配置，双栈 TUN 仅在显式选择实验布局时启用。
pub fn build_standalone_yaml(ctxs: &[ExportNodeCtx], opts: &ExportOptions) -> String {
    if opts.dual_stack_tun() {
        return build_dual_stack_tun_yaml(ctxs, opts);
    }
    let effective = effective_options(opts);
    let opts = &effective;
    let CollectedProxies {
        front_list,
        landing_list,
        direct_ips,
        managed_ips,
        entry_domains,
    } = collect_proxies(ctxs, opts, true);
    let process_mode = json_str(process_mode(opts));
    let test_url = if opts.test_url.trim().is_empty() {
        MIHOMO_DELAY_TEST_URL
    } else {
        opts.test_url.trim()
    };
    let minimal = opts.standalone_layout == "minimal";
    let has_front = !front_list.is_empty();
    let emit_ops = opts.include_ops_channel && !managed_ips.is_empty();
    let ops_target = if emit_ops { GROUP_OPS } else { "DIRECT" };

    let front_names: Vec<String> = front_list
        .iter()
        .filter_map(|p| p.get("name").and_then(Value::as_str).map(String::from))
        .collect();
    let landing_names: Vec<String> = landing_list
        .iter()
        .filter_map(|p| p.get("name").and_then(Value::as_str).map(String::from))
        .collect();
    let dual = opts.standalone_layout == "dual_landing" && landing_names.len() >= 2;
    let has_direct_fb = landing_names.len() >= 2;

    let mut out = String::with_capacity(12_288);
    let _ = writeln!(out, "# NodeDeck 纯自建无订阅配置 · {}\nmode: rule\nallow-lan: false\nlog-level: warning\nunified-delay: true\ntcp-concurrent: true\nfind-process-mode: {process_mode}\nkeep-alive-interval: {EXPORT_KEEP_ALIVE_INTERVAL_SEC}\nkeep-alive-idle: {EXPORT_KEEP_ALIVE_IDLE_SEC}\ngeodata-mode: false\ngeodata-loader: memconservative\n\nprofile:\n  store-selected: true\n  store-fake-ip: true\n\nproxies:", opts.standalone_layout);
    for p in front_list.iter().chain(landing_list.iter()) {
        out.push_str(&render_proxy_yaml_block(p));
        out.push_str("\n\n");
    }

    out.push_str("proxy-groups:\n");
    if has_front {
        if front_names.len() >= 2 {
            let _ = write!(
                out,
                "  - name: \"{GROUP_FRONT_FALLBACK}\"\n    type: fallback\n    proxies:\n"
            );
            for n in &front_names {
                let _ = writeln!(out, "      - {}", json_str(n));
            }
            let _ = writeln!(out, "    url: {}\n    interval: {EXPORT_FALLBACK_INTERVAL_SEC}\n    timeout: {EXPORT_FALLBACK_TIMEOUT_MS}\n    lazy: true\n", json_str(test_url));
        }
        let mut fronts: Vec<_> = front_names.iter().map(String::as_str).collect();
        if front_names.len() >= 2 {
            fronts.insert(0, GROUP_FRONT_FALLBACK);
        }
        append_select(&mut out, GROUP_FRONT, &fronts, false);
    }
    if has_direct_fb {
        let direct_pair = !has_front && is_direct_pair(ctxs, &landing_list);
        for (name, kind) in [
            (GROUP_SELF_FALLBACK, "fallback"),
            (GROUP_SELF_FAST, "url-test"),
        ] {
            let _ = write!(
                out,
                "  - name: {}\n    type: {kind}\n    proxies:\n",
                json_str(name)
            );
            for n in &landing_names {
                let _ = writeln!(out, "      - {}", json_str(n));
            }
            if direct_pair {
                let _ = writeln!(out, "    url: {}\n    interval: {EXPORT_DIRECT_PAIR_INTERVAL_SEC}\n    timeout: {EXPORT_DIRECT_PAIR_TIMEOUT_MS}", json_str(test_url));
                if kind == "url-test" {
                    let _ = writeln!(
                        out,
                        "    tolerance: {EXPORT_DIRECT_PAIR_TOLERANCE_MS}\n    lazy: true\n"
                    );
                } else {
                    // 即使暂时没有流量，也要检查主线是否恢复。
                    out.push_str("    lazy: false\n\n");
                }
            } else {
                let _ = writeln!(out, "    url: {}\n    interval: {EXPORT_URL_TEST_INTERVAL_SEC}\n    tolerance: {EXPORT_URL_TEST_TOLERANCE_MS}\n    timeout: {EXPORT_FALLBACK_TIMEOUT_MS}\n    lazy: true\n", json_str(test_url));
            }
        }
    }
    let fallback = if has_front { GROUP_FRONT } else { "DIRECT" };
    let mut members: Vec<_> = landing_names.iter().map(String::as_str).collect();
    if has_direct_fb {
        members.splice(0..0, [GROUP_SELF_FALLBACK, GROUP_SELF_FAST]);
    }
    if members.is_empty() {
        members.push(fallback);
    }
    append_select(&mut out, GROUP_LANDING, &members, false);

    if !minimal {
        for name in [GROUP_AI, GROUP_GOOGLE] {
            append_select(&mut out, name, &[GROUP_LANDING, fallback], false);
        }
        let mut daily = vec![GROUP_LANDING, fallback];
        if dual {
            daily.insert(0, &landing_names[1]);
        }
        append_select(&mut out, GROUP_DAILY, &daily, false);
        append_select(
            &mut out,
            GROUP_DEFAULT,
            &[GROUP_DAILY, GROUP_LANDING, fallback],
            false,
        );
    }
    if emit_ops {
        let alt = if has_front {
            GROUP_FRONT
        } else {
            GROUP_LANDING
        };
        append_select(&mut out, GROUP_OPS, &["DIRECT", alt], false);
    }

    append_yaml_policy(
        &mut out,
        opts,
        if minimal {
            Layout::Minimal
        } else {
            Layout::Standalone
        },
        &direct_ips,
        &entry_domains,
        &managed_ips,
        ops_target,
    );
    out
}
