//! 本机代理、主 VPS 快捷绑定与 Apple HIG 外观设置（浅色/深色 + 6 强调色 + 紧凑密度 + 演示沙箱切换）

use crate::state::{AsyncEvent, NodeDeckApp};
use eframe::egui::{self, RichText, Ui};
use nodedeck_core::ssh_client::SshTarget;
use nodedeck_domain::constants::MAIN_VPS_NODE_ID;
use nodedeck_ui_kit::tokens::{AccentPreset, ThemeTokens};
use nodedeck_ui_kit::ui_config::{components, layout, timing, typography};
use nodedeck_ui_kit::widgets::{
    action_btn, card, inline_segments, primary_btn, secondary_btn, section_header, ButtonStyle,
};
use serde_json::Value;
use std::sync::Arc;

pub fn render(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    // 1. 外观与行为设置（即时生效）
    card(ui, t, |ui| {
        section_header(
            ui,
            t,
            "界面外观与桌面托盘行为",
            "外观即时生效，保存后下次启动沿用",
        );
        ui.add_space(layout::SPACE_SM);
        ui.horizontal_wrapped(|ui| {
            ui.label("主题模式：");
            let mut theme = usize::from(app.config.ui_theme == "dark");
            if inline_segments(ui, t, "settings_theme", &["☀️ 浅色", "🌙 深色"], &mut theme) {
                app.config.ui_theme = if theme == 0 { "light" } else { "dark" }.into();
                app.settings_draft.ui_theme.clone_from(&app.config.ui_theme);
            }
            ui.separator();
            ui.checkbox(&mut app.config.ui_compact, "紧凑信息密度");
            app.settings_draft.ui_compact = app.config.ui_compact;
            ui.checkbox(&mut app.config.close_to_tray, "关闭主窗口时最小化到系统托盘");
            app.settings_draft.close_to_tray = app.config.close_to_tray;
        });
        ui.add_space(layout::SPACE_SM);
        ui.horizontal_wrapped(|ui| {
            ui.label("全局强调色：");
            for preset in AccentPreset::ALL {
                let active = app.config.ui_accent == preset.as_key();
                let b = if active {
                    primary_btn(ui, t, preset.label())
                } else {
                    secondary_btn(ui, t, preset.label())
                };
                if b.clicked() {
                    app.config.ui_accent = preset.as_key().into();
                    app.settings_draft.ui_accent = preset.as_key().into();
                }
            }
        });
        ui.add_space(layout::SPACE_SM);
        ui.horizontal_wrapped(|ui| {
            ui.label("自动轮询周期 (秒)：");
            let mut manual = app.config.poll_interval_sec == 0;
            if ui.checkbox(&mut manual, "手动").changed() {
                app.set_poll_interval(if manual { 0 } else { timing::POLL_INTERVAL_MIN_SEC });
            }
            let mut interval = app.config.poll_interval_sec.max(timing::POLL_INTERVAL_MIN_SEC);
            if ui
                .add_enabled(
                    !manual,
                    egui::Slider::new(
                        &mut interval,
                        timing::POLL_INTERVAL_MIN_SEC..=timing::POLL_INTERVAL_MAX_SEC,
                    ),
                )
                .changed()
            {
                app.set_poll_interval(interval);
            }
            ui.separator();
            let mut demo = app.demo_mode;
            if ui
                .checkbox(&mut demo, "🧪 离线演示模式 (RFC 5737 沙箱)")
                .changed()
            {
                app.request_demo_toggle();
            }
        });
    });
    ui.add_space(t.gap);

    // 2. 主 VPS 与本机 Mihomo API 参数
    card(ui, t, |ui| {
        section_header(
            ui,
            t,
            "主 VPS 与本机 Mihomo / Clash API 配置",
            "仅保存在程序同目录 config.json，零遥测零上传",
        );
        ui.add_space(layout::SPACE_SM);
        let width = (ui.available_width() - components::FORM_LABEL_W - t.gap).max(0.0);
        let draft = &mut app.settings_draft;
        egui::Grid::new("settings_form_grid")
            .num_columns(2)
            .spacing([t.gap, layout::SPACE_SM])
            .show(ui, |ui| {
                let field = |ui: &mut Ui, label, value: &mut String, password| {
                    ui.add_sized(
                        [components::FORM_LABEL_W, components::BTN_HEIGHT],
                        egui::Label::new(label).halign(egui::Align::Min),
                    );
                    ui.add(
                        egui::TextEdit::singleline(value)
                            .desired_width(width)
                            .password(password),
                    );
                    ui.end_row();
                };
                field(ui, "主 VPS 名称", &mut draft.name, false);
                field(ui, "主 VPS 地址 (IP / 域名)", &mut draft.host, false);
                ui.label("SSH 端口 / 用户名");
                ui.horizontal(|ui| {
                    ui.set_width(width);
                    ui.add(egui::DragValue::new(&mut draft.ssh_port).range(components::PORT_RANGE));
                    ui.add(egui::TextEdit::singleline(&mut draft.user).desired_width(ui.available_width()));
                });
                ui.end_row();
                field(ui, "全局默认 SSH 私钥路径", &mut draft.key_path, false);
                ui.label("主 VPS 月流量配额 (GB)");
                ui.add(egui::DragValue::new(&mut draft.monthly_quota_gb).range(components::QUOTA_GB_RANGE));
                ui.end_row();
                field(ui, "本机 Mihomo API 地址", &mut draft.mihomo_api_url, false);
                field(ui, "Mihomo API Secret", &mut draft.mihomo_secret, true);
                field(ui, "链式代理默认前置组名", &mut draft.dialer_proxy, false);
            });
        ui.add_space(layout::SPACE_SM);
        ui.horizontal_wrapped(|ui| {
            if action_btn(
                ui,
                t,
                "💾 保存全部配置",
                app.is_busy("save_settings"),
                ButtonStyle::Primary,
            )
            .clicked()
            {
                if app.demo_mode {
                    let draft = &app.settings_draft;
                    app.config.name.clone_from(&draft.name);
                    app.config.host.clone_from(&draft.host);
                    app.config.ssh_port = draft.ssh_port;
                    app.config.user.clone_from(&draft.user);
                    app.config.key_path.clone_from(&draft.key_path);
                    app.config.monthly_quota_gb = draft.monthly_quota_gb;
                    app.config.mihomo_api_url.clone_from(&draft.mihomo_api_url);
                    app.config.mihomo_secret.clone_from(&draft.mihomo_secret);
                    app.config.dialer_proxy.clone_from(&draft.dialer_proxy);
                    app.ensure_valid_active_node();
                    app.toast("Demo 模式配置已更新（不写盘）", "blue");
                } else {
                    let mut next = app.settings_draft.clone();
                    next.ui_theme = app.config.ui_theme.clone();
                    next.ui_accent = app.config.ui_accent.clone();
                    next.ui_compact = app.config.ui_compact;
                    next.close_to_tray = app.config.close_to_tray;
                    next.poll_interval_sec = app.config.poll_interval_sec;
                    next.term_font_size = app.config.term_font_size;
                    let core = Arc::clone(&app.core);
                    app.spawn_dedup("save_settings", async move {
                        let res = core
                            .save_config(next)
                            .await
                            .map(|_| Value::Null)
                            .map_err(|e| e.error);
                        AsyncEvent::ActionDone {
                            key: "save_settings".into(),
                            ok_msg: Some("配置已原子保存至 config.json".into()),
                            res,
                            refresh_tab: true,
                        }
                    });
                }
            }
            if secondary_btn(ui, t, "🔑 一键配置主 VPS 免密").clicked() {
                if app.demo_mode {
                    app.toast("演示模式仅预览，免密向导需要真实节点", "blue");
                    return;
                }
                let target = SshTarget {
                    node_id: MAIN_VPS_NODE_ID.into(),
                    host: app.settings_draft.host.clone(),
                    ssh_port: app.settings_draft.ssh_port,
                    user: app.settings_draft.user.clone(),
                    key_path: app.settings_draft.key_path.clone(),
                };
                match app.core.launch_ssh_wizard(&target) {
                    Ok(_) => app.toast("已启动免密向导终端窗口", "green"),
                    Err(e) => app.toast(e.error, "red"),
                }
            }
        });
        ui.add_space(layout::SPACE_SM);
        ui.label(
            RichText::new(format!(
                "当前数据目录：{}",
                nodedeck_core::config_store::resolve_panel_dir().display()
            ))
            .size(typography::CAPTION)
            .color(t.muted),
        );
    });
}
