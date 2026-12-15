//! 零公网暴露远端 sing-box 面板（纯原生弹窗替代独立 WebView2 子窗口，经 127.0.0.1 加密 SSH 隧道实时轮询）

use crate::state::{AsyncEvent, NodeDeckApp};
use eframe::egui::{self, RichText};
use nodedeck_domain::format::fmt_bytes;
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::widgets::{danger_btn, pill, secondary_btn, sub_panel};
use serde_json::Value;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub fn render_modal(ctx: &egui::Context, app: &mut NodeDeckApp, t: &ThemeTokens) {
    if !app.remote_panel.open {
        return;
    }
    let Some(info) = app.remote_panel.info.clone() else {
        return;
    };

    // 每 2 秒自动经本机 127.0.0.1 隧道轮询远端 sing-box
    let need_poll = app
        .remote_panel
        .last_poll
        .is_none_or(|t0| t0.elapsed() >= Duration::from_secs(2));
    if need_poll && !app.demo_mode {
        app.remote_panel.last_poll = Some(Instant::now());
        let core = Arc::clone(&app.core);
        let nid = info.node_id.clone();
        let rules = app.remote_panel.show_rules;
        app.spawn_dedup("poll_remote_panel", async move {
            AsyncEvent::RemotePanelPolled(core.poll_remote_panel(&nid, rules).await.map_err(|e| e.error))
        });
    }

    let mut open = app.remote_panel.open;
    let title = format!("📊 {} · 加密隧道 sing-box 面板 (127.0.0.1:{})", info.node_name, info.local_port);
    egui::Window::new(title)
        .open(&mut open)
        .default_width(760.0)
        .default_height(500.0)
        .resizable(true)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                pill(ui, t, &format!("SSH 隧道 127.0.0.1:{} -> 远端 :{}", info.local_port, info.remote_port), "green");
                ui.checkbox(&mut app.remote_panel.show_rules, "同时拉取规则");
                if secondary_btn(ui, t, "关闭隧道").clicked() {
                    let core = Arc::clone(&app.core);
                    let nid = info.node_id.clone();
                    app.rt.spawn(async move { core.close_remote_panel(&nid).await; });
                    app.remote_panel.open = false;
                }
            });
            ui.separator();
            if let Some(data) = app.remote_panel.data.clone() {
                let conns = data.get("connections").and_then(|c| c.get("connections")).and_then(Value::as_array).cloned().unwrap_or_default();
                ui.label(RichText::new(format!("实时连接数：{}", conns.len())).strong());
                egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                    for c in conns.iter().take(100) {
                        let cid = c.get("id").and_then(Value::as_str).unwrap_or("");
                        let meta = c.get("metadata");
                        let host = meta.and_then(|m| m.get("host").or_else(|| m.get("destinationIP"))).and_then(Value::as_str).unwrap_or("--");
                        let dn = c.get("download").and_then(Value::as_u64).unwrap_or(0);
                        let up = c.get("upload").and_then(Value::as_u64).unwrap_or(0);
                        sub_panel(ui, t, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(host).strong());
                                ui.label(RichText::new(format!("↓{} ↑{}", fmt_bytes(dn), fmt_bytes(up))).size(12.0).color(t.muted));
                                if !cid.is_empty() {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if danger_btn(ui, t, "断开").clicked() {
                                            let core = Arc::clone(&app.core);
                                            let nid = info.node_id.clone();
                                            let cid_s = cid.to_string();
                                            app.spawn_bg(async move {
                                                let res = core.close_remote_panel_conn(&nid, &cid_s).await.map_err(|e| e.error);
                                                AsyncEvent::ActionDone { key: "rclose".into(), ok_msg: Some("已断开远端连接".into()), res, refresh_tab: false }
                                            });
                                        }
                                    });
                                }
                            });
                        });
                    }
                });
            } else {
                ui.label(RichText::new("正在通过 127.0.0.1 加密隧道采集数据...").color(t.muted));
            }
        });
    if !open {
        let core = Arc::clone(&app.core);
        let nid = info.node_id;
        app.rt.spawn(async move { core.close_remote_panel(&nid).await; });
        app.remote_panel.open = false;
    }
}
