//! 统一多机多厂家节点池、月费去重计算、智能粘贴解析与动态出口旗帜推断（铁律 #3 唯一真源）

use crate::constants::{
    ASSET_DETAILS_KEY, DEFAULT_HOST_EXIT_API_URL, DEFAULT_NAT_SINGBOX_CONFIG, DEFAULT_SERVICE_PORT,
    DEFAULT_SSH_PORT, DEFAULT_SSH_USER, DEFAULT_VPS_SINGBOX_CONFIG, EXIT_CODE_PATTERN,
    MAIN_VPS_NODE_ID, PROFILE_ID_PATTERN, TRAFFIC_RESET_DAY_MAX, TRAFFIC_RESET_DAY_MIN,
};
use crate::format::{calc_monthly_cost, country_flag};
use crate::model::{AppConfig, EngineProfileConfig, ExitAdapterConfig, ManagedNode};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use regex::Regex;
use std::collections::{BTreeMap, HashSet};
use std::net::IpAddr;
use std::sync::OnceLock;
use url::Url;

static EXIT_RE: OnceLock<Regex> = OnceLock::new();
static PROFILE_RE: OnceLock<Regex> = OnceLock::new();

pub fn is_valid_exit_code(code: &str) -> bool {
    EXIT_RE
        .get_or_init(|| Regex::new(EXIT_CODE_PATTERN).expect("exit regex"))
        .is_match(code.trim())
}

pub fn infer_exit_flag(code: &str, label: &str) -> &'static str {
    let probe = format!("{} {}", code, label).to_ascii_lowercase();
    let rules: &[(&[&str], &str)] = &[
        (&["us", "usa", "america", "at&t", "los angeles", "new york", "seattle", "美国", "洛杉矶", "硅谷"], "🇺🇸"),
        (&["jp", "japan", "softbank", "ntt", "kddi", "tokyo", "osaka", "日本", "东京", "大阪"], "🇯🇵"),
        (&["hk", "hkt", "hgc", "hkbn", "hong kong", "香港"], "🇭🇰"),
        (&["sg", "sgv", "singapore", "viewqwest", "新加坡", "狮城"], "🇸🇬"),
        (&["tw", "hinet", "taiwan", "taipei", "台湾", "台北"], "🇹🇼"),
        (&["kr", "korea", "seoul", "skt", "韩国", "首尔"], "🇰🇷"),
        (&["au", "australia", "sydney", "澳洲", "澳大利亚"], "🇦🇺"),
        (&["mo", "mos", "macau", "ctm", "澳门"], "🇲🇴"),
        (&["my", "malaysia", "马来"], "🇲🇾"),
        (&["uk", "gb", "britain", "london", "英国", "伦敦"], "🇬🇧"),
        (&["de", "germany", "frankfurt", "德国", "法兰克福"], "🇩🇪"),
        (&["fr", "france", "paris", "法国", "巴黎"], "🇫🇷"),
        (&["nl", "netherlands", "amsterdam", "荷兰"], "🇳🇱"),
        (&["ca", "canada", "toronto", "加拿大"], "🇨🇦"),
        (&["direct", "直连", "默认"], "🌐"),
    ];
    for (keys, flag) in rules {
        if keys.iter().any(|k| probe.contains(k)) {
            return flag;
        }
    }
    let prefix = code.trim().chars().take(2).collect::<String>();
    country_flag(&prefix)
}

pub fn is_primary_bound(cfg: &AppConfig) -> bool {
    !cfg.host.trim().is_empty()
}

pub fn is_monitor_only(node: &ManagedNode) -> bool {
    node.engine_profile.engine_hint == "monitor_only"
}

pub fn is_unified_vps(cfg: &AppConfig, node_id: &str, no_python_ids: &HashSet<String>) -> bool {
    if node_id == MAIN_VPS_NODE_ID {
        return is_primary_bound(cfg);
    }
    cfg.nat_nodes.iter().any(|n| {
        n.id == node_id
            && n.node_role == "vps"
            && !n.public_ip.trim().is_empty()
            && n.ssh_port > 0
            && !no_python_ids.contains(node_id)
    })
}

/// 将主 VPS 与全部附加节点归一化为统一 ManagedNode 列表
pub fn normalize_node_pool(cfg: &AppConfig) -> Vec<ManagedNode> {
    let mut out = Vec::with_capacity(cfg.nat_nodes.len() + 1);
    if is_primary_bound(cfg) {
        let mut ep = cfg.engine_profile.clone();
        if ep.config_path.is_empty() {
            ep.config_path = DEFAULT_VPS_SINGBOX_CONFIG.to_string();
        }
        out.push(ManagedNode {
            id: MAIN_VPS_NODE_ID.to_string(),
            is_primary: true,
            node_role: "vps".to_string(),
            topology_role: cfg.topology_role.clone(),
            name: if cfg.name.is_empty() { "My Primary VPS".into() } else { cfg.name.clone() },
            region: if cfg.region.is_empty() { "US".into() } else { cfg.region.clone() },
            provider_name: if cfg.provider_name.is_empty() { "默认主 VPS".into() } else { cfg.provider_name.clone() },
            group_name: if cfg.group_name.is_empty() { "主力节点".into() } else { cfg.group_name.clone() },
            host: cfg.host.clone(),
            ssh_port: if cfg.ssh_port == 0 { DEFAULT_SSH_PORT } else { cfg.ssh_port },
            service_port: if cfg.service_port == 0 { DEFAULT_SERVICE_PORT } else { cfg.service_port },
            ssh_user: if cfg.user.is_empty() { DEFAULT_SSH_USER.into() } else { cfg.user.clone() },
            ssh_key_path: cfg.key_path.clone(),
            reality_public_key: cfg.reality_public_key.clone(),
            monthly_quota_gb: cfg.monthly_quota_gb,
            traffic_billing_mode: cfg.traffic_billing_mode.clone(),
            traffic_reset_day: cfg.traffic_reset_day.filter(|d| (TRAFFIC_RESET_DAY_MIN..=TRAFFIC_RESET_DAY_MAX).contains(d)),
            port_bandwidth_mbps: cfg.port_bandwidth_mbps,
            price_cny: cfg.price_cny,
            billing_cycle: if cfg.billing_cycle.is_empty() { "monthly".into() } else { cfg.billing_cycle.clone() },
            billing_included_in_account: cfg.billing_included_in_account,
            provider_profile_id: cfg.provider_profile_id.clone(),
            expires_at: cfg.expires_at.clone(),
            auto_renew: cfg.auto_renew,
            plan: cfg.plan.clone(),
            portal_url: cfg.portal_url.clone(),
            notes: cfg.notes.clone(),
            asset_details: cfg.extra.get(ASSET_DETAILS_KEY)
                .or_else(|| cfg.primary_node_metadata.as_ref()?.extra.get(ASSET_DETAILS_KEY))
                .filter(|value| value.is_object())
                .cloned(),
            engine_profile: ep,
            exit_adapter: ExitAdapterConfig {
                adapter_type: "none".into(),
                ..Default::default()
            },
        });
    }

    for n in &cfg.nat_nodes {
        let role = if n.node_role == "vps" { "vps" } else { "nat" };
        let default_adapter = if role == "nat" { "auto_host_api" } else { "none" };
        let mut adapter = n.exit_adapter.clone();
        if adapter.adapter_type.is_empty() {
            adapter.adapter_type = default_adapter.to_string();
        }
        if adapter.api_base_url.is_empty() && adapter.adapter_type == "auto_host_api" {
            adapter.api_base_url = DEFAULT_HOST_EXIT_API_URL.to_string();
        }
        let cfg_path = if !n.engine_profile.config_path.is_empty() {
            n.engine_profile.config_path.clone()
        } else if !n.singbox_config_path.is_empty() {
            n.singbox_config_path.clone()
        } else if role == "vps" {
            DEFAULT_VPS_SINGBOX_CONFIG.to_string()
        } else {
            DEFAULT_NAT_SINGBOX_CONFIG.to_string()
        };
        let provider = if !n.provider_name.trim().is_empty() {
            n.provider_name.trim().to_string()
        } else if !n.provider_profile_id.trim().is_empty() {
            n.provider_profile_id.trim().to_string()
        } else {
            "未分类厂家".to_string()
        };
        out.push(ManagedNode {
            id: n.id.clone(),
            is_primary: false,
            node_role: role.to_string(),
            topology_role: n.topology_role.clone(),
            name: if n.name.is_empty() { n.id.clone() } else { n.name.clone() },
            region: if n.region.is_empty() { "JP".into() } else { n.region.clone() },
            provider_name: provider,
            group_name: if !n.group_name.trim().is_empty() {
                n.group_name.trim().to_string()
            } else if role == "vps" {
                "多机 VPS".into()
            } else {
                "家宽 NAT".into()
            },
            host: n.public_ip.clone(),
            ssh_port: n.ssh_port,
            service_port: n.service_port,
            ssh_user: if n.ssh_user.is_empty() { DEFAULT_SSH_USER.into() } else { n.ssh_user.clone() },
            ssh_key_path: if n.ssh_key_path.trim().is_empty() { cfg.key_path.clone() } else { n.ssh_key_path.clone() },
            reality_public_key: n.reality_public_key.clone(),
            monthly_quota_gb: n.monthly_quota_gb,
            traffic_billing_mode: n.traffic_billing_mode.clone(),
            traffic_reset_day: n.traffic_reset_day.filter(|d| (TRAFFIC_RESET_DAY_MIN..=TRAFFIC_RESET_DAY_MAX).contains(d)),
            port_bandwidth_mbps: n.port_bandwidth_mbps,
            price_cny: n.price_cny,
            billing_cycle: if n.billing_cycle.is_empty() { "monthly".into() } else { n.billing_cycle.clone() },
            billing_included_in_account: n.billing_included_in_account,
            provider_profile_id: n.provider_profile_id.clone(),
            expires_at: n.expires_at.clone(),
            auto_renew: n.auto_renew,
            plan: n.plan.clone(),
            portal_url: n.portal_url.clone(),
            notes: n.notes.clone(),
            asset_details: n.extra.get(ASSET_DETAILS_KEY).filter(|value| value.is_object()).cloned(),
            engine_profile: EngineProfileConfig {
                engine_hint: if n.engine_profile.engine_hint.is_empty() { "auto".into() } else { n.engine_profile.engine_hint.clone() },
                panel_url: n.engine_profile.panel_url.clone(),
                panel_token: n.engine_profile.panel_token.clone(),
                config_path: cfg_path,
            },
            exit_adapter: adapter,
        });
    }
    out
}

pub fn get_managed_node(cfg: &AppConfig, node_id: &str) -> Option<ManagedNode> {
    normalize_node_pool(cfg).into_iter().find(|n| n.id == node_id)
}

pub fn filter_node_pool(nodes: &[ManagedNode], role: &str, provider: &str, query: &str) -> Vec<ManagedNode> {
    let kw = query.trim().to_ascii_lowercase();
    nodes
        .iter()
        .filter(|n| {
            if role != "all" && !role.is_empty() && n.node_role != role {
                return false;
            }
            if provider != "all" && !provider.is_empty() && n.provider_name != provider {
                return false;
            }
            if !kw.is_empty() {
                let hay = format!(
                    "{} {} {} {} {} {}",
                    n.name, n.provider_name, n.group_name, n.region, n.host, n.node_role
                )
                .to_ascii_lowercase();
                if !hay.contains(&kw) {
                    return false;
                }
            }
            true
        })
        .cloned()
        .collect()
}

pub fn group_nodes_by_provider(nodes: &[ManagedNode]) -> BTreeMap<String, Vec<ManagedNode>> {
    let mut map: BTreeMap<String, Vec<ManagedNode>> = BTreeMap::new();
    for n in nodes {
        map.entry(n.provider_name.clone()).or_default().push(n.clone());
    }
    map
}

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CostSummary {
    pub airport_cost: f64,
    pub vps_cost: f64,
    pub nat_cost: f64,
    pub monthly_total: f64,
    pub yearly_total: f64,
    pub deduped_count: usize,
}

pub fn calc_deduplicated_monthly_cost(cfg: &AppConfig) -> CostSummary {
    cost_for_pool(cfg, &normalize_node_pool(cfg))
}

/// Reuse the normalized pool when sending totals and expiry in the same IPC response.
pub fn cost_for_pool(cfg: &AppConfig, pool: &[ManagedNode]) -> CostSummary {
    let mut out = CostSummary::default();
    for acc in &cfg.provider_accounts {
        let m = calc_monthly_cost(acc.price_cny, &acc.billing_cycle);
        match acc.category.as_str() {
            "vps" => out.vps_cost += m,
            "nat" => out.nat_cost += m,
            _ => out.airport_cost += m,
        }
    }
    for node in pool {
        if node.billing_included_in_account {
            if !node.is_primary || node.price_cny > 0.0 {
                out.deduped_count += 1;
            }
        } else {
            let m = calc_monthly_cost(node.price_cny, &node.billing_cycle);
            if node.node_role == "vps" {
                out.vps_cost += m;
            } else {
                out.nat_cost += m;
            }
        }
    }
    out.monthly_total = out.airport_cost + out.vps_cost + out.nat_cost;
    out.yearly_total = out.monthly_total * 12.0;
    out
}

pub fn find_presets_referencing_node(cfg: &AppConfig, node_id: &str) -> Vec<String> {
    if node_id.is_empty() {
        return Vec::new();
    }
    let references = |key: &str| {
        key == node_id || key.strip_prefix(node_id).is_some_and(|suffix| suffix.starts_with("::"))
            || serde_json::from_str::<Vec<serde_json::Value>>(key).ok()
                .and_then(|parts| parts.first().and_then(serde_json::Value::as_str).map(str::to_owned))
                .is_some_and(|id| id == node_id)
    };
    cfg.export_presets
        .iter()
        .filter(|p| {
            p.node_keys.iter().any(|k| references(k))
                || p.front_node_keys.iter().any(|k| references(k))
                || p.app_routes
                    .iter()
                    .any(|r| r.landing_keys.iter().any(|k| references(k)))
        })
        .map(|p| {
            if !p.name.is_empty() {
                p.name.clone()
            } else if !p.id.is_empty() {
                p.id.clone()
            } else {
                "未命名方案".to_string()
            }
        })
        .collect()
}

pub fn suggest_profile_slug(raw_name: &str, existing_ids: &[String]) -> String {
    let used: HashSet<String> = existing_ids.iter().map(|s| s.trim().to_ascii_lowercase()).collect();
    let trimmed = raw_name.trim();
    let re = PROFILE_RE.get_or_init(|| Regex::new(PROFILE_ID_PATTERN).expect("profile re"));
    if re.is_match(trimmed) && !used.contains(&trimmed.to_ascii_lowercase()) {
        return trimmed.to_string();
    }
    let mut base: String = trimmed
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    while base.contains("__") {
        base = base.replace("__", "_");
    }
    base = base.trim_matches('_').chars().take(28).collect();
    if base.is_empty() {
        base = "provider".to_string();
    }
    if !used.contains(&base) {
        return base;
    }
    for i in 2..999 {
        let cand = format!("{base}_{i}");
        if !used.contains(&cand) {
            return cand;
        }
    }
    format!("provider_{}", &uuid::Uuid::new_v4().simple().to_string()[..8])
}

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickImportParsed {
    pub matched: bool,
    pub kind: String,
    pub summary: String,
    pub public_ip: Option<String>,
    pub service_port: Option<u16>,
    pub ssh_port: Option<u16>,
    pub ssh_user: Option<String>,
    pub name: Option<String>,
    pub reality_public_key: Option<String>,
    pub share_link: Option<String>,
}

pub(crate) fn valid_import_host(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 {
        return false;
    }
    if host.parse::<IpAddr>().is_ok() {
        return true;
    }
    if host.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return false;
    }
    host.trim_end_matches('.').split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

/// 智能粘贴解析（支持 7 种协议分享链接 + 两种 SS 编码 + IPv6 + ssh 命令行）
pub fn parse_quick_import_text(raw_text: &str) -> QuickImportParsed {
    let raw = raw_text.trim();
    if raw.is_empty() || raw.contains(['\r', '\n', '\0']) {
        return QuickImportParsed {
            summary: "未识别有效的分享链接或 SSH 地址".into(),
            ..Default::default()
        };
    }

    let lower = raw.to_ascii_lowercase();
    for scheme in ["vless", "trojan", "ss", "socks5", "socks", "hy2", "hysteria2"] {
        let prefix = format!("{scheme}://");
        if lower.starts_with(&prefix) {
            let mut input = raw.to_string();
            if scheme == "ss" {
                let main_part = raw.split(['?', '#']).next().unwrap_or("");
                if !main_part.contains('@') {
                    let rest = &raw[prefix.len()..];
                    let (enc, suffix) = match rest.find(['?', '#']) {
                        Some(pos) => (&rest[..pos], &rest[pos..]),
                        None => (rest, ""),
                    };
                    let norm = enc.replace('-', "+").replace('_', "/");
                    let padded = match norm.len() % 4 {
                        2 => format!("{norm}=="),
                        3 => format!("{norm}="),
                        _ => norm,
                    };
                    if let Ok(bytes) = B64.decode(padded.as_bytes()) {
                        if let Ok(decoded) = String::from_utf8(bytes) {
                            if let Some(at) = decoded.rfind('@') {
                                input = format!("ss://{}{suffix}", &decoded[at + 1..]);
                            }
                        }
                    }
                }
            }
            if let Ok(parsed) = Url::parse(&input) {
                let host = parsed.host_str().unwrap_or("").trim_matches(|c| c == '[' || c == ']').to_string();
                let port = parsed.port().unwrap_or(0);
                if !host.is_empty() && port > 0 && valid_import_host(&host) {
                    let name = parsed
                        .fragment()
                        .map(|f| url::form_urlencoded::parse(format!("k={f}").as_bytes()).next().map(|(_, v)| v.into_owned()).unwrap_or_else(|| f.to_string()))
                        .filter(|s| !s.is_empty());
                    let pbk = parsed.query_pairs().find(|(k, _)| k == "pbk").map(|(_, v)| v.into_owned()).filter(|s| !s.is_empty());
                    return QuickImportParsed {
                        matched: true,
                        kind: scheme.to_string(),
                        summary: format!("已识别 {} 分享链接", scheme.to_ascii_uppercase()),
                        public_ip: Some(host),
                        service_port: Some(port),
                        name,
                        reality_public_key: pbk,
                        share_link: Some(raw.to_string()),
                        ..Default::default()
                    };
                }
            }
            return QuickImportParsed {
                summary: "分享链接格式无效".into(),
                ..Default::default()
            };
        }
    }

    // SSH 文本解析（ssh -p 2222 root@host / root@host:2222）
    let mut tokens: Vec<&str> = raw.split_whitespace().collect();
    let is_cmd = tokens.first().copied() == Some("ssh");
    if is_cmd {
        tokens.remove(0);
    } else if tokens.len() != 1 {
        return QuickImportParsed { summary: "未识别有效的分享链接或 SSH 地址".into(), ..Default::default() };
    }
    let mut dest = "";
    let mut port_opt: Option<&str> = None;
    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i];
        if is_cmd && tok.starts_with("-p") && port_opt.is_none() {
            if tok.len() > 2 {
                port_opt = Some(&tok[2..]);
            } else if i + 1 < tokens.len() {
                i += 1;
                port_opt = Some(tokens[i]);
            } else {
                return QuickImportParsed::default();
            }
        } else if dest.is_empty() && !tok.starts_with('-') {
            dest = tok;
        } else {
            return QuickImportParsed::default();
        }
        i += 1;
    }
    let (user_part, host_port) = match dest.split_once('@') {
        Some((u, hp)) => (Some(u), hp),
        None => {
            if !is_cmd {
                return QuickImportParsed::default();
            }
            (None, dest)
        }
    };
    let (host, inline_port) = if host_port.starts_with('[') {
        if let Some(end) = host_port.find(']') {
            let h = &host_port[1..end];
            let p = host_port[end + 1..].strip_prefix(':');
            (h, p)
        } else {
            return QuickImportParsed::default();
        }
    } else if let Some((h, p)) = host_port.rsplit_once(':') {
        (h, Some(p))
    } else {
        (host_port, None)
    };
    if port_opt.is_some() && inline_port.is_some() {
        return QuickImportParsed::default();
    }
    let port_str = port_opt.or(inline_port).unwrap_or("22");
    let Ok(ssh_port) = port_str.parse::<u16>() else {
        return QuickImportParsed::default();
    };
    if ssh_port == 0 || !valid_import_host(host) {
        return QuickImportParsed::default();
    }
    QuickImportParsed {
        matched: true,
        kind: "ssh".into(),
        summary: "已识别 SSH 地址、用户名和端口".into(),
        public_ip: Some(host.to_string()),
        ssh_port: Some(ssh_port),
        ssh_user: Some(user_part.unwrap_or("root").to_string()),
        ..Default::default()
    }
}
