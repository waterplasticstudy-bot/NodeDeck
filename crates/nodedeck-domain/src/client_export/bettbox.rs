use super::*;

// 成品门禁核对整段覆写，避免在白名单复制与最终赋值之间混入旧订阅字段。
pub(super) const BETTBOX_DNS_OVERRIDE: &str = r#"  const policy = {};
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
pub(super) fn bettbox_groups(
    fronts: &[Value],
    landings: &[Value],
    airport_first: bool,
    ops: bool,
) -> Vec<Value> {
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
        groups
            .push(json!({"name": name, "type": "select", "proxies": [GROUP_LANDING, GROUP_FRONT]}));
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
        groups
            .push(json!({"name": GROUP_OPS, "type": "select", "proxies": ["DIRECT", GROUP_FRONT]}));
    }
    groups
}

pub(super) const BETTBOX_RULE_PROVIDER_OVERRIDE: &str = r#"  function isRetiredProvider(key, provider) {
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

pub(super) const BETTBOX_PROXY_OVERRIDE: &str = r#"  const injected = [...member.frontNodes, ...member.landingNodes];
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
    let effective = effective_options(opts);
    let opts = &effective;
    let CollectedProxies {
        front_list,
        landing_list,
        direct_ips,
        managed_ips,
        entry_domains,
    } = collect_proxies(ctxs, opts, false);
    let emit_ops = opts.include_ops_channel && !managed_ips.is_empty();
    let ops_target = if emit_ops { GROUP_OPS } else { "DIRECT" };
    let groups = bettbox_groups(
        &front_list,
        &landing_list,
        opts.default_outbound_mode == "airport",
        emit_ops,
    );
    let member_cfg = json!({
        "frontNodes": front_list,
        "landingNodes": landing_list,
        "proxy-groups": groups,
        "builtinTargets": EXPORT_BUILTIN_TARGETS,
        "cnOnlyVendors": EXPORT_CN_ONLY_VENDORS,
        "processMode": process_mode(opts),
        "devicePreset": opts.device_preset,
        "rule-providers": rule_providers(opts, Layout::Bettbox),
        "rules": export_rules(opts, Layout::Bettbox, &direct_ips, &entry_domains, &managed_ips, ops_target),
        "dns": dns_settings(opts, &entry_domains),
        "preservedDnsKeys": EXPORT_BETTBOX_PRESERVED_DNS_KEYS,
        "dnsPolicies": merged_dns_policies(opts, &entry_domains),
        "sniffer": sniffer_settings(&direct_ips, &entry_domains, &managed_ips),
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
  if (member.devicePreset === "mobile_cn") config["allow-lan"] = false;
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
