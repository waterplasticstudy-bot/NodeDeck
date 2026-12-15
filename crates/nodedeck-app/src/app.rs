//! NodeDeck v2.0 纯原生桌面主壳（Apple HIG 侧栏、顶栏切机条、定时轮询去重、全弹窗与托盘调度）

use crate::state::{AsyncEvent, NavTab, NodeDeckApp};
use crate::tray::{NativeTray, TrayAction};
use crate::views;
use eframe::egui::{self, CornerRadius, Frame, Margin, RichText, Stroke, Vec2, ViewportCommand};
use nodedeck_domain::format::{country_flag, get_expiry_meta};
use nodedeck_domain::node_pool::normalize_node_pool;
use nodedeck_ui_kit::tokens::{apply_theme, install_cjk_fonts, AccentPreset, ThemeTokens};
use nodedeck_ui_kit::widgets::{
    notice_box, pill, primary_btn, qr_matrix_widget, secondary_btn,
};
use std::sync::Arc;
use std::time::Duration;

pub struct NodeDeckShell {
    pub app: NodeDeckApp,
    pub tray: Option<NativeTray>,
    last_theme: (bool, AccentPreset, bool),
}

impl NodeDeckShell {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        rt: Arc<tokio::runtime::Runtime>,
        core: Arc<nodedeck_core::NodeDeckCore>,
        demo_mode: bool,
    ) -> Self {
        install_cjk_fonts(&cc.egui_ctx);
        let app = NodeDeckApp::new(rt, core, cc.egui_ctx.clone(), demo_mode);
        let theme_key = app.current_theme();
        let tokens = ThemeTokens::build(theme_key.0, theme_key.1, theme_key.2);
        apply_theme(&cc.egui_ctx, &tokens);
        let tray = NativeTray::try_init();
        Self {
            app,
            tray,
            last_theme: theme_key,
        }
    }

    fn handle_tray(&mut self, ctx: &egui::Context) {
        let Some(tray) = &self.tray else {
            return;
        };
        for act in tray.poll_actions() {
            match act {
                TrayAction::ShowWindow => {
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                TrayAction::SetMihomoMode(mode) => {
                    if !self.app.demo_mode {
                        let core = Arc::clone(&self.app.core);
                        self.app.spawn_bg(async move {
                            let res = core.set_mihomo_mode(mode).await.map_err(|e| e.error);
                            AsyncEvent::ActionDone {
                                key: "tray_mode".into(),
                                ok_msg: Some(format!("托盘已切换代理模式为 {mode}")),
                                res,
                                refresh_tab: true,
                            }
                        });
                    }
                }
                TrayAction::Refresh => {
                    self.app.refresh_current_tab();
                }
                TrayAction::Quit => {
                    self.app.should_exit = true;
                    let core = Arc::clone(&self.app.core);
                    self.app.rt.block_on(async move {
                        let _ = tokio::time::timeout(Duration::from_millis(600), core.shutdown()).await;
                    });
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
    }
}

impl eframe::App for NodeDeckShell {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.app.drain_events();
        self.handle_tray(&ctx);

        // 拦截关闭按钮收进托盘（仅当托盘初始化成功时才隐藏窗口，避免无托盘图标变成隐形进程）
        if ctx.input(|i| i.viewport().close_requested())
            && self.app.config.close_to_tray
            && self.tray.is_some()
            && !self.app.should_exit
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }

        // 主题热更新（仅在主题/强调色/密度变更时重新应用，避免每帧重复克隆样式）
        let theme_key = self.app.current_theme();
        let tokens = ThemeTokens::build(theme_key.0, theme_key.1, theme_key.2);
        if theme_key != self.last_theme {
            apply_theme(&ctx, &tokens);
            self.last_theme = theme_key;
        }

        // 自动轮询调度（低功耗：空闲时仅按配置周期唤醒重绘，绝不空转占 CPU）
        let poll_sec = self.app.config.poll_interval_sec.clamp(5, 60);
        if !self.app.demo_mode
            && matches!(self.app.tab, NavTab::Overview | NavTab::Audit | NavTab::Mihomo)
            && self.app.last_poll.elapsed() >= Duration::from_secs(poll_sec)
        {
            self.app.refresh_current_tab();
        }
        ctx.request_repaint_after(Duration::from_millis(if self.app.remote_panel.open { 800 } else { 1500 }));

        // 统计即将到期资产数量用于侧栏徽标
        let urgent_count = normalize_node_pool(&self.app.config)
            .iter()
            .filter(|n| get_expiry_meta(&n.expires_at, n.auto_renew).urgent)
            .count()
            + self
                .app
                .config
                .provider_accounts
                .iter()
                .filter(|a| get_expiry_meta(&a.expires_at, a.auto_renew).urgent)
                .count();

        // 左侧 Apple HIG 固定导航栏
        egui::Panel::left("nodedeck_sidebar")
            .exact_size(226.0)
            .frame(
                Frame::NONE
                    .fill(tokens.sidebar_bg)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .inner_margin(Margin::symmetric(12, 14)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("NodeDeck").size(19.0).strong().color(tokens.text));
                    pill(ui, &tokens, "v2.0 Rust", "blue");
                });
                ui.label(RichText::new("零 WebView 原生运维工作台").size(11.0).color(tokens.muted));
                ui.add_space(10.0);

                // 节点快速切换器
                let pool = normalize_node_pool(&self.app.config);
                let active_label = pool
                    .iter()
                    .find(|n| n.id == self.app.active_node_id)
                    .map(|n| format!("{} {}", country_flag(&n.region), n.name))
                    .unwrap_or_else(|| "未绑定节点".into());
                let prev_id = self.app.active_node_id.clone();
                egui::ComboBox::from_id_salt("sidebar_node_switcher")
                    .width(ui.available_width())
                    .selected_text(active_label)
                    .show_ui(ui, |ui| {
                        for n in &pool {
                            ui.selectable_value(
                                &mut self.app.active_node_id,
                                n.id.clone(),
                                format!("{} {} ({})", country_flag(&n.region), n.name, n.host),
                            );
                        }
                    });
                if self.app.active_node_id != prev_id {
                    self.app.last_error.clear();
                    self.app.refresh_current_tab();
                }

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);

                // 10 大功能导航
                for nav in NavTab::ALL {
                    let selected = self.app.tab == nav;
                    let label = if nav == NavTab::Assets && urgent_count > 0 {
                        format!("{} ({urgent_count})", nav.label())
                    } else {
                        nav.label().to_string()
                    };
                    let fill = if selected { tokens.accent_bg } else { egui::Color32::TRANSPARENT };
                    let text_c = if selected { tokens.accent } else { tokens.text_2 };
                    let btn = egui::Button::new(RichText::new(label).color(text_c).size(13.5).strong())
                        .fill(fill)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(tokens.radius_sm))
                        .min_size(Vec2::new(ui.available_width(), 32.0));
                    if ui.add(btn).clicked() {
                        self.app.tab = nav;
                        self.app.refresh_current_tab();
                    }
                    ui.add_space(2.0);
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.add_space(4.0);
                    if self.app.demo_mode {
                        pill(ui, &tokens, "🧪 Demo 沙箱模式", "orange");
                    } else {
                        pill(ui, &tokens, "● 纯原生零遥测", "green");
                    }
                    if !self.app.in_flight.is_empty() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new("正在同步...").size(11.5).color(tokens.muted));
                        });
                    }
                });
            });

        // 顶部统一状态条
        egui::Panel::top("nodedeck_topbar")
            .exact_size(48.0)
            .frame(
                Frame::NONE
                    .fill(tokens.bg_elev)
                    .stroke(Stroke::new(1.0, tokens.border))
                    .inner_margin(Margin::symmetric(18, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(RichText::new(self.app.tab.title()).size(16.0).strong().color(tokens.text));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let theme_icon = if self.app.config.ui_theme == "dark" { "☀️ 浅色" } else { "🌙 深色" };
                        if secondary_btn(ui, &tokens, theme_icon).clicked() {
                            let next_theme = if self.app.config.ui_theme == "dark" { "light".to_string() } else { "dark".to_string() };
                            self.app.config.ui_theme = next_theme.clone();
                            self.app.settings_draft.ui_theme = next_theme.clone();
                            if !self.app.demo_mode {
                                let core = Arc::clone(&self.app.core);
                                self.app.spawn_bg(async move {
                                    let res = core.save_ui_theme(next_theme).await.map(|_| serde_json::Value::Null).map_err(|e| e.error);
                                    AsyncEvent::ActionDone { key: "ui_theme".into(), ok_msg: None, res, refresh_tab: false }
                                });
                            }
                        }
                        if self.app.demo_mode {
                            if secondary_btn(ui, &tokens, "退出演示模式").clicked() {
                                self.app.toggle_demo_mode(false);
                            }
                        } else if secondary_btn(ui, &tokens, "🧪 演示沙箱").clicked() {
                            self.app.toggle_demo_mode(true);
                        }
                    });
                });
            });

        // 主内容区
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(tokens.bg).inner_margin(Margin::same(16)))
            .show(ui, |ui| {
                if self.app.tab == NavTab::Terminal {
                    views::terminal::render(ui, &mut self.app, &tokens);
                } else {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.app.tab {
                        NavTab::Overview => views::overview::render(ui, &mut self.app, &tokens),
                        NavTab::Mihomo => views::mihomo::render(ui, &mut self.app, &tokens),
                        NavTab::Terminal => unreachable!(),
                        NavTab::Singbox => views::singbox::render(ui, &mut self.app, &tokens),
                        NavTab::Audit => views::audit::render(ui, &mut self.app, &tokens),
                        NavTab::Users => views::users::render(ui, &mut self.app, &tokens),
                        NavTab::Logs => views::logs::render(ui, &mut self.app, &tokens),
                        NavTab::Assets => views::assets::render(ui, &mut self.app, &tokens),
                        NavTab::Exporter => views::exporter::render(ui, &mut self.app, &tokens),
                        NavTab::Settings => views::settings::render(ui, &mut self.app, &tokens),
                    });
                }
            });

        // 全局弹窗层
        render_qr_modal(&ctx, &mut self.app, &tokens);
        views::setup_wizard::render_modal(&ctx, &mut self.app, &tokens);
        views::singbox::render_inbound_modal(&ctx, &mut self.app, &tokens);
        views::assets::render_editors(&ctx, &mut self.app, &tokens);
        views::terminal::render_paste_guard_modal(&ctx, &mut self.app, &tokens);
        views::remote_panel::render_modal(&ctx, &mut self.app, &tokens);

        // 底部轻提示 Toast 浮层
        if !self.app.toasts.is_empty() {
            egui::Area::new(egui::Id::unique("nodedeck_toast_area"))
                .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-18.0, -18.0))
                .show(&ctx, |ui| {
                    for toast in &self.app.toasts {
                        notice_box(ui, &tokens, toast.tone, &toast.text);
                        ui.add_space(4.0);
                    }
                });
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let core = Arc::clone(&self.app.core);
        self.app.rt.block_on(async move {
            let _ = tokio::time::timeout(Duration::from_millis(600), core.shutdown()).await;
        });
    }
}

fn render_qr_modal(ctx: &egui::Context, app: &mut NodeDeckApp, t: &ThemeTokens) {
    let Some(modal) = app.qr_modal.as_ref() else {
        return;
    };
    let title = modal.title.clone();
    let link = modal.link.clone();
    let yaml = modal.yaml.clone();
    let matrix = modal.matrix.clone();
    let mut open = true;
    egui::Window::new(format!("📱 节点二维码与单节点导出 · {title}"))
        .open(&mut open)
        .default_width(520.0)
        .collapsible(false)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                match &matrix {
                    Ok(mat) => qr_matrix_widget(ui, mat, 196.0),
                    Err(e) => notice_box(ui, t, "orange", e),
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new("标准分享链接").strong());
                    let mut l_preview = link.clone();
                    ui.add(egui::TextEdit::multiline(&mut l_preview).desired_rows(3));
                    if primary_btn(ui, t, "📋 复制分享链接").clicked() {
                        ui.ctx().copy_text(link.clone());
                        app.toast("已复制节点分享链接", "green");
                    }
                    ui.add_space(6.0);
                    ui.label(RichText::new("Mihomo 单节点 YAML").strong());
                    let mut y_preview = yaml.clone();
                    ui.add(egui::TextEdit::multiline(&mut y_preview).desired_rows(4));
                    if secondary_btn(ui, t, "📋 复制单节点 YAML").clicked() {
                        ui.ctx().copy_text(yaml.clone());
                        app.toast("已复制单节点 YAML", "green");
                    }
                });
            });
        });
    if !open {
        app.qr_modal = None;
    }
}
