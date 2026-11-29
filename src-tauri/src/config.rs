//! 本机配置读写、多节点 NAT 档案、多账号与订阅台账（零个人预设，全手动引入）

#[cfg(target_os = "macos")]
use crate::constants::MAC_APP_DATA_DIR_NAME;
#[cfg(target_os = "windows")]
use crate::constants::{WIN_OPENSSH_BIN, WIN_OPENSSH_KEYGEN_BIN};
use crate::constants::{
    CONFIG_FILE_NAME, DEFAULT_BILLING_CYCLE, DEFAULT_CLASH_API_PORT, DEFAULT_DIALER_PROXY,
    DEFAULT_HOST, DEFAULT_KEY_PATH, DEFAULT_MIHOMO_API_URL, DEFAULT_MONTHLY_QUOTA_GB,
    DEFAULT_NAT_SINGBOX_CONFIG, DEFAULT_SERVER_NAME, DEFAULT_SNI, DEFAULT_SSH_PORT,
    DEFAULT_SSH_USER, DEFAULT_VLESS_FLOW, DEFAULT_VLESS_FP, PROVIDER_CATEGORY_VPS,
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
    /// 上次官方同步时的本机计费周期总量。None 表示还没锚过，展示时不加增量。
    #[serde(default)]
    pub cycle_anchor_bytes: Option<u64>,
    /// 锚点来源：vnstat 或 ledger。与当前来源不一致时不把两套数字相减。
    #[serde(default)]
    pub cycle_anchor_source: String,
}

/// 轻量 LXC / Alpine NAT 实例配置（同时服务节点控制面板与续费台账）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NatNodeConfig {
    pub id: String,
    pub name: String,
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
    pub traffic_snapshot: Option<TrafficSnapshot>,
    pub notes: String,
}

impl Default for NatNodeConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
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
    pub region: String,
    pub host: String,
    pub ssh_port: u16,
    pub user: String,
    pub key_path: String,
    pub reality_public_key: String,
    #[serde(rename = "monthlyQuotaGB")]
    pub monthly_quota_gb: u64,
    /// 主 VPS 官方流量来源。空字符串表示按「唯一 VPS 账号 / 唯一快照」自动关联。
    #[serde(default)]
    pub official_traffic_account_id: String,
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
            region: "US".to_string(),
            host: DEFAULT_HOST.to_string(),
            ssh_port: DEFAULT_SSH_PORT,
            user: DEFAULT_SSH_USER.to_string(),
            key_path: DEFAULT_KEY_PATH.to_string(),
            reality_public_key: String::new(),
            monthly_quota_gb: DEFAULT_MONTHLY_QUOTA_GB,
            official_traffic_account_id: String::new(),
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

/// 主 VPS 总览应挂上的官方流量。规则与前端 resolveOfficialTrafficLink 一致。
pub enum OfficialTrafficLink<'a> {
    Resolved(&'a ProviderAccountConfig),
    Ambiguous,
    Missing,
}

fn snapshot_billable(account: &ProviderAccountConfig) -> bool {
    account
        .traffic_snapshot
        .as_ref()
        .is_some_and(|snap| snap.total_bytes > 0)
}

pub fn resolve_official_traffic_link(cfg: &AppConfig) -> OfficialTrafficLink<'_> {
    let accounts = &cfg.provider_accounts;
    let explicit = cfg.official_traffic_account_id.trim();
    if !explicit.is_empty() {
        return match accounts.iter().find(|account| account.id == explicit) {
            Some(account) => OfficialTrafficLink::Resolved(account),
            None if accounts.is_empty() => OfficialTrafficLink::Missing,
            None => OfficialTrafficLink::Ambiguous,
        };
    }

    let vps_with_snap: Vec<_> = accounts
        .iter()
        .filter(|account| account.category == PROVIDER_CATEGORY_VPS && snapshot_billable(account))
        .collect();
    if vps_with_snap.len() == 1 {
        return OfficialTrafficLink::Resolved(vps_with_snap[0]);
    }

    let vps_count = accounts
        .iter()
        .filter(|account| account.category == PROVIDER_CATEGORY_VPS)
        .count();
    if vps_count == 0 {
        let with_snap: Vec<_> = accounts
            .iter()
            .filter(|account| snapshot_billable(account))
            .collect();
        if with_snap.len() == 1 {
            return OfficialTrafficLink::Resolved(with_snap[0]);
        }
    }

    let vps_accounts: Vec<_> = accounts
        .iter()
        .filter(|account| account.category == PROVIDER_CATEGORY_VPS)
        .collect();
    if vps_accounts.len() == 1 {
        return OfficialTrafficLink::Resolved(vps_accounts[0]);
    }
    if accounts.len() == 1 {
        return OfficialTrafficLink::Resolved(&accounts[0]);
    }
    if accounts.len() > 1 {
        OfficialTrafficLink::Ambiguous
    } else {
        OfficialTrafficLink::Missing
    }
}

pub struct OfficialTrafficOverview {
    pub account_id: String,
    pub billing_cycle: String,
    pub portal_ready: bool,
    pub ambiguous: bool,
    pub snapshot: Option<TrafficSnapshot>,
}

fn billing_cycle_or_default(cycle: &str) -> String {
    let trimmed = cycle.trim();
    if trimmed.is_empty() {
        DEFAULT_BILLING_CYCLE.to_string()
    } else {
        trimmed.to_string()
    }
}

/// 附加到 get_overview。无可用 totalBytes 的快照保持 None，不能用开机计数冒充。
pub fn official_traffic_for_overview(cfg: &AppConfig) -> OfficialTrafficOverview {
    match resolve_official_traffic_link(cfg) {
        OfficialTrafficLink::Resolved(account) => OfficialTrafficOverview {
            account_id: account.id.clone(),
            billing_cycle: billing_cycle_or_default(&account.billing_cycle),
            portal_ready: !account.portal_url.trim().is_empty(),
            ambiguous: false,
            snapshot: account
                .traffic_snapshot
                .clone()
                .filter(|snap| snap.total_bytes > 0),
        },
        OfficialTrafficLink::Ambiguous => OfficialTrafficOverview {
            account_id: String::new(),
            billing_cycle: DEFAULT_BILLING_CYCLE.to_string(),
            portal_ready: false,
            ambiguous: true,
            snapshot: None,
        },
        OfficialTrafficLink::Missing => OfficialTrafficOverview {
            account_id: String::new(),
            billing_cycle: DEFAULT_BILLING_CYCLE.to_string(),
            portal_ready: false,
            ambiguous: false,
            snapshot: None,
        },
    }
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

    fn sample_account(id: &str, category: &str, total_bytes: u64) -> ProviderAccountConfig {
        ProviderAccountConfig {
            id: id.to_string(),
            category: category.to_string(),
            portal_url: "https://panel.example.com/dashboard".to_string(),
            billing_cycle: "monthly".to_string(),
            traffic_snapshot: (total_bytes > 0).then(|| TrafficSnapshot {
                used_bytes: 100,
                total_bytes,
                percent: 1.0,
                source: "dashboard".to_string(),
                ..TrafficSnapshot::default()
            }),
            ..ProviderAccountConfig::default()
        }
    }

    fn config_with(accounts: Vec<ProviderAccountConfig>) -> AppConfig {
        AppConfig {
            provider_accounts: accounts,
            ..AppConfig::default()
        }
    }

    #[test]
    fn traffic_snapshot_without_anchor_stays_unanchored() {
        let snap: TrafficSnapshot = serde_json::from_str(r#"{"totalBytes":10,"usedBytes":1}"#).unwrap();
        assert!(snap.cycle_anchor_bytes.is_none());
        assert!(snap.cycle_anchor_source.is_empty());
    }

    #[test]
    fn legacy_config_without_traffic_account_still_loads() {
        let raw = r#"{"name":"n","host":"198.51.100.10","monthlyQuotaGB":3000}"#;
        let cfg: AppConfig = serde_json::from_str(raw).unwrap();
        assert_eq!(cfg.official_traffic_account_id, "");
        assert_eq!(cfg.monthly_quota_gb, 3000);
        assert!(cfg.provider_accounts.is_empty());
    }

    #[test]
    fn official_traffic_prefers_explicit_account_and_ignores_bootless_airport() {
        let cfg = config_with(vec![
            sample_account("airport", "airport", 2_000_u64 << 30),
            sample_account("vps", "vps", 3_000_u64 << 30),
        ]);
        let auto = official_traffic_for_overview(&cfg);
        assert_eq!(auto.account_id, "vps");
        assert!(auto.snapshot.is_some());
        assert!(!auto.ambiguous);

        let pinned_cfg = AppConfig {
            official_traffic_account_id: "airport".to_string(),
            ..cfg
        };
        let pinned = official_traffic_for_overview(&pinned_cfg);
        assert_eq!(pinned.account_id, "airport");
        assert_eq!(
            pinned.snapshot.as_ref().map(|snap| snap.total_bytes),
            Some(2_000_u64 << 30)
        );
    }

    #[test]
    fn official_traffic_does_not_treat_airport_snapshot_as_vps_monthly() {
        let cfg = config_with(vec![
            sample_account("airport", "airport", 2_000_u64 << 30),
            sample_account("vps", "vps", 0),
        ]);
        let view = official_traffic_for_overview(&cfg);
        assert_eq!(view.account_id, "vps");
        assert!(
            view.snapshot.is_none(),
            "开机或机场快照不能冒充这台 VPS 的月度用量"
        );
        assert!(view.portal_ready);
        assert!(!view.ambiguous);
    }

    #[test]
    fn official_traffic_stays_ambiguous_when_two_vps_snapshots_exist() {
        let cfg = config_with(vec![
            sample_account("vps_a", "vps", 1024),
            sample_account("vps_b", "vps", 2048),
        ]);
        let view = official_traffic_for_overview(&cfg);
        assert!(view.account_id.is_empty());
        assert!(view.snapshot.is_none());
        assert!(view.ambiguous);
    }
}
