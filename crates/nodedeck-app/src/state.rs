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
use nodedeck_domain::model::{AppConfig, NatNodeConfig, ProviderAccountConfig, TrafficSnapshot};
use nodedeck_domain::node_pool::{is_primary_bound, normalize_node_pool};
use nodedeck_domain::qr::QrMatrix;
use nodedeck_ui_kit::terminal_view::TerminalEmulator;
use nodedeck_ui_kit::tokens::AccentPreset;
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
        Self::Overview, Self::Mihomo, Self::Terminal, Self::Singbox, Self::Audit,
        Self::Users, Self::Logs, Self::Assets, Self::Exporter, Self::Settings,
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
    OverviewLoaded { node_id: String, res: Result<Value, String> },
    SingboxLoaded { node_id: String, res: Result<Value, String> },
    UsersMatrixLoaded(Result<Value, String>),
    AuditLoaded { node_id: String, res: Result<Value, String> },
    LogsLoaded { node_id: String, res: Result<Value, String> },
    NatExitsLoaded { node_id: String, res: Result<Value, String> },
    MihomoLoaded(Value),
    ConnectivityProbed(Value),
    MihomoRulesLoaded(Result<Value, String>),
    IpChecked { node_id: String, res: Result<Value, String> },
    HopProbed(Result<Value, String>),
    TcpPinged { node_id: String, res: Result<Value, String> },
    QuickFillProbed(Result<Value, String>),
    WizardPreflight(Result<PreflightReport, String>),
    WizardInstalled(Result<InstallReport, String>),
    WizardDnsVerified(Result<DnsVerifyReport, String>),
    WizardApplied(Result<Value, String>),
    SubSynced { account_id: String, res: Result<(TrafficSnapshot, bool), String> },
    RemotePanelOpened(Result<TunnelInfo, String>),
    RemotePanelPolled(Result<Value, String>),
    PtyOpened(Result<(PtySessionInfo, Option<String>), String>),
    PtyData { session_id: String, bytes: Vec<u8> },
    PtyExit { session_id: String },
    ActionDone { key: String, ok_msg: Option<String>, res: Result<Value, String>, refresh_tab: bool },
}

pub struct Toast {
    pub text: String,
    pub tone: &'static str,
    pub expires_at: Instant,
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
    pub apply_result: Option<Value>,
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
            port: 443,
            tag: "vless-reality-in".into(),
            username: "setup-user".into(),
            cert_mode: "acme_native".into(),
            acme_provider: "letsencrypt".into(),
            ws_path: "/nodedeck".into(),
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
}

pub struct ExporterState {
    pub opts: ExportOptions,
    pub selected_landing_keys: HashSet<String>,
    pub selected_front_keys: HashSet<String>,
    pub filename_input: String,
}

impl Default for ExporterState {
    fn default() -> Self {
        Self {
            opts: ExportOptions::default(),
            selected_landing_keys: HashSet::new(),
            selected_front_keys: HashSet::new(),
            filename_input: "nodedeck-config.yaml".into(),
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
    pub toasts: Vec<Toast>,
    pub should_exit: bool,

    // 各页面缓存数据
    pub overview_by_node: HashMap<String, Value>,
    pub rx_history: HashMap<String, VecDeque<f32>>,
    pub tx_history: HashMap<String, VecDeque<f32>>,
    pub cpu_history: HashMap<String, VecDeque<f32>>,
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
    pub audit_search: String,
    pub hop_from_id: String,
    pub hop_to_id: String,
    pub hop_result: Option<Value>,

    pub logs_by_node: HashMap<String, String>,
    pub logs_lines: u64,
    pub logs_search: String,
    pub ip_check_by_node: HashMap<String, Value>,

    pub nat_exits_by_node: HashMap<String, Value>,
    pub tcp_ping_by_node: HashMap<String, Value>,

    pub mihomo_status: Option<Value>,
    pub mihomo_probes: Option<Value>,
    pub mihomo_rules: Vec<String>,
    pub mihomo_search: String,
    pub mihomo_test_url: String,
    pub mihomo_subtab: usize, // 0=策略组, 1=连接, 2=规则

    pub terminal_tabs: Vec<TerminalTab>,
    pub active_term_idx: usize,
    pub term_show_snippets: bool,
    pub new_snippet_title: String,
    pub new_snippet_cmd: String,

    pub assets_grouped: bool,
    pub assets_filter_role: String,
    pub assets_search: String,

    // 弹窗与向导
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
            last_poll: Instant::now() - Duration::from_secs(60),
            last_error: String::new(),
            toasts: Vec::new(),
            should_exit: false,
            overview_by_node: HashMap::new(),
            rx_history: HashMap::new(),
            tx_history: HashMap::new(),
            cpu_history: HashMap::new(),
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
            audit_search: String::new(),
            hop_from_id: MAIN_VPS_NODE_ID.into(),
            hop_to_id: String::new(),
            hop_result: None,
            logs_by_node: HashMap::new(),
            logs_lines: 120,
            logs_search: String::new(),
            ip_check_by_node: HashMap::new(),
            nat_exits_by_node: HashMap::new(),
            tcp_ping_by_node: HashMap::new(),
            mihomo_status: None,
            mihomo_probes: None,
            mihomo_rules: Vec::new(),
            mihomo_search: String::new(),
            mihomo_test_url: nodedeck_domain::constants::MIHOMO_DELAY_TEST_URL.into(),
            mihomo_subtab: 0,
            terminal_tabs: Vec::new(),
            active_term_idx: 0,
            term_show_snippets: true,
            new_snippet_title: String::new(),
            new_snippet_cmd: String::new(),
            assets_grouped: true,
            assets_filter_role: "all".into(),
            assets_search: String::new(),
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
        self.toasts.push(Toast {
            text: text.into(),
            tone,
            expires_at: Instant::now() + Duration::from_secs(4),
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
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
        self.rt.spawn(async move {
            let ev = fut.await;
            let _ = tx.send(ev);
            ctx.request_repaint();
        });
    }

    pub fn spawn_bg<F>(&self, fut: F)
    where
        F: Future<Output = AsyncEvent> + Send + 'static,
    {
        let tx = self.tx.clone();
        let ctx = self.egui_ctx.clone();
        self.rt.spawn(async move {
            let ev = fut.await;
            let _ = tx.send(ev);
            ctx.request_repaint();
        });
    }

    pub fn seed_demo_caches(&mut self) {
        self.config = demo_data::demo_config();
        self.settings_draft = self.config.clone();
        let nodes = normalize_node_pool(&self.config);
        if !nodes.iter().any(|n| n.id == self.active_node_id) {
            self.active_node_id = nodes.first().map(|n| n.id.clone()).unwrap_or_default();
        }
        for n in &nodes {
            let ov = demo_data::demo_overview(&n.id);
            self.overview_by_node.insert(n.id.clone(), ov);
            self.singbox_by_node.insert(n.id.clone(), demo_data::demo_singbox_config(&n.id));
            self.rx_history.insert(n.id.clone(), VecDeque::from([18.4, 24.1, 29.5, 22.8, 34.2, 31.6, 38.9, 34.2]));
            self.tx_history.insert(n.id.clone(), VecDeque::from([16.1, 21.0, 26.8, 20.4, 32.0, 29.8, 36.1, 32.9]));
            self.cpu_history.insert(n.id.clone(), VecDeque::from([11.0, 13.5, 16.2, 14.8, 12.1, 15.6, 14.2]));
            self.logs_by_node.insert(
                n.id.clone(),
                format!("Dec 16 01:15:02 {} sing-box[1402]: INFO[0000] inbound/vless[vless-reality-in]: listening on [::]:443\nDec 16 01:15:04 {} sing-box[1402]: INFO[0002] router: matched rule domain_suffix=generativelanguage.googleapis.com -> direct\nDec 16 01:15:09 {} sing-box[1402]: INFO[0007] inbound/vless: connection accepted from 192.0.2.15 (user=Alice)", n.name, n.name, n.name),
            );
            if n.node_role == "nat" {
                self.nat_exits_by_node.insert(n.id.clone(), demo_data::demo_nat_exits());
            }
        }
        let aud = demo_data::demo_audit();
        let rows = parse_conn_rows(&aud);
        self.audit_recent = self.audit_tracker.merge_recent(&self.active_node_id, &rows, 1_700_000_000_000);
        self.audit_by_node.insert(self.active_node_id.clone(), aud);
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
                "inbounds": demo_data::demo_singbox_config(&n.id).get("inbounds").cloned().unwrap_or_default()
            })).collect::<Vec<_>>()
        }));
    }

    pub fn toggle_demo_mode(&mut self, on: bool) {
        self.demo_mode = on;
        self.overview_by_node.clear();
        self.singbox_by_node.clear();
        self.audit_by_node.clear();
        self.logs_by_node.clear();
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

    pub fn refresh_current_tab(&mut self) {
        self.ensure_valid_active_node();
        self.last_poll = Instant::now();
        if self.demo_mode {
            return;
        }
        let nid = self.active_node_id.clone();
        let core = Arc::clone(&self.core);
        match self.tab {
            NavTab::Overview => {
                if !nid.is_empty() {
                    let is_nat = self.config.nat_nodes.iter().any(|n| n.id == nid && n.node_role != "vps");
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
            NavTab::Singbox => {
                if !nid.is_empty() {
                    let n1 = nid.clone();
                    self.spawn_dedup(format!("singbox:{nid}"), async move {
                        let res = core.get_singbox_config(&n1).await.map_err(|e| e.error);
                        AsyncEvent::SingboxLoaded { node_id: n1, res }
                    });
                }
            }
            NavTab::Users => {
                self.spawn_dedup("users_matrix", async move {
                    let res = core.get_all_nodes_users().await.map_err(|e| e.error);
                    AsyncEvent::UsersMatrixLoaded(res)
                });
            }
            NavTab::Audit => {
                if !nid.is_empty() {
                    let n1 = nid.clone();
                    self.spawn_dedup(format!("audit:{nid}"), async move {
                        let res = core.get_audit(&n1).await.map_err(|e| e.error);
                        AsyncEvent::AuditLoaded { node_id: n1, res }
                    });
                }
            }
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
                self.spawn_dedup("mihomo_status", async move {
                    AsyncEvent::MihomoLoaded(core.get_mihomo_status().await)
                });
            }
            _ => {}
        }
    }

    pub fn open_terminal_tab(&mut self, node_id: String, initial_cmd: Option<String>) {
        if self.demo_mode {
            let mut emu = TerminalEmulator::new(110, 32);
            emu.process_bytes(b"\x1b[1;36mNodeDeck v2.0 Pure-Rust VT100 Terminal (Demo Mode)\x1b[0m\r\nroot@tokyo-front-vps:~# sing-box version\r\nsing-box version 1.12.14\r\nroot@tokyo-front-vps:~# ");
            self.terminal_tabs.push(TerminalTab {
                info: PtySessionInfo {
                    session_id: format!("demo_{}", self.terminal_tabs.len() + 1),
                    node_id,
                    node_name: "Demo-SSH".into(),
                    host: "198.51.100.10".into(),
                    port: 22,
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
        self.rt.spawn(async move {
            match core.open_pty(&node_id, 110, 32).await {
                Ok((info, mut pty_rx)) => {
                    let sid = info.session_id.clone();
                    let _ = tx.send(AsyncEvent::PtyOpened(Ok((info, initial_cmd))));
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
                    let _ = tx.send(AsyncEvent::PtyOpened(Err(e.error)));
                    ctx.request_repaint();
                }
            }
        });
    }

    pub fn drain_events(&mut self) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                AsyncEvent::OverviewLoaded { node_id, res } => {
                    self.in_flight.remove(&format!("overview:{node_id}"));
                    match res {
                        Ok(val) => {
                            self.last_error.clear();
                            if let Some(net) = val.get("network") {
                                let rx_mbps = (net.get("rxBps").and_then(Value::as_u64).unwrap_or(0) as f32 * 8.0) / 1e6;
                                let tx_mbps = (net.get("txBps").and_then(Value::as_u64).unwrap_or(0) as f32 * 8.0) / 1e6;
                                push_hist(self.rx_history.entry(node_id.clone()).or_default(), rx_mbps);
                                push_hist(self.tx_history.entry(node_id.clone()).or_default(), tx_mbps);
                            }
                            if let Some(cpu) = val.get("system").and_then(|s| s.get("cpuPct")).and_then(Value::as_f64) {
                                push_hist(self.cpu_history.entry(node_id.clone()).or_default(), cpu as f32);
                            }
                            self.overview_by_node.insert(node_id, val);
                        }
                        Err(e) => {
                            self.last_error = e;
                        }
                    }
                }
                AsyncEvent::SingboxLoaded { node_id, res } => {
                    self.in_flight.remove(&format!("singbox:{node_id}"));
                    match res {
                        Ok(v) => { self.singbox_by_node.insert(node_id, v); }
                        Err(e) => self.toast(format!("读取引擎配置失败：{e}"), "red"),
                    }
                }
                AsyncEvent::UsersMatrixLoaded(res) => {
                    self.in_flight.remove("users_matrix");
                    match res {
                        Ok(v) => self.users_matrix = Some(v),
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
                            self.audit_rates = self.audit_tracker.compute_rates(&node_id, up, dn, &rows, now_ms);
                            self.audit_recent = self.audit_tracker.merge_recent(&node_id, &rows, now_ms);
                            self.audit_by_node.insert(node_id, v);
                        }
                        Err(e) => self.toast(format!("读取审计失败：{e}"), "red"),
                    }
                }
                AsyncEvent::LogsLoaded { node_id, res } => {
                    self.in_flight.remove(&format!("logs:{node_id}"));
                    match res {
                        Ok(v) => {
                            let txt = v.get("logs").and_then(Value::as_str).unwrap_or("").to_string();
                            self.logs_by_node.insert(node_id, txt);
                        }
                        Err(e) => self.toast(format!("拉取日志失败：{e}"), "red"),
                    }
                }
                AsyncEvent::NatExitsLoaded { node_id, res } => {
                    self.in_flight.remove(&format!("exits:{node_id}"));
                    if let Ok(v) = res {
                        self.nat_exits_by_node.insert(node_id, v);
                    }
                }
                AsyncEvent::MihomoLoaded(v) => {
                    self.in_flight.remove("mihomo_status");
                    self.mihomo_status = Some(v);
                }
                AsyncEvent::ConnectivityProbed(v) => {
                    self.in_flight.remove("probe_conn");
                    self.mihomo_probes = Some(v);
                }
                AsyncEvent::MihomoRulesLoaded(res) => {
                    self.in_flight.remove("mihomo_rules");
                    if let Ok(v) = res {
                        self.mihomo_rules = v
                            .get("rules")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .map(|r| {
                                        format!(
                                            "{} , {} -> {}",
                                            r.get("type").and_then(Value::as_str).unwrap_or(""),
                                            r.get("payload").and_then(Value::as_str).unwrap_or(""),
                                            r.get("proxy").and_then(Value::as_str).unwrap_or(""),
                                        )
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                    }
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
                    if let Ok(v) = res {
                        self.tcp_ping_by_node.insert(node_id, v);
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
                            let sb = v.get("singboxVersion").and_then(Value::as_str).unwrap_or("未安装");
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
                    self.wizard.busy_msg.clear();
                    match res {
                        Ok(r) => {
                            self.wizard.last_error.clear();
                            self.wizard.preflight = Some(r);
                        }
                        Err(e) => self.wizard.last_error = e,
                    }
                }
                AsyncEvent::WizardInstalled(res) => {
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
                    self.wizard.busy_msg.clear();
                    match res {
                        Ok(r) => {
                            self.wizard.last_error.clear();
                            self.wizard.dns_report = Some(r);
                        }
                        Err(e) => self.wizard.last_error = e,
                    }
                }
                AsyncEvent::WizardApplied(res) => {
                    self.wizard.busy_msg.clear();
                    match res {
                        Ok(v) => {
                            self.wizard.last_error.clear();
                            self.wizard.apply_result = Some(v);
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
                            if let Some(acc) = self.config.provider_accounts.iter_mut().find(|a| a.id == account_id) {
                                acc.traffic_snapshot = Some(snap);
                            }
                            if !self.demo_mode {
                                let accs = self.config.provider_accounts.clone();
                                let core = Arc::clone(&self.core);
                                self.spawn_bg(async move {
                                    let r = core.save_provider_accounts(accs).await.map(|_| Value::Null).map_err(|e| e.error);
                                    AsyncEvent::ActionDone { key: "save_acc".into(), ok_msg: None, res: r, refresh_tab: false }
                                });
                            }
                            self.toast(if via_proxy { "订阅流量同步成功（经本机代理）" } else { "订阅流量同步成功" }, "green");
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
                AsyncEvent::RemotePanelPolled(res) => {
                    self.in_flight.remove("poll_remote_panel");
                    if let Ok(v) = res {
                        self.remote_panel.data = Some(v);
                    }
                }
                AsyncEvent::PtyOpened(res) => match res {
                    Ok((info, init_cmd)) => {
                        let sid = info.session_id.clone();
                        self.terminal_tabs.push(TerminalTab {
                            info,
                            emu: TerminalEmulator::new(110, 32),
                            closed: false,
                        });
                        self.active_term_idx = self.terminal_tabs.len() - 1;
                        if let Some(cmd) = init_cmd {
                            let _ = self.core.terminal.write(&sid, format!("{cmd}\r").as_bytes());
                        }
                    }
                    Err(e) => self.toast(format!("启动 SSH 终端失败：{e}"), "red"),
                },
                AsyncEvent::PtyData { session_id, bytes } => {
                    if let Some(tab) = self.terminal_tabs.iter_mut().find(|t| t.info.session_id == session_id) {
                        tab.emu.process_bytes(&bytes);
                    }
                }
                AsyncEvent::PtyExit { session_id } => {
                    if let Some(tab) = self.terminal_tabs.iter_mut().find(|t| t.info.session_id == session_id) {
                        tab.closed = true;
                        tab.emu.process_bytes("\r\n\x1b[33m[SSH 会话已结束]\x1b[0m\r\n".as_bytes());
                    }
                }
                AsyncEvent::ActionDone { key, ok_msg, res, refresh_tab } => {
                    self.in_flight.remove(&key);
                    match res {
                        Ok(_) => {
                            if let Some(m) = ok_msg {
                                self.toast(m, "green");
                            }
                            if !self.demo_mode {
                                self.config = nodedeck_core::config_store::load_config();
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
        InboundMutateInput {
            op: op.to_string(),
            orig_tag: if ed.orig_tag.is_empty() { None } else { Some(ed.orig_tag.clone()) },
            tag: Some(ed.tag.clone()),
            proto: Some(ed.proto.clone()),
            port: Some(ed.port),
            sni: if ed.sni.is_empty() { None } else { Some(ed.sni.clone()) },
            method: if ed.method.is_empty() { None } else { Some(ed.method.clone()) },
            username: if ed.username.is_empty() { None } else { Some(ed.username.clone()) },
            password: if ed.password.is_empty() { None } else { Some(ed.password.clone()) },
            orig_name: None,
            skip_ufw: Some(ed.skip_ufw),
            cert_mode: if ed.cert_mode.is_empty() { None } else { Some(ed.cert_mode.clone()) },
            domain: if ed.domain.is_empty() { None } else { Some(ed.domain.clone()) },
            email: if ed.email.is_empty() { None } else { Some(ed.email.clone()) },
            provider: Some("letsencrypt".into()),
            certificate_path: if ed.cert_path.is_empty() { None } else { Some(ed.cert_path.clone()) },
            key_path: if ed.key_path.is_empty() { None } else { Some(ed.key_path.clone()) },
            certificate_pem: if ed.cert_pem.is_empty() { None } else { Some(ed.cert_pem.replace("\r\n", "\n")) },
            key_pem: if ed.key_pem.is_empty() { None } else { Some(ed.key_pem.replace("\r\n", "\n")) },
            ws_path: if ed.ws_path.is_empty() { None } else { Some(ed.ws_path.clone()) },
            ws_host: if ed.ws_host.is_empty() { None } else { Some(ed.ws_host.clone()) },
            setup: false,
            public_key: None,
        }
    }

    pub fn has_any_node(&self) -> bool {
        is_primary_bound(&self.config) || !self.config.nat_nodes.is_empty()
    }
}

fn push_hist(q: &mut VecDeque<f32>, v: f32) {
    if q.len() >= MAX_HISTORY_POINTS {
        q.pop_front();
    }
    q.push_back(v);
}
