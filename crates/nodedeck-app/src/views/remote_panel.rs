//! 零公网暴露远端 sing-box 面板（纯原生弹窗替代独立 WebView2 子窗口，经 127.0.0.1 加密 SSH 隧道实时轮询）

use crate::state::{AsyncEvent, NodeDeckApp};
use eframe::egui::{self, RichText};
use nodedeck_domain::format::fmt_bytes;
use nodedeck_ui_kit::egui_extras::{Column, TableBuilder};
use nodedeck_ui_kit::layout::centered_modal;
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::ui_config::{components, timing};
use nodedeck_ui_kit::widgets::{action_btn, notice_box_with_action, pill, ButtonStyle};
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

    let due = app
        .remote_panel
        .last_poll
        .is_none_or(|last| last.elapsed() >= Duration::from_secs(timing::REMOTE_PANEL_POLL_SEC));
    let mut open = true;
    let mode = if app.demo_mode {
        "离线演示面板"
    } else {
        "加密隧道面板"
    };
    let title = format!("{} · {mode}", info.node_name);
    let mut refresh = false;
    let mut close = false;
    let mut disconnect = None;
    let busy = app.is_busy("poll_remote_panel");
    centered_modal(
        ctx,
        t,
        "remote_panel",
        &title,
        components::MODAL_WIDTH_LG,
        &mut open,
        |ui| {
            ui.horizontal_wrapped(|ui| {
                if app.demo_mode {
                    pill(ui, t, "演示数据", "blue");
                } else {
                    pill(
                        ui,
                        t,
                        &format!("127.0.0.1:{} → 远端 :{}", info.local_port, info.remote_port),
                        "green",
                    );
                }
                refresh = ui
                    .checkbox(&mut app.remote_panel.show_rules, "同时拉取规则")
                    .changed();
                refresh |= action_btn(ui, t, "刷新", busy, ButtonStyle::Secondary).clicked();
                close = action_btn(
                    ui,
                    t,
                    if app.demo_mode {
                        "关闭面板"
                    } else {
                        "关闭隧道"
                    },
                    false,
                    ButtonStyle::Danger,
                )
                .clicked();
            });
            ui.separator();
            if let Some(error) = &app.remote_panel.error {
                refresh |= notice_box_with_action(ui, t, "red", error).clicked();
            }
            let Some(data) = &app.remote_panel.data else {
                if app.remote_panel.error.is_none() {
                    ui.label("正在通过加密隧道采集连接…");
                }
                return;
            };
            let connections = data
                .pointer("/connections/connections")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or_default();
            ui.label(RichText::new(format!("实时连接 · {}", connections.len())).strong());
            TableBuilder::new(ui)
                .striped(true)
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .column(Column::remainder())
                .column(Column::initial(
                    nodedeck_ui_kit::ui_config::monitor::TABLE_TRAFFIC_WIDTH,
                ))
                .column(Column::exact(
                    nodedeck_ui_kit::ui_config::monitor::TABLE_ACTION_WIDTH,
                ))
                .max_scroll_height(ctx.content_rect().height() * components::REMOTE_TABLE_RATIO)
                .header(components::TABLE_ROW_HEIGHT, |mut row| {
                    for label in ["目标", "双向流量", "操作"] {
                        row.col(|ui| {
                            ui.strong(label);
                        });
                    }
                })
                .body(|body| {
                    body.rows(components::TABLE_ROW_HEIGHT, connections.len(), |mut row| {
                        let conn = &connections[row.index()];
                        let meta = &conn["metadata"];
                        let host = meta["host"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .or_else(|| meta["destinationIP"].as_str())
                            .unwrap_or("—");
                        row.col(|ui| {
                            ui.add(egui::Label::new(host).truncate()).on_hover_text(host);
                        });
                        row.col(|ui| {
                            let bytes = |key: &str| fmt_bytes(conn[key].as_u64().unwrap_or_default());
                            ui.add(
                                egui::Label::new(format!("↓{} ↑{}", bytes("download"), bytes("upload")))
                                    .truncate(),
                            );
                        });
                        row.col(|ui| {
                            if let Some(id) = conn["id"].as_str().filter(|id| !id.is_empty()) {
                                let key = format!("rclose:{}:{id}", info.node_id);
                                if action_btn(ui, t, "断开", app.is_busy(&key), ButtonStyle::Danger).clicked()
                                {
                                    disconnect = Some((id.to_owned(), key));
                                }
                            }
                        });
                    })
                });
            if app.remote_panel.show_rules {
                if let Some(rules) = data.pointer("/rules/rules").and_then(Value::as_array) {
                    ui.collapsing(format!("分流规则 · {}", rules.len()), |ui| {
                        for rule in rules {
                            let field = |key: &str| rule[key].as_str().unwrap_or_default();
                            ui.label(format!(
                                "{}  {} → {}",
                                field("type"),
                                field("payload"),
                                field("proxy")
                            ));
                        }
                    });
                }
            }
        },
    );
    if !open || close {
        app.close_remote_panel();
        app.toast("已关闭远端面板", "blue");
        return;
    }
    if app.demo_mode {
        if refresh {
            app.toast("演示连接列表已刷新", "green");
        }
        if let Some((id, _)) = disconnect {
            if let Some(rows) = app
                .remote_panel
                .data
                .as_mut()
                .and_then(|data| data.pointer_mut("/connections/connections"))
                .and_then(Value::as_array_mut)
            {
                rows.retain(|row| row["id"] != id);
            }
            app.toast("已断开演示连接", "green");
        }
        return;
    }
    if let Some((id, key)) = disconnect {
        let core = Arc::clone(&app.core);
        let node_id = info.node_id.clone();
        app.spawn_dedup(key.clone(), async move {
            let res = core
                .close_remote_panel_conn(&node_id, &id)
                .await
                .map_err(|e| e.error);
            AsyncEvent::ActionDone {
                key,
                ok_msg: Some("已断开远端连接".into()),
                res,
                refresh_tab: false,
            }
        });
    }
    if refresh {
        app.remote_panel.last_poll = None;
    }
    if (due || refresh) && !busy {
        app.remote_panel.last_poll = Some(Instant::now());
        let core = Arc::clone(&app.core);
        let node_id = info.node_id;
        let rules = app.remote_panel.show_rules;
        app.spawn_dedup("poll_remote_panel", async move {
            let res = core.poll_remote_panel(&node_id, rules).await.map_err(|e| e.error);
            AsyncEvent::RemotePanelPolled { node_id, res }
        });
    }
}
