//! NodeDeck 原生主壳、响应式导航与全局交互。
use crate::state::{AsyncEvent, ConfirmAction, NavTab, NodeDeckApp};
use crate::tray::{NativeTray, TrayAction};
use crate::views;
use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, FontId, Frame, Layout, Margin, RichText, Sense, Stroke, Ui,
    Vec2, ViewportCommand,
};
use nodedeck_domain::format::{country_flag, fmt_uptime, get_expiry_meta};
use nodedeck_domain::model::ManagedNode;
use nodedeck_domain::node_pool::normalize_node_pool;
use nodedeck_ui_kit::layout::{centered_modal, split_row};
use nodedeck_ui_kit::tokens::{apply_theme, install_cjk_fonts, AccentPreset, ThemeTokens};
use nodedeck_ui_kit::ui_config::{components as c, layout as l, timing, typography as font};
use nodedeck_ui_kit::widgets::{
    action_btn, notice_box, pill, qr_matrix_widget, secondary_btn, segmented_toggle, toast_card, ButtonStyle,
};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

#[cfg(test)]
mod tests;

fn load_icon(ctx: &egui::Context) -> egui::TextureHandle {
    let image = image::load_from_memory(include_bytes!("../assets/app-icon.png"))
        .expect("embedded NodeDeck icon")
        .into_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    ctx.load_texture(
        "NodeDeck",
        egui::ColorImage::from_rgba_unmultiplied(size, &image),
        egui::TextureOptions::LINEAR,
    )
}

pub struct NodeDeckShell {
    pub app: NodeDeckApp,
    pub tray: Option<NativeTray>,
    icon: egui::TextureHandle,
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
        let icon = load_icon(&cc.egui_ctx);
        let tray = NativeTray::try_init();
        Self {
            app,
            tray,
            icon,
            last_theme: theme_key,
        }
    }

    fn shutdown(&self) {
        self.app.rt.block_on(async {
            let _ = tokio::time::timeout(
                Duration::from_millis(timing::SHUTDOWN_TIMEOUT_MS),
                self.app.core.shutdown(),
            )
            .await;
        });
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
                    manual_refresh(&mut self.app);
                }
                TrayAction::Quit => {
                    self.app.should_exit = true;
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

        self.render(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.shutdown();
    }
}

impl NodeDeckShell {
    fn render(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let narrow = ctx.content_rect().width() < l::BREAKPOINT_COMPACT_SIDEBAR;
        let (dark, accent, dense) = self.app.current_theme();
        let key = (dark, accent, dense || narrow);
        let t = ThemeTokens::build(key.0, key.1, key.2);
        if key != self.last_theme {
            apply_theme(&ctx, &t);
            self.last_theme = key;
            ctx.request_discard("更新主题或窗口密度");
        }
        let app = &mut self.app;
        if app.tab != NavTab::Exporter {
            app.exporter.sync_attempted.clear();
        }
        shortcuts(&ctx, app);
        schedule(&ctx, app);
        let nodes = normalize_node_pool(&app.config);
        let width = if narrow {
            l::SIDEBAR_WIDTH_COMPACT
        } else {
            l::SIDEBAR_WIDTH_NORMAL
        };
        egui::Panel::left("nodedeck_sidebar")
            .exact_size(width)
            .resizable(false)
            .frame(Frame::NONE.fill(t.sidebar_bg).inner_margin(l::SIDEBAR_PAD))
            .show(ui, |ui| {
                let height = ui.available_height();
                egui::ScrollArea::vertical()
                    .id_salt("nav_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        sidebar(ui, app, &t, &self.icon, &nodes, height);
                    });
            });
        let margin = if t.compact {
            l::PAGE_MARGIN_COMPACT
        } else {
            l::PAGE_MARGIN_NORMAL
        };
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(t.bg).inner_margin(margin))
            .show(ui, |ui| {
                let viewport_height = ui.available_height();
                let active = nodes.iter().find(|node| node.id == app.active_node_id);
                egui::ScrollArea::vertical()
                    .id_salt(("page", app.tab as usize))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if matches!(app.tab, NavTab::Terminal | NavTab::Logs) {
                            ui.set_max_height(viewport_height);
                        }
                        page_header(ui, app, &t, active);
                        ui.add_space(t.gap);
                        match app.tab {
                            NavTab::Overview => views::overview::render(ui, app, &t),
                            NavTab::Mihomo => views::mihomo::render(ui, app, &t),
                            NavTab::Terminal => views::terminal::render(ui, app, &t),
                            NavTab::Singbox => views::singbox::render(ui, app, &t),
                            NavTab::Audit => views::audit::render(ui, app, &t),
                            NavTab::Users => views::users::render(ui, app, &t),
                            NavTab::Logs => views::logs::render(ui, app, &t),
                            NavTab::Assets => views::assets::render(ui, app, &t),
                            NavTab::Exporter => views::exporter::render(ui, app, &t),
                            NavTab::Settings => views::settings::render(ui, app, &t),
                        }
                    });
            });
        views::setup_wizard::render_modal(&ctx, app, &t);
        views::singbox::render_inbound_modal(&ctx, app, &t);
        views::assets::render_editors(&ctx, app, &t);
        views::terminal::render_paste_guard_modal(&ctx, app, &t);
        views::remote_panel::render_modal(&ctx, app, &t);
        render_qr_modal(&ctx, app, &t);
        render_confirm(&ctx, app, &t);
        render_toasts(&ctx, app, &t);
    }
}

fn schedule(ctx: &egui::Context, app: &mut NodeDeckApp) {
    let seconds = app.config.poll_interval_sec;
    if seconds != 0 && matches!(app.tab, NavTab::Overview | NavTab::Audit | NavTab::Mihomo) {
        let interval =
            Duration::from_secs(seconds.clamp(timing::POLL_INTERVAL_MIN_SEC, timing::POLL_INTERVAL_MAX_SEC));
        if app.last_poll.elapsed() >= interval && !app.refresh_busy() {
            app.refresh_current_tab();
        }
        if !app.refresh_busy() {
            ctx.request_repaint_after(interval.saturating_sub(app.last_poll.elapsed()));
        }
    }
    let delay = if !app.toasts.is_empty() || !app.in_flight.is_empty() {
        timing::REPAINT_ACTIVE_MS
    } else if app.remote_panel.open {
        timing::REPAINT_REMOTE_PANEL_MS
    } else {
        timing::REPAINT_IDLE_MS
    };
    ctx.request_repaint_after(Duration::from_millis(delay));
}

fn manual_refresh(app: &mut NodeDeckApp) {
    if app.refresh_busy() {
        return;
    }
    if app.tab == NavTab::Exporter {
        app.sync_export_protocols(true);
        return;
    }
    app.refresh_current_tab();
    if app.demo_mode {
        app.toast("已刷新演示数据", "green");
    } else if app.tab == NavTab::Mihomo && app.mihomo_subtab == 1 && app.mihomo_conn_paused {
        app.toast("连接刷新已暂停", "orange");
    } else if !app.refresh_busy() {
        app.toast("当前页面使用本地数据", "blue");
    }
}

fn shortcuts(ctx: &egui::Context, app: &mut NodeDeckApp) {
    if app.confirm_dialog.is_some() || app.qr_modal.is_some() {
        return;
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::R)) {
        manual_refresh(app);
    }
}

fn rtt(app: &NodeDeckApp) -> Option<u64> {
    let data = app.overview_by_node.get(&app.active_node_id)?;
    data.get("rttMs").or_else(|| data.get("sshLatencyMs"))?.as_u64()
}

fn nav_badge(app: &NodeDeckApp, tab: NavTab, nodes: &[ManagedNode]) -> Option<String> {
    let id = &app.active_node_id;
    match tab {
        NavTab::Overview => rtt(app).map(|ms| format!("{ms}ms")),
        NavTab::Mihomo => app.mihomo_status.as_ref().map(|v| {
            let mode = match v["mode"].as_str() {
                Some("global") => "全局",
                Some("direct") => "直连",
                Some("rule") => "规则",
                _ => "离线",
            };
            if app.mihomo_rules.is_empty() {
                mode.to_owned()
            } else {
                format!("{mode} {}", app.mihomo_rules.len())
            }
        }),
        NavTab::Singbox => app
            .singbox_by_node
            .get(id)?
            .get("routeRules")?
            .as_array()
            .map(|rules| format!("规则 {}", rules.len())),
        NavTab::Audit => app
            .audit_by_node
            .get(id)?
            .get("connections")?
            .as_array()
            .map(|rows| format!("活跃 {}", rows.len())),
        NavTab::Assets => {
            let count = nodes
                .iter()
                .filter(|n| get_expiry_meta(&n.expires_at, n.auto_renew).urgent)
                .count()
                + app
                    .config
                    .provider_accounts
                    .iter()
                    .filter(|a| get_expiry_meta(&a.expires_at, a.auto_renew).urgent)
                    .count();
            (count > 0).then(|| format!("临期 {count}"))
        }
        NavTab::Terminal => {
            let count = app.terminal_tabs.iter().filter(|tab| !tab.closed).count();
            (count > 0).then(|| count.to_string())
        }
        _ => None,
    }
}

fn sidebar(
    ui: &mut Ui,
    app: &mut NodeDeckApp,
    t: &ThemeTokens,
    icon: &egui::TextureHandle,
    nodes: &[ManagedNode],
    height: f32,
) {
    let top = ui.cursor().top();
    let active = nodes.iter().find(|node| node.id == app.active_node_id);
    let short = height < l::SIDEBAR_SHORT_HEIGHT;
    ui.spacing_mut().item_spacing =
        Vec2::new(l::SPACE_SM, if short { l::NAV_GAP_SHORT } else { l::SPACE_XS });
    ui.horizontal(|ui| {
        ui.add(
            egui::Image::new(icon)
                .fit_to_exact_size(Vec2::splat(c::APP_ICON_SIZE))
                .corner_radius(t.radius_sm),
        );
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(l::SPACE_XS);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("NodeDeck")
                        .color(t.text)
                        .size(font::SECTION_TITLE)
                        .strong(),
                );
                Frame::NONE
                    .fill(t.accent_bg)
                    .corner_radius(t.radius_sm)
                    .inner_margin(Margin::symmetric(c::BADGE_PAD_X, c::BADGE_PAD_Y))
                    .show(ui, |ui| {
                        ui.label(RichText::new("v2.0").size(font::CAPTION).strong().color(t.accent));
                    });
            });
            let host = active.map_or("未绑定", |n| n.host.as_str());
            let mode = if app.demo_mode { "演示" } else { "托管" };
            let status = format!("{host} · {mode}");
            ui.add(egui::Label::new(RichText::new(&status).size(font::CAPTION).color(t.muted)).truncate())
                .on_hover_text(status);
        });
    });
    ui.add_space(if short { l::SPACE_XS } else { l::SPACE_SM });
    ui.label(RichText::new("当前托管节点").size(font::CAPTION).color(t.muted));
    let previous = app.active_node_id.clone();
    let label = active
        .map(|n| format!("{} {}", country_flag(&n.region), n.name))
        .unwrap_or_else(|| "未绑定节点".into());
    egui::ComboBox::from_id_salt("sidebar_node_switcher")
        .width(ui.available_width())
        .truncate()
        .selected_text(label)
        .show_ui(ui, |ui| {
            for n in nodes {
                ui.selectable_value(
                    &mut app.active_node_id,
                    n.id.clone(),
                    format!("{} {} ({})", country_flag(&n.region), n.name, n.host),
                );
            }
        });
    if previous != app.active_node_id {
        app.last_error.clear();
        app.refresh_current_tab();
    }
    for nav in NavTab::ALL {
        let group = match nav {
            NavTab::Overview => Some("节点控制面板"),
            NavTab::Assets => Some("资产与工具"),
            NavTab::Settings => Some("系统"),
            _ => None,
        };
        if let Some(group) = group {
            ui.add_space(if short { l::SPACE_XS } else { l::SPACE_SM });
            ui.label(RichText::new(group).size(font::CAPTION).color(t.muted).strong());
        }
        let badge = nav_badge(app, nav, nodes);
        let row_h = if t.compact || short {
            c::BTN_HEIGHT_SM
        } else {
            c::BTN_HEIGHT
        };
        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::click());
        let selected = app.tab == nav;
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, nav.label()));
        let fill = if response.is_pointer_button_down_on() {
            t.sub_active
        } else if response.hovered() {
            t.sub_hover
        } else if selected {
            t.accent_bg
        } else {
            Color32::TRANSPARENT
        };
        let border = if response.has_focus() {
            Stroke::new(l::BORDER, t.accent)
        } else {
            Stroke::NONE
        };
        ui.painter()
            .rect(rect, t.radius_sm, fill, border, egui::StrokeKind::Inside);
        let mut inner = rect.shrink2(Vec2::new(l::SPACE_SM, 0.0));
        if let Some(badge) = badge {
            let (fg, bg) = if nav == NavTab::Assets {
                (t.orange, t.orange_bg)
            } else if selected {
                (t.accent, t.accent_bg)
            } else {
                (t.text_2, t.bg_sub)
            };
            let galley = ui
                .painter()
                .layout_no_wrap(badge, FontId::proportional(font::CAPTION), fg);
            let size = galley.size() + Vec2::new(c::BADGE_PAD_X as f32, c::BADGE_PAD_Y as f32) * 2.0;
            let badge_rect = Align2::RIGHT_CENTER.anchor_size(inner.right_center(), size);
            ui.painter().rect_filled(badge_rect, t.radius_sm, bg);
            ui.painter()
                .galley(badge_rect.center() - galley.size() / 2.0, galley, fg);
            inner.max.x = badge_rect.left() - l::SPACE_XS;
        }
        let color = if selected { t.accent } else { t.text_2 };
        ui.painter_at(inner).text(
            inner.left_center(),
            Align2::LEFT_CENTER,
            nav.label(),
            FontId::proportional(if t.compact { font::SMALL } else { font::BODY }),
            color,
        );
        if response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(nav.title())
            .clicked()
        {
            app.tab = nav;
            app.refresh_current_tab();
        }
    }
    let footer_id = ui.make_persistent_id("nav_footer");
    let footer_height = ui.data_mut(|d| d.get_temp::<f32>(footer_id)).unwrap_or_default();
    ui.add_space((height - (ui.cursor().top() - top) - footer_height).max(l::SPACE_SM));
    let footer = ui.vertical(|ui| sidebar_footer(ui, app, t, short));
    let measured = footer.response.rect.height();
    if measured != footer_height {
        ui.data_mut(|d| d.insert_temp(footer_id, measured));
        ui.ctx().request_discard("侧栏底部高度改变");
    }
}

fn sidebar_footer(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens, short: bool) {
    ui.spacing_mut().item_spacing.y = if short { l::SPACE_XS } else { l::SPACE_SM };
    let label = if app.demo_mode {
        "演示模式  ·  退出"
    } else {
        "进入演示模式"
    };
    let style = if app.demo_mode {
        ButtonStyle::PillPrimary
    } else {
        ButtonStyle::PillSecondary
    };
    ui.vertical_centered_justified(|ui| {
        if action_btn(ui, t, label, false, style).clicked() {
            app.request_demo_toggle();
        }
    });
    let mut theme = usize::from(t.dark);
    let busy = app.is_busy("ui_theme");
    let changed = ui
        .add_enabled_ui(!busy, |ui| {
            segmented_toggle(ui, t, "theme", &["☀️ 浅色", "🌙 深色"], &mut theme)
        })
        .inner;
    if changed {
        let next = if theme == 0 { "light" } else { "dark" }.to_owned();
        app.config.ui_theme.clone_from(&next);
        app.settings_draft.ui_theme.clone_from(&next);
        if !app.demo_mode {
            let core = Arc::clone(&app.core);
            app.spawn_dedup("ui_theme", async move {
                let res = core
                    .save_ui_theme(next)
                    .await
                    .map(|_| Value::Null)
                    .map_err(|e| e.error);
                AsyncEvent::ActionDone {
                    key: "ui_theme".into(),
                    ok_msg: None,
                    res,
                    refresh_tab: false,
                }
            });
        }
    }
    Frame::NONE
        .fill(t.green_bg)
        .corner_radius(t.radius_sm)
        .inner_margin(l::SPACE_SM as i8)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = l::SPACE_XS;
            ui.label(
                RichText::new("●  零遥测原生沙箱")
                    .size(font::SMALL)
                    .color(t.green)
                    .strong(),
            );
            ui.label(
                RichText::new("账号隔离，数据仅存本机")
                    .size(font::CAPTION)
                    .color(t.text_2),
            );
        });
}

fn page_header(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens, node: Option<&ManagedNode>) {
    let mut options = timing::POLL_INTERVAL_OPTIONS_SEC.to_vec();
    let current = app.config.poll_interval_sec;
    if !options.contains(&current) {
        options.insert(0, current);
    }
    let mut selected = options.iter().position(|&s| s == current).unwrap_or_default();
    let labels: Vec<_> = options
        .iter()
        .map(|&s| {
            if s == 0 {
                "手动".into()
            } else {
                format!("{s}秒")
            }
        })
        .collect();
    let busy = app.refresh_busy();
    let (_, (changed, clicked)) = split_row(
        ui,
        |ui| {
            ui.label(
                RichText::new(app.tab.title())
                    .size(font::PAGE_TITLE)
                    .strong()
                    .color(t.text),
            );
        },
        |ui| {
            let width = c::SEGMENT_MIN_W * labels.len() as f32 + (c::SEGMENT_INSET as f32 + l::BORDER) * 2.0;
            ui.horizontal(|ui| {
                let changed = ui
                    .allocate_ui_with_layout(
                        Vec2::new(width, c::BTN_HEIGHT),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(width);
                            segmented_toggle(ui, t, "poll", &labels, &mut selected)
                        },
                    )
                    .inner;
                let clicked = action_btn(ui, t, "↻ 刷新", busy, ButtonStyle::PillPrimary)
                    .on_hover_text("刷新当前页面 (Ctrl+R)")
                    .clicked();
                (changed, clicked)
            })
            .inner
        },
    );
    if changed {
        app.set_poll_interval(options[selected]);
    }
    if clicked {
        manual_refresh(app);
    }
    let overview = app.overview_by_node.get(&app.active_node_id);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(l::SPACE_SM, l::SPACE_XS);
        if let Some(n) = node {
            pill(ui, t, &format!("{} · {}", n.name, n.host), "accent");
        } else {
            pill(ui, t, "未绑定节点", "gray");
        }
        let service = overview.and_then(|v| v.get("singbox").or_else(|| v.get("service")));
        let running = service.and_then(|s| {
            s["active"]
                .as_bool()
                .or_else(|| s["status"].as_str().map(|s| s == "active"))
        });
        match running {
            Some(true) => pill(ui, t, "● sing-box 运行中", "green"),
            Some(false) => pill(ui, t, "sing-box 未运行", "orange"),
            None => pill(ui, t, "sing-box 待采集", "gray"),
        }
        if let Some(ms) = rtt(app) {
            pill(ui, t, &format!("往返 {ms} ms"), latency_tone(ms));
        }
        if let Some(seconds) = overview.and_then(|v| {
            v["uptimeSec"]
                .as_u64()
                .or_else(|| v["system"]["uptimeSec"].as_u64())
        }) {
            pill(ui, t, &format!("已运行 {}", fmt_uptime(seconds)), "gray");
        }
        if let Some(time) = &app.last_updated {
            pill(ui, t, &format!("更新于 {time}"), "gray");
        }
        if app.is_any_prefix_busy("exits:") {
            ui.spinner().on_hover_text("正在更新出口状态");
        }
    });
}

pub(crate) fn latency_tone(ms: u64) -> &'static str {
    if ms <= c::RTT_GOOD_MS {
        "green"
    } else if ms <= c::RTT_WARN_MS {
        "orange"
    } else {
        "red"
    }
}

fn render_confirm(ctx: &egui::Context, app: &mut NodeDeckApp, t: &ThemeTokens) {
    let Some(dialog) = app.confirm_dialog.take() else {
        return;
    };
    let mut open = true;
    let mut cancel = false;
    let confirmed = centered_modal(
        ctx,
        t,
        "confirm",
        &dialog.title,
        c::MODAL_WIDTH_SM,
        &mut open,
        |ui| {
            ui.label(&dialog.message);
            ui.add_space(t.gap);
            split_row(
                ui,
                |ui| cancel = secondary_btn(ui, t, "取消").clicked(),
                |ui| {
                    let style = if matches!(dialog.action, ConfirmAction::ToggleDemo(_)) {
                        ButtonStyle::Primary
                    } else {
                        ButtonStyle::Danger
                    };
                    action_btn(ui, t, &dialog.confirm_label, false, style).clicked()
                },
            )
            .1
        },
    );
    if confirmed == Some(true) && open {
        match dialog.action {
            ConfirmAction::ToggleDemo(on) => app.toggle_demo_mode(on),
            ConfirmAction::DeleteAccount(_)
            | ConfirmAction::DeleteMachine(_)
            | ConfirmAction::UnbindPrimary => views::assets::execute_confirm(app, dialog.action),
            ConfirmAction::DeleteUser { .. } => views::users::execute_confirm(app, dialog.action),
            ConfirmAction::DeleteInbound { .. } => views::singbox::execute_confirm(app, dialog.action),
        }
    } else if open && !cancel {
        app.confirm_dialog = Some(dialog);
    }
}

fn render_qr_modal(ctx: &egui::Context, app: &mut NodeDeckApp, t: &ThemeTokens) {
    let Some(modal) = app.qr_modal.as_ref() else {
        return;
    };
    let mut open = true;
    let title = format!("节点二维码与单节点导出 · {}", modal.title);
    let mut copied = None;
    centered_modal(ctx, t, "qr", &title, c::MODAL_WIDTH_MD, &mut open, |ui| {
        ui.horizontal_top(|ui| {
            match &modal.matrix {
                Ok(matrix) => qr_matrix_widget(ui, matrix, c::QR_SIZE_PX),
                Err(error) => {
                    ui.allocate_ui(Vec2::new(c::QR_SIZE_PX, 0.0), |ui| {
                        notice_box(ui, t, "orange", error)
                    });
                }
            }
            ui.vertical(|ui| {
                for (name, mut text, rows) in [
                    ("分享链接", modal.link.as_str(), c::QR_LINK_ROWS),
                    ("单节点 YAML", modal.yaml.as_str(), c::QR_YAML_ROWS),
                ] {
                    ui.label(RichText::new(name).strong());
                    egui::ScrollArea::vertical()
                        .id_salt(name)
                        .max_height(ui.text_style_height(&egui::TextStyle::Monospace) * rows as f32)
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut text)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_rows(rows)
                                    .desired_width(ui.available_width()),
                            );
                        });
                    if secondary_btn(ui, t, &format!("复制{name}")).clicked() {
                        ui.ctx().copy_text(text.to_owned());
                        copied = Some(name);
                    }
                }
            });
        });
    });
    if !open {
        app.qr_modal = None;
    }
    if let Some(name) = copied {
        app.toast(format!("已复制{name}"), "green");
    }
}

fn render_toasts(ctx: &egui::Context, app: &mut NodeDeckApp, t: &ThemeTokens) {
    if app.toasts.is_empty() {
        return;
    }
    egui::Area::new(egui::Id::unique("nodedeck_toasts"))
        .order(egui::Order::Foreground)
        .anchor(
            Align2::RIGHT_BOTTOM,
            Vec2::new(-c::TOAST_OFFSET_X, -c::TOAST_OFFSET_Y),
        )
        .show(ctx, |ui| {
            ui.set_width(c::TOAST_WIDTH.min(ctx.content_rect().width() - 2.0 * c::TOAST_OFFSET_X));
            app.toasts.retain(|toast| {
                !ui.push_id(toast.expires_at, |ui| {
                    toast_card(ui, t, &toast.text, toast.tone, toast.remaining_fraction())
                })
                .inner
            });
        });
    ctx.request_repaint_after(Duration::from_millis(timing::REPAINT_ACTIVE_MS));
}
