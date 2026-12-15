//! 多标签纯 Rust 原生 VT100 交互式 SSH 终端（支持多机标签、快捷命令抽屉、多行/长文本粘贴二次确认护栏）

use crate::state::{AsyncEvent, NodeDeckApp, PasteGuardModal};
use eframe::egui::{self, RichText, Ui};
use nodedeck_domain::constants::{DEFAULT_TERMINAL_SNIPPETS, PTY_PASTE_LONG_CHARS, PTY_PASTE_PREVIEW_CHARS};
use nodedeck_domain::model::TerminalSnippet;
use nodedeck_domain::node_pool::normalize_node_pool;
use nodedeck_ui_kit::terminal_view::render_terminal_canvas;
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::widgets::{card, danger_btn, empty_state, primary_btn, secondary_btn, sub_panel};
use std::sync::Arc;

pub fn render(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    let pool = normalize_node_pool(&app.config);
    ui.horizontal_wrapped(|ui| {
        if !app.active_node_id.is_empty() {
            if primary_btn(ui, t, "+ 新建当前节点 SSH").clicked() {
                let nid = app.active_node_id.clone();
                app.open_terminal_tab(nid, None);
            }
            if secondary_btn(ui, t, "⚡ 一键呼出 sb").clicked() {
                let nid = app.active_node_id.clone();
                app.open_terminal_tab(nid, Some("sb".into()));
            }
        }
        if secondary_btn(ui, t, if app.term_show_snippets { "隐藏快捷命令" } else { "显示快捷命令" }).clicked() {
            app.term_show_snippets = !app.term_show_snippets;
        }
        ui.label("字号");
        ui.add(egui::Slider::new(&mut app.config.term_font_size, 11.0..=20.0).show_value(true));
        if !app.terminal_tabs.is_empty() && secondary_btn(ui, t, "📋 复制当前屏内容").clicked() {
            if let Some(tab) = app.terminal_tabs.get(app.active_term_idx) {
                ui.ctx().copy_text(tab.emu.visible_text());
                app.toast("已复制终端屏幕文本", "green");
            }
        }
    });
    ui.add_space(6.0);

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
                let b = if i == app.active_term_idx { primary_btn(ui, t, &title) } else { secondary_btn(ui, t, &title) };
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
            if app.active_term_idx >= app.terminal_tabs.len() && !app.terminal_tabs.is_empty() {
                app.active_term_idx = app.terminal_tabs.len() - 1;
            }
        }
        ui.add_space(6.0);
    }

    if app.terminal_tabs.is_empty() {
        if pool.is_empty() {
            empty_state(ui, t, "尚未配置服务器", "请先添加节点后再打开 SSH 终端。");
        } else {
            empty_state(ui, t, "交互式原生 SSH 终端已就绪", "点击上方「+ 新建当前节点 SSH」开启零延迟 ConPTY/VT100 会话。");
        }
        return;
    }

    let font_size = app.config.term_font_size;
    let canvas_h = (ui.available_height() - if app.term_show_snippets { 165.0 } else { 18.0 }).max(260.0);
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
            let needs_guard = pasted.contains('\n') || pasted.contains('\r') || pasted.chars().count() > PTY_PASTE_LONG_CHARS;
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
        ui.add_space(8.0);
        card(ui, t, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("常用快捷命令：").strong().size(12.5));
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
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut app.new_snippet_title).hint_text("自定义名称").desired_width(120.0));
                ui.add(egui::TextEdit::singleline(&mut app.new_snippet_cmd).hint_text("命令内容（如 wg show）").desired_width(240.0));
                if secondary_btn(ui, t, "+ 保存命令").clicked()
                    && !app.new_snippet_title.trim().is_empty()
                    && !app.new_snippet_cmd.trim().is_empty()
                {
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
                    if !app.demo_mode {
                        let list = app.config.terminal_snippets.clone();
                        let core = Arc::clone(&app.core);
                        app.spawn_bg(async move {
                            let res = core.save_terminal_snippets(list).await.map(|_| serde_json::Value::Null).map_err(|e| e.error);
                            AsyncEvent::ActionDone { key: "save_sn".into(), ok_msg: Some("快捷命令已保存".into()), res, refresh_tab: false }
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
            tab.emu.process_bytes(format!("{cmd}\r\n[Demo 输出] OK\r\nroot@demo:~# ").as_bytes());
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

    egui::Window::new("⚠️ 终端高危粘贴二次确认")
        .collapsible(false)
        .resizable(false)
        .default_width(480.0)
        .show(ctx, |ui| {
            ui.label(RichText::new(format!("检测到即将向终端粘贴包含换行符或超过阈值的内容（共 {chars} 字符），可能立即触发命令执行：")).strong());
            ui.add_space(6.0);
            sub_panel(ui, t, |ui| {
                ui.label(RichText::new(&preview).monospace().size(12.0));
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if danger_btn(ui, t, "确认原样发送").clicked() {
                    let still_open = app.terminal_tabs.iter().any(|tb| tb.info.session_id == sid && !tb.closed);
                    if still_open && !app.demo_mode {
                        let _ = app.core.terminal.write(&sid, full.as_bytes());
                    }
                    keep = false;
                }
                if secondary_btn(ui, t, "取消丢弃").clicked() {
                    keep = false;
                }
            });
        });
    if !keep {
        app.paste_modal = None;
    }
}
