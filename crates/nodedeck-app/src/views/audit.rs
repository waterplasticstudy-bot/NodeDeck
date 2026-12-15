//! 成员实时流量审计、60 秒有界连接表、持久化账本与双机链路延迟透视

use crate::state::{AsyncEvent, NodeDeckApp};
use eframe::egui::{self, RichText, Ui};
use nodedeck_domain::audit_engine::{is_domestic_leak_domain, is_suspicious_location_domain};
use nodedeck_domain::format::{annotate_host, fmt_bytes, fmt_rate};
use nodedeck_domain::node_pool::normalize_node_pool;
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::widgets::{
    card, danger_btn, empty_state, notice_box, pill, primary_btn, secondary_btn, section_header,
    sub_panel,
};
use serde_json::Value;
use std::sync::Arc;

pub fn render(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    let nid = app.active_node_id.clone();
    if nid.is_empty() {
        empty_state(ui, t, "尚未选择节点", "请先选择托管服务器以查看流量与连接审计。");
        return;
    }

    ui.horizontal_wrapped(|ui| {
        if primary_btn(ui, t, "🔄 刷新审计").clicked() {
            app.refresh_current_tab();
        }
        if secondary_btn(ui, t, "⚙️ 开启 clash_api 审计").clicked() && !app.demo_mode {
            let core = Arc::clone(&app.core);
            let n1 = nid.clone();
            app.spawn_dedup("cfg_audit", async move {
                let res = core.configure_audit(&n1, true).await.map_err(|e| e.error);
                AsyncEvent::ActionDone { key: "cfg_audit".into(), ok_msg: Some("已开启节点 clash_api 实时审计".into()), res, refresh_tab: true }
            });
        }
        if secondary_btn(ui, t, "📒 安装/开启持久账本").clicked() && !app.demo_mode {
            let core = Arc::clone(&app.core);
            let n1 = nid.clone();
            app.spawn_dedup("ledger_install", async move {
                let res = core.manage_node_ledger(&n1, "install", None, None).await.map_err(|e| e.error);
                AsyncEvent::ActionDone { key: "ledger_install".into(), ok_msg: Some("已部署月度成员流量账本".into()), res, refresh_tab: true }
            });
        }
        ui.add(egui::TextEdit::singleline(&mut app.audit_search).hint_text("筛选成员 / 域名 / IP..."));
    });
    ui.add_space(t.gap);

    let Some(aud) = app.audit_by_node.get(&nid).cloned() else {
        notice_box(ui, t, "blue", "正在拉取实时连接与流量账本...");
        return;
    };

    // 总速率与累计流量横幅
    let up_tot = aud.get("uploadTotal").and_then(Value::as_u64).unwrap_or(0);
    let dn_tot = aud.get("downloadTotal").and_then(Value::as_u64).unwrap_or(0);
    ui.columns(3, |cols| {
        card(&mut cols[0], t, |ui| {
            ui.label(RichText::new("全机实时速率").size(12.0).color(t.muted));
            ui.label(RichText::new(format!("↓ {}   ↑ {}", fmt_rate(app.audit_rates.total_down_bps), fmt_rate(app.audit_rates.total_up_bps))).size(16.0).strong());
        });
        card(&mut cols[1], t, |ui| {
            ui.label(RichText::new("本周期审计累计").size(12.0).color(t.muted));
            ui.label(RichText::new(format!("↓ {}   ↑ {}", fmt_bytes(dn_tot), fmt_bytes(up_tot))).size(16.0).strong());
        });
        card(&mut cols[2], t, |ui| {
            let active_cnt = app.audit_recent.iter().filter(|c| !c.ended).count();
            ui.label(RichText::new("活跃 / 60秒留存连接").size(12.0).color(t.muted));
            ui.label(RichText::new(format!("{active_cnt} 活跃 / {} 留存", app.audit_recent.len())).size(16.0).strong());
        });
    });
    ui.add_space(t.gap);

    // 成员月度持久化账本
    if let Some(users_map) = aud.get("ledger").and_then(|l| l.get("users")).and_then(Value::as_object) {
        if !users_map.is_empty() {
            card(ui, t, |ui| {
                let month = aud.get("ledger").and_then(|l| l.get("month")).and_then(Value::as_str).unwrap_or("本月");
                section_header(ui, t, &format!("成员持久流量账本 ({month})"), "含每成员实时上下行速率与累计用量");
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for (uname, stat) in users_map {
                        let u_up = stat.get("upload").and_then(Value::as_u64).unwrap_or(0);
                        let u_dn = stat.get("download").and_then(Value::as_u64).unwrap_or(0);
                        let rate_str = app
                            .audit_rates
                            .users
                            .get(uname)
                            .map(|r| format!(" · ↓{}", fmt_rate(r.down_bps)))
                            .unwrap_or_default();
                        sub_panel(ui, t, |ui| {
                            ui.label(RichText::new(uname).strong().size(13.5));
                            ui.label(RichText::new(format!("总计 {} (↓{} ↑{}){rate_str}", fmt_bytes(u_up + u_dn), fmt_bytes(u_dn), fmt_bytes(u_up))).size(12.0).color(t.text_2));
                        });
                    }
                });
            });
            ui.add_space(t.gap);
        }
    }

    // 双机链路延迟透视器
    let pool = normalize_node_pool(&app.config);
    if pool.len() >= 2 {
        card(ui, t, |ui| {
            section_header(ui, t, "双机链路 TCP 三次握手透视", "从指定前置 VPS 向目标落地机实测三连握手延迟与丢包率");
            ui.add_space(6.0);
            if app.hop_to_id.is_empty() {
                app.hop_to_id = pool.iter().find(|n| n.id != app.hop_from_id).map(|n| n.id.clone()).unwrap_or_default();
            }
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("hop_from")
                    .selected_text(pool.iter().find(|n| n.id == app.hop_from_id).map(|n| n.name.as_str()).unwrap_or("来源 VPS"))
                    .show_ui(ui, |ui| {
                        for n in pool.iter().filter(|n| n.node_role == "vps") {
                            ui.selectable_value(&mut app.hop_from_id, n.id.clone(), &n.name);
                        }
                    });
                ui.label("→");
                egui::ComboBox::from_id_salt("hop_to")
                    .selected_text(pool.iter().find(|n| n.id == app.hop_to_id).map(|n| n.name.as_str()).unwrap_or("目标节点"))
                    .show_ui(ui, |ui| {
                        for n in &pool {
                            ui.selectable_value(&mut app.hop_to_id, n.id.clone(), &n.name);
                        }
                    });
                if primary_btn(ui, t, "⚡ 探测双跳延迟").clicked() {
                    if app.demo_mode {
                        app.hop_result = Some(serde_json::json!({ "ok": true, "avgMs": 62.4, "lossPct": 0.0, "samplesMs": [61.2, 62.8, 63.1] }));
                    } else {
                        let core = Arc::clone(&app.core);
                        let f = app.hop_from_id.clone();
                        let to = app.hop_to_id.clone();
                        app.spawn_dedup("hop_probe", async move {
                            AsyncEvent::HopProbed(core.probe_hop_latency(&f, &to).await.map_err(|e| e.error))
                        });
                    }
                }
                if let Some(hr) = &app.hop_result {
                    let avg = hr.get("avgMs").and_then(Value::as_f64).map(|m| format!("{m:.1} ms")).unwrap_or_else(|| "超时".into());
                    let loss = hr.get("lossPct").and_then(Value::as_f64).unwrap_or(100.0);
                    pill(ui, t, &format!("均值 {avg} · 丢包 {loss:.0}%"), if loss == 0.0 { "green" } else { "orange" });
                }
            });
        });
        ui.add_space(t.gap);
    }

    // 实时与最近 60 秒连接表
    card(ui, t, |ui| {
        section_header(ui, t, "实时与最近 60 秒连接明细", "自动标红定位上报域与国内域名绕流");
        ui.add_space(6.0);
        let kw = app.audit_search.trim().to_ascii_lowercase();
        let rows: Vec<_> = app
            .audit_recent
            .iter()
            .filter(|c| kw.is_empty() || format!("{} {} {} {}", c.user, c.host, c.source_ip, c.dest_ip).to_ascii_lowercase().contains(&kw))
            .take(80)
            .cloned()
            .collect();
        if rows.is_empty() {
            ui.label(RichText::new("暂无活跃或近期连接记录").color(t.muted));
            return;
        }
        for c in rows {
            ui.horizontal_wrapped(|ui| {
                pill(ui, t, if c.ended { "已结束" } else { "在线" }, if c.ended { "gray" } else { "green" });
                ui.label(RichText::new(if c.user.is_empty() { "未标注" } else { &c.user }).strong());
                let target_host = if !c.host.is_empty() { &c.host } else { &c.dest_ip };
                ui.label(format!("{target_host}:{}", c.port));
                if let Some((tag, tone)) = annotate_host(target_host, c.port) {
                    pill(ui, t, tag, tone);
                }
                if is_suspicious_location_domain(target_host) {
                    pill(ui, t, "⚠️ 定位上报", "red");
                } else if is_domestic_leak_domain(target_host) {
                    pill(ui, t, "国内绕流", "orange");
                }
                ui.label(RichText::new(format!("↓{} ↑{} · 来源 {}", fmt_bytes(c.download), fmt_bytes(c.upload), c.source_ip)).size(11.5).color(t.muted));
                if !c.ended && !c.id.is_empty() && !app.demo_mode {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if danger_btn(ui, t, "断开").clicked() {
                            let core = Arc::clone(&app.core);
                            let n1 = nid.clone();
                            let cid = c.id.clone();
                            app.spawn_dedup(format!("close_c:{cid}"), async move {
                                let res = core.close_vps_conn(&n1, &cid).await.map_err(|e| e.error);
                                AsyncEvent::ActionDone { key: format!("close_c:{cid}"), ok_msg: Some("已断开连接".into()), res, refresh_tab: true }
                            });
                        }
                    });
                }
            });
            ui.separator();
        }
    });
}
