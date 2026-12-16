//! 多标签纯 Rust 原生 VT100 交互式 SSH 终端（支持多机标签、快捷命令抽屉、多行/长文本粘贴二次确认护栏）

use crate::state::{AsyncEvent, NodeDeckApp, PasteGuardModal};
use eframe::egui::{self, RichText, Ui};
use nodedeck_domain::constants::{DEFAULT_TERMINAL_SNIPPETS, PTY_PASTE_LONG_CHARS, PTY_PASTE_PREVIEW_CHARS};
use nodedeck_domain::model::TerminalSnippet;
use nodedeck_domain::node_pool::normalize_node_pool;
use nodedeck_ui_kit::layout::centered_modal;
use nodedeck_ui_kit::terminal_view::render_terminal_canvas;
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::ui_config::{components, layout, typography};
use nodedeck_ui_kit::widgets::{
    action_btn, card, danger_btn, empty_state_with_cta, primary_btn, secondary_btn, sub_panel, ButtonStyle,
};
use std::sync::Arc;

pub fn render(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    let pool = normalize_node_pool(&app.config);
    if !pool.iter().any(|n| n.id == app.terminal_target_node_id) {
        app.terminal_target_node_id = app.active_node_id.clone();
    }
    ui.horizontal_wrapped(|ui| {
        ui.label("目标节点");
        egui::ComboBox::from_id_salt("terminal_target")
            .width(components::NODE_PICKER_W)
            .truncate()
            .selected_text(
                pool.iter()
                    .find(|n| n.id == app.terminal_target_node_id)
                    .map(|n| n.name.as_str())
                    .unwrap_or("选择节点"),
            )
            .show_ui(ui, |ui| {
                for node in &pool {
                    ui.selectable_value(&mut app.terminal_target_node_id, node.id.clone(), &node.name);
                }
            });
        if !app.terminal_target_node_id.is_empty() {
            if action_btn(ui, t, "+ 新建 SSH", app.is_busy("pty_open"), ButtonStyle::Primary).clicked() {
                let nid = app.terminal_target_node_id.clone();
                app.open_terminal_tab(nid, None);
            }
            if action_btn(
                ui,
                t,
                "⚡ 一键呼出 sb",
                app.is_busy("pty_open"),
                ButtonStyle::Secondary,
            )
            .clicked()
            {
                let nid = app.terminal_target_node_id.clone();
                app.open_terminal_tab(nid, Some("sb".into()));
            }
        }
        if secondary_btn(
            ui,
            t,
            if app.term_show_snippets {
                "隐藏快捷命令"
            } else {
                "显示快捷命令"
            },
        )
        .clicked()
        {
            app.term_show_snippets = !app.term_show_snippets;
        }
        ui.label("字号");
        if ui
            .add(
                egui::Slider::new(
                    &mut app.config.term_font_size,
                    components::TERM_FONT_MIN..=components::TERM_FONT_MAX,
                )
                .show_value(true),
            )
            .on_hover_text("双击恢复默认字号")
            .double_clicked()
        {
            app.config.term_font_size = components::TERM_DEFAULT_FONT;
        }
        if !app.terminal_tabs.is_empty() && secondary_btn(ui, t, "📋 复制当前屏内容").clicked() {
            if let Some(tab) = app.terminal_tabs.get(app.active_term_idx) {
                ui.ctx().copy_text(tab.emu.visible_text());
                app.toast("已复制终端屏幕文本", "green");
            }
        }
    });
    ui.add_space(layout::SPACE_SM);

    // 终端标签栏
    if !app.terminal_tabs.is_empty() {
        let mut close_idx = None;
        ui.horizontal_wrapped(|ui| {
            for (i, tab) in app.terminal_tabs.iter().enumerate() {
                let title = format!(
                    "{} ({}){}",
                    tab.info.node_name,
                    tab.info.host,
                    if tab.closed { " [已断开]" } else { "" }
                );
                let b = if i == app.active_term_idx {
                    primary_btn(ui, t, &title)
                } else {
                    secondary_btn(ui, t, &title)
                };
                if b.clicked() {
                    app.active_term_idx = i;
                }
                if ui.small_button("×").clicked() {
                    close_idx = Some(i);
                }
            }
        });
        if let Some(idx) = close_idx {
            let removed = app.terminal_tabs.remove(idx);
            if !app.demo_mode {
                app.core.terminal.close(&removed.info.session_id);
            }
            if idx < app.active_term_idx || app.active_term_idx >= app.terminal_tabs.len() {
                app.active_term_idx = app.active_term_idx.saturating_sub(1);
            }
        }
        ui.add_space(layout::SPACE_SM);
    }

    if app.terminal_tabs.is_empty() {
        if pool.is_empty() {
            if empty_state_with_cta(
                ui,
                t,
                "尚未配置服务器",
                "添加托管节点后即可使用 SSH 终端。",
                "管理节点",
            )
            .clicked()
            {
                app.tab = crate::state::NavTab::Assets;
            }
        } else if app.is_busy("pty_open") {
            ui.spinner();
            ui.label("正在连接目标节点…");
        } else if empty_state_with_cta(
            ui,
            t,
            "交互式 SSH 终端",
            "选择目标节点后开启独立会话。",
            "连接所选节点",
        )
        .clicked()
        {
            app.open_terminal_tab(app.terminal_target_node_id.clone(), None);
        }
        return;
    }

    let font_size = app.config.term_font_size;
    let canvas_h = (ui.available_height()
        - if app.term_show_snippets {
            components::TERM_SNIPPETS_PANEL_H + t.gap
        } else {
            t.gap
        })
    .max(components::TERM_MIN_HEIGHT);
    let active_idx = app.active_term_idx.min(app.terminal_tabs.len() - 1);
    let sid = app.terminal_tabs[active_idx].info.session_id.clone();
    let is_closed = app.terminal_tabs[active_idx].closed;

    let out = render_terminal_canvas(ui, t, &mut app.terminal_tabs[active_idx].emu, font_size, canvas_h);
    if !is_closed && !app.demo_mode {
        if let Some((c, r)) = out.resized {
            app.core.terminal.resize(&sid, c, r);
        }
        if !out.bytes_to_send.is_empty() {
            let _ = app.core.terminal.write(&sid, &out.bytes_to_send);
        }
        if let Some(pasted) = out.pasted_text {
            let needs_guard = pasted.contains('\n')
                || pasted.contains('\r')
                || pasted.chars().count() > PTY_PASTE_LONG_CHARS;
            if needs_guard {
                let preview: String = pasted.chars().take(PTY_PASTE_PREVIEW_CHARS).collect();
                app.paste_modal = Some(PasteGuardModal {
                    session_id: sid.clone(),
                    full_text: pasted,
                    preview,
                });
            } else {
                let _ = app.core.terminal.write(&sid, pasted.as_bytes());
            }
        }
    }

    // 快捷命令抽屉
    if app.term_show_snippets {
        ui.add_space(layout::SPACE_SM);
        card(ui, t, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("常用快捷命令：").strong().size(typography::BODY));
                if app.config.terminal_snippets.is_empty() {
                    for (_, title, cmd) in DEFAULT_TERMINAL_SNIPPETS {
                        if secondary_btn(ui, t, title).clicked() {
                            send_snippet(app, &sid, cmd);
                        }
                    }
                } else {
                    let list = app.config.terminal_snippets.clone();
                    for sn in list {
                        if secondary_btn(ui, t, &sn.title).clicked() {
                            send_snippet(app, &sid, &sn.command);
                        }
                    }
                }
            });
            ui.add_space(layout::SPACE_SM);
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut app.new_snippet_title)
                        .hint_text("自定义名称")
                        .desired_width(components::TERM_SNIPPET_NAME_W),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut app.new_snippet_cmd)
                        .hint_text("命令内容（如 wg show）")
                        .desired_width(components::TERM_SNIPPET_CMD_W),
                );
                if action_btn(
                    ui,
                    t,
                    "+ 保存命令",
                    app.is_busy("save_sn"),
                    ButtonStyle::Secondary,
                )
                .clicked()
                {
                    if app.new_snippet_title.trim().is_empty() || app.new_snippet_cmd.trim().is_empty() {
                        app.toast("请填写命令名称和内容", "orange");
                        return;
                    }
                    if app.config.terminal_snippets.is_empty() {
                        app.config.terminal_snippets = DEFAULT_TERMINAL_SNIPPETS
                            .iter()
                            .map(|(id, ti, c)| TerminalSnippet {
                                id: (*id).into(),
                                title: (*ti).into(),
                                command: (*c).into(),
                                scope: "all".into(),
                            })
                            .collect();
                    }
                    app.config.terminal_snippets.push(TerminalSnippet {
                        id: format!("sn_{}", uuid::Uuid::new_v4().simple()),
                        title: app.new_snippet_title.trim().into(),
                        command: app.new_snippet_cmd.trim().into(),
                        scope: "all".into(),
                    });
                    app.new_snippet_title.clear();
                    app.new_snippet_cmd.clear();
                    if app.demo_mode {
                        app.toast("演示命令已保存", "green");
                    } else {
                        let list = app.config.terminal_snippets.clone();
                        let core = Arc::clone(&app.core);
                        app.spawn_dedup("save_sn", async move {
                            let res = core
                                .save_terminal_snippets(list)
                                .await
                                .map(|_| serde_json::Value::Null)
                                .map_err(|e| e.error);
                            AsyncEvent::ActionDone {
                                key: "save_sn".into(),
                                ok_msg: Some("快捷命令已保存".into()),
                                res,
                                refresh_tab: false,
                            }
                        });
                    }
                }
            });
        });
    }
}

fn send_snippet(app: &mut NodeDeckApp, sid: &str, cmd: &str) {
    if app.demo_mode {
        if let Some(tab) = app.terminal_tabs.iter_mut().find(|t| t.info.session_id == sid) {
            tab.emu
                .process_bytes(format!("{cmd}\r\n[Demo 输出] OK\r\nroot@demo:~# ").as_bytes());
        }
    } else {
        let _ = app.core.terminal.write(sid, format!("{cmd}\r").as_bytes());
    }
}

pub fn render_paste_guard_modal(ctx: &egui::Context, app: &mut NodeDeckApp, t: &ThemeTokens) {
    let Some(modal) = app.paste_modal.as_ref() else {
        return;
    };
    let sid = modal.session_id.clone();
    let full = modal.full_text.clone();
    let preview = modal.preview.clone();
    let chars = full.chars().count();
    let mut keep = true;

    let mut open = true;
    centered_modal(
        ctx,
        t,
        "terminal_paste",
        "确认粘贴到终端",
        components::MODAL_WIDTH_SM,
        &mut open,
        |ui| {
            ui.label(RichText::new(format!("检测到即将向终端粘贴包含换行符或超过阈值的内容（共 {chars} 字符），可能立即触发命令执行：")).strong());
            ui.add_space(layout::SPACE_SM);
            sub_panel(ui, t, |ui| {
                ui.label(RichText::new(&preview).monospace().size(typography::MONO));
            });
            ui.add_space(t.gap);
            ui.horizontal(|ui| {
                if danger_btn(ui, t, "确认原样发送").clicked() {
                    let still_open = app
                        .terminal_tabs
                        .iter()
                        .any(|tb| tb.info.session_id == sid && !tb.closed);
                    if still_open && !app.demo_mode {
                        match app.core.terminal.write(&sid, full.as_bytes()) {
                            Ok(()) => app.toast("已发送到原终端会话", "green"),
                            Err(e) => app.toast(e.error, "red"),
                        }
                    } else {
                        app.toast("原终端会话不可用，粘贴已取消", "orange");
                    }
                    keep = false;
                }
                if secondary_btn(ui, t, "取消丢弃").clicked() {
                    keep = false;
                }
            });
        },
    );
    if !keep || !open {
        app.paste_modal = None;
    }
}
