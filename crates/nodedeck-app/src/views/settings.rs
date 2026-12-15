//! 本机代理、主 VPS 快捷绑定与 Apple HIG 外观设置（浅色/深色 + 6 强调色 + 紧凑密度 + 演示沙箱切换）

use crate::state::{AsyncEvent, NodeDeckApp};
use eframe::egui::{self, RichText, Ui};
use nodedeck_core::ssh_client::SshTarget;
use nodedeck_ui_kit::tokens::{AccentPreset, ThemeTokens};
use nodedeck_ui_kit::widgets::{card, primary_btn, secondary_btn, section_header};
use serde_json::Value;
use std::sync::Arc;

pub fn render(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    // 1. 外观与行为设置（即时生效）
    card(ui, t, |ui| {
        section_header(ui, t, "界面外观与桌面托盘行为", "消费全站唯一 Apple HIG Design Tokens，支持即时切换零闪烁");
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("主题模式：");
            let light_btn = if app.config.ui_theme != "dark" { primary_btn(ui, t, "☀️ 浅色 Light") } else { secondary_btn(ui, t, "☀️ 浅色 Light") };
            if light_btn.clicked() {
                app.config.ui_theme = "light".into();
                app.settings_draft.ui_theme = "light".into();
            }
            let dark_btn = if app.config.ui_theme == "dark" { primary_btn(ui, t, "🌙 深色 Dark") } else { secondary_btn(ui, t, "🌙 深色 Dark") };
            if dark_btn.clicked() {
                app.config.ui_theme = "dark".into();
                app.settings_draft.ui_theme = "dark".into();
            }
            ui.separator();
            ui.checkbox(&mut app.config.ui_compact, "紧凑信息密度");
            app.settings_draft.ui_compact = app.config.ui_compact;
            ui.checkbox(&mut app.config.close_to_tray, "关闭主窗口时最小化到系统托盘");
            app.settings_draft.close_to_tray = app.config.close_to_tray;
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("全局强调色：");
            for preset in AccentPreset::ALL {
                let active = app.config.ui_accent == preset.as_key();
                let b = if active { primary_btn(ui, t, preset.label()) } else { secondary_btn(ui, t, preset.label()) };
                if b.clicked() {
                    app.config.ui_accent = preset.as_key().into();
                    app.settings_draft.ui_accent = preset.as_key().into();
                }
            }
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("自动轮询周期 (秒)：");
            ui.add(egui::Slider::new(&mut app.config.poll_interval_sec, 5..=60));
            app.settings_draft.poll_interval_sec = app.config.poll_interval_sec;
            ui.separator();
            let mut demo = app.demo_mode;
            if ui.checkbox(&mut demo, "🧪 离线演示模式 (RFC 5737 沙箱)").changed() {
                app.toggle_demo_mode(demo);
            }
        });
    });
    ui.add_space(t.gap);

    // 2. 主 VPS 与本机 Mihomo API 参数
    card(ui, t, |ui| {
        section_header(ui, t, "主 VPS 与本机 Mihomo / Clash API 配置", "仅保存在程序同目录 config.json，零遥测零上传");
        ui.add_space(8.0);
        egui::Grid::new("settings_form_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            ui.label("主 VPS 名称"); ui.text_edit_singleline(&mut app.settings_draft.name); ui.end_row();
            ui.label("主 VPS 地址 (IP / 域名)"); ui.text_edit_singleline(&mut app.settings_draft.host); ui.end_row();
            ui.label("SSH 端口 / 用户名");
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut app.settings_draft.ssh_port).range(1..=65535));
                ui.text_edit_singleline(&mut app.settings_draft.user);
            });
            ui.end_row();
            ui.label("全局默认 SSH 私钥路径"); ui.text_edit_singleline(&mut app.settings_draft.key_path); ui.end_row();
            ui.label("主 VPS 月流量配额 (GB)"); ui.add(egui::DragValue::new(&mut app.settings_draft.monthly_quota_gb).range(10..=100_000)); ui.end_row();
            ui.label("本机 Mihomo API 地址"); ui.text_edit_singleline(&mut app.settings_draft.mihomo_api_url); ui.end_row();
            ui.label("Mihomo API Secret"); ui.add(egui::TextEdit::singleline(&mut app.settings_draft.mihomo_secret).password(true)); ui.end_row();
            ui.label("链式代理默认前置组名"); ui.text_edit_singleline(&mut app.settings_draft.dialer_proxy); ui.end_row();
        });
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            if primary_btn(ui, t, "💾 保存全部配置").clicked() {
                if app.demo_mode {
                    app.config = app.settings_draft.clone();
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
                        let res = core.save_config(next).await.map(|_| Value::Null).map_err(|e| e.error);
                        AsyncEvent::ActionDone { key: "save_settings".into(), ok_msg: Some("配置已原子保存至 config.json".into()), res, refresh_tab: true }
                    });
                }
            }
            if secondary_btn(ui, t, "🔑 一键配置主 VPS 免密").clicked() && !app.demo_mode {
                let target = SshTarget {
                    node_id: "vps_main".into(),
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
        ui.add_space(6.0);
        ui.label(RichText::new(format!("当前数据目录：{}", nodedeck_core::config_store::resolve_panel_dir().display())).size(11.5).color(t.muted));
    });
}
