//! 离线客户端配置生成器与结构护栏（11 协议、3 格式、4 个默认场景与独立双栈实验）。

use crate::constants::{
    CORE_CN_FALLBACK_DOMAINS, DEFAULT_SNI, DEFAULT_WG_CLIENT_IP, EXPORT_AI_CORE_DOMAINS,
    EXPORT_AI_RULE_PROVIDERS, EXPORT_ANTI_LOCATION_DOMAINS, EXPORT_APAC_FILTER_RE2,
    EXPORT_APPLE_LOCATION_DOMAIN, EXPORT_BETTBOX_PRESERVED_DNS_KEYS, EXPORT_BUILTIN_TARGETS,
    EXPORT_CN_EXTRA_DIRECT_DOMAINS, EXPORT_CN_ONLY_VENDORS, EXPORT_CN_STUN_DOMAINS,
    EXPORT_DNS_BOOTSTRAP, EXPORT_DNS_DOMESTIC, EXPORT_DNS_OVERSEAS, EXPORT_DOMESTIC_DNS_POLICIES,
    EXPORT_FAKE_IP_FILTER_ENTRIES, EXPORT_FAKE_IP_RANGE, EXPORT_FALLBACK_INTERVAL_SEC,
    EXPORT_FALLBACK_TIMEOUT_MS, EXPORT_FRONT_CACHE_PATH, EXPORT_FRONT_HEALTH_SEC,
    EXPORT_FRONT_PROVIDER, EXPORT_FRONT_REFRESH_SEC, EXPORT_FRONT_USER_AGENT,
    EXPORT_GOOGLE_CN_DOMAIN, EXPORT_KEEP_ALIVE_IDLE_SEC, EXPORT_KEEP_ALIVE_INTERVAL_SEC,
    EXPORT_MEDIA_DOMAINS, EXPORT_OVERSEAS_STUN_DOMAINS, EXPORT_PROXY_EXIT_DOMAINS,
    EXPORT_QUIC_BLOCK_RULE, EXPORT_RULE_CACHE_DIR, EXPORT_RULE_INTERVAL_SEC,
    EXPORT_SERVICE_RULE_PROVIDERS, EXPORT_SHARED_RULE_PROVIDERS, EXPORT_SNIFFER_FORCE_DOMAINS,
    EXPORT_SNIFFER_HTTP_PORTS, EXPORT_SNIFFER_SKIP_CIDRS, EXPORT_SNIFFER_SKIP_DOMAINS,
    EXPORT_SNIFFER_TLS_PORTS, EXPORT_URL_TEST_INTERVAL_SEC, EXPORT_URL_TEST_TOLERANCE_MS,
    EXPORT_VENDOR_DIRECT_DOMAINS, GROUP_AI, GROUP_AIRPORT, GROUP_DAILY, GROUP_DEFAULT, GROUP_FAST,
    GROUP_FRONT, GROUP_FRONT_FALLBACK, GROUP_GITHUB, GROUP_GOOGLE, GROUP_HOME_FALLBACK,
    GROUP_LANDING, GROUP_MEDIA, GROUP_OPS, GROUP_SOCIAL, GROUP_STABLE, MIHOMO_DELAY_TEST_URL,
    MRS_MIRRORS, SS2022_DEFAULT_METHOD,
};
use crate::model::AppRouteRuleConfig;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::net::IpAddr;

pub use crate::constants::{HIGH_MULT_RE2, INFO_FILTER_RE2};
mod bettbox;
mod lint;
mod yaml;
pub use bettbox::build_bettbox_universal_js;
use bettbox::*;
pub use lint::lint_generated_export;
use yaml::*;
pub use yaml::{
    build_all_platform_yaml, build_proxy_object, build_standalone_yaml, render_single_proxy_yaml,
};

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
    /// 主入口资产配置的公网 IPv6 或 DDNS AAAA 域名。仅独立双栈 TUN 实验布局读取。
    pub public_ipv6: String,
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
    /// 双栈 TUN 实验模式下可选开启：将主流影音与大流量站点默认分流至备入口（Entry-B-v4）。
    pub route_media_to_backup: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            format: "standalone_yaml".into(),
            standalone_layout: "minimal".into(),
            landing_access_mode: "direct".into(),
            allow_group_airport_select: false,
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
            route_media_to_backup: false,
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
    ScenarioTemplate {
        id: "standalone_minimal",
        label: "纯自建极简包",
        format: "standalone_yaml",
        standalone_layout: "minimal",
        landing_access_mode: "direct",
        default_outbound_mode: "landing",
        allow_group_airport_select: false,
    },
    ScenarioTemplate {
        id: "standalone_dual_landing",
        label: "纯自建双落地分流包",
        format: "standalone_yaml",
        standalone_layout: "dual_landing",
        landing_access_mode: "direct",
        default_outbound_mode: "landing",
        allow_group_airport_select: false,
    },
    ScenarioTemplate {
        id: "hybrid_dual_direct",
        label: "双直连家宽 + 机场分流主力版",
        format: "all_platform_yaml",
        standalone_layout: "standard",
        landing_access_mode: "direct_with_chain_backup",
        default_outbound_mode: "airport",
        allow_group_airport_select: true,
    },
    ScenarioTemplate {
        id: "hybrid_8020",
        label: "80/20 机场 + 自建主力版 (.js)",
        format: "bettbox_js",
        standalone_layout: "standard",
        landing_access_mode: "chained",
        default_outbound_mode: "airport",
        allow_group_airport_select: false,
    },
    ScenarioTemplate {
        id: "experimental_dual_stack_tun",
        label: "实验 · 双栈入口 + TUN 极限防漏",
        format: "standalone_yaml",
        standalone_layout: crate::constants::EXPORT_DUAL_STACK_TUN_LAYOUT,
        landing_access_mode: "direct",
        default_outbound_mode: "landing",
        allow_group_airport_select: false,
    },
];

impl ExportOptions {
    fn dual_stack_tun(&self) -> bool {
        self.format == "standalone_yaml"
            && self.standalone_layout == crate::constants::EXPORT_DUAL_STACK_TUN_LAYOUT
    }
}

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
    let mut s = raw.trim().to_ascii_lowercase();
    while let Some(rest) = s
        .strip_prefix("*.")
        .or_else(|| s.strip_prefix("+."))
        .or_else(|| s.strip_prefix('.'))
    {
        s = rest.to_string();
    }
    let domain = s.trim_end_matches('.').to_string();
    (domain.contains('.')
        && !domain.contains(char::is_whitespace)
        && !domain.contains('*')
        && !domain.contains('+'))
    .then_some(domain)
}

fn normalize_domain_lines(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for d in raw
        .lines()
        .flat_map(|l| l.split(','))
        .filter_map(normalize_domain)
    {
        if seen.insert(d.clone()) {
            out.push(d);
        }
    }
    out
}

/// 导出前草稿校验（正则合法性、Go RE2 禁前瞻、必填字段）
pub fn validate_export_draft(ctxs: &[ExportNodeCtx], opts: &ExportOptions) -> ExportValidation {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    if !crate::constants::EXPORT_DEVICE_PRESETS.contains(&opts.device_preset.as_str()) {
        errors.push("终端预设无效".into());
    }
    if ctxs.is_empty() {
        errors.push("请至少选择 1 个节点后再生成配置".into());
    }
    if !opts.custom_exclude.trim().is_empty() {
        if opts.custom_exclude.contains("(?=")
            || opts.custom_exclude.contains("(?!")
            || opts.custom_exclude.contains("(?<=")
            || opts.custom_exclude.contains("(?<!")
        {
            errors.push("自定义排除正则包含 Go RE2 不支持的前瞻/后顾断言".into());
        } else if Regex::new(opts.custom_exclude.trim()).is_err() {
            errors.push("自定义排除正则表达式语法无效".into());
        }
    }
    if opts.format == "all_platform_yaml" && opts.front_sub_url.trim().is_empty() {
        warnings.push("未填写前置机场订阅链接，将生成占位模板".into());
    }
    let mut node_count = ctxs.len();
    if opts.dual_stack_tun() {
        match dual_stack_entries(ctxs, opts) {
            Ok(entries) => {
                node_count = entries.len();
                if node_count == 2 {
                    warnings.push("主入口缺少有效公网 IPv6 或 DDNS 域名，已退回双入口 IPv4".into());
                }
            }
            Err(message) => errors.push(message.into()),
        }
        if ctxs
            .iter()
            .any(|c| c.proto == "vless" && c.public_key.trim().is_empty())
        {
            warnings.push("VLESS 入口未填写 Reality 公钥".into());
        }
    } else {
        for c in ctxs {
            if c.host.trim().is_empty() {
                warnings.push(format!("节点 {} 缺少服务器地址", c.node_name));
            }
            if c.proto == "vless" && c.public_key.trim().is_empty() {
                warnings.push(format!("VLESS 节点 {} 未填写 Reality 公钥", c.node_name));
            }
        }
    }
    ExportValidation {
        ok: errors.is_empty(),
        errors,
        warnings,
        node_count,
    }
}

pub fn validate_export_filename(filename: &str) -> Result<(), crate::model::CoreError> {
    let stem = filename
        .split('.')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && matches!(stem.as_bytes()[3], b'1'..=b'9'));
    if filename.trim().is_empty()
        || filename.ends_with([' ', '.'])
        || filename.contains("..")
        || filename
            .chars()
            .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
        || reserved
    {
        return Err(crate::model::CoreError::validation("导出文件名无效"));
    }
    Ok(())
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportBatchItem {
    pub filename: String,
    pub nodes: Vec<ExportNodeCtx>,
    pub options: ExportOptions,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportBatchResult {
    pub filename: String,
    pub path: Option<String>,
    pub error: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportPreview {
    pub content: String,
    pub size_bytes: usize,
    pub validation: ExportValidation,
    pub lint: Option<ExportValidation>,
}

pub fn build_export_preview(
    nodes: &[ExportNodeCtx],
    options: &ExportOptions,
) -> Result<ExportPreview, crate::model::CoreError> {
    let mut preview = render_checked_export(nodes, options)?;
    if options.dual_stack_tun() {
        preview.content = redact_dual_stack_preview(&preview.content);
    }
    Ok(preview)
}

// 始终先校验完整成品。只有预览路径可对内容脱敏，文件和剪贴板取完整内容。
fn render_checked_export(
    nodes: &[ExportNodeCtx],
    options: &ExportOptions,
) -> Result<ExportPreview, crate::model::CoreError> {
    let validation = validate_export_draft(nodes, options);
    let render = match options.format.as_str() {
        "all_platform_yaml" => build_all_platform_yaml,
        "standalone_yaml" => build_standalone_yaml,
        "bettbox_js" => build_bettbox_universal_js,
        _ => return Err(crate::model::CoreError::validation("不支持的导出格式")),
    };
    let content = if validation.ok {
        render(nodes, options)
    } else {
        String::new()
    };
    let lint = validation
        .ok
        .then(|| lint_generated_export(&content, &options.format));
    Ok(ExportPreview {
        size_bytes: content.len(),
        content,
        validation,
        lint,
    })
}

pub fn render_export_item(item: &ExportBatchItem) -> Result<String, crate::model::CoreError> {
    validate_export_filename(&item.filename)?;
    let preview = render_checked_export(&item.nodes, &item.options)?;
    let errors = preview
        .validation
        .errors
        .into_iter()
        .chain(preview.lint.into_iter().flat_map(|lint| lint.errors))
        .collect::<Vec<_>>();
    if !errors.is_empty() {
        return Err(crate::model::CoreError::validation(errors.join(" · ")));
    }
    if preview.content.trim().is_empty()
        || preview
            .content
            .contains("REPLACE_WITH_FRONT_AIRPORT_SUB_URL")
    {
        return Err(crate::model::CoreError::validation("请先补全导出方案"));
    }
    Ok(preview.content)
}

pub fn save_export_batch(
    items: Vec<ExportBatchItem>,
    mut save: impl FnMut(&str, &str) -> Result<std::path::PathBuf, crate::model::CoreError>,
) -> Vec<ExportBatchResult> {
    // Detect Windows case-insensitive collisions before writing either of the colliding items.
    let mut counts = HashMap::new();
    for item in &items {
        *counts.entry(item.filename.to_lowercase()).or_insert(0usize) += 1;
    }
    items
        .into_iter()
        .map(|item| {
            let result = if counts[&item.filename.to_lowercase()] > 1 {
                Err(crate::model::CoreError::validation("批量文件名重复"))
            } else {
                render_export_item(&item).and_then(|content| save(&item.filename, &content))
            };
            let (path, error) = match result {
                Ok(path) => (Some(path.to_string_lossy().into_owned()), None),
                Err(error) => (None, Some(error.to_string())),
            };
            ExportBatchResult {
                filename: item.filename,
                path,
                error,
            }
        })
        .collect()
}
