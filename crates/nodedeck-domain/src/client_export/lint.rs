use super::*;
use crate::constants::{
    EXPORT_DUAL_STACK_CN_IM_DOMAINS, EXPORT_DUAL_STACK_DNS_HIJACK, EXPORT_DUAL_STACK_ENTRIES,
    EXPORT_DUAL_STACK_OVERSEAS_STUN_PORTS, EXPORT_DUAL_STACK_TUN_INET6_ADDRESS,
    EXPORT_DUAL_STACK_TUN_MARKER, EXPORT_FAKE_IP_RANGE6, GROUP_DUAL_STACK_MEDIA,
    GROUP_SELF_FALLBACK, GROUP_SELF_FAST,
};

/// 仅解析本生成器的顶层 YAML 段，避免节点名称、注释或 DNS 文本冒充规则。
pub(super) fn yaml_section<'a>(content: &'a str, header: &str) -> impl Iterator<Item = &'a str> {
    content
        .split_once(header)
        .map_or("", |(_, rest)| rest)
        .lines()
        .take_while(|line| line.is_empty() || line.starts_with(' '))
        .filter(|line| !line.trim().is_empty())
}

pub(super) fn lint_rule_order(rules: &[String], errors: &mut Vec<String>) {
    // 顺序只看顶层匹配项，QUIC 的 NOT/OR 中也会引用同名国内集。
    let mut positions = BTreeMap::new();
    for (index, rule) in rules.iter().enumerate() {
        let mut fields = rule.split(',');
        if let (Some(kind @ ("DOMAIN-SUFFIX" | "RULE-SET")), Some(key)) =
            (fields.next(), fields.next())
        {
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
    before(
        location,
        EXPORT_APPLE_LOCATION_DOMAIN,
        apple,
        "apple_cn_domain",
    );
    for (pos, key) in [
        (apple, "apple_cn_domain"),
        (microsoft, "microsoft_cn_domain"),
        (cn, "cn_domain"),
    ] {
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
pub(super) struct ExportRefs {
    name: String,
    #[serde(default)]
    server: Option<String>,
    #[serde(rename = "dialer-proxy")]
    dialer: Option<String>,
    #[serde(default)]
    udp: Option<bool>,
    #[serde(default)]
    proxies: Vec<String>,
    #[serde(default, rename = "use")]
    uses: Vec<String>,
}

pub(super) fn yaml_string(raw: &str) -> String {
    let raw = raw.trim();
    serde_json::from_str(raw).unwrap_or_else(|_| raw.trim_matches('\'').to_owned())
}

// 生成器使用块列表，兼容单项和行内静态列表。
pub(super) fn yaml_members(raw: &str) -> Vec<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Vec::new();
    }
    if let Some(items) = raw.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return serde_json::from_str(raw).unwrap_or_else(|_| {
            items
                .split(',')
                .filter(|s| !s.trim().is_empty())
                .map(yaml_string)
                .collect()
        });
    }
    vec![yaml_string(raw)]
}

pub(super) fn yaml_refs(content: &str, section: &str) -> Vec<ExportRefs> {
    let mut entries = Vec::new();
    let mut list = "";
    for line in yaml_section(content, section) {
        if let Some(name) = line.strip_prefix("  - name: ") {
            entries.push(ExportRefs {
                name: yaml_string(name),
                ..Default::default()
            });
            list = "";
        } else if let Some(entry) = entries.last_mut() {
            if let Some(member) = line.strip_prefix("      - ") {
                match list {
                    "proxies" => entry.proxies.push(yaml_string(member)),
                    "use" => entry.uses.push(yaml_string(member)),
                    _ => {}
                }
            } else if let Some((field, value)) =
                line.strip_prefix("    ").and_then(|s| s.split_once(':'))
            {
                list = field;
                match field {
                    "server" => entry.server = Some(yaml_string(value)),
                    "dialer-proxy" => entry.dialer = Some(yaml_string(value)),
                    "udp" => entry.udp = value.trim().parse::<bool>().ok(),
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
pub(super) fn has_proxy_cycle(graph: &[Vec<usize>]) -> bool {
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

pub(super) fn lint_references(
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
                errors.push(format!(
                    "节点 {} 的 dialer-proxy 引用无效：{target}",
                    proxy.name
                ));
            }
        }
    }
    let group_names: HashSet<_> = groups.iter().map(|g| g.name.as_str()).collect();
    for (i, group) in groups.iter().enumerate() {
        for member in &group.proxies {
            if let Some(&next) = names.get(member.as_str()) {
                graph[proxies.len() + i].push(next);
            } else if !EXPORT_BUILTIN_TARGETS.contains(&member.as_str()) {
                errors.push(format!(
                    "策略组 {} 的静态成员引用无效：{member}",
                    group.name
                ));
            }
        }
        for key in &group.uses {
            if !proxy_providers.contains(key) {
                errors.push(format!(
                    "策略组 {} 的 use 引用 {key} 未在 proxy-providers 中定义",
                    group.name
                ));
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
        for key in rule_provider_keys(rule) {
            lint_retired_provider(key, errors);
            if !providers.contains(key) && missing.insert(key) {
                errors.push(format!("RULE-SET,{key} 未在 rule-providers 中定义"));
            }
        }
    }
    lint_rule_order(rules, errors);
}

pub(super) fn lint_retired_provider(value: &str, errors: &mut Vec<String>) {
    let normalized = value.replace('\\', "/");
    let path = normalized
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .trim_end_matches('/');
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
pub(super) fn lint_vendor_provider(key: &str, url: &str, path: &str, errors: &mut Vec<String>) {
    for value in [key, url, path] {
        lint_retired_provider(value, errors);
    }
    let Some(vendor) = key.strip_suffix("_cn_domain") else {
        return;
    };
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

pub(super) fn lint_provider_graph(
    content: &str,
    proxies: &[ExportRefs],
    groups: &[ExportRefs],
    errors: &mut Vec<String>,
) {
    let mut providers: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut current = String::new();
    for line in yaml_section(content, "\nproxy-providers:\n") {
        if line.starts_with("  ") && !line.starts_with("   ") {
            current = yaml_string(line.trim().trim_end_matches(':'));
            providers.entry(current.clone()).or_default();
        } else if let Some((key, target)) = line.trim().split_once(':') {
            if matches!(key, "proxy" | "dialer-proxy") {
                providers
                    .entry(current.clone())
                    .or_default()
                    .push(yaml_string(target));
            }
        }
    }
    let nodes: Vec<_> = proxies.iter().chain(groups).collect();
    let names: HashMap<_, _> = nodes
        .iter()
        .enumerate()
        .map(|(i, node)| (node.name.as_str(), i))
        .collect();
    let provider_indices: HashMap<_, _> = providers
        .keys()
        .enumerate()
        .map(|(i, name)| (name.as_str(), nodes.len() + i))
        .collect();
    let mut graph = vec![Vec::new(); nodes.len() + providers.len()];
    for (index, node) in nodes.iter().enumerate() {
        for target in node.dialer.iter().chain(node.proxies.iter()) {
            if let Some(next) = names.get(target.as_str()) {
                graph[index].push(*next);
            }
        }
        for provider in &node.uses {
            if let Some(next) = provider_indices.get(provider.as_str()) {
                graph[index].push(*next);
            }
        }
    }
    for (name, targets) in &providers {
        for target in targets {
            if let Some(next) = names.get(target.as_str()) {
                graph[provider_indices[name.as_str()]].push(*next);
            } else if !EXPORT_BUILTIN_TARGETS.contains(&target.as_str()) {
                errors.push(format!("proxy-provider {name} 的代理目标未定义：{target}"));
            }
        }
    }
    if has_proxy_cycle(&graph) {
        errors.push("检测到 proxy-provider 代理循环依赖".into());
    }
}

pub(super) fn lint_yaml(content: &str, errors: &mut Vec<String>) {
    let experiment = content
        .lines()
        .any(|line| line == EXPORT_DUAL_STACK_TUN_MARKER);
    if content.contains('\t') {
        errors.push("YAML 包含非法 Tab 缩进".into());
    }
    let mut providers = HashSet::new();
    let mut lines = yaml_section(content, "\nrule-providers:\n").peekable();
    while let Some(line) = lines.next() {
        let Some(key) = line.strip_prefix("  ").and_then(|s| s.strip_suffix(':')) else {
            continue;
        };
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
        .filter_map(|line| {
            line.strip_suffix(':')
                .or_else(|| line.split_once(": ").map(|(key, _)| key))
        })
        .map(yaml_string)
        .collect();
    lint_references(
        &proxies,
        &groups,
        &rules,
        &providers,
        &proxy_providers,
        errors,
    );
    lint_provider_graph(content, &proxies, &groups, errors);
    let dns: Vec<_> = yaml_section(content, "\ndns:\n").collect();
    if !experiment
        && (!content.lines().any(|line| line == "ipv6: false") || !dns.contains(&"  ipv6: false"))
    {
        errors.push("缺少顶层/DNS 双层 ipv6: false 护栏".into());
    }
    if !dns.contains(&"  respect-rules: true") {
        errors.push("DNS 缺少 respect-rules: true".into());
    }
    if !dns.contains(&"  fake-ip-filter-mode: blacklist") {
        errors.push("缺少 fake-ip-filter-mode: blacklist".into());
    }
    let actual = dns
        .iter()
        .skip_while(|line| **line != "  nameserver-policy:")
        .skip(1);
    let direct_google = rules.iter().any(|rule| {
        rule == &format!("DOMAIN-SUFFIX,{EXPORT_GOOGLE_CN_DOMAIN},DIRECT")
            || rule == &format!("DOMAIN,{EXPORT_GOOGLE_CN_DOMAIN},DIRECT")
    });
    let expected = dns_policies().into_iter().map(|(key, servers)| {
        let servers = if direct_google && key == format!("+.{EXPORT_GOOGLE_CN_DOMAIN}") {
            EXPORT_DNS_DOMESTIC
        } else {
            servers
        };
        format!("    {}: {}", json_str(&key), json!(servers))
    });
    if !actual.take(dns_policies().len()).copied().eq(expected) {
        errors.push(format!(
            "DNS +.{EXPORT_GOOGLE_CN_DOMAIN} 海外 DoH 或国内策略顺序错误"
        ));
    }
    let mut policy_keys = HashSet::new();
    for line in dns
        .iter()
        .skip_while(|line| **line != "  nameserver-policy:")
        .skip(1)
    {
        if let Some((key, _)) = line.trim().split_once(": ") {
            if !policy_keys.insert(key) {
                errors.push(format!("DNS 策略键重复：{key}"));
            }
        }
    }
    if dns
        .iter()
        .any(|line| matches!(line.trim(), "- \"*.cn\"" | "- \"+.cn\""))
    {
        errors.push("fake-ip-filter 禁止通配整个 cn 后缀".into());
    }
    if experiment {
        // 通用引用报错会回显节点名、策略键等外部文本。实验模式只返回固定诊断。
        if !errors.is_empty() {
            errors.clear();
            errors.push("实验配置的 YAML、策略引用或 DNS 结构无效".into());
        }
        if !content.lines().any(|line| line == "ipv6: true") {
            errors.push("实验防漏模式缺少顶层 ipv6: true".into());
        }
        let expected_range6 = format!("  fake-ip-range6: {EXPORT_FAKE_IP_RANGE6}");
        if !dns.contains(&"  ipv6: true")
            || !dns.contains(&"  enable: true")
            || !dns.contains(&expected_range6.as_str())
        {
            errors.push("实验双栈防漏模式要求 DNS 已启用、ipv6: true 且配置隔离 fake-ip-range6".into());
        }
        lint_dual_stack_tun(content, &proxies, &groups, &rules, errors);
    }
}

fn tun_list<'a>(tun: &[&'a str], field: &str) -> Vec<&'a str> {
    tun.iter()
        .skip_while(|line| **line != field)
        .skip(1)
        .map_while(|line| line.strip_prefix("    - "))
        .map(|value| value.trim_matches('"'))
        .collect()
}

fn lint_dual_stack_tun(
    content: &str,
    proxies: &[ExportRefs],
    groups: &[ExportRefs],
    rules: &[String],
    errors: &mut Vec<String>,
) {
    if proxies.iter().any(|proxy| proxy.udp != Some(true)) {
        errors.push("实验防漏模式要求全节点显式 udp: true".into());
    }
    let tun: Vec<_> = yaml_section(content, "\ntun:\n").collect();
    for field in [
        "  enable: true",
        "  strict-route: true",
        "  auto-route: true",
        "  auto-detect-interface: true",
    ] {
        if !tun.contains(&field) {
            errors.push(format!("实验防漏模式缺少 TUN 护栏 {}", field.trim()));
        }
    }
    let hijack = tun_list(&tun, "  dns-hijack:");
    if !EXPORT_DUAL_STACK_DNS_HIJACK
        .iter()
        .all(|endpoint| hijack.contains(endpoint))
    {
        errors.push("实验防漏模式 DNS 劫持必须同时覆盖 IPv4/IPv6".into());
    }
    if tun_list(&tun, "  inet6-address:") != [EXPORT_DUAL_STACK_TUN_INET6_ADDRESS] {
        errors.push("实验防漏模式 inet6-address 必须是 ULA 数组".into());
    }

    let names: Vec<_> = proxies.iter().map(|proxy| proxy.name.as_str()).collect();
    if !(2..=3).contains(&names.len())
        || names != EXPORT_DUAL_STACK_ENTRIES[..names.len()]
        || [GROUP_SELF_FALLBACK, GROUP_SELF_FAST].iter().any(|name| {
            !groups
                .iter()
                .any(|group| group.name == *name && group.proxies == names)
        })
    {
        errors.push("双栈入口和两组成员必须依次为主 IPv4、备 IPv4、可选主 IPv6".into());
    }
    for (index, proxy) in proxies.iter().enumerate() {
        let Some(server) = proxy.server.as_deref() else {
            errors.push("双栈入口缺少 server 地址".into());
            continue;
        };
        if let Ok(ip) = server.parse::<IpAddr>() {
            let kind = if ip.is_ipv4() { "IP-CIDR" } else { "IP-CIDR6" };
            let expected = format!("{kind},{},DIRECT,no-resolve", host_cidr(&ip));
            if ip.is_ipv6() != (index == 2) || rules.get(index) != Some(&expected) {
                errors.push("入口 IPv4 /32、IPv6 /128 必须在规则首部直连".into());
            }
        } else if index == 2 {
            if let Some(domain) = parse_dual_stack_ddns_domain(server) {
                let expected = format!("DOMAIN,{domain},DIRECT");
                if rules.get(index) != Some(&expected)
                    || !content.contains(&format!("- \"+.{domain}\""))
                {
                    errors.push("双栈第三入口 DDNS 域名必须在规则首部直连并豁免 Fake-IP".into());
                }
            } else {
                errors.push("双栈第三入口 server 必须为裸 IPv6 地址或合法 DDNS 域名".into());
            }
        } else {
            errors.push("双栈主备 IPv4 入口 server 必须为裸 IPv4 地址".into());
        }
    }
    if rules
        .iter()
        .any(|rule| rule.ends_with(&format!(",{GROUP_DUAL_STACK_MEDIA}")))
        && !groups.iter().any(|group| {
            group.name == GROUP_DUAL_STACK_MEDIA
                && group.proxies.first().map(String::as_str) == Some(EXPORT_DUAL_STACK_ENTRIES[1])
                && group.proxies.iter().any(|member| member == GROUP_LANDING)
        })
    {
        errors.push("双栈影音分流组必须默认指向备入口并包含落地出口回退".into());
    }
    let position = |wanted: &str| rules.iter().position(|rule| rule == wanted);
    let cn_domain = position("RULE-SET,cn_domain,DIRECT");
    let cn_ip = position("RULE-SET,cn_ip,DIRECT,no-resolve");
    let fallback = position(&format!("MATCH,{GROUP_LANDING}"));
    if rules.iter().any(|rule| rule == "IP-CIDR6,::/0,REJECT,no-resolve")
        || !matches!((cn_domain, cn_ip, fallback),
            (Some(d), Some(ip), Some(last)) if d < ip && ip + 1 == last)
    {
        errors.push("国内直连与双栈最终出口顺序无效（禁止 ::/0 REJECT 阻断境外 IPv6）".into());
    }
    let first_stun = position(&format!(
        "DOMAIN-SUFFIX,{},REJECT",
        EXPORT_OVERSEAS_STUN_DOMAINS[0]
    ));
    if EXPORT_DUAL_STACK_CN_IM_DOMAINS.iter().any(|domain| {
        let direct = position(&format!("DOMAIN-SUFFIX,{domain},DIRECT"));
        !matches!((direct, first_stun), (Some(i), Some(s)) if i < s)
    }) || EXPORT_DUAL_STACK_OVERSEAS_STUN_PORTS.iter().any(|port| {
        let block = position(&dual_stack_stun_rule(port));
        !matches!((first_stun, block, cn_domain), (Some(s), Some(i), Some(d)) if s < i && i < d)
    }) {
        errors.push("国内语音放行或境外 STUN 端口护栏无效".into());
    }
}

pub(super) fn lint_bettbox(content: &str, errors: &mut Vec<String>) {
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
        || !script.contains("config.rules = member.rules.slice()")
    {
        errors.push("Bettbox 缺少 rule-providers 旧厂商过滤、合并或 rules 注入".into());
    }
    if !script.contains(BETTBOX_PROXY_OVERRIDE)
        || member["builtinTargets"] != json!(EXPORT_BUILTIN_TARGETS)
    {
        errors.push("Bettbox 节点或策略组覆写逻辑不完整".into());
    }
    let proxy_providers = member["proxy-providers"]
        .as_object()
        .map(|definitions| definitions.keys().cloned().collect())
        .unwrap_or_default();
    let parse_refs = |key: &str| Vec::<ExportRefs>::deserialize(&member[key]);
    match (
        parse_refs("frontNodes"),
        parse_refs("landingNodes"),
        parse_refs("proxy-groups"),
    ) {
        (Ok(mut proxies), Ok(landings), Ok(groups)) => {
            proxies.extend(landings);
            if groups.first().is_none_or(|g| g.name != GROUP_FRONT) {
                errors.push("Bettbox 缺少首位前置策略组".into());
            }
            match Vec::<String>::deserialize(&member["rules"]) {
                Ok(rules) => lint_references(
                    &proxies,
                    &groups,
                    &rules,
                    &providers,
                    &proxy_providers,
                    errors,
                ),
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
    let direct_google = member["rules"].as_array().is_some_and(|rules| {
        rules.iter().any(|rule| {
            rule.as_str().is_some_and(|rule| {
                rule == format!("DOMAIN-SUFFIX,{EXPORT_GOOGLE_CN_DOMAIN},DIRECT")
                    || rule == format!("DOMAIN,{EXPORT_GOOGLE_CN_DOMAIN},DIRECT")
            })
        })
    });
    let mut expected = dns_policies();
    if direct_google {
        expected[0].1 = EXPORT_DNS_DOMESTIC;
    }
    if !member["dnsPolicies"].as_array().is_some_and(|actual| {
        actual.get(..expected.len()) == json!(expected).as_array().map(Vec::as_slice)
    }) {
        errors.push(format!(
            "DNS +.{EXPORT_GOOGLE_CN_DOMAIN} 解析或国内策略顺序错误"
        ));
    }
    let mut policy_keys = HashSet::new();
    for policy in member["dnsPolicies"].as_array().into_iter().flatten() {
        if let Some(key) = policy.get(0).and_then(Value::as_str) {
            if !policy_keys.insert(key) {
                errors.push(format!("DNS 策略键重复：{key}"));
            }
        }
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
    ExportValidation {
        ok: errors.is_empty(),
        errors,
        ..Default::default()
    }
}
