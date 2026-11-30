//! 本机配置读写、多节点 NAT 档案、多账号与订阅台账（零个人预设，全手动引入）

#[cfg(target_os = "macos")]
use crate::constants::MAC_APP_DATA_DIR_NAME;
#[cfg(target_os = "windows")]
use crate::constants::{WIN_OPENSSH_BIN, WIN_OPENSSH_KEYGEN_BIN};
use crate::constants::{
    CONFIG_FILE_NAME, DEFAULT_CLASH_API_PORT, DEFAULT_DIALER_PROXY, DEFAULT_HOST, DEFAULT_KEY_PATH,
    DEFAULT_MIHOMO_API_URL, DEFAULT_MONTHLY_QUOTA_GB, DEFAULT_NAT_SINGBOX_CONFIG,
    DEFAULT_SERVER_NAME, DEFAULT_SNI, DEFAULT_SSH_PORT, DEFAULT_SSH_USER, DEFAULT_VLESS_FLOW,
    DEFAULT_VLESS_FP,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
#[cfg(target_os = "windows")]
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
    pub portal_url: String,
    pub public_ip: String,
    pub service_port: u16,
    #[serde(rename = "monthlyQuotaGB")]
    pub monthly_quota_gb: u64,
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
            portal_url: String::new(),
            public_ip: String::new(),
            service_port: 0,
            monthly_quota_gb: 100,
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
    pub region: String,
    pub host: String,
    pub ssh_port: u16,
    pub user: String,
    pub key_path: String,
    pub reality_public_key: String,
    pub engine_profile: EngineProfileConfig,
    #[serde(rename = "monthlyQuotaGB")]
    pub monthly_quota_gb: u64,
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
            region: "US".to_string(),
            host: DEFAULT_HOST.to_string(),
            ssh_port: DEFAULT_SSH_PORT,
            user: DEFAULT_SSH_USER.to_string(),
            key_path: DEFAULT_KEY_PATH.to_string(),
            reality_public_key: String::new(),
            engine_profile: EngineProfileConfig::default(),
            monthly_quota_gb: DEFAULT_MONTHLY_QUOTA_GB,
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

fn load_config_unlocked() -> AppConfig {
    let path = config_file_path();
    match fs::read_to_string(&path) {
        Ok(raw) => serde_json::from_str::<AppConfig>(&raw).unwrap_or_default(),
        Err(_) => AppConfig::default(),
    }
}

fn save_config_unlocked(next: &AppConfig) -> Result<AppConfig, String> {
    let path = config_file_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
    }
    let body = serde_json::to_string_pretty(next)
        .map_err(|e| format!("序列化配置失败: {e}"))?
        + "\n";
    let tmp_path = path.with_extension("json.tmp");
    fs::write(&tmp_path, body.as_bytes()).map_err(|e| format!("写入临时配置文件失败: {e}"))?;
    if let Err(rename_err) = fs::rename(&tmp_path, &path) {
        // Windows 极少数杀软占用瞬间回退覆盖写，并清理临时文件
        fs::write(&path, body.as_bytes())
            .map_err(|e| format!("写入配置文件失败: {e} (rename: {rename_err})"))?;
        let _ = fs::remove_file(&tmp_path);
    }
    Ok(next.clone())
}

pub fn load_config() -> AppConfig {
    let _guard = config_lock().lock().unwrap_or_else(|e| e.into_inner());
    load_config_unlocked()
}

/// 原子读-改-写配置事务（互斥锁 + 临时文件原子替换，消除并发覆盖与断电损坏风险）
pub fn update_config<F>(mutator: F) -> Result<AppConfig, String>
where
    F: FnOnce(&mut AppConfig),
{
    let _guard = config_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut cfg = load_config_unlocked();
    mutator(&mut cfg);
    save_config_unlocked(&cfg)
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
    let effective_flow = if flow.is_empty() { DEFAULT_VLESS_FLOW } else { flow };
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
        if cfg.name.trim().is_empty() { "VPS" } else { cfg.name.trim() },
        if name.is_empty() { "user" } else { name }
    );
    let tag: String = url::form_urlencoded::byte_serialize(label_raw.as_bytes()).collect();
    format!("vless://{uuid}@{}:{port}?{query}#{tag}", cfg.host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_preset_deserializes_legacy_v110_json() {
        let raw = r#"{"id":"p1","name":"Legacy","format":"yaml","nodeKeys":["a"],"excludeHighMult":true}"#;
        let parsed: ExportPresetConfig = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.id, "p1");
        assert!(parsed.exit_fallback_regions.is_empty());
        assert!(parsed.app_routes.is_empty());
        assert_eq!(parsed.exit_fallback_mode, "");
        assert!(!parsed.include_all_managed_ips);

        let with_apps = r#"{"id":"p2","name":"BybitSafe","appRoutes":[{"id":"r1","presetId":"bybit","name":"Bybit","icon":"🟡","domains":["bybit.com"],"keywords":["bybit"],"targetMode":"custom_group","landingKeys":["nat_jp"],"fallbackRegions":["JP","KR","TW"],"blockedRegions":["US","HK"]}]}"#;
        let parsed2: ExportPresetConfig = serde_json::from_str(with_apps).unwrap();
        assert_eq!(parsed2.app_routes.len(), 1);
        assert_eq!(parsed2.app_routes[0].name, "Bybit");
        assert_eq!(parsed2.app_routes[0].fallback_regions, vec!["JP", "KR", "TW"]);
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
        assert!(!s2.contains('\\'), "unix paths should normalize backslashes: {s2}");
    }
}
