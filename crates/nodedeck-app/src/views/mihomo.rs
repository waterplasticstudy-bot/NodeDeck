//! 本机 Mihomo / Clash Meta API DIY 控制面板（模式切换、AI 并发探针、策略组切节点测速、连接与规则）

use crate::state::{AsyncEvent, NodeDeckApp};
use eframe::egui::{self, RichText, Ui};
use nodedeck_domain::constants::{MIHOMO_DELAY_GOOD_MS, MIHOMO_DELAY_WARN_MS, PROBE_GOOD_MS, PROBE_WARN_MS};
use nodedeck_domain::format::fmt_bytes;
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::widgets::{
    card, danger_btn, notice_box, pill, primary_btn, secondary_btn, section_header, sub_panel,
};
use serde_json::Value;
use std::sync::Arc;

pub fn render(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    ui.horizontal_wrapped(|ui| {
        if primary_btn(ui, t, "🔄 刷新 Mihomo").clicked() {
            app.refresh_current_tab();
        }
        if secondary_btn(ui, t, "🌐 AI 连通性并发测速").clicked() {
            if app.demo_mode {
                app.mihomo_probes = Some(serde_json::json!({
                    "probes": [
                        { "name": "Gemini API", "ok": true, "ms": 218 },
                        { "name": "Claude", "ok": true, "ms": 264 },
                        { "name": "ChatGPT", "ok": true, "ms": 241 },
                        { "name": "Cloudflare", "ok": true, "ms": 92 },
                        { "name": "Google 204", "ok": true, "ms": 146 }
                    ]
                }));
            } else {
                let core = Arc::clone(&app.core);
                app.spawn_dedup("probe_conn", async move {
                    AsyncEvent::ConnectivityProbed(core.probe_connectivity().await)
                });
            }
        }
        ui.separator();
        for (idx, lbl) in [(0, "策略组"), (1, "活动连接"), (2, "分流规则")] {
            let b = if app.mihomo_subtab == idx { primary_btn(ui, t, lbl) } else { secondary_btn(ui, t, lbl) };
            if b.clicked() {
                app.mihomo_subtab = idx;
                if idx == 2 && app.mihomo_rules.is_empty() && !app.demo_mode {
                    let core = Arc::clone(&app.core);
                    app.spawn_dedup("mihomo_rules", async move {
                        AsyncEvent::MihomoRulesLoaded(core.get_mihomo_rules().await.map_err(|e| e.error))
                    });
                }
            }
        }
        ui.add(egui::TextEdit::singleline(&mut app.mihomo_search).hint_text("筛选节点 / 域名 / 规则..."));
    });
    ui.add_space(t.gap);

    let Some(st) = app.mihomo_status.clone() else {
        notice_box(ui, t, "blue", "正在连接本机 Mihomo API...");
        return;
    };
    let online = st.get("online").and_then(Value::as_bool).unwrap_or(false);
    if !online {
        notice_box(ui, t, "orange", &format!("本机 Mihomo / Clash API 未连接（当前地址：{}）。可在「系统设置」核对端口与 Secret。", app.config.mihomo_api_url));
        return;
    }

    // 顶栏状态与模式切换
    let cur_mode = st.get("mode").and_then(Value::as_str).unwrap_or("rule");
    let ver = st.get("version").and_then(Value::as_str).unwrap_or("Mihomo");
    let up = st.get("uploadTotal").and_then(Value::as_u64).unwrap_or(0);
    let dn = st.get("downloadTotal").and_then(Value::as_u64).unwrap_or(0);
    card(ui, t, |ui| {
        ui.horizontal_wrapped(|ui| {
            pill(ui, t, &format!("● 在线 · {ver}"), "green");
            ui.label(RichText::new(format!("↓ {}  ↑ {}", fmt_bytes(dn), fmt_bytes(up))).size(12.5).color(t.text_2));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (m, lbl) in [("direct", "直连 Direct"), ("global", "全局 Global"), ("rule", "规则 Rule")] {
                    let b = if cur_mode.eq_ignore_ascii_case(m) { primary_btn(ui, t, lbl) } else { secondary_btn(ui, t, lbl) };
                    if b.clicked() && !app.demo_mode {
                        let core = Arc::clone(&app.core);
                        let m_s = m.to_string();
                        app.spawn_dedup("set_mode", async move {
                            let res = core.set_mihomo_mode(&m_s).await.map_err(|e| e.error);
                            AsyncEvent::ActionDone { key: "set_mode".into(), ok_msg: Some(format!("代理模式已切换为 {m_s}")), res, refresh_tab: true }
                        });
                    }
                }
            });
        });
    });

    // AI 连通性探针结果条
    if let Some(pr) = &app.mihomo_probes {
        if let Some(arr) = pr.get("probes").and_then(Value::as_array) {
            ui.add_space(t.gap);
            card(ui, t, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("外网 / AI 实测连通性：").strong());
                    for p in arr {
                        let name = p.get("name").and_then(Value::as_str).unwrap_or("");
                        let ok = p.get("ok").and_then(Value::as_bool).unwrap_or(false);
                        let ms = p.get("ms").and_then(Value::as_u64).unwrap_or(0);
                        let tone = if !ok { "red" } else if ms <= PROBE_GOOD_MS { "green" } else if ms <= PROBE_WARN_MS { "orange" } else { "red" };
                        let txt = if ok { format!("{name} {ms}ms") } else { format!("{name} 失败") };
                        pill(ui, t, &txt, tone);
                    }
                });
            });
        }
    }
    ui.add_space(t.gap);

    let kw = app.mihomo_search.trim().to_ascii_lowercase();
    match app.mihomo_subtab {
        0 => {
            if let Some(groups) = st.get("groups").and_then(Value::as_array) {
                for g in groups {
                    let gname = g.get("name").and_then(Value::as_str).unwrap_or("");
                    let gtype = g.get("type").and_then(Value::as_str).unwrap_or("Selector");
                    let now = g.get("now").and_then(Value::as_str).unwrap_or("");
                    card(ui, t, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(gname).strong().size(14.5));
                            pill(ui, t, gtype, "gray");
                            pill(ui, t, &format!("当前：{now}"), "blue");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if secondary_btn(ui, t, "⚡ 整组测速").clicked() && !app.demo_mode {
                                    let core = Arc::clone(&app.core);
                                    let gn = gname.to_string();
                                    let url = app.mihomo_test_url.clone();
                                    app.spawn_dedup(format!("gdelay:{gn}"), async move {
                                        let res = core.test_mihomo_group_delay(&gn, Some(&url), Some(5000)).await.map_err(|e| e.error);
                                        AsyncEvent::ActionDone { key: format!("gdelay:{gn}"), ok_msg: Some(format!("{gn} 测速完成")), res, refresh_tab: true }
                                    });
                                }
                            });
                        });
                        ui.add_space(6.0);
                        if let Some(nodes) = g.get("all").and_then(Value::as_array) {
                            ui.horizontal_wrapped(|ui| {
                                for n in nodes.iter().take(48) {
                                    let nname = n.get("name").and_then(Value::as_str).unwrap_or("");
                                    if !kw.is_empty() && !nname.to_ascii_lowercase().contains(&kw) {
                                        continue;
                                    }
                                    let delay = n.get("delay").and_then(Value::as_u64).unwrap_or(0);
                                    let delay_txt = if delay > 0 { format!(" {delay}ms") } else { String::new() };
                                    let selected = nname == now;
                                    let label = format!("{nname}{delay_txt}");
                                    let tone = if delay == 0 { "gray" } else if delay <= MIHOMO_DELAY_GOOD_MS { "green" } else if delay <= MIHOMO_DELAY_WARN_MS { "orange" } else { "red" };
                                    let resp = if selected { primary_btn(ui, t, &label) } else { secondary_btn(ui, t, &label) };
                                    if delay > 0 && !selected {
                                        let _ = tone;
                                    }
                                    if resp.clicked() && !selected && gtype == "Selector" {
                                        if app.demo_mode {
                                            app.toast(format!("Demo：{gname} -> {nname}"), "green");
                                        } else {
                                            let core = Arc::clone(&app.core);
                                            let gn = gname.to_string();
                                            let nn = nname.to_string();
                                            app.spawn_dedup(format!("sel:{gn}"), async move {
                                                let res = core.select_mihomo_node(&gn, &nn).await.map_err(|e| e.error);
                                                AsyncEvent::ActionDone { key: format!("sel:{gn}"), ok_msg: Some(format!("已切换 {gn} -> {nn}")), res, refresh_tab: true }
                                            });
                                        }
                                    }
                                }
                            });
                        }
                    });
                    ui.add_space(6.0);
                }
            }
        }
        1 => {
            card(ui, t, |ui| {
                section_header(ui, t, "本机活动连接", "支持实时搜索与单条断连");
                ui.add_space(6.0);
                if let Some(conns) = st.get("connections").and_then(Value::as_array) {
                    for c in conns.iter().take(100) {
                        let proc_name = c.get("process").and_then(Value::as_str).unwrap_or("--");
                        let host = c.get("host").and_then(Value::as_str).unwrap_or("--");
                        let rule = c.get("rule").and_then(Value::as_str).unwrap_or("");
                        let cid = c.get("id").and_then(Value::as_str).unwrap_or("");
                        let dn = c.get("download").and_then(Value::as_u64).unwrap_or(0);
                        let up = c.get("upload").and_then(Value::as_u64).unwrap_or(0);
                        if !kw.is_empty() && !format!("{proc_name} {host} {rule}").to_ascii_lowercase().contains(&kw) {
                            continue;
                        }
                        sub_panel(ui, t, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                pill(ui, t, proc_name, "blue");
                                ui.label(RichText::new(host).strong());
                                pill(ui, t, rule, "gray");
                                ui.label(RichText::new(format!("↓{} ↑{}", fmt_bytes(dn), fmt_bytes(up))).size(12.0).color(t.muted));
                                if !cid.is_empty() && !app.demo_mode {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if danger_btn(ui, t, "断开").clicked() {
                                            let core = Arc::clone(&app.core);
                                            let id_s = cid.to_string();
                                            app.spawn_dedup(format!("mclose:{id_s}"), async move {
                                                let res = core.close_mihomo_conn(&id_s).await.map_err(|e| e.error);
                                                AsyncEvent::ActionDone { key: format!("mclose:{id_s}"), ok_msg: Some("已断开连接".into()), res, refresh_tab: true }
                                            });
                                        }
                                    });
                                }
                            });
                        });
                        ui.add_space(3.0);
                    }
                }
            });
        }
        _ => {
            card(ui, t, |ui| {
                section_header(ui, t, "生效分流规则", "按关键词快速过滤当前 Mihomo 路由规则");
                ui.add_space(6.0);
                for r in app.mihomo_rules.iter().filter(|r| kw.is_empty() || r.to_ascii_lowercase().contains(&kw)).take(200) {
                    ui.label(RichText::new(r).monospace().size(12.0));
                }
            });
        }
    }
}
