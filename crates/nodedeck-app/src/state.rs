//! NodeDeck v2.0 原生桌面应用状态模型、异步任务派发器与防并发去重控制器

use eframe::egui;
use nodedeck_core::alpine::InboundMutateInput;
use nodedeck_core::dns_check::DnsVerifyReport;
use nodedeck_core::provision::{InstallReport, PreflightReport};
use nodedeck_core::terminal::{PtyEvent, PtySessionInfo};
use nodedeck_core::tunnel::TunnelInfo;
use nodedeck_core::NodeDeckCore;
use nodedeck_domain::audit_engine::{parse_conn_rows, AuditConnRow, AuditRates, AuditTracker};
use nodedeck_domain::client_export::ExportOptions;
use nodedeck_domain::constants::{MAIN_VPS_NODE_ID, MAX_HISTORY_POINTS};
use nodedeck_domain::demo_data;
use nodedeck_domain::format::fmt_mbps_num;
use nodedeck_domain::model::{AppConfig, NatNodeConfig, ProviderAccountConfig, TrafficSnapshot};
use nodedeck_domain::node_pool::{is_primary_bound, normalize_node_pool};
use nodedeck_domain::qr::QrMatrix;
use nodedeck_ui_kit::terminal_view::TerminalEmulator;
use nodedeck_ui_kit::tokens::AccentPreset;
use nodedeck_ui_kit::ui_config::{components, demo, timing};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavTab {
    Overview,
    Mihomo,
    Terminal,
    Singbox,
    Audit,
    Users,
    Logs,
    Assets,
    Exporter,
    Settings,
}

impl NavTab {
    pub const ALL: [Self; 10] = [
        Self::Overview,
        Self::Mihomo,
        Self::Terminal,
        Self::Singbox,
        Self::Audit,
        Self::Users,
        Self::Logs,
        Self::Assets,
        Self::Exporter,
        Self::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Overview => "📊 节点总览",
            Self::Mihomo => "🚀 本机 Mihomo",
            Self::Terminal => "💻 SSH 终端",
            Self::Singbox => "⚙️ 引擎与协议",
            Self::Audit => "🛡️ 流量与审计",
            Self::Users => "👥 全节点成员",
            Self::Logs => "📜 运行日志",
            Self::Assets => "💳 资产与续费",
            Self::Exporter => "📦 离线导出器",
            Self::Settings => "🔧 系统设置",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Overview => "节点总览",
            Self::Mihomo => "本机 Mihomo · 全链路与分流",
            Self::Terminal => "交互式 SSH 终端与管理脚本",
            Self::Singbox => "节点引擎与协议管理",
            Self::Audit => "成员流量与在线监控",
            Self::Users => "全节点用户与门禁",
            Self::Logs => "日志与运维",
            Self::Assets => "续费与多机资产中心",
            Self::Exporter => "纯本地三形态离线配置导出器",
            Self::Settings => "本机与外观设置",
        }
    }
}

pub enum AsyncEvent {
    Scoped {
        generation: u64,
        event: Box<AsyncEvent>,
    },
    OverviewLoaded {
        node_id: String,
        res: Result<Value, String>,
    },
    SingboxLoaded {
        node_id: String,
        res: Result<Value, String>,
    },
    UsersMatrixLoaded(Result<Value, String>),
    AuditLoaded {
        node_id: String,
        res: Result<Value, String>,
    },
    LogsLoaded {
        node_id: String,
        res: Result<Value, String>,
    },
    NatExitsLoaded {
        node_id: String,
        res: Result<Value, String>,
    },
    MihomoLoaded(Value),
    ConnectivityProbed(Value),
    MihomoRulesLoaded(Result<Value, String>),
    IpChecked {
        node_id: String,
        res: Result<Value, String>,
    },
    HopProbed(Result<Value, String>),
    TcpPinged {
        node_id: String,
        res: Result<Value, String>,
    },
    QuickFillProbed(Result<Value, String>),
    WizardPreflight(Result<PreflightReport, String>),
    WizardInstalled(Result<InstallReport, String>),
    WizardDnsVerified(Result<DnsVerifyReport, String>),
    WizardApplied(Result<Value, String>),
    SubSynced {
        account_id: String,
        res: Result<(TrafficSnapshot, bool), String>,
    },
    RemotePanelOpened(Result<TunnelInfo, String>),
    RemotePanelPolled {
        node_id: String,
        res: Result<Value, String>,
    },
    PtyOpened(Result<(PtySessionInfo, Option<String>), String>),
    PtyData {
        session_id: String,
        bytes: Vec<u8>,
    },
    PtyExit {
        session_id: String,
    },
    ActionDone {
        key: String,
        ok_msg: Option<String>,
        res: Result<Value, String>,
        refresh_tab: bool,
    },
}

pub struct Toast {
    pub text: String,
    pub tone: &'static str,
    pub expires_at: Instant,
    duration: Duration,
}

impl Toast {
    pub fn remaining_fraction(&self) -> f32 {
        (self
            .expires_at
            .saturating_duration_since(Instant::now())
            .as_secs_f32()
            / self.duration.as_secs_f32())
        .clamp(0.0, 1.0)
    }
}

pub enum ConfirmAction {
    ToggleDemo(bool),
    DeleteAccount(String),
    DeleteMachine(String),
    UnbindPrimary,
    DeleteUser {
        node_id: String,
        tag: String,
        name: String,
        paused_uuid: Option<String>,
    },
    DeleteInbound {
        node_id: String,
        tag: String,
    },
}

pub struct ConfirmDialog {
    pub title: String,
    pub message: String,
    pub confirm_label: String,
    pub action: ConfirmAction,
}

pub struct QrModal {
    pub title: String,
    pub link: String,
    pub yaml: String,
    pub matrix: Result<QrMatrix, String>,
}

pub struct PasteGuardModal {
    pub session_id: String,
    pub full_text: String,
    pub preview: String,
}

pub struct TerminalTab {
    pub info: PtySessionInfo,
    pub emu: TerminalEmulator,
    pub closed: bool,
}

#[derive(Default)]
pub struct SetupWizardState {
    pub open: bool,
    pub step: usize,
    pub mode: String, // "single" | "chain"
    pub node_id: String,
    pub protocol: String,
    pub port: u16,
    pub tag: String,
    pub username: String,
    pub cert_mode: String, // "acme_native" | "existing_files" | "origin_pem"
    pub domain: String,
    pub email: String,
    pub acme_provider: String,
    pub cert_path: String,
    pub key_path: String,
    pub cert_pem: String,
    pub key_pem: String,
    pub ws_path: String,
    pub ws_host: String,
    pub busy_msg: String,
    pub preflight: Option<PreflightReport>,
    pub install: Option<InstallReport>,
    pub dns_report: Option<DnsVerifyReport>,
    pub last_error: String,
}

impl SetupWizardState {
    pub fn reset_for(&mut self, default_node: String) {
        *self = Self {
            open: true,
            step: 0,
            mode: "single".into(),
            node_id: default_node,
            protocol: "vless".into(),
            port: nodedeck_domain::constants::STANDARD_TLS_PORT,
            tag: "vless-reality-in".into(),
            username: "setup-user".into(),
            cert_mode: "acme_native".into(),
            acme_provider: "letsencrypt".into(),
            ws_path: nodedeck_domain::constants::DEFAULT_WS_PATH.into(),
            ..Default::default()
        };
    }
}

#[derive(Default)]
pub struct MachineEditorState {
    pub open: bool,
    pub editing_id: Option<String>,
    pub is_primary: bool,
    pub quick_paste: String,
    pub form: NatNodeConfig,
    pub probe_status: String,
}

#[derive(Default)]
pub struct AccountEditorState {
    pub open: bool,
    pub editing_id: Option<String>,
    pub form: ProviderAccountConfig,
    pub traffic_paste_buf: String,
}

#[derive(Default)]
pub struct InboundEditorState {
    pub open: bool,
    pub is_edit: bool,
    pub orig_tag: String,
    pub proto: String,
    pub tag: String,
    pub port: u16,
    pub sni: String,
    pub username: String,
    pub password: String,
    pub method: String,
    pub skip_ufw: bool,
    pub cert_mode: String,
    pub domain: String,
    pub email: String,
    pub cert_path: String,
    pub key_path: String,
    pub cert_pem: String,
    pub key_pem: String,
    pub ws_path: String,
    pub ws_host: String,
}

#[derive(Default)]
pub struct RemotePanelState {
    pub open: bool,
    pub info: Option<TunnelInfo>,
    pub data: Option<Value>,
    pub last_poll: Option<Instant>,
    pub show_rules: bool,
    pub error: Option<String>,
}

pub struct ExporterState {
    pub opts: ExportOptions,
    pub selected_landing_keys: HashSet<String>,
    pub selected_front_keys: HashSet<String>,
    pub filename_input: String,
    /// 同一次进入导出器只自动尝试一次，网络失败交给重试按钮。
    pub sync_attempted: HashSet<String>,
    pub selection_initialized: bool,
}

impl Default for ExporterState {
    fn default() -> Self {
        Self {
            opts: ExportOptions::default(),
            selected_landing_keys: HashSet::new(),
            selected_front_keys: HashSet::new(),
            filename_input: "nodedeck-config.yaml".into(),
            sync_attempted: HashSet::new(),
            selection_initialized: false,
        }
    }
}

pub struct NodeDeckApp {
    pub rt: Arc<tokio::runtime::Runtime>,
    pub core: Arc<NodeDeckCore>,
    pub tx: mpsc::Sender<AsyncEvent>,
    pub rx: mpsc::Receiver<AsyncEvent>,
    pub egui_ctx: egui::Context,

    pub demo_mode: bool,
    pub config: AppConfig,
    pub tab: NavTab,
    pub active_node_id: String,
    pub in_flight: HashSet<String>,
    pub last_poll: Instant,
    pub last_error: String,
    pub last_updated: Option<String>,
    event_generation: u64,
    pub toasts: Vec<Toast>,
    pub should_exit: bool,

    // 各页面缓存数据
    pub overview_by_node: HashMap<String, Value>,
    pub rx_history: HashMap<String, VecDeque<f32>>,
    pub tx_history: HashMap<String, VecDeque<f32>>,
    pub cpu_history: HashMap<String, VecDeque<f32>>,
    pub mem_history: HashMap<String, VecDeque<f32>>,
    pub time_history: HashMap<String, VecDeque<String>>,
    pub singbox_by_node: HashMap<String, Value>,
    pub users_matrix: Option<Value>,
    pub users_filter_role: String,
    pub users_search: String,
    pub new_user_name: String,
    pub new_user_flow: String,

    pub audit_by_node: HashMap<String, Value>,
    pub audit_tracker: AuditTracker,
    pub audit_rates: AuditRates,
    pub audit_recent: Vec<AuditConnRow>,
    audit_node_id: String,
    pub audit_search: String,
    pub hop_from_id: String,
    pub hop_to_id: String,
    pub hop_result: Option<Value>,

    pub logs_by_node: HashMap<String, String>,
    pub logs_lines: u64,
    pub logs_errors: HashMap<String, String>,
    pub logs_search: String,
    pub ip_check_by_node: HashMap<String, Value>,

    pub nat_exits_by_node: HashMap<String, Value>,
    pub tcp_ping_by_node: HashMap<String, Value>,

    pub mihomo_status: Option<Value>,
    pub mihomo_probes: Option<Value>,
    pub mihomo_rules: Vec<Value>,
    pub mihomo_search: String,
    pub mihomo_test_url: String,
    pub mihomo_sort: usize,
    pub mihomo_hide_timeout: bool,
    pub mihomo_density: usize,
    pub mihomo_conn_paused: bool,
    pub mihomo_conn_sort: usize,
    pub mihomo_timeout_ms: u64,
    pub mihomo_subtab: usize, // 0=策略组, 1=连接, 2=规则

    pub terminal_target_node_id: String,
    pub terminal_tabs: Vec<TerminalTab>,
    pub active_term_idx: usize,
    pub term_show_snippets: bool,
    pub new_snippet_title: String,
    pub new_snippet_cmd: String,

    pub assets_grouped: bool,
    pub assets_filter_role: String,
    pub assets_search: String,

    // 弹窗与向导
    pub confirm_dialog: Option<ConfirmDialog>,
    pub qr_modal: Option<QrModal>,
    pub paste_modal: Option<PasteGuardModal>,
    pub wizard: SetupWizardState,
    pub machine_editor: MachineEditorState,
    pub account_editor: AccountEditorState,
    pub inbound_editor: InboundEditorState,
    pub remote_panel: RemotePanelState,
    pub exporter: ExporterState,

    // 设置页草稿
    pub settings_draft: AppConfig,
}

impl NodeDeckApp {
    pub fn new(
        rt: Arc<tokio::runtime::Runtime>,
        core: Arc<NodeDeckCore>,
        egui_ctx: egui::Context,
        demo_mode: bool,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let config = if demo_mode {
            demo_data::demo_config()
        } else {
            nodedeck_core::config_store::load_config()
        };
        let active_node_id = normalize_node_pool(&config)
            .first()
            .map(|n| n.id.clone())
            .unwrap_or_default();
        let settings_draft = config.clone();

        let mut app = Self {
            rt,
            core,
            tx,
            rx,
            egui_ctx,
            demo_mode,
            config,
            tab: NavTab::Overview,
            active_node_id,
            in_flight: HashSet::new(),
            last_poll: Instant::now(),
            last_error: String::new(),
            last_updated: None,
            event_generation: 0,
            toasts: Vec::new(),
            should_exit: false,
            overview_by_node: HashMap::new(),
            rx_history: HashMap::new(),
            tx_history: HashMap::new(),
            cpu_history: HashMap::new(),
            mem_history: HashMap::new(),
            time_history: HashMap::new(),
            singbox_by_node: HashMap::new(),
            users_matrix: None,
            users_filter_role: "all".into(),
            users_search: String::new(),
            new_user_name: String::new(),
            new_user_flow: "xtls-rprx-vision".into(),
            audit_by_node: HashMap::new(),
            audit_tracker: AuditTracker::default(),
            audit_rates: AuditRates::default(),
            audit_recent: Vec::new(),
            audit_node_id: String::new(),
            audit_search: String::new(),
            hop_from_id: MAIN_VPS_NODE_ID.into(),
            hop_to_id: String::new(),
            hop_result: None,
            logs_by_node: HashMap::new(),
            logs_lines: components::LOG_LINES[1],
            logs_errors: HashMap::new(),
            logs_search: String::new(),
            ip_check_by_node: HashMap::new(),
            nat_exits_by_node: HashMap::new(),
            tcp_ping_by_node: HashMap::new(),
            mihomo_status: None,
            mihomo_probes: None,
            mihomo_rules: Vec::new(),
            mihomo_search: String::new(),
            mihomo_test_url: nodedeck_domain::constants::MIHOMO_DELAY_TEST_URL.into(),
            mihomo_sort: 0,
            mihomo_hide_timeout: false,
            mihomo_density: 0,
            mihomo_conn_paused: false,
            mihomo_conn_sort: 0,
            mihomo_timeout_ms: components::MIHOMO_DELAY_TIMEOUT_MS,
            mihomo_subtab: 0,
            terminal_target_node_id: String::new(),
            terminal_tabs: Vec::new(),
            active_term_idx: 0,
            term_show_snippets: true,
            new_snippet_title: String::new(),
            new_snippet_cmd: String::new(),
            assets_grouped: true,
            assets_filter_role: "all".into(),
            assets_search: String::new(),
            confirm_dialog: None,
            qr_modal: None,
            paste_modal: None,
            wizard: SetupWizardState::default(),
            machine_editor: MachineEditorState::default(),
            account_editor: AccountEditorState::default(),
            inbound_editor: InboundEditorState::default(),
            remote_panel: RemotePanelState::default(),
            exporter: ExporterState::default(),
            settings_draft,
        };
        if demo_mode {
            app.seed_demo_caches();
        } else {
            app.refresh_current_tab();
        }
        app
    }

    pub fn toast(&mut self, text: impl Into<String>, tone: &'static str) {
        let duration = Duration::from_millis(if tone == "red" {
            timing::TOAST_ERROR_DURATION_MS
        } else {
            timing::TOAST_DURATION_MS
        });
        self.toasts.push(Toast {
            text: text.into(),
            tone,
            expires_at: Instant::now() + duration,
            duration,
        });
        let overflow = self.toasts.len().saturating_sub(timing::TOAST_MAX_STACK);
        self.toasts.drain(..overflow);
        self.egui_ctx.request_repaint();
    }

    pub fn is_busy(&self, key: &str) -> bool {
        self.in_flight.contains(key)
    }

    pub fn is_any_prefix_busy(&self, prefix: &str) -> bool {
        self.in_flight.iter().any(|key| key.starts_with(prefix))
    }

    pub fn refresh_busy(&self) -> bool {
        let key = match self.tab {
            NavTab::Overview => "overview:",
            NavTab::Singbox => "singbox:",
            NavTab::Users => "users_matrix",
            NavTab::Audit => "audit:",
            NavTab::Logs => "logs:",
            NavTab::Exporter => return self.is_any_prefix_busy("singbox:"),
            NavTab::Mihomo => "mihomo_status",
            _ => return false,
        };
        match self.tab {
            NavTab::Overview | NavTab::Singbox | NavTab::Audit | NavTab::Logs => {
                self.is_busy(&format!("{key}{}", self.active_node_id))
            }
            _ => self.is_busy(key),
        }
    }

    pub fn set_poll_interval(&mut self, seconds: u64) {
        let seconds = if seconds == 0 {
            0
        } else {
            seconds.clamp(timing::POLL_INTERVAL_MIN_SEC, timing::POLL_INTERVAL_MAX_SEC)
        };
        self.config.poll_interval_sec = seconds;
        self.settings_draft.poll_interval_sec = seconds;
        self.last_poll = Instant::now();
    }

    /// 关闭面板时一并释放隧道，供关闭按钮和全局 Esc 共用。
    pub fn close_remote_panel(&mut self) {
        self.remote_panel.open = false;
        self.remote_panel.error = None;
        self.remote_panel.data = None;
        self.remote_panel.last_poll = None;
        if let Some(info) = self.remote_panel.info.take() {
            if self.demo_mode {
                return;
            }
            let core = Arc::clone(&self.core);
            self.rt.spawn(async move {
                core.close_remote_panel(&info.node_id).await;
            });
        }
    }

    pub fn current_theme(&self) -> (bool, AccentPreset, bool) {
        (
            self.config.ui_theme == "dark",
            AccentPreset::from_str_key(&self.config.ui_accent),
            self.config.ui_compact,
        )
    }

    /// 异步派发带去重键的后台任务，完成后自动唤醒 UI 重绘
    pub fn spawn_dedup<F>(&mut self, key: impl Into<String>, fut: F)
    where
        F: Future<Output = AsyncEvent> + Send + 'static,
    {
        let k = key.into();
        if !self.in_flight.insert(k) {
            return;
        }
        let tx = self.tx.clone();
        let ctx = self.egui_ctx.clone();
        let generation = self.event_generation;
        self.rt.spawn(async move {
            let ev = fut.await;
            let _ = tx.send(AsyncEvent::Scoped {
                generation,
                event: Box::new(ev),
            });
            ctx.request_repaint();
        });
    }

    pub fn spawn_bg<F>(&self, fut: F)
    where
        F: Future<Output = AsyncEvent> + Send + 'static,
    {
        let tx = self.tx.clone();
        let ctx = self.egui_ctx.clone();
        let generation = self.event_generation;
        self.rt.spawn(async move {
            let ev = fut.await;
            let _ = tx.send(AsyncEvent::Scoped {
                generation,
                event: Box::new(ev),
            });
            ctx.request_repaint();
        });
    }

    pub fn seed_demo_caches(&mut self) {
        let prev_theme = self.config.ui_theme.clone();
        let prev_accent = self.config.ui_accent.clone();
        let prev_compact = self.config.ui_compact;
        self.config = demo_data::demo_config();
        if !prev_theme.is_empty() {
            self.config.ui_theme = prev_theme;
        }
        if !prev_accent.is_empty() {
            self.config.ui_accent = prev_accent;
        }
        self.config.ui_compact = prev_compact;
        self.settings_draft = self.config.clone();
        let nodes = normalize_node_pool(&self.config);
        if !nodes.iter().any(|n| n.id == self.active_node_id) {
            self.active_node_id = nodes.first().map(|n| n.id.clone()).unwrap_or_default();
        }
        for n in &nodes {
            let ov = demo_data::demo_overview(&n.id);
            self.singbox_by_node
                .insert(n.id.clone(), demo_data::demo_singbox_config(&n.id));
            self.rx_history
                .insert(n.id.clone(), VecDeque::from(demo::RX_HISTORY));
            self.tx_history
                .insert(n.id.clone(), VecDeque::from(demo::TX_HISTORY));
            self.cpu_history
                .insert(n.id.clone(), VecDeque::from(demo::CPU_HISTORY));
            self.mem_history
                .insert(n.id.clone(), VecDeque::from(demo::MEM_HISTORY));
            let sample_count = demo::RX_HISTORY.len();
            let now = local_seconds() + SECONDS_PER_DAY;
            self.time_history.insert(
                n.id.clone(),
                (0..sample_count)
                    .map(|idx| {
                        format_timestamp(
                            now.saturating_sub((sample_count - 1 - idx) as u64 * demo::SAMPLE_INTERVAL_SEC),
                        )
                    })
                    .collect(),
            );
            self.record_overview(&n.id, ov, true);
            self.logs_by_node.insert(
                n.id.clone(),
                format!("Dec 16 01:15:02 {} sing-box[1402]: INFO[0000] inbound/vless[vless-reality-in]: listening on [::]:443\nDec 16 01:15:04 {} sing-box[1402]: INFO[0002] router: matched rule domain_suffix=generativelanguage.googleapis.com -> direct\nDec 16 01:15:09 {} sing-box[1402]: INFO[0007] inbound/vless: connection accepted from 192.0.2.15 (user=Alice)", n.name, n.name, n.name),
            );
            if n.node_role == "nat" {
                self.nat_exits_by_node
                    .insert(n.id.clone(), demo_data::demo_nat_exits());
            }
        }
        self.last_updated = Some(sample_timestamp());
        let aud = demo_data::demo_audit();
        let rows = parse_conn_rows(&aud);
        self.audit_node_id.clone_from(&self.active_node_id);
        self.audit_recent = self.audit_tracker.merge_recent(&self.active_node_id, &rows, 0);
        for node in &nodes {
            self.audit_by_node.insert(node.id.clone(), aud.clone());
        }
        self.mihomo_status = Some(demo_data::demo_mihomo_status());
        self.users_matrix = Some(serde_json::json!({
            "nodes": nodes.iter().map(|n| serde_json::json!({
                "nodeId": n.id,
                "nodeName": n.name,
                "nodeRole": n.node_role,
                "nodeKind": if n.is_primary { "primary" } else { &n.node_role },
                "topologyRole": n.topology_role,
                "host": n.host,
                "publicKey": n.reality_public_key,
                "ok": true,
                "inbounds": self.singbox_by_node[&n.id]["inbounds"]
            })).collect::<Vec<_>>()
        }));
    }

    /// 演示种子最后一个点用节点实际快照覆盖；后续采集则追加五个同步样本。
    fn record_overview(&mut self, id: &str, raw: Value, replace_last: bool) {
        let value = normalize_overview(raw);
        let system = &value["system"];
        let rate = |key: &str| {
            let bytes = value["network"][key].as_f64().unwrap_or_default();
            fmt_mbps_num(bytes.round() as u64) as f32
        };
        let timestamp = sample_timestamp();
        for (history, sample) in [
            (&mut self.rx_history, rate("rxBps")),
            (&mut self.tx_history, rate("txBps")),
            (
                &mut self.cpu_history,
                system["cpuPct"].as_f64().unwrap_or_default() as f32,
            ),
            (
                &mut self.mem_history,
                system["memPct"].as_f64().unwrap_or_default() as f32,
            ),
        ] {
            push_hist(history.entry(id.to_owned()).or_default(), sample, replace_last);
        }
        push_hist(
            self.time_history.entry(id.to_owned()).or_default(),
            timestamp.clone(),
            replace_last,
        );
        if id == self.active_node_id {
            self.last_error.clear();
            self.last_updated = Some(timestamp);
        }
        self.overview_by_node.insert(id.to_owned(), value);
    }

    pub fn confirm(
        &mut self,
        title: impl Into<String>,
        message: impl Into<String>,
        confirm_label: impl Into<String>,
        action: ConfirmAction,
    ) {
        self.confirm_dialog = Some(ConfirmDialog {
            title: title.into(),
            message: message.into(),
            confirm_label: confirm_label.into(),
            action,
        });
    }

    pub fn request_demo_toggle(&mut self) {
        let (title, message, label) = if self.demo_mode {
            (
                "退出演示模式",
                "将重新载入本机配置并恢复真实节点连接。演示中的临时修改会清空。",
                "退出演示",
            )
        } else {
            (
                "进入演示模式",
                "将关闭当前终端和远端面板，并切换到本地示例数据。",
                "进入演示",
            )
        };
        self.confirm(title, message, label, ConfirmAction::ToggleDemo(!self.demo_mode));
    }

    pub fn toggle_demo_mode(&mut self, on: bool) {
        if self.demo_mode == on {
            return;
        }
        self.event_generation = self.event_generation.wrapping_add(1);
        self.in_flight.clear();
        self.close_remote_panel();
        for tab in self.terminal_tabs.drain(..) {
            if !self.demo_mode && !tab.closed {
                self.core.terminal.close(&tab.info.session_id);
            }
        }
        self.active_term_idx = 0;
        self.terminal_target_node_id.clear();
        self.paste_modal = None;
        self.qr_modal = None;
        self.wizard = SetupWizardState::default();
        self.machine_editor = MachineEditorState::default();
        self.account_editor = AccountEditorState::default();
        self.inbound_editor = InboundEditorState::default();
        self.exporter = ExporterState::default();
        self.hop_result = None;
        self.toasts.clear();
        self.last_updated = None;
        self.last_error.clear();
        self.rx_history.clear();
        self.tx_history.clear();
        self.cpu_history.clear();
        self.mem_history.clear();
        self.time_history.clear();
        self.nat_exits_by_node.clear();
        self.tcp_ping_by_node.clear();
        self.ip_check_by_node.clear();
        self.mihomo_probes = None;
        self.mihomo_rules.clear();
        self.audit_recent.clear();
        self.audit_node_id.clear();
        self.audit_tracker = AuditTracker::default();
        self.audit_rates = AuditRates::default();
        self.demo_mode = on;
        self.overview_by_node.clear();
        self.singbox_by_node.clear();
        self.audit_by_node.clear();
        self.logs_by_node.clear();
        self.logs_errors.clear();
        self.users_matrix = None;
        self.mihomo_status = None;
        if on {
            self.seed_demo_caches();
            self.toast("已切换至纯本地 RFC-5737 离线演示沙箱（绝不触碰真实配置）", "blue");
        } else {
            self.config = nodedeck_core::config_store::load_config();
            self.settings_draft = self.config.clone();
            let nodes = normalize_node_pool(&self.config);
            self.active_node_id = nodes.first().map(|n| n.id.clone()).unwrap_or_default();
            self.toast("已切回真实节点模式", "green");
            self.refresh_current_tab();
        }
    }

    pub fn ensure_valid_active_node(&mut self) {
        let pool = normalize_node_pool(&self.config);
        if pool.is_empty() {
            self.active_node_id.clear();
        } else if !pool.iter().any(|n| n.id == self.active_node_id) {
            self.active_node_id = pool[0].id.clone();
        }
    }

    pub(crate) fn fetch_protocols(&mut self, node_id: String) {
        let core = Arc::clone(&self.core);
        self.spawn_dedup(format!("singbox:{node_id}"), async move {
            let res = core.get_singbox_config(&node_id).await.map_err(|e| e.error);
            AsyncEvent::SingboxLoaded { node_id, res }
        });
    }

    pub fn sync_export_protocols(&mut self, force: bool) {
        if self.demo_mode {
            if force {
                self.toast("演示节点协议已从本地样本加载", "green");
            }
            return;
        }
        let nodes = normalize_node_pool(&self.config);
        if force && nodes.is_empty() {
            self.toast("请先添加托管节点", "orange");
        }
        for node in nodes {
            if !force
                && (self.singbox_by_node.contains_key(&node.id)
                    || self.exporter.sync_attempted.contains(&node.id))
            {
                continue;
            }
            self.singbox_by_node.remove(&node.id);
            self.exporter.sync_attempted.insert(node.id.clone());
            self.fetch_protocols(node.id);
        }
    }

    fn fetch_audit(&mut self, node_id: String) {
        if self.audit_node_id != node_id {
            self.audit_node_id.clone_from(&node_id);
            self.audit_rates = AuditRates::default();
            self.audit_recent.clear();
        }
        let core = Arc::clone(&self.core);
        self.spawn_dedup(format!("audit:{node_id}"), async move {
            let res = core.get_audit(&node_id).await.map_err(|e| e.error);
            AsyncEvent::AuditLoaded { node_id, res }
        });
    }

    pub fn refresh_current_tab(&mut self) {
        self.ensure_valid_active_node();
        self.last_updated = self
            .time_history
            .get(&self.active_node_id)
            .and_then(|q| q.back())
            .cloned();
        self.last_poll = Instant::now();
        if self.demo_mode {
            if self.tab == NavTab::Overview && !self.active_node_id.is_empty() {
                let id = self.active_node_id.clone();
                self.record_overview(&id, demo_data::demo_overview(&id), false);
            } else {
                self.last_updated = Some(sample_timestamp());
            }
            return;
        }
        let nid = self.active_node_id.clone();
        let core = Arc::clone(&self.core);
        match self.tab {
            NavTab::Overview => {
                if !nid.is_empty() {
                    self.fetch_audit(nid.clone());
                    let is_nat = self
                        .config
                        .nat_nodes
                        .iter()
                        .any(|n| n.id == nid && n.node_role != "vps");
                    let n1 = nid.clone();
                    let c1 = Arc::clone(&core);
                    self.spawn_dedup(format!("overview:{nid}"), async move {
                        let res = c1.get_overview(&n1).await.map_err(|e| e.error);
                        AsyncEvent::OverviewLoaded { node_id: n1, res }
                    });
                    if is_nat {
                        let n2 = nid.clone();
                        let c2 = Arc::clone(&core);
                        self.spawn_dedup(format!("exits:{nid}"), async move {
                            let res = c2.get_nat_exit_status(&n2).await.map_err(|e| e.error);
                            AsyncEvent::NatExitsLoaded { node_id: n2, res }
                        });
                    }
                }
            }
            NavTab::Singbox if !nid.is_empty() => self.fetch_protocols(nid),
            NavTab::Exporter => self.sync_export_protocols(false),
            NavTab::Users => {
                self.spawn_dedup("users_matrix", async move {
                    let res = core.get_all_nodes_users().await.map_err(|e| e.error);
                    AsyncEvent::UsersMatrixLoaded(res)
                });
            }
            NavTab::Audit if !nid.is_empty() => self.fetch_audit(nid),
            NavTab::Logs => {
                if !nid.is_empty() {
                    let n1 = nid.clone();
                    let lines = self.logs_lines;
                    self.spawn_dedup(format!("logs:{nid}"), async move {
                        let res = core.get_logs(&n1, lines).await.map_err(|e| e.error);
                        AsyncEvent::LogsLoaded { node_id: n1, res }
                    });
                }
            }
            NavTab::Mihomo => {
                if self.mihomo_subtab == 1 && self.mihomo_conn_paused {
                    return;
                }
                self.spawn_dedup("mihomo_status", async move {
                    AsyncEvent::MihomoLoaded(core.get_mihomo_status().await)
                });
            }
            _ => {}
        }
    }

    pub fn open_terminal_tab(&mut self, node_id: String, initial_cmd: Option<String>) {
        self.terminal_target_node_id = node_id.clone();
        if self.demo_mode {
            let Some(node) = nodedeck_domain::node_pool::get_managed_node(&self.config, &node_id) else {
                self.toast("目标节点已移除", "orange");
                return;
            };
            let mut emu = TerminalEmulator::new(components::TERM_INITIAL_COLS, components::TERM_INITIAL_ROWS);
            emu.process_bytes(
                format!(
                    "NodeDeck · Demo · {}\r\n{}@{}:~# ",
                    node.name, node.ssh_user, node.host
                )
                .as_bytes(),
            );
            if let Some(command) = initial_cmd {
                emu.process_bytes(format!("{command}\r\n[Demo] OK\r\n").as_bytes());
            }
            self.terminal_tabs.push(TerminalTab {
                info: PtySessionInfo {
                    session_id: format!("demo_{}", uuid::Uuid::new_v4().simple()),
                    node_id,
                    node_name: node.name,
                    host: node.host,
                    port: node.ssh_port,
                },
                emu,
                closed: false,
            });
            self.active_term_idx = self.terminal_tabs.len() - 1;
            self.tab = NavTab::Terminal;
            return;
        }
        let core = Arc::clone(&self.core);
        let tx = self.tx.clone();
        let ctx = self.egui_ctx.clone();
        self.tab = NavTab::Terminal;
        if !self.in_flight.insert("pty_open".into()) {
            return;
        }
        let generation = self.event_generation;
        self.rt.spawn(async move {
            match core
                .open_pty(
                    &node_id,
                    components::TERM_INITIAL_COLS,
                    components::TERM_INITIAL_ROWS,
                )
                .await
            {
                Ok((info, mut pty_rx)) => {
                    let sid = info.session_id.clone();
                    let _ = tx.send(AsyncEvent::Scoped {
                        generation,
                        event: Box::new(AsyncEvent::PtyOpened(Ok((info, initial_cmd)))),
                    });
                    ctx.request_repaint();
                    while let Some(ev) = pty_rx.recv().await {
                        match ev {
                            PtyEvent::Data { session_id, bytes } => {
                                let _ = tx.send(AsyncEvent::PtyData { session_id, bytes });
                            }
                            PtyEvent::Exit { session_id } => {
                                let _ = tx.send(AsyncEvent::PtyExit { session_id });
                                break;
                            }
                        }
                        ctx.request_repaint();
                    }
                    let _ = sid;
                }
                Err(e) => {
                    let _ = tx.send(AsyncEvent::Scoped {
                        generation,
                        event: Box::new(AsyncEvent::PtyOpened(Err(e.error))),
                    });
                    ctx.request_repaint();
                }
            }
        });
    }

    pub fn drain_events(&mut self) {
        while let Ok(ev) = self.rx.try_recv() {
            let ev = match ev {
                AsyncEvent::Scoped { generation, event } if generation == self.event_generation => *event,
                AsyncEvent::Scoped { event, .. } => {
                    match *event {
                        AsyncEvent::RemotePanelOpened(Ok(info)) => {
                            let core = Arc::clone(&self.core);
                            self.rt.spawn(async move {
                                core.close_remote_panel(&info.node_id).await;
                            });
                        }
                        AsyncEvent::PtyOpened(Ok((info, _))) => {
                            self.core.terminal.close(&info.session_id);
                        }
                        _ => {}
                    }
                    continue;
                }
                other => other,
            };
            match ev {
                AsyncEvent::Scoped { .. } => unreachable!("scoped events are unwrapped once"),
                AsyncEvent::OverviewLoaded { node_id, res } => {
                    self.in_flight.remove(&format!("overview:{node_id}"));
                    match res {
                        Ok(val) => self.record_overview(&node_id, val, false),
                        Err(e) => {
                            if node_id == self.active_node_id {
                                self.last_error = e;
                            }
                        }
                    }
                }
                AsyncEvent::SingboxLoaded { node_id, res } => {
                    self.in_flight.remove(&format!("singbox:{node_id}"));
                    match res {
                        Ok(v) => {
                            if node_id == self.active_node_id {
                                self.last_updated = Some(sample_timestamp());
                            }
                            let mut config = v;
                            if let Some(object) = config.as_object_mut() {
                                if let Some(rules) = object.remove("rules") {
                                    object.entry("routeRules").or_insert(rules);
                                }
                            }
                            self.singbox_by_node.insert(node_id, config);
                            if self.tab == NavTab::Exporter && !self.is_any_prefix_busy("singbox:") {
                                self.last_updated = Some(sample_timestamp());
                                if normalize_node_pool(&self.config)
                                    .iter()
                                    .all(|n| self.singbox_by_node.contains_key(&n.id))
                                {
                                    self.toast("全部节点协议已同步", "green");
                                }
                            }
                        }
                        Err(e) => self.toast(format!("读取引擎配置失败：{e}"), "red"),
                    }
                }
                AsyncEvent::UsersMatrixLoaded(res) => {
                    self.in_flight.remove("users_matrix");
                    match res {
                        Ok(v) => {
                            self.users_matrix = Some(v);
                            if self.tab == NavTab::Users {
                                self.last_updated = Some(sample_timestamp());
                            }
                        }
                        Err(e) => self.toast(format!("扫描节点成员失败：{e}"), "red"),
                    }
                }
                AsyncEvent::AuditLoaded { node_id, res } => {
                    self.in_flight.remove(&format!("audit:{node_id}"));
                    match res {
                        Ok(v) => {
                            let rows = parse_conn_rows(&v);
                            let up = v.get("uploadTotal").and_then(Value::as_u64).unwrap_or(0);
                            let dn = v.get("downloadTotal").and_then(Value::as_u64).unwrap_or(0);
                            let now_ms = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_millis() as u64)
                                .unwrap_or(0);
                            let rates = self.audit_tracker.compute_rates(&node_id, up, dn, &rows, now_ms);
                            let recent = self.audit_tracker.merge_recent(&node_id, &rows, now_ms);
                            if node_id == self.active_node_id {
                                self.audit_rates = rates;
                                self.audit_recent = recent;
                                if self.tab == NavTab::Audit {
                                    self.last_updated = Some(sample_timestamp());
                                }
                            }
                            self.audit_by_node.insert(node_id, v);
                        }
                        Err(e) if self.tab == NavTab::Audit => {
                            self.toast(format!("读取审计失败：{e}"), "red")
                        }
                        Err(_) => {}
                    }
                }
                AsyncEvent::LogsLoaded { node_id, res } => {
                    self.in_flight.remove(&format!("logs:{node_id}"));
                    match res {
                        Ok(v) => {
                            let txt = v.get("logs").and_then(Value::as_str).unwrap_or("").to_string();
                            if node_id == self.active_node_id {
                                self.last_updated = Some(sample_timestamp());
                            }
                            self.logs_errors.remove(&node_id);
                            self.logs_by_node.insert(node_id, txt);
                        }
                        Err(e) => {
                            self.logs_errors.insert(node_id, format!("拉取日志失败：{e}"));
                        }
                    }
                }
                AsyncEvent::NatExitsLoaded { node_id, res } => {
                    self.in_flight.remove(&format!("exits:{node_id}"));
                    match res {
                        Ok(value) => {
                            let status = self.nat_exits_by_node.entry(node_id).or_default();
                            merge_exit_status(status, value);
                        }
                        Err(e) => self.toast(format!("出口查询失败：{e}"), "red"),
                    }
                }
                AsyncEvent::MihomoLoaded(v) => {
                    self.in_flight.remove("mihomo_status");
                    if self.mihomo_conn_paused && self.mihomo_subtab == 1 {
                        continue;
                    }
                    self.mihomo_status = Some(v);
                    if self.tab == NavTab::Mihomo {
                        self.last_updated = Some(sample_timestamp());
                    }
                }
                AsyncEvent::ConnectivityProbed(v) => {
                    self.in_flight.remove("probe_conn");
                    self.mihomo_probes = Some(v);
                }
                AsyncEvent::MihomoRulesLoaded(res) => {
                    self.in_flight.remove("mihomo_rules");
                    let v = match res {
                        Ok(v) => v,
                        Err(e) => {
                            self.toast(format!("读取分流规则失败：{e}"), "red");
                            continue;
                        }
                    };
                    self.mihomo_rules = v["rules"].as_array().cloned().unwrap_or_default();
                }
                AsyncEvent::IpChecked { node_id, res } => {
                    self.in_flight.remove(&format!("ipcheck:{node_id}"));
                    match res {
                        Ok(v) => {
                            self.ip_check_by_node.insert(node_id, v);
                            self.toast("出口 IP 体检已完成", "green");
                        }
                        Err(e) => self.toast(format!("IP 体检失败：{e}"), "red"),
                    }
                }
                AsyncEvent::HopProbed(res) => {
                    self.in_flight.remove("hop_probe");
                    match res {
                        Ok(v) => self.hop_result = Some(v),
                        Err(e) => self.toast(format!("双跳探针失败：{e}"), "red"),
                    }
                }
                AsyncEvent::TcpPinged { node_id, res } => {
                    self.in_flight.remove(&format!("tcpping:{node_id}"));
                    match res {
                        Ok(v) => {
                            self.tcp_ping_by_node.insert(node_id, v);
                        }
                        Err(e) => self.toast(format!("TCP 测速失败：{e}"), "red"),
                    }
                }
                AsyncEvent::QuickFillProbed(res) => {
                    self.in_flight.remove("quick_fill");
                    match res {
                        Ok(v) => {
                            if let Some(p) = v.get("servicePort").and_then(Value::as_u64) {
                                self.machine_editor.form.service_port = p as u16;
                            }
                            if let Some(pk) = v.get("realityPublicKey").and_then(Value::as_str) {
                                self.machine_editor.form.reality_public_key = pk.into();
                            }
                            if let Some(cp) = v.get("singboxConfigPath").and_then(Value::as_str) {
                                self.machine_editor.form.singbox_config_path = cp.into();
                                self.machine_editor.form.engine_profile.config_path = cp.into();
                            }
                            let os = v.get("os").and_then(Value::as_str).unwrap_or("Linux");
                            let sb = v
                                .get("singboxVersion")
                                .and_then(Value::as_str)
                                .unwrap_or("未安装");
                            self.machine_editor.probe_status = format!("探测成功：{os} · {sb}");
                            self.toast("SSH 只读快填探测成功", "green");
                        }
                        Err(e) => {
                            self.machine_editor.probe_status = format!("探测失败：{e}");
                            self.toast(format!("SSH 探测失败：{e}"), "red");
                        }
                    }
                }
                AsyncEvent::WizardPreflight(res) => {
                    self.in_flight.remove("wizard:preflight");
                    self.wizard.busy_msg.clear();
                    match res {
                        Ok(r) => {
                            self.wizard.last_error.clear();
                            self.wizard.preflight = Some(r);
                            self.toast("机器体检完成", "green");
                        }
                        Err(e) => self.wizard.last_error = e,
                    }
                }
                AsyncEvent::WizardInstalled(res) => {
                    self.in_flight.remove("wizard:install");
                    self.wizard.busy_msg.clear();
                    match res {
                        Ok(r) => {
                            self.wizard.last_error.clear();
                            self.wizard.install = Some(r);
                            self.toast("sing-box 官方安装/校验完成", "green");
                        }
                        Err(e) => self.wizard.last_error = e,
                    }
                }
                AsyncEvent::WizardDnsVerified(res) => {
                    self.in_flight.remove("wizard:dns");
                    self.wizard.busy_msg.clear();
                    match res {
                        Ok(r) => {
                            self.wizard.last_error.clear();
                            self.wizard.dns_report = Some(r);
                            self.toast("DNS 与端口校验完成", "blue");
                        }
                        Err(e) => self.wizard.last_error = e,
                    }
                }
                AsyncEvent::WizardApplied(res) => {
                    self.in_flight.remove("wizard:apply");
                    self.wizard.busy_msg.clear();
                    match res {
                        Ok(_) => {
                            self.wizard.last_error.clear();
                            self.singbox_by_node.remove(&self.wizard.node_id);
                            self.exporter.sync_attempted.remove(&self.wizard.node_id);
                            self.fetch_protocols(self.wizard.node_id.clone());
                            self.wizard.step = 4;
                            self.toast("节点入站已安全应用并生效", "green");
                            if !self.demo_mode {
                                self.config = nodedeck_core::config_store::load_config();
                            }
                        }
                        Err(e) => self.wizard.last_error = e,
                    }
                }
                AsyncEvent::SubSynced { account_id, res } => {
                    self.in_flight.remove(&format!("sub:{account_id}"));
                    match res {
                        Ok((snap, via_proxy)) => {
                            if let Some(acc) = self
                                .config
                                .provider_accounts
                                .iter_mut()
                                .find(|a| a.id == account_id)
                            {
                                acc.traffic_snapshot = Some(snap);
                            }
                            if !self.demo_mode {
                                let accs = self.config.provider_accounts.clone();
                                let core = Arc::clone(&self.core);
                                self.spawn_bg(async move {
                                    let r = core
                                        .save_provider_accounts(accs)
                                        .await
                                        .map(|_| Value::Null)
                                        .map_err(|e| e.error);
                                    AsyncEvent::ActionDone {
                                        key: "save_acc".into(),
                                        ok_msg: None,
                                        res: r,
                                        refresh_tab: false,
                                    }
                                });
                            }
                            self.toast(
                                if via_proxy {
                                    "订阅流量同步成功（经本机代理）"
                                } else {
                                    "订阅流量同步成功"
                                },
                                "green",
                            );
                        }
                        Err(e) => self.toast(format!("订阅同步失败：{e}"), "red"),
                    }
                }
                AsyncEvent::RemotePanelOpened(res) => {
                    self.in_flight.remove("open_remote_panel");
                    match res {
                        Ok(info) => {
                            self.remote_panel.open = true;
                            self.remote_panel.info = Some(info);
                            self.remote_panel.last_poll = None;
                            self.toast("已建立 127.0.0.1 加密 SSH 隧道面板", "green");
                        }
                        Err(e) => self.toast(format!("打开远端面板失败：{e}"), "red"),
                    }
                }
                AsyncEvent::RemotePanelPolled { node_id, res } => {
                    self.in_flight.remove("poll_remote_panel");
                    if self
                        .remote_panel
                        .info
                        .as_ref()
                        .is_none_or(|info| info.node_id != node_id)
                    {
                        continue;
                    }
                    match res {
                        Ok(data)
                            if data
                                .pointer("/connections/connections")
                                .is_some_and(Value::is_array) =>
                        {
                            self.remote_panel.data = Some(data);
                            self.remote_panel.error = None;
                        }
                        Ok(_) => self.remote_panel.error = Some("隧道未返回有效连接数据".into()),
                        Err(error) => self.remote_panel.error = Some(error),
                    }
                }
                AsyncEvent::PtyOpened(res) => {
                    self.in_flight.remove("pty_open");
                    match res {
                        Ok((info, init_cmd)) => {
                            let sid = info.session_id.clone();
                            self.terminal_tabs.push(TerminalTab {
                                info,
                                emu: TerminalEmulator::new(
                                    components::TERM_INITIAL_COLS,
                                    components::TERM_INITIAL_ROWS,
                                ),
                                closed: false,
                            });
                            self.active_term_idx = self.terminal_tabs.len() - 1;
                            if let Some(cmd) = init_cmd {
                                let _ = self.core.terminal.write(&sid, format!("{cmd}\r").as_bytes());
                            }
                        }
                        Err(e) => self.toast(format!("启动 SSH 终端失败：{e}"), "red"),
                    }
                }
                AsyncEvent::PtyData { session_id, bytes } => {
                    if let Some(tab) = self
                        .terminal_tabs
                        .iter_mut()
                        .find(|t| t.info.session_id == session_id)
                    {
                        tab.emu.process_bytes(&bytes);
                    }
                }
                AsyncEvent::PtyExit { session_id } => {
                    if let Some(tab) = self
                        .terminal_tabs
                        .iter_mut()
                        .find(|t| t.info.session_id == session_id)
                    {
                        tab.closed = true;
                        tab.emu
                            .process_bytes("\r\n\x1b[33m[SSH 会话已结束]\x1b[0m\r\n".as_bytes());
                    }
                }
                AsyncEvent::ActionDone {
                    key,
                    ok_msg,
                    res,
                    refresh_tab,
                } => {
                    self.in_flight.remove(&key);
                    match res {
                        Ok(_) => {
                            if let Some(m) = ok_msg {
                                self.toast(m, "green");
                            }
                            if key.starts_with("rclose:") {
                                self.remote_panel.last_poll = None;
                            }
                            if key == "mutate_inb"
                                || key.starts_with("del_inb:")
                                || key.starts_with("restore:")
                                || key == "add_user"
                                || key.starts_with("delu:")
                                || key.starts_with("togu:")
                            {
                                self.singbox_by_node.clear();
                                self.exporter.sync_attempted.clear();
                            }
                            if !self.demo_mode
                                && matches!(
                                    key.as_str(),
                                    "save_settings"
                                        | "save_nodes"
                                        | "save_cfg"
                                        | "save_sn"
                                        | "save_acc"
                                        | "del_acc"
                                        | "del_node"
                                        | "promote_primary"
                                        | "unbind_primary"
                                        | "mutate_inb"
                                )
                            {
                                if matches!(
                                    key.as_str(),
                                    "save_settings"
                                        | "save_nodes"
                                        | "save_cfg"
                                        | "del_node"
                                        | "promote_primary"
                                        | "unbind_primary"
                                ) {
                                    self.singbox_by_node.clear();
                                    self.exporter.sync_attempted.clear();
                                }
                                let poll_interval = self.config.poll_interval_sec;
                                self.config = nodedeck_core::config_store::load_config();
                                if key != "save_settings" {
                                    self.config.poll_interval_sec = poll_interval;
                                }
                                self.settings_draft = self.config.clone();
                                self.ensure_valid_active_node();
                            }
                            if refresh_tab {
                                self.refresh_current_tab();
                            }
                        }
                        Err(e) => self.toast(e, "red"),
                    }
                }
            }
        }
        let now = Instant::now();
        self.toasts.retain(|t| t.expires_at > now);
    }

    pub fn build_inbound_mutate(&self, op: &str) -> InboundMutateInput {
        let ed = &self.inbound_editor;
        let tls = nodedeck_domain::constants::TLS_INBOUND_PROTOS.contains(&ed.proto.as_str());
        InboundMutateInput {
            op: op.to_string(),
            orig_tag: if ed.orig_tag.is_empty() {
                None
            } else {
                Some(ed.orig_tag.clone())
            },
            tag: Some(ed.tag.clone()),
            proto: Some(ed.proto.clone()),
            port: Some(ed.port),
            sni: if ed.sni.is_empty() {
                None
            } else {
                Some(ed.sni.clone())
            },
            method: if ed.method.is_empty() {
                None
            } else {
                Some(ed.method.clone())
            },
            username: if ed.username.is_empty() {
                None
            } else {
                Some(ed.username.clone())
            },
            password: if ed.password.is_empty() {
                None
            } else {
                Some(ed.password.clone())
            },
            orig_name: None,
            skip_ufw: Some(ed.skip_ufw),
            cert_mode: if !tls || ed.cert_mode.is_empty() {
                None
            } else {
                Some(ed.cert_mode.clone())
            },
            domain: if !tls || ed.domain.is_empty() {
                None
            } else {
                Some(ed.domain.clone())
            },
            email: if !tls || ed.email.is_empty() {
                None
            } else {
                Some(ed.email.clone())
            },
            provider: Some("letsencrypt".into()),
            certificate_path: if !tls || ed.cert_path.is_empty() {
                None
            } else {
                Some(ed.cert_path.clone())
            },
            key_path: if !tls || ed.key_path.is_empty() {
                None
            } else {
                Some(ed.key_path.clone())
            },
            certificate_pem: if !tls || ed.cert_pem.is_empty() {
                None
            } else {
                Some(ed.cert_pem.replace("\r\n", "\n"))
            },
            key_pem: if !tls || ed.key_pem.is_empty() {
                None
            } else {
                Some(ed.key_pem.replace("\r\n", "\n"))
            },
            ws_path: if ed.ws_path.is_empty() {
                None
            } else {
                Some(ed.ws_path.clone())
            },
            ws_host: if ed.ws_host.is_empty() {
                None
            } else {
                Some(ed.ws_host.clone())
            },
            setup: false,
            public_key: None,
        }
    }

    /// 演示编辑后同步成员矩阵与引擎视图，共用同一份入站数据。
    pub(crate) fn sync_demo_inbounds(&mut self, node_id: &str) {
        if !self.demo_mode {
            return;
        }
        let Some(config) = self.singbox_by_node.get(node_id) else {
            return;
        };
        let Some(nodes) = self.users_matrix.as_mut().and_then(|v| v["nodes"].as_array_mut()) else {
            return;
        };
        if let Some(node) = nodes.iter_mut().find(|n| n["nodeId"] == node_id) {
            node["inbounds"] = config["inbounds"].clone();
        }
    }

    pub fn has_any_node(&self) -> bool {
        is_primary_bound(&self.config) || !self.config.nat_nodes.is_empty()
    }
}

fn merge_exit_status(status: &mut Value, mut incoming: Value) {
    // 测速返回 items，周期轮询返回 exits。按出口代码合并，保留当前选择与最近一次测速。
    let measured = incoming.get("items").is_some();
    let (items, target) = if measured {
        (&incoming["items"], &mut *status)
    } else {
        (&status["exits"], &mut incoming)
    };
    if let (Some(items), Some(exits)) = (
        items.as_array(),
        target.get_mut("exits").and_then(Value::as_array_mut),
    ) {
        for exit in exits {
            if let Some(item) = items.iter().find(|sample| sample["code"] == exit["code"]) {
                let key = if measured { "ms" } else { "latencyMs" };
                if let Some(ms) = item.get(key) {
                    exit["latencyMs"] = ms.clone();
                }
            }
        }
    }
    if !measured {
        *status = incoming;
    }
}

/// Python 和 Alpine 上报字节，统一转换为视图和演示快照使用的 MiB。
fn normalize_overview(mut data: Value) -> Value {
    if !data.is_object() {
        return data;
    }
    if data["system"].is_object() {
        let sys = &mut data["system"];
        if sys["memPct"].is_null() {
            let used = sys["memUsedMB"].as_f64().unwrap_or_default();
            let total = sys["memTotalMB"].as_f64().unwrap_or_default();
            if total > 0.0 {
                sys["memPct"] = Value::from(used / total * 100.0);
            }
        }
        return data;
    }
    let mib = 1024.0 * 1024.0;
    let load = data["cpu"]["load"]
        .as_array()
        .map(|values| {
            values
                .iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join(" / ")
        })
        .or_else(|| data["load"].as_str().map(str::to_owned));
    data["system"] = serde_json::json!({
        "cpuPct":data["cpu"]["percent"].as_f64().or_else(||data["cpuPercent"].as_f64()),
        "memUsedMB":data["memory"]["used"].as_f64().map(|bytes|bytes/mib),
        "memTotalMB":data["memory"]["total"].as_f64().map(|bytes|bytes/mib),
        "memPct":data["memory"]["percent"],
        "diskPct":data["disk"]["percent"],
        "uptimeSec":data["uptimeSec"],
        "loadAvg":load,
    });
    data
}

fn push_hist<T>(q: &mut VecDeque<T>, v: T, replace_last: bool) {
    if replace_last {
        q.pop_back();
    }
    if q.len() >= MAX_HISTORY_POINTS {
        q.pop_front();
    }
    q.push_back(v);
}

// 在采集时记录系统本地时钟。演示历史按当天秒数回推，跨午夜时按 24 小时回绕。
const SECONDS_PER_DAY: u64 = 24 * 60 * 60;

fn sample_timestamp() -> String {
    format_timestamp(local_seconds())
}

#[cfg(windows)]
fn local_seconds() -> u64 {
    #[derive(Default)]
    #[repr(C)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocalTime(time: *mut SystemTime);
    }
    let mut time = SystemTime::default();
    // SAFETY: 字段顺序、对齐与 Win32 SYSTEMTIME 相同，缓冲区在调用期可独占写入。
    unsafe { GetLocalTime(&mut time) };
    u64::from(time.hour) * 3600 + u64::from(time.minute) * 60 + u64::from(time.second)
}

#[cfg(not(windows))]
fn local_seconds() -> u64 {
    // Rust 标准库不提供平台时区信息，在其他系统回退到 UTC。
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        % SECONDS_PER_DAY
}

fn format_timestamp(seconds: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo_app() -> NodeDeckApp {
        let runtime = Arc::new(tokio::runtime::Runtime::new().expect("test runtime"));
        NodeDeckApp::new(
            runtime,
            Arc::new(NodeDeckCore::new()),
            egui::Context::default(),
            true,
        )
    }

    #[test]
    fn local_clock_history_rolls_over_at_midnight() {
        let now = local_seconds();
        assert!(now < SECONDS_PER_DAY);
        assert_eq!(format_timestamp(SECONDS_PER_DAY - 1), "23:59:59");
        assert_eq!(format_timestamp(SECONDS_PER_DAY), "00:00:00");
        let app = demo_app();
        let timestamp = app.time_history[&app.active_node_id].back().unwrap();
        let elapsed = (local_seconds() + SECONDS_PER_DAY - now) % SECONDS_PER_DAY;
        assert!((0..=elapsed).any(|offset| format_timestamp(now + offset) == *timestamp));
    }

    #[test]
    fn exit_latency_merges_fractional_and_unreachable_results_by_code() {
        let mut status = serde_json::json!({"currentExitCode":"hk","exits":[{"code":"jp"},{"code":"hk"}]});
        merge_exit_status(
            &mut status,
            serde_json::json!({"items":[{"code":"hk","ms":3.6},{"code":"jp","ms":null}]}),
        );
        assert_eq!(status["currentExitCode"], "hk");
        assert_eq!(status["exits"][1]["latencyMs"], 3.6);
        assert!(status["exits"][0].get("latencyMs").unwrap().is_null());
        merge_exit_status(
            &mut status,
            serde_json::json!({"currentExitCode":"jp","exits":[{"code":"hk"},{"code":"jp"}]}),
        );
        assert_eq!(status["exits"][0]["latencyMs"], 3.6);
        assert_eq!(status["currentExitCode"], "jp");
    }

    #[test]
    fn toast_limits_and_error_duration_follow_config() {
        let mut app = demo_app();
        for _ in 0..=timing::TOAST_MAX_STACK {
            app.toast("notice", "blue");
        }
        assert_eq!(app.toasts.len(), timing::TOAST_MAX_STACK);
        assert_eq!(
            app.toasts.last().unwrap().duration,
            Duration::from_millis(timing::TOAST_DURATION_MS)
        );
        app.toast("error", "red");
        let error = app.toasts.last().unwrap();
        assert_eq!(
            error.duration,
            Duration::from_millis(timing::TOAST_ERROR_DURATION_MS)
        );
        assert!(error.remaining_fraction() > 0.0 && error.remaining_fraction() <= 1.0);
    }

    #[test]
    fn manual_poll_is_preserved_and_other_intervals_clamped() {
        let mut app = demo_app();
        app.set_poll_interval(0);
        assert_eq!(app.config.poll_interval_sec, 0);
        assert_eq!(app.settings_draft.poll_interval_sec, 0);
        app.set_poll_interval(1);
        assert_eq!(app.config.poll_interval_sec, timing::POLL_INTERVAL_MIN_SEC);
        app.set_poll_interval(u64::MAX);
        assert_eq!(app.config.poll_interval_sec, timing::POLL_INTERVAL_MAX_SEC);
    }

    #[test]
    fn native_agents_share_metrics_with_demo() {
        let mut app = demo_app();
        let node = app.active_node_id.clone();
        for cpu in [
            serde_json::json!({"cpu":{"percent":12.5}}),
            serde_json::json!({"cpuPercent":12.5}),
        ] {
            let mut raw = cpu;
            raw["memory"] = serde_json::json!({"used": 1048576, "total":4194304, "percent":25.0});
            raw["network"] = serde_json::json!({"rxBps":125000.0, "txBps":250000.0});
            app.record_overview(&node, raw, false);
            assert_eq!(app.cpu_history[&node].back(), Some(&12.5));
            assert_eq!(app.mem_history[&node].back(), Some(&25.0));
            assert_eq!(app.rx_history[&node].back(), Some(&1.0));
            assert_eq!(app.overview_by_node[&node]["system"]["memUsedMB"], 1.0);
        }
    }

    #[test]
    fn history_samples_are_aligned_and_stale_events_are_ignored() {
        let mut app = demo_app();
        let node_id = app.active_node_id.clone();
        let initial = app.rx_history[&node_id].len();
        assert_eq!(app.tx_history[&node_id].len(), initial);
        assert_eq!(app.cpu_history[&node_id].len(), initial);
        assert_eq!(app.mem_history[&node_id].len(), initial);
        assert_eq!(app.time_history[&node_id].len(), initial);
        app.tx
            .send(AsyncEvent::Scoped {
                generation: app.event_generation.wrapping_add(1),
                event: Box::new(AsyncEvent::OverviewLoaded {
                    node_id: node_id.clone(),
                    res: Ok(Value::Null),
                }),
            })
            .unwrap();
        app.drain_events();
        assert_eq!(app.rx_history[&node_id].len(), initial);
        app.tx
            .send(AsyncEvent::OverviewLoaded {
                node_id: node_id.clone(),
                res: Ok(serde_json::json!({
                    "network": {"rxBps": 125_000, "txBps": 250_000},
                    "system": {"cpuPct": 25.0, "memUsedMB": 512, "memTotalMB": 1024}
                })),
            })
            .unwrap();
        app.drain_events();
        assert_eq!(app.rx_history[&node_id].back(), Some(&1.0));
        assert_eq!(app.tx_history[&node_id].back(), Some(&2.0));
        assert_eq!(app.mem_history[&node_id].back(), Some(&50.0));
        assert_eq!(app.time_history[&node_id].len(), initial + 1);
        assert_eq!(app.last_updated.as_ref(), app.time_history[&node_id].back());
    }
}
