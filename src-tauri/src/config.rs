//! 本机配置读写、多节点 NAT 档案、多账号与订阅台账（零个人预设，全手动引入）

#[cfg(target_os = "macos")]
use crate::constants::MAC_APP_DATA_DIR_NAME;
use crate::constants::{
    CONFIG_FILE_NAME, DEFAULT_CLASH_API_PORT, DEFAULT_DIALER_PROXY, DEFAULT_HOST, DEFAULT_KEY_PATH,
    DEFAULT_MIHOMO_API_URL, DEFAULT_MONTHLY_QUOTA_GB, DEFAULT_NAT_SINGBOX_CONFIG,
    DEFAULT_SERVER_NAME, DEFAULT_SNI, DEFAULT_SSH_PORT, DEFAULT_SSH_USER, DEFAULT_VLESS_FLOW,
    DEFAULT_VLESS_FP,
};
#[cfg(target_os = "windows")]
use crate::constants::{WIN_OPENSSH_BIN, WIN_OPENSSH_KEYGEN_BIN};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use url::form_urlencoded;

static CONFIG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn config_lock() -> &'static Mutex<()> {
    CONFIG_LOCK.get_or_init(|| Mutex::new(()))
}

/// 自定义 APP / 服务专属分流与节点绑定规则（仅存本机 config.json，支持跨平台 YAML 与 Bettbox JS）
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct AppRouteRuleConfig {
    pub id: String,
    pub preset_id: String,
    pub name: String,
    pub icon: String,
    pub domains: Vec<String>,
    pub keywords: Vec<String>,
    pub processes: Vec<String>,
    pub target_mode: String,
    pub landing_keys: Vec<String>,
    pub fallback_regions: Vec<String>,
    pub blocked_regions: Vec<String>,
}

/// 纯本地离线客户端配置导出方案预设（仅保存在本机 config.json，绝不上传；全部新字段默认向后兼容）
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ExportPresetConfig {
    pub id: String,
    pub name: String,
    pub format: String,
    pub device_preset: String,
    pub node_keys: Vec<String>,
    #[serde(default)]
    pub front_node_keys: Vec<String>,
    pub front_sub_url: String,
    pub exclude_high_mult: bool,
    pub prefer_apac: bool,
    pub custom_exclude: String,
    pub include_ops: bool,
    pub filename: String,
    pub exit_fallback_mode: String,
    pub exit_fallback_regions: Vec<String>,
    pub front_region_mode: String,
    pub front_regions: Vec<String>,
    pub default_outbound_mode: String,
    pub include_all_managed_ips: bool,
    pub test_url: String,
    pub custom_exit_domains: String,
    pub custom_direct_domains: String,
    pub custom_reject_domains: String,
    #[serde(default)]
    pub app_routes: Vec<AppRouteRuleConfig>,
    #[serde(default)]
    pub standalone_layout: String,
    #[serde(default)]
    pub media_google_region_mode: String,
    #[serde(default)]
    pub mrs_mirror_id: String,
    #[serde(default)]
    pub include_cn_fallback_direct: Option<bool>,
    #[serde(default)]
    pub landing_access_mode: String,
    #[serde(default)]
    pub allow_group_airport_select: bool,
}

/// 本地交互终端快捷命令片段（仅保存在本机 config.json，零云端同步）
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct TerminalSnippet {
    pub id: String,
    pub title: String,
    pub command: String,
    pub scope: String,
}

/// 仪表盘识别、宿主机原生计费或单次订阅头同步的本地持久化流量快照
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct TrafficSnapshot {
    pub used_bytes: u64,
    pub total_bytes: u64,
    pub used_text: String,
    pub total_text: String,
    pub percent: f64,
    pub cycle_text: String,
    pub expires_at: String,
    pub synced_at: String,
    pub source: String,
}

/// 节点代理引擎 / 面板描述档案（支持自动探测或人工指定 sing-box / sb-script / s-ui / 3x-ui / xray-raw）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EngineProfileConfig {
    pub engine_hint: String,
    pub panel_url: String,
    pub panel_token: String,
    pub config_path: String,
}

impl Default for EngineProfileConfig {
    fn default() -> Self {
        Self {
            engine_hint: "auto".to_string(),
            panel_url: String::new(),
            panel_token: String::new(),
            config_path: String::new(),
        }
    }
}

/// 跨厂家 NAT 出口适配器配置（兼容原厂 10.10.0.1 API、自定义 HTTP JSON 与自定义 SSH 命令）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExitAdapterConfig {
    pub adapter_type: String,
    pub api_base_url: String,
    pub status_cmd: String,
    pub switch_cmd: String,
    pub latency_cmd: String,
}

impl Default for ExitAdapterConfig {
    fn default() -> Self {
        Self {
            adapter_type: "auto_host_api".to_string(),
            api_base_url: String::new(),
            status_cmd: String::new(),
            switch_cmd: String::new(),
            latency_cmd: String::new(),
        }
    }
}

/// 统一托管机器实例配置（同时支持任意数量 NAT 与扩展 VPS，向后兼容旧版 natNodes[]）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NatNodeConfig {
    pub id: String,
    pub name: String,
    pub node_role: String,
    pub provider_name: String,
    pub group_name: String,
    pub region: String,
    pub plan: String,
    pub provider_profile_id: String,
    #[serde(default)]
    pub billing_included_in_account: bool,
    #[serde(default)]
    pub topology_role: String,
    pub portal_url: String,
    pub public_ip: String,
    pub service_port: u16,
    #[serde(rename = "monthlyQuotaGB")]
    pub monthly_quota_gb: u64,
    #[serde(default)]
    pub traffic_billing_mode: String,
    #[serde(default)]
    pub port_bandwidth_mbps: u64,
    pub billing_cycle: String,
    pub price_cny: f64,
    pub expires_at: String,
    pub auto_renew: bool,
    pub share_link: String,
    pub ssh_port: u16,
    pub ssh_user: String,
    pub ssh_key_path: String,
    pub singbox_config_path: String,
    pub reality_public_key: String,
    pub engine_profile: EngineProfileConfig,
    pub exit_adapter: ExitAdapterConfig,
    pub traffic_snapshot: Option<TrafficSnapshot>,
    pub notes: String,
}

impl Default for NatNodeConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            node_role: "nat".to_string(),
            provider_name: String::new(),
            group_name: String::new(),
            region: "JP".to_string(),
            plan: String::new(),
            provider_profile_id: "provider_1".to_string(),
            billing_included_in_account: false,
            topology_role: String::new(),
            portal_url: String::new(),
            public_ip: String::new(),
            service_port: 0,
            monthly_quota_gb: 100,
            traffic_billing_mode: String::new(),
            port_bandwidth_mbps: 0,
            billing_cycle: "monthly".to_string(),
            price_cny: 0.0,
            expires_at: String::new(),
            auto_renew: false,
            share_link: String::new(),
            ssh_port: 0,
            ssh_user: DEFAULT_SSH_USER.to_string(),
            ssh_key_path: String::new(),
            singbox_config_path: DEFAULT_NAT_SINGBOX_CONFIG.to_string(),
            reality_public_key: String::new(),
            engine_profile: EngineProfileConfig::default(),
            exit_adapter: ExitAdapterConfig::default(),
            traffic_snapshot: None,
            notes: String::new(),
        }
    }
}

/// 服务商 / 订阅多账号卡片配置（绝不存密码；支持仪表盘识别 + 可选单次订阅头查询）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProviderAccountConfig {
    pub id: String,
    pub profile_id: String,
    pub name: String,
    pub category: String,
    pub accent_color: String,
    pub account_label: String,
    pub portal_url: String,
    pub renew_url: String,
    pub subscription_url: String,
    pub plan_name: String,
    pub billing_cycle: String,
    pub price_cny: f64,
    pub expires_at: String,
    pub auto_renew: bool,
    pub traffic_snapshot: Option<TrafficSnapshot>,
    pub notes: String,
}

impl Default for ProviderAccountConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            profile_id: String::new(),
            name: String::new(),
            category: "airport".to_string(),
            accent_color: "blue".to_string(),
            account_label: String::new(),
            portal_url: String::new(),
            renew_url: String::new(),
            subscription_url: String::new(),
            plan_name: String::new(),
            billing_cycle: "monthly".to_string(),
            price_cny: 0.0,
            expires_at: String::new(),
            auto_renew: false,
            traffic_snapshot: None,
            notes: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    pub name: String,
    pub provider_name: String,
    pub group_name: String,
    #[serde(default)]
    pub topology_role: String,
    #[serde(default)]
    pub provider_profile_id: String,
    #[serde(default)]
    pub billing_included_in_account: bool,
    #[serde(default)]
    pub price_cny: f64,
    #[serde(default)]
    pub expires_at: String,
    #[serde(default)]
    pub auto_renew: bool,
    #[serde(default)]
    pub portal_url: String,
    #[serde(default)]
    pub plan: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub service_port: u16,
    #[serde(default)]
    pub billing_cycle: String,
    #[serde(default)]
    pub primary_node_metadata: Option<NatNodeConfig>,
    pub region: String,
    pub host: String,
    pub ssh_port: u16,
    pub user: String,
    pub key_path: String,
    pub reality_public_key: String,
    pub engine_profile: EngineProfileConfig,
    #[serde(rename = "monthlyQuotaGB")]
    pub monthly_quota_gb: u64,
    #[serde(default)]
    pub traffic_billing_mode: String,
    #[serde(default)]
    pub port_bandwidth_mbps: u64,
    pub clash_api_port: u16,
    #[serde(alias = "bettboxApiUrl")]
    pub mihomo_api_url: String,
    #[serde(alias = "bettboxSecret")]
    pub mihomo_secret: String,
    pub dialer_proxy: String,
    pub close_to_tray: bool,
    #[serde(default)]
    pub nat_nodes: Vec<NatNodeConfig>,
    #[serde(default)]
    pub provider_accounts: Vec<ProviderAccountConfig>,
    #[serde(default)]
    pub export_presets: Vec<ExportPresetConfig>,
    #[serde(default)]
    pub member_quotas_gb: HashMap<String, f64>,
    #[serde(default)]
    pub terminal_snippets: Vec<TerminalSnippet>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            name: DEFAULT_SERVER_NAME.to_string(),
            provider_name: String::new(),
            group_name: String::new(),
            topology_role: String::new(),
            provider_profile_id: String::new(),
            billing_included_in_account: false,
            price_cny: 0.0,
            expires_at: String::new(),
            auto_renew: false,
            portal_url: String::new(),
            plan: String::new(),
            notes: String::new(),
            service_port: 0,
            billing_cycle: "monthly".to_string(),
            primary_node_metadata: None,
            region: "US".to_string(),
            host: DEFAULT_HOST.to_string(),
            ssh_port: DEFAULT_SSH_PORT,
            user: DEFAULT_SSH_USER.to_string(),
            key_path: DEFAULT_KEY_PATH.to_string(),
            reality_public_key: String::new(),
            engine_profile: EngineProfileConfig::default(),
            monthly_quota_gb: DEFAULT_MONTHLY_QUOTA_GB,
            traffic_billing_mode: String::new(),
            port_bandwidth_mbps: 0,
            clash_api_port: DEFAULT_CLASH_API_PORT,
            mihomo_api_url: DEFAULT_MIHOMO_API_URL.to_string(),
            mihomo_secret: String::new(),
            dialer_proxy: DEFAULT_DIALER_PROXY.to_string(),
            close_to_tray: true,
            nat_nodes: Vec::new(),
            provider_accounts: Vec::new(),
            export_presets: Vec::new(),
            member_quotas_gb: HashMap::new(),
            terminal_snippets: Vec::new(),
        }
    }
}

/// 定位配置文件目录：优先可执行文件同目录，开发期向上回溯；macOS .app 只读包自动落盘至 Application Support
pub fn resolve_panel_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join(CONFIG_FILE_NAME).exists() {
                return dir.to_path_buf();
            }
            for ancestor in dir.ancestors().skip(1).take(4) {
                if ancestor.join(CONFIG_FILE_NAME).exists() {
                    return ancestor.to_path_buf();
                }
            }
            #[cfg(target_os = "macos")]
            if dir.to_string_lossy().contains(".app/Contents/MacOS") {
                if let Ok(home) = std::env::var("HOME") {
                    if !home.trim().is_empty() {
                        return PathBuf::from(home)
                            .join("Library")
                            .join("Application Support")
                            .join(MAC_APP_DATA_DIR_NAME);
                    }
                }
            }
            return dir.to_path_buf();
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn config_file_path() -> PathBuf {
    resolve_panel_dir().join(CONFIG_FILE_NAME)
}

fn read_config(path: &Path) -> Result<AppConfig, String> {
    match fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str(&raw).map_err(|e| format!("配置文件无法解析：{e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(AppConfig::default()),
        Err(e) => Err(format!("读取配置文件失败：{e}")),
    }
}

fn save_config_unlocked(next: &AppConfig) -> Result<AppConfig, String> {
    let path = config_file_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
    }
    let body =
        serde_json::to_string_pretty(next).map_err(|e| format!("序列化配置失败: {e}"))? + "\n";
    let tmp_path = path.with_extension("json.tmp");
    fs::write(&tmp_path, body.as_bytes()).map_err(|e| format!("写入临时配置文件失败: {e}"))?;
    if let Err(rename_err) = fs::rename(&tmp_path, &path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("无法原子替换配置文件：{rename_err}"));
    }
    Ok(next.clone())
}

pub fn load_config() -> AppConfig {
    let _guard = config_lock().lock().unwrap_or_else(|e| e.into_inner());
    read_config(&config_file_path()).unwrap_or_default()
}

/// 原子读-改-写配置事务（互斥锁 + 临时文件原子替换，消除并发覆盖与断电损坏风险）
pub fn update_config<F>(mutator: F) -> Result<AppConfig, String>
where
    F: FnOnce(&mut AppConfig),
{
    try_update_config(|cfg| {
        mutator(cfg);
        Ok(())
    })
}

/// 可失败的配置事务：校验或变换失败时绝不写盘。
pub fn try_update_config<F>(mutator: F) -> Result<AppConfig, String>
where
    F: FnOnce(&mut AppConfig) -> Result<(), String>,
{
    let _guard = config_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut cfg = read_config(&config_file_path())?;
    mutator(&mut cfg)?;
    save_config_unlocked(&cfg)
}

/// 清空主机绑定与账单字段，保留本机和节点池配置。
pub fn clear_primary_binding(cfg: &mut AppConfig) {
    cfg.host.clear();
    cfg.reality_public_key.clear();
    cfg.name.clear();
    cfg.provider_name.clear();
    cfg.group_name.clear();
    cfg.portal_url.clear();
    cfg.plan.clear();
    cfg.notes.clear();
    cfg.expires_at.clear();
    cfg.price_cny = 0.0;
    cfg.topology_role.clear();
    cfg.provider_profile_id.clear();
    cfg.billing_included_in_account = false;
    cfg.auto_renew = false;
    cfg.service_port = 0;
    cfg.traffic_billing_mode.clear();
    cfg.port_bandwidth_mbps = 0;
    cfg.billing_cycle = "monthly".to_string();
    cfg.primary_node_metadata = None;
}

/// 当主 VPS 更换全局私钥路径或主副互换时，将旧密钥固化到仍依赖空值继承的扩展机，防止鉴权断连。
pub fn preserve_inherited_ssh_keys(
    cfg: &mut AppConfig,
    old_key: &str,
    new_key: &str,
    skip_node_id: Option<&str>,
) -> usize {
    let prev = old_key.trim();
    let next = new_key.trim();
    if prev.is_empty() || next.is_empty() || prev == next {
        return 0;
    }
    let mut updated = 0;
    for node in &mut cfg.nat_nodes {
        if skip_node_id.is_some_and(|id| node.id == id) {
            continue;
        }
        if node.ssh_key_path.trim().is_empty() {
            node.ssh_key_path = prev.to_string();
            updated += 1;
        }
    }
    updated
}

/// 在同一事务内交换主副机；原主机以独立 VPS 原位置保存。
pub fn promote_primary_binding(
    cfg: &mut AppConfig,
    node_id: &str,
) -> Result<Option<String>, String> {
    let index = cfg
        .nat_nodes
        .iter()
        .position(|node| node.id == node_id)
        .ok_or_else(|| "未找到要提升的机器".to_string())?;
    let node = cfg.nat_nodes[index].clone();
    if node.node_role != "vps" || node.public_ip.trim().is_empty() {
        return Err("仅可将已绑定的独立 VPS 设为主 VPS".to_string());
    }
    let demoted = if !cfg.host.trim().is_empty() {
        let mut timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let id = loop {
            let id = format!("vps_{timestamp}");
            if !cfg.nat_nodes.iter().any(|node| node.id == id) {
                break id;
            }
            timestamp += 1;
        };
        cfg.nat_nodes[index] = NatNodeConfig {
            id: id.clone(),
            name: cfg.name.clone(),
            node_role: "vps".to_string(),
            provider_name: cfg.provider_name.clone(),
            group_name: cfg.group_name.clone(),
            region: cfg.region.clone(),
            plan: cfg.plan.clone(),
            provider_profile_id: cfg.provider_profile_id.clone(),
            billing_included_in_account: cfg.billing_included_in_account,
            topology_role: cfg.topology_role.clone(),
            portal_url: cfg.portal_url.clone(),
            public_ip: cfg.host.clone(),
            service_port: cfg.service_port,
            monthly_quota_gb: cfg.monthly_quota_gb,
            traffic_billing_mode: cfg.traffic_billing_mode.clone(),
            port_bandwidth_mbps: cfg.port_bandwidth_mbps,
            price_cny: cfg.price_cny,
            expires_at: cfg.expires_at.clone(),
            auto_renew: cfg.auto_renew,
            ssh_port: cfg.ssh_port,
            ssh_user: cfg.user.clone(),
            ssh_key_path: cfg.key_path.clone(),
            singbox_config_path: cfg
                .primary_node_metadata
                .as_ref()
                .map(|node| node.singbox_config_path.clone())
                .filter(|path| !path.is_empty())
                .unwrap_or_else(|| cfg.engine_profile.config_path.clone()),
            reality_public_key: cfg.reality_public_key.clone(),
            engine_profile: cfg.engine_profile.clone(),
            notes: cfg.notes.clone(),
            billing_cycle: cfg.billing_cycle.clone(),
            exit_adapter: ExitAdapterConfig {
                adapter_type: "none".to_string(),
                ..Default::default()
            },
            ..cfg.primary_node_metadata.clone().unwrap_or_default()
        };
        Some(id)
    } else {
        cfg.nat_nodes.remove(index);
        None
    };
    // 预设与成员配额跟随机器身份，不跟随主副槽位移动。
    let remap = |key: &str| -> Option<String> {
        if let Some(suffix) = key.strip_prefix(&format!("{node_id}::")) {
            Some(format!("vps_main::{suffix}"))
        } else if let Some(suffix) = key.strip_prefix("vps_main::") {
            demoted.as_ref().map(|id| format!("{id}::{suffix}"))
        } else {
            Some(key.to_string())
        }
    };
    for preset in &mut cfg.export_presets {
        preset.node_keys = preset
            .node_keys
            .iter()
            .filter_map(|key| remap(key))
            .collect();
        preset.front_node_keys = preset
            .front_node_keys
            .iter()
            .filter_map(|key| remap(key))
            .collect();
        for rule in &mut preset.app_routes {
            rule.landing_keys = rule
                .landing_keys
                .iter()
                .filter_map(|key| remap(key))
                .collect();
        }
    }
    cfg.member_quotas_gb = cfg
        .member_quotas_gb
        .iter()
        .filter_map(|(key, value)| remap(key).map(|key| (key, *value)))
        .collect();
    cfg.primary_node_metadata = Some(node.clone());
    cfg.billing_cycle = node.billing_cycle.clone();
    cfg.host = node.public_ip;
    cfg.name = node.name;
    cfg.provider_name = node.provider_name;
    cfg.group_name = node.group_name;
    cfg.region = node.region;
    cfg.ssh_port = node.ssh_port;
    cfg.user = node.ssh_user;
    if !node.ssh_key_path.trim().is_empty() {
        let prev_key = cfg.key_path.clone();
        preserve_inherited_ssh_keys(cfg, &prev_key, &node.ssh_key_path, demoted.as_deref());
        cfg.key_path = node.ssh_key_path;
    }
    cfg.reality_public_key = node.reality_public_key;
    cfg.monthly_quota_gb = node.monthly_quota_gb;
    cfg.traffic_billing_mode = node.traffic_billing_mode;
    cfg.port_bandwidth_mbps = node.port_bandwidth_mbps;
    cfg.topology_role = node.topology_role;
    cfg.provider_profile_id = node.provider_profile_id;
    cfg.billing_included_in_account = node.billing_included_in_account;
    cfg.price_cny = node.price_cny;
    cfg.expires_at = node.expires_at;
    cfg.auto_renew = node.auto_renew;
    cfg.portal_url = node.portal_url;
    cfg.plan = node.plan;
    cfg.notes = node.notes;
    cfg.service_port = node.service_port;
    cfg.engine_profile = node.engine_profile;
    if cfg.engine_profile.config_path.is_empty() {
        cfg.engine_profile.config_path = node.singbox_config_path;
    }
    Ok(demoted)
}

/// 解析含 %USERPROFILE% 或 ~ 前缀的私钥路径（跨 Windows / macOS 自动归一化路径分隔符）
pub fn resolve_key_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return PathBuf::new();
    }
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();

    let mut expanded = trimmed.to_string();
    if !home.is_empty() {
        let lower = expanded.to_ascii_lowercase();
        if let Some(pos) = lower.find("%userprofile%") {
            expanded.replace_range(pos..pos + "%userprofile%".len(), &home);
        } else if expanded == "~" {
            expanded = home.clone();
        } else if expanded.starts_with("~/") || expanded.starts_with("~\\") {
            expanded = format!("{home}{}", &expanded[1..]);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        expanded = expanded.replace('\\', "/");
    }
    PathBuf::from(expanded)
}

#[cfg(target_os = "windows")]
pub fn get_ssh_bin() -> String {
    if Path::new(WIN_OPENSSH_BIN).exists() {
        WIN_OPENSSH_BIN.to_string()
    } else {
        "ssh".to_string()
    }
}

#[cfg(not(target_os = "windows"))]
pub fn get_ssh_bin() -> String {
    "ssh".to_string()
}

#[cfg(target_os = "windows")]
pub fn get_ssh_keygen_bin() -> String {
    if Path::new(WIN_OPENSSH_KEYGEN_BIN).exists() {
        WIN_OPENSSH_KEYGEN_BIN.to_string()
    } else {
        "ssh-keygen".to_string()
    }
}

#[cfg(not(target_os = "windows"))]
pub fn get_ssh_keygen_bin() -> String {
    "ssh-keygen".to_string()
}

/// RFC 3986 片段百分号编码（空格编为 %20 而非 +，与前端 encodeURIComponent 保持一致）
fn percent_encode_fragment(raw: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(raw.len());
    for byte in raw.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(*byte as char);
        } else {
            let _ = write!(&mut out, "%{byte:02X}");
        }
    }
    out
}

/// 拼接标准 VLESS + Reality 分享链接
pub fn build_vless_link(
    cfg: &AppConfig,
    name: &str,
    uuid: &str,
    flow: &str,
    port: u64,
    sni: &str,
    short_id: &str,
) -> String {
    let effective_flow = if flow.is_empty() {
        DEFAULT_VLESS_FLOW
    } else {
        flow
    };
    let effective_sni = if sni.is_empty() { DEFAULT_SNI } else { sni };
    let query: String = form_urlencoded::Serializer::new(String::new())
        .append_pair("encryption", "none")
        .append_pair("flow", effective_flow)
        .append_pair("security", "reality")
        .append_pair("sni", effective_sni)
        .append_pair("fp", DEFAULT_VLESS_FP)
        .append_pair("pbk", &cfg.reality_public_key)
        .append_pair("sid", short_id)
        .append_pair("type", "tcp")
        .finish();
    let label_raw = format!(
        "{}-{}",
        if cfg.name.trim().is_empty() {
            "VPS"
        } else {
            cfg.name.trim()
        },
        if name.is_empty() { "user" } else { name }
    );
    let tag = percent_encode_fragment(&label_raw);
    format!("vless://{uuid}@{}:{port}?{query}#{tag}", cfg.host)
}

/// 更新主 VPS 引擎配置时同步刷新 primary_node_metadata，避免后续降级回填旧 configPath
pub fn apply_primary_engine_profile(current: &mut AppConfig, ep: EngineProfileConfig) {
    if let Some(meta) = current.primary_node_metadata.as_mut() {
        if !ep.config_path.trim().is_empty() {
            meta.singbox_config_path = ep.config_path.clone();
        }
        meta.engine_profile = ep.clone();
    }
    current.engine_profile = ep;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_machine_fields_default_without_data_loss() {
        let node: NatNodeConfig =
            serde_json::from_str(r#"{"id":"legacy","publicIp":"192.0.2.10"}"#).unwrap();
        assert!(!node.billing_included_in_account);
        assert!(node.topology_role.is_empty());
        let cfg: AppConfig = serde_json::from_str(r#"{"host":"192.0.2.10"}"#).unwrap();
        assert_eq!(cfg.price_cny, 0.0);
        assert_eq!(cfg.service_port, 0);
        assert!(cfg.primary_node_metadata.is_none());
    }

    #[test]
    fn malformed_existing_config_cannot_be_used_as_an_empty_transaction_base() {
        let path = std::env::temp_dir().join(format!("nodedeck-test-{}.json", uuid::Uuid::new_v4()));
        assert!(read_config(&path).is_ok());
        fs::write(&path, b"{").unwrap();
        assert!(read_config(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn unbind_primary_preserves_local_preferences_and_node_pool() {
        let mut cfg = AppConfig {
            host: "192.0.2.10".to_string(),
            name: "Primary".to_string(),
            key_path: "example-key".to_string(),
            price_cny: 42.0,
            topology_role: "front".to_string(),
            provider_profile_id: "example-account".to_string(),
            billing_included_in_account: true,
            nat_nodes: vec![NatNodeConfig {
                id: "secondary".to_string(),
                ..Default::default()
            }],
            export_presets: vec![ExportPresetConfig {
                id: "export".to_string(),
                ..Default::default()
            }],
            terminal_snippets: vec![TerminalSnippet {
                id: "snippet".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let before = cfg.clone();
        clear_primary_binding(&mut cfg);
        assert!(cfg.host.is_empty());
        assert!(cfg.name.is_empty());
        assert!(cfg.topology_role.is_empty());
        assert!(cfg.provider_profile_id.is_empty());
        assert!(!cfg.billing_included_in_account);
        assert_eq!(cfg.price_cny, 0.0);
        assert_eq!(cfg.key_path, before.key_path);
        assert_eq!(cfg.mihomo_api_url, before.mihomo_api_url);
        assert_eq!(cfg.close_to_tray, before.close_to_tray);
        assert_eq!(
            serde_json::to_value(&cfg.nat_nodes).unwrap(),
            serde_json::to_value(&before.nat_nodes).unwrap()
        );
        assert_eq!(cfg.export_presets[0].id, "export");
        assert_eq!(cfg.terminal_snippets[0].id, "snippet");
    }

    #[test]
    fn promote_swaps_machine_fields_and_references_then_round_trips_metadata() {
        let secondary = NatNodeConfig {
            id: "secondary".to_string(),
            node_role: "vps".to_string(),
            name: "Secondary".to_string(),
            public_ip: "198.51.100.20".to_string(),
            ssh_port: 2222,
            ssh_user: "operator".to_string(),
            ssh_key_path: "secondary-key".to_string(),
            topology_role: "landing".to_string(),
            billing_cycle: "yearly".to_string(),
            price_cny: 120.0,
            share_link: "socks://example@198.51.100.20:1080".to_string(),
            singbox_config_path: "/etc/sing-box/secondary.json".to_string(),
            engine_profile: EngineProfileConfig {
                config_path: "/etc/sing-box/engine.json".to_string(),
                ..Default::default()
            },
            traffic_snapshot: Some(TrafficSnapshot {
                used_bytes: 1234,
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut cfg = AppConfig {
            host: "192.0.2.10".to_string(),
            name: "Primary".to_string(),
            key_path: "primary-key".to_string(),
            topology_role: "front".to_string(),
            price_cny: 30.0,
            billing_cycle: "quarterly".to_string(),
            nat_nodes: vec![secondary.clone()],
            export_presets: vec![ExportPresetConfig {
                node_keys: vec!["secondary::user".to_string()],
                front_node_keys: vec!["vps_main::front".to_string()],
                ..Default::default()
            }],
            member_quotas_gb: HashMap::from([
                ("secondary::user".to_string(), 25.0),
                ("vps_main::user".to_string(), 50.0),
            ]),
            ..Default::default()
        };
        let id = promote_primary_binding(&mut cfg, "secondary")
            .unwrap()
            .unwrap();
        assert_eq!(cfg.host, secondary.public_ip);
        assert_eq!(cfg.billing_cycle, "yearly");
        assert_eq!(cfg.nat_nodes[0].id, id);
        assert_eq!(cfg.nat_nodes[0].billing_cycle, "quarterly");
        assert_eq!(cfg.nat_nodes[0].public_ip, "192.0.2.10");
        assert_eq!(cfg.export_presets[0].node_keys, vec!["vps_main::user"]);
        assert_eq!(
            cfg.export_presets[0].front_node_keys,
            vec![format!("{id}::front")]
        );
        assert_eq!(cfg.member_quotas_gb["vps_main::user"], 25.0);
        assert_eq!(cfg.member_quotas_gb[&format!("{id}::user")], 50.0);
        promote_primary_binding(&mut cfg, &id).unwrap();
        assert_eq!(cfg.host, "192.0.2.10");
        let restored = &cfg.nat_nodes[0];
        assert_eq!(restored.share_link, secondary.share_link);
        assert_eq!(restored.traffic_snapshot.as_ref().unwrap().used_bytes, 1234);
        assert_eq!(restored.singbox_config_path, secondary.singbox_config_path);
        assert_eq!(
            restored.engine_profile.config_path,
            secondary.engine_profile.config_path
        );
        assert_eq!(restored.ssh_key_path, secondary.ssh_key_path);
    }

    #[test]
    fn promote_into_empty_slot_keeps_fallback_key_and_rejects_nat() {
        let mut cfg = AppConfig {
            key_path: "fallback-key".to_string(),
            nat_nodes: vec![NatNodeConfig {
                id: "secondary".to_string(),
                node_role: "vps".to_string(),
                public_ip: "203.0.113.10".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(promote_primary_binding(&mut cfg, "missing").is_err());
        cfg.nat_nodes[0].node_role = "nat".to_string();
        assert!(promote_primary_binding(&mut cfg, "secondary").is_err());
        cfg.nat_nodes[0].node_role = "vps".to_string();
        assert!(promote_primary_binding(&mut cfg, "secondary")
            .unwrap()
            .is_none());
        assert_eq!(cfg.host, "203.0.113.10");
        assert_eq!(cfg.key_path, "fallback-key");
        assert!(cfg.nat_nodes.is_empty());
    }

    #[test]
    fn export_preset_deserializes_legacy_v110_json() {
        let raw = r#"{"id":"p1","name":"Legacy","format":"yaml","nodeKeys":["a"],"excludeHighMult":true}"#;
        let parsed: ExportPresetConfig = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.id, "p1");
        assert!(parsed.exit_fallback_regions.is_empty());
        assert!(parsed.app_routes.is_empty());
        assert_eq!(parsed.exit_fallback_mode, "");
        assert!(!parsed.include_all_managed_ips);
        assert_eq!(parsed.standalone_layout, "");
        assert_eq!(parsed.media_google_region_mode, "");
        assert_eq!(parsed.mrs_mirror_id, "");
        assert_eq!(parsed.include_cn_fallback_direct, None);

        let with_apps = r#"{"id":"p2","name":"BybitSafe","appRoutes":[{"id":"r1","presetId":"bybit","name":"Bybit","icon":"🟡","domains":["bybit.com"],"keywords":["bybit"],"targetMode":"custom_group","landingKeys":["nat_jp"],"fallbackRegions":["JP","KR","TW"],"blockedRegions":["US","HK"]}]}"#;
        let parsed2: ExportPresetConfig = serde_json::from_str(with_apps).unwrap();
        assert_eq!(parsed2.app_routes.len(), 1);
        assert_eq!(parsed2.app_routes[0].name, "Bybit");
        assert_eq!(
            parsed2.app_routes[0].fallback_regions,
            vec!["JP", "KR", "TW"]
        );
    }

    #[test]
    fn export_preset_preserves_new_layout_mirror_and_optional_direct_setting() {
        let raw = r#"{"id":"new","standaloneLayout":"dual_landing","mediaGoogleRegionMode":"media_only_airport","mrsMirrorId":"fastly","includeCnFallbackDirect":false,"landingAccessMode":"direct_with_chain_backup","allowGroupAirportSelect":true}"#;
        let parsed: ExportPresetConfig = serde_json::from_str(raw).unwrap();
        let encoded = serde_json::to_value(&parsed).unwrap();
        assert_eq!(encoded["standaloneLayout"], "dual_landing");
        assert_eq!(encoded["mediaGoogleRegionMode"], "media_only_airport");
        assert_eq!(encoded["mrsMirrorId"], "fastly");
        assert_eq!(encoded["includeCnFallbackDirect"], false);
        assert_eq!(encoded["landingAccessMode"], "direct_with_chain_backup");
        assert_eq!(encoded["allowGroupAirportSelect"], true);
        let decoded: ExportPresetConfig = serde_json::from_value(encoded).unwrap();
        assert_eq!(decoded.include_cn_fallback_direct, Some(false));
        assert_eq!(decoded.landing_access_mode, "direct_with_chain_backup");
        assert!(decoded.allow_group_airport_select);
        let enabled: ExportPresetConfig = serde_json::from_str(r#"{"includeCnFallbackDirect":true}"#).unwrap();
        assert_eq!(enabled.include_cn_fallback_direct, Some(true));
        assert_eq!(enabled.landing_access_mode, "");
        assert!(!enabled.allow_group_airport_select);
    }

    #[test]
    fn billing_mode_and_bandwidth_round_trip_and_default_on_legacy() {
        let legacy = r#"{"id":"n1","name":"LegacyNode","publicIp":"198.51.100.12"}"#;
        let parsed: NatNodeConfig = serde_json::from_str(legacy).unwrap();
        assert_eq!(parsed.traffic_billing_mode, "");
        assert_eq!(parsed.port_bandwidth_mbps, 0);

        let modern = r#"{"id":"n2","name":"UniNode","publicIp":"198.51.100.13","trafficBillingMode":"unidirectional","portBandwidthMbps":80}"#;
        let parsed2: NatNodeConfig = serde_json::from_str(modern).unwrap();
        assert_eq!(parsed2.traffic_billing_mode, "unidirectional");
        assert_eq!(parsed2.port_bandwidth_mbps, 80);
        let encoded = serde_json::to_value(&parsed2).unwrap();
        assert_eq!(encoded["trafficBillingMode"], "unidirectional");
        assert_eq!(encoded["portBandwidthMbps"], 80);
    }

    #[test]
    fn resolve_key_path_expands_tilde_and_userprofile() {
        let p1 = resolve_key_path("~/.ssh/id_ed25519");
        let s1 = p1.to_string_lossy();
        assert!(!s1.starts_with('~'), "tilde should expand: {s1}");
        assert!(s1.ends_with("id_ed25519"));

        let p2 = resolve_key_path(r"%USERPROFILE%\.ssh\id_ed25519");
        let s2 = p2.to_string_lossy();
        assert!(!s2.to_ascii_lowercase().contains("%userprofile%"));
        #[cfg(not(target_os = "windows"))]
        assert!(
            !s2.contains('\\'),
            "unix paths should normalize backslashes: {s2}"
        );
    }

    #[test]
    fn updating_primary_engine_profile_syncs_metadata_across_demotion() {
        let mut cfg = AppConfig {
            host: "192.0.2.10".to_string(),
            name: "Primary".to_string(),
            primary_node_metadata: Some(NatNodeConfig {
                id: "old_id".to_string(),
                node_role: "vps".to_string(),
                singbox_config_path: "/old/sing-box.json".to_string(),
                engine_profile: EngineProfileConfig {
                    engine_hint: "sing-box".to_string(),
                    config_path: "/old/sing-box.json".to_string(),
                    ..Default::default()
                },
                ..Default::default()
            }),
            nat_nodes: vec![NatNodeConfig {
                id: "secondary".to_string(),
                node_role: "vps".to_string(),
                public_ip: "198.51.100.20".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        };
        apply_primary_engine_profile(
            &mut cfg,
            EngineProfileConfig {
                engine_hint: "monitor_only".to_string(),
                config_path: "/etc/sing-box/custom.json".to_string(),
                panel_url: "http://127.0.0.1:2053".to_string(),
                panel_token: String::new(),
            },
        );
        assert_eq!(cfg.engine_profile.engine_hint, "monitor_only");
        assert_eq!(
            cfg.primary_node_metadata.as_ref().unwrap().singbox_config_path,
            "/etc/sing-box/custom.json"
        );
        let demoted_id = promote_primary_binding(&mut cfg, "secondary")
            .unwrap()
            .unwrap();
        let demoted = cfg.nat_nodes.iter().find(|n| n.id == demoted_id).unwrap();
        assert_eq!(demoted.engine_profile.engine_hint, "monitor_only");
        assert_eq!(demoted.singbox_config_path, "/etc/sing-box/custom.json");
    }

    #[test]
    fn promote_primary_materializes_old_key_for_siblings_inheriting_empty_key() {
        let mut cfg = AppConfig {
            host: "192.0.2.10".to_string(),
            name: "Primary".to_string(),
            key_path: "old-primary-key".to_string(),
            nat_nodes: vec![
                NatNodeConfig {
                    id: "target_vps".to_string(),
                    node_role: "vps".to_string(),
                    public_ip: "198.51.100.20".to_string(),
                    ssh_key_path: "new-target-key".to_string(),
                    ..Default::default()
                },
                NatNodeConfig {
                    id: "sibling_inheriting".to_string(),
                    node_role: "vps".to_string(),
                    public_ip: "203.0.113.30".to_string(),
                    ssh_key_path: String::new(),
                    ..Default::default()
                },
                NatNodeConfig {
                    id: "sibling_explicit".to_string(),
                    node_role: "vps".to_string(),
                    public_ip: "203.0.113.40".to_string(),
                    ssh_key_path: "explicit-key".to_string(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let demoted_id = promote_primary_binding(&mut cfg, "target_vps")
            .unwrap()
            .unwrap();
        assert_eq!(cfg.key_path, "new-target-key");
        let inherited = cfg
            .nat_nodes
            .iter()
            .find(|n| n.id == "sibling_inheriting")
            .unwrap();
        assert_eq!(inherited.ssh_key_path, "old-primary-key");
        let explicit = cfg
            .nat_nodes
            .iter()
            .find(|n| n.id == "sibling_explicit")
            .unwrap();
        assert_eq!(explicit.ssh_key_path, "explicit-key");
        let demoted = cfg.nat_nodes.iter().find(|n| n.id == demoted_id).unwrap();
        assert_eq!(demoted.ssh_key_path, "old-primary-key");
    }

    #[test]
    fn build_vless_link_percent_encodes_spaces_in_fragment() {
        let cfg = AppConfig {
            name: "Relay #4638 US".to_string(),
            host: "198.51.100.10".to_string(),
            reality_public_key: "DemoPublicKey".to_string(),
            ..Default::default()
        };
        let link = build_vless_link(
            &cfg,
            "me",
            "11111111-1111-4111-8111-111111111111",
            "xtls-rprx-vision",
            443,
            "swdist.apple.com",
            "a1b2c3d4",
        );
        let (_, fragment) = link.split_once('#').expect("fragment expected");
        assert!(fragment.contains("%20"), "spaces must encode as %20: {fragment}");
        assert!(!fragment.contains('+'), "fragment must not contain + for spaces: {fragment}");
        assert!(fragment.contains("%234638"), "# in name must percent-encode: {fragment}");
    }
}
