//! 核心持久化数据模型（100% 兼容既有 config.json 字段并无损保留未知扩展键）

use crate::constants::{
    DEFAULT_CLASH_API_PORT, DEFAULT_DIALER_PROXY, DEFAULT_FLEET_CARD_SCALE, DEFAULT_HOST,
    DEFAULT_KEY_PATH, DEFAULT_MIHOMO_API_URL, DEFAULT_MONTHLY_QUOTA_GB, DEFAULT_NAT_SINGBOX_CONFIG,
    DEFAULT_POLL_INTERVAL_SEC, DEFAULT_SERVER_NAME, DEFAULT_SSH_PORT, DEFAULT_SSH_USER,
    MONITOR_DEFAULT_NODES, MONITOR_IDLE_DEFAULT_SEC, MONITOR_IDLE_MAX_SEC, MONITOR_IDLE_MIN_SEC,
    MONITOR_MAX_NODES, PROBE_DEFAULT_BASELINE_RTT_MS, TRAFFIC_CALIBRATION_MAX_BYTES,
    TRAFFIC_CYCLE_DEFAULT_TZ_OFFSET_MIN, TRAFFIC_CYCLE_TZ_MAX, TRAFFIC_CYCLE_TZ_MIN,
    TRAFFIC_RESET_DAY_MAX, TRAFFIC_RESET_DAY_MIN,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

/// 统一业务与网络错误结构
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoreError {
    pub code: String,
    pub error: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw: Option<String>,
}

impl CoreError {
    pub fn new(code: &str, error: impl Into<String>, raw: Option<String>) -> Self {
        Self {
            code: code.to_string(),
            error: error.into(),
            raw,
        }
    }

    pub fn validation(msg: impl Into<String>) -> Self {
        Self::new("VALIDATION_ERROR", msg, None)
    }
}

impl std::fmt::Display for CoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.code, self.error)
    }
}

impl std::error::Error for CoreError {}

/// 自定义 APP / 服务专属分流与节点绑定规则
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

/// 纯本地离线客户端配置导出方案预设
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ExportPresetConfig {
    pub id: String,
    pub name: String,
    pub format: String,
    pub device_preset: String,
    pub node_keys: Vec<String>,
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
    pub app_routes: Vec<AppRouteRuleConfig>,
    pub standalone_layout: String,
    pub mrs_mirror_id: String,
    pub include_cn_fallback_direct: Option<bool>,
    pub landing_access_mode: String,
    pub allow_group_airport_select: bool,
    #[serde(flatten, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, Value>,
}

/// 本地交互终端快捷命令片段
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct TerminalSnippet {
    pub id: String,
    pub title: String,
    pub command: String,
    pub scope: String,
}

/// 成员受信任来源网段（经 Rust 归一化后的 CIDR，单 IP 自动补 /32 或 /128）
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct TrustedCidrEntry {
    pub network: String,
    pub note: String,
}

/// 成员级防共用信任策略（本机配置持久化，不影响远端账本与导出配置）
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct MemberPolicy {
    pub node_id: String,
    pub name: String,
    pub trust_multi_exit: bool,
    pub trusted_cidrs: Vec<TrustedCidrEntry>,
    pub updated_at: u64,
}

/// 三网运营商枚举（固定顺序：电信 CT / 联通 CU / 移动 CM）
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Carrier {
    #[serde(rename = "ct")]
    Ct,
    #[serde(rename = "cu")]
    Cu,
    #[serde(rename = "cm")]
    Cm,
}

impl Carrier {
    pub const ALL: [Carrier; 3] = [Carrier::Ct, Carrier::Cu, Carrier::Cm];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ct => "ct",
            Self::Cu => "cu",
            Self::Cm => "cm",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Ct => "电信",
            Self::Cu => "联通",
            Self::Cm => "移动",
        }
    }
}

/// 泛型三网固定三槽容器（严格序列化为 `{ ct, cu, cm }`）
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Tri<T> {
    pub ct: T,
    pub cu: T,
    pub cm: T,
}

impl<T> Tri<T> {
    pub fn get(&self, carrier: Carrier) -> &T {
        match carrier {
            Carrier::Ct => &self.ct,
            Carrier::Cu => &self.cu,
            Carrier::Cm => &self.cm,
        }
    }

    pub fn get_mut(&mut self, carrier: Carrier) -> &mut T {
        match carrier {
            Carrier::Ct => &mut self.ct,
            Carrier::Cu => &mut self.cu,
            Carrier::Cm => &mut self.cm,
        }
    }

    pub fn map<U>(self, mut f: impl FnMut(Carrier, T) -> U) -> Tri<U> {
        Tri {
            ct: f(Carrier::Ct, self.ct),
            cu: f(Carrier::Cu, self.cu),
            cm: f(Carrier::Cm, self.cm),
        }
    }

    pub fn map_ref<U>(&self, mut f: impl FnMut(Carrier, &T) -> U) -> Tri<U> {
        Tri {
            ct: f(Carrier::Ct, &self.ct),
            cu: f(Carrier::Cu, &self.cu),
            cm: f(Carrier::Cm, &self.cm),
        }
    }
}

/// 主动探针协议（仅允许无应用载荷的 TCP 建连测速或 ICMP 回显）
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, Default)]
pub enum ProbeProto {
    #[serde(rename = "tcping")]
    #[default]
    Tcping,
    #[serde(rename = "icmp")]
    Icmp,
}

/// 主动探针频率档位：默认 `budget20m`（严格 <20 MB/31天），可选 `highFreq60s`（TCPing 60s ~43 MB/31天）
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, Default)]
pub enum ProbeCadenceMode {
    #[serde(rename = "budget20m")]
    #[default]
    Budget20m,
    #[serde(rename = "highFreq60s")]
    HighFreq60s,
}

/// 单个出站探测目标（TCPing 必含 1–65535 端口；ICMP 省略端口）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProbeTarget {
    pub host: String,
    pub proto: ProbeProto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    pub timeout_ms: u16,
}

/// 目标目录条目（本地用户授权或经复核的预设条目）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CatalogTarget {
    pub id: String,
    pub carrier: Carrier,
    pub name: String,
    pub region: String,
    pub provenance: String,
    pub verified_at_ms: Option<u64>,
    pub target: ProbeTarget,
    pub fallback: Option<ProbeTarget>,
}

/// 单节点单运营商覆盖槽位
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum ProbeSlot {
    #[default]
    Inherit,
    Off,
    Use { id: String },
}

/// 用户显式批准的非 80/443 精确端点白名单
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApprovedEndpoint {
    pub host: String,
    pub proto: ProbeProto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
}

/// 全局 + 单机覆盖三网探针策略（本机配置持久化，支持 revision 乐观锁）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct ProbePolicy {
    pub version: u32,
    pub revision: String,
    pub enabled: bool,
    pub preset: String,
    pub primary: Option<Carrier>,
    pub cadence_mode: ProbeCadenceMode,
    /// Enable a second independently scheduled protocol per carrier.
    pub dual_protocol: bool,
    pub comparison_targets: Tri<Option<ProbeTarget>>,
    pub baseline_rtt_ms: u16,
    pub catalog: Vec<CatalogTarget>,
    pub defaults: Tri<Option<String>>,
    pub overrides: BTreeMap<String, Tri<ProbeSlot>>,
    /// Linux probe interface by node. Missing entries follow the system route.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub egress_interfaces: BTreeMap<String, String>,
    /// Explicit probe participants. Omitted for older installations that monitor all nodes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub probe_node_ids: Option<Vec<String>>,
    pub approved_endpoints: Vec<ApprovedEndpoint>,
    #[serde(flatten, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, Value>,
}

impl Default for ProbePolicy {
    fn default() -> Self {
        Self {
            version: 1,
            revision: "rev-0".to_string(),
            enabled: false,
            preset: "triDefault".to_string(),
            primary: None,
            cadence_mode: ProbeCadenceMode::Budget20m,
            dual_protocol: false,
            comparison_targets: Tri::default(),
            baseline_rtt_ms: PROBE_DEFAULT_BASELINE_RTT_MS,
            catalog: Vec::new(),
            defaults: Tri::default(),
            overrides: BTreeMap::new(),
            egress_interfaces: BTreeMap::new(),
            probe_node_ids: None,
            approved_endpoints: Vec::new(),
            extra: BTreeMap::new(),
        }
    }
}

/// 多节点后台遥测与物理绑定代际配置（v2.2 默认开启，尊重 v1 显式关闭）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct MonitoringConfig {
    pub version: u32,
    pub live_window: String,
    pub background_enabled: bool,
    pub background_node_ids: Vec<String>,
    pub binding_ids: BTreeMap<String, String>,
    pub active_interval_sec: u64,
    pub idle_interval_sec: u64,
    pub max_monitored_nodes: usize,
    pub fleet_sparkline_enabled: bool,
    pub tcp_handshake_probe: bool,
    #[serde(flatten, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, Value>,
}

impl Default for MonitoringConfig {
    fn default() -> Self {
        Self {
            version: 2,
            live_window: "15m".to_string(),
            background_enabled: true,
            active_interval_sec: 0,
            idle_interval_sec: MONITOR_IDLE_DEFAULT_SEC,
            max_monitored_nodes: MONITOR_DEFAULT_NODES,
            fleet_sparkline_enabled: true,
            tcp_handshake_probe: false,
            background_node_ids: Vec::new(),
            binding_ids: BTreeMap::new(),
            extra: BTreeMap::new(),
        }
    }
}

impl MonitoringConfig {
    pub fn normalize(&mut self) {
        self.idle_interval_sec = self.idle_interval_sec.clamp(MONITOR_IDLE_MIN_SEC, MONITOR_IDLE_MAX_SEC);
        self.max_monitored_nodes = self.max_monitored_nodes.clamp(1, MONITOR_MAX_NODES);
    }
}

#[test]
fn monitoring_v1_preserves_explicit_opt_out_and_unknown_fields() {
    let cfg: AppConfig = serde_json::from_str(r#"{"monitoring":{"version":1,"backgroundEnabled":false,"future":42}}"#).unwrap();
    assert!(!cfg.monitoring.background_enabled);
    assert_eq!(cfg.monitoring.extra["future"], 42);
    assert_eq!(cfg.monitoring.idle_interval_sec, MONITOR_IDLE_DEFAULT_SEC);
    let defaults: AppConfig = serde_json::from_str("{}").unwrap();
    assert!(defaults.monitoring.background_enabled);
    assert_eq!(defaults.monitoring.version, 2);
}

/// 流量快照（订阅头同步 / 剪贴板识别 / 宿主机计费）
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

/// 节点代理引擎 / 面板描述档案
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

/// 跨厂家 NAT 出口适配器配置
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

/// 统一托管机器配置（兼容旧版 natNodes[]，同时承载独立 VPS 与 NAT）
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
    pub billing_included_in_account: bool,
    pub topology_role: String,
    pub portal_url: String,
    pub public_ip: String,
    pub service_port: u16,
    #[serde(rename = "monthlyQuotaGB")]
    pub monthly_quota_gb: u64,
    pub traffic_billing_mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub traffic_reset_day: Option<u8>,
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
    #[serde(flatten, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, Value>,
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
            traffic_reset_day: None,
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
            extra: BTreeMap::new(),
        }
    }
}

/// 服务商 / 订阅多账号卡片配置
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
    #[serde(flatten, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, Value>,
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
            extra: BTreeMap::new(),
        }
    }
}

/// 顶层应用配置（与 v1.x `config.json` 100% 向后兼容）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    pub name: String,
    pub provider_name: String,
    pub group_name: String,
    pub topology_role: String,
    pub provider_profile_id: String,
    pub billing_included_in_account: bool,
    pub price_cny: f64,
    pub expires_at: String,
    pub auto_renew: bool,
    pub portal_url: String,
    pub plan: String,
    pub notes: String,
    pub service_port: u16,
    pub billing_cycle: String,
    pub primary_node_metadata: Option<Box<NatNodeConfig>>,
    pub region: String,
    pub host: String,
    pub ssh_port: u16,
    pub user: String,
    pub key_path: String,
    pub reality_public_key: String,
    pub engine_profile: EngineProfileConfig,
    #[serde(rename = "monthlyQuotaGB")]
    pub monthly_quota_gb: u64,
    pub traffic_billing_mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub traffic_reset_day: Option<u8>,
    pub port_bandwidth_mbps: u64,
    pub clash_api_port: u16,
    #[serde(alias = "bettboxApiUrl")]
    pub mihomo_api_url: String,
    #[serde(alias = "bettboxSecret")]
    pub mihomo_secret: String,
    pub dialer_proxy: String,
    #[serde(rename = "minimizeToTray", alias = "closeToTray")]
    pub close_to_tray: bool,
    pub nat_nodes: Vec<NatNodeConfig>,
    pub provider_accounts: Vec<ProviderAccountConfig>,
    pub export_presets: Vec<ExportPresetConfig>,
    pub member_quotas_gb: HashMap<String, f64>,
    /// 显式记录“本节点该成员不限额度”（键为 `nodeId:name`），防止删除局部额度后意外继承旧裸名配额
    pub member_quota_unlimited: HashMap<String, bool>,
    pub member_policy_version: u32,
    pub member_policies: Vec<MemberPolicy>,
    pub terminal_snippets: Vec<TerminalSnippet>,
    // 桌面偏好（旧 config.json 缺省自动填默认值，绝不破坏兼容）
    pub ui_theme: String,
    pub ui_accent: String,
    pub ui_compact: bool,
    pub ui_member_view: String,
    pub ui_fleet_view: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ui_fleet_order: Vec<String>,
    pub ui_fleet_card_scale: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ui_fleet_card_spans: BTreeMap<String, String>,
    pub poll_interval_sec: u64,
    pub term_font_size: f32,
    pub term_right_click_paste: bool,
    /// 多节点后台遥测、实时窗口与物理绑定代际配置（兼容旧 config.json 缺省）
    pub monitoring: MonitoringConfig,
    /// 三网探针全局模板、单机覆盖与授权目标目录（兼容旧 config.json 缺省）
    pub probe_policy: ProbePolicy,
    #[serde(flatten, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, Value>,
}

impl AppConfig {
    /// Node identifiers key both runtime sessions and per-node audit histories.
    pub fn validate_node_ids(&self) -> Result<(), CoreError> {
        let mut ids = std::collections::HashSet::new();
        if self
            .nat_nodes
            .iter()
            .any(|node| node.id.is_empty() || node.id == crate::constants::MAIN_VPS_NODE_ID || !ids.insert(&node.id))
        {
            return Err(CoreError::validation(
                "节点 ID 必须非空、唯一且不能占用主节点 ID",
            ));
        }
        Ok(())
    }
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
            traffic_reset_day: None,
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
            member_quota_unlimited: HashMap::new(),
            member_policy_version: 1,
            member_policies: Vec::new(),
            terminal_snippets: Vec::new(),
            ui_theme: "light".to_string(),
            ui_accent: "blue".to_string(),
            ui_compact: false,
            ui_member_view: "list".to_string(),
            ui_fleet_view: "cards".to_string(),
            ui_fleet_order: Vec::new(),
            ui_fleet_card_scale: DEFAULT_FLEET_CARD_SCALE.to_string(),
            ui_fleet_card_spans: BTreeMap::new(),
            poll_interval_sec: DEFAULT_POLL_INTERVAL_SEC,
            term_font_size: crate::constants::DEFAULT_TERM_FONT,
            term_right_click_paste: true,
            monitoring: MonitoringConfig::default(),
            probe_policy: ProbePolicy::default(),
            extra: BTreeMap::new(),
        }
    }
}

/// 统一归一化后的托管节点视图（主 VPS + 全部扩展 VPS/NAT）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedNode {
    pub id: String,
    pub is_primary: bool,
    pub node_role: String,
    pub topology_role: String,
    pub name: String,
    pub region: String,
    pub provider_name: String,
    pub group_name: String,
    pub host: String,
    pub ssh_port: u16,
    pub service_port: u16,
    pub ssh_user: String,
    pub ssh_key_path: String,
    pub reality_public_key: String,
    pub monthly_quota_gb: u64,
    pub traffic_billing_mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub traffic_reset_day: Option<u8>,
    pub port_bandwidth_mbps: u64,
    pub price_cny: f64,
    pub billing_cycle: String,
    pub billing_included_in_account: bool,
    pub provider_profile_id: String,
    pub expires_at: String,
    pub auto_renew: bool,
    pub plan: String,
    pub portal_url: String,
    pub notes: String,
    /// Provider-verified asset metadata; persisted losslessly through config extras.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_details: Option<Value>,
    pub engine_profile: EngineProfileConfig,
    pub exit_adapter: ExitAdapterConfig,
}

/// 远端 v3 守护账期流量配置与人工校准入参
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CycleTrafficSyncInput {
    pub node_id: String,
    pub reset_day: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tz_offset_min: Option<i16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rx_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx_bytes: Option<u64>,
}

impl CycleTrafficSyncInput {
    /// 统一校验账单日、时区偏移与成对校准字节数，返回归一化后的时区偏移分钟数
    pub fn validate(&self) -> Result<i16, CoreError> {
        if self.node_id.trim().is_empty() {
            return Err(CoreError::validation("缺少目标节点标识"));
        }
        if !(TRAFFIC_RESET_DAY_MIN..=TRAFFIC_RESET_DAY_MAX).contains(&self.reset_day) {
            return Err(CoreError::validation("账单重置日必须为 1–31 的整数"));
        }
        let tz = self.tz_offset_min.unwrap_or(TRAFFIC_CYCLE_DEFAULT_TZ_OFFSET_MIN);
        if !(TRAFFIC_CYCLE_TZ_MIN..=TRAFFIC_CYCLE_TZ_MAX).contains(&tz) {
            return Err(CoreError::validation("时区偏移必须为 -720 至 840 分钟"));
        }
        match (self.rx_bytes, self.tx_bytes) {
            (Some(rx), Some(tx)) => {
                if rx > TRAFFIC_CALIBRATION_MAX_BYTES || tx > TRAFFIC_CALIBRATION_MAX_BYTES {
                    return Err(CoreError::validation("校准流量超出允许范围"));
                }
            }
            (None, None) => {}
            _ => return Err(CoreError::validation("校准上下行流量必须成对提供")),
        }
        Ok(tz)
    }
}

/// 远端 v3 守护账期流量同步回执
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CycleTrafficSyncResult {
    pub ok: bool,
    pub applied: bool,
    pub cycle_start: String,
    pub reset_day: u8,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calibrated_at: Option<u64>,
    pub message: String,
}

#[cfg(test)]
mod layout_and_cycle_compat_tests {
    use super::*;

    #[test]
    fn legacy_config_defaults_cycle_and_fleet_layout_fields() {
        let cfg: AppConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(cfg.traffic_reset_day, None);
        assert!(cfg.ui_fleet_order.is_empty());
        assert_eq!(cfg.ui_fleet_card_scale, DEFAULT_FLEET_CARD_SCALE);
        assert!(cfg.ui_fleet_card_spans.is_empty());

        let loaded: AppConfig = serde_json::from_str(
            r#"{"trafficResetDay":5,"uiFleetOrder":["vps_b","vps_main"],"uiFleetCardScale":"compact","uiFleetCardSpans":{"vps_main":"wide"}}"#,
        )
        .unwrap();
        assert_eq!(loaded.traffic_reset_day, Some(5));
        assert_eq!(loaded.ui_fleet_order, vec!["vps_b", "vps_main"]);
        assert_eq!(loaded.ui_fleet_card_scale, "compact");
        assert_eq!(loaded.ui_fleet_card_spans.get("vps_main").map(String::as_str), Some("wide"));
    }
}
