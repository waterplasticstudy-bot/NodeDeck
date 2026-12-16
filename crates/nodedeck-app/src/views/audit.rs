//! 成员实时流量审计、60 秒连接表、持久账本与双机延迟透视。
use crate::state::{AsyncEvent, NavTab, NodeDeckApp};
use eframe::egui::{self, Color32, RichText, Ui};
use nodedeck_domain::audit_engine::{
    is_domestic_leak_domain, is_suspicious_location_domain, parse_conn_rows,
};
use nodedeck_domain::constants::AUDIT_RECENT_TTL_MS;
use nodedeck_domain::format::{annotate_host, fmt_bytes, fmt_rate};
use nodedeck_domain::node_pool::normalize_node_pool;
use nodedeck_ui_kit::egui_extras::{Column, TableBuilder};
use nodedeck_ui_kit::layout::{equal_height_grid, responsive_cols, split_row};
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::ui_config::{chart, components, layout, monitor, typography};
use nodedeck_ui_kit::widgets::{
    action_btn, card, card_with_min_h, empty_state_with_cta, notice_box_with_action, pill, progress_bar,
    section_header, ButtonStyle,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct MemberSummary {
    pub name: String,
    pub upload: u64,
    pub download: u64,
    pub connections: usize,
    pub sources: BTreeSet<String>,
}
impl MemberSummary {
    pub fn total(&self) -> u64 {
        self.upload.saturating_add(self.download)
    }
}
/// 账本提供累计流量，实时连接提供在线状态，尚未入账成员使用当前连接流量。
pub(crate) fn member_summaries(audit: &Value) -> Vec<MemberSummary> {
    let mut members: BTreeMap<String, MemberSummary> = BTreeMap::new();
    let ledger = audit
        .get("ledger")
        .and_then(|v| v.get("users"))
        .and_then(Value::as_object);
    if let Some(ledger) = ledger {
        for (name, value) in ledger {
            members.insert(
                name.clone(),
                MemberSummary {
                    name: name.clone(),
                    upload: value["monthUp"]
                        .as_u64()
                        .or_else(|| value["upload"].as_u64())
                        .unwrap_or_default(),
                    download: value["monthDown"]
                        .as_u64()
                        .or_else(|| value["download"].as_u64())
                        .unwrap_or_default(),
                    ..Default::default()
                },
            );
        }
    }
    if let Some(configured) = audit["configuredUsers"].as_array() {
        for name in configured.iter().filter_map(Value::as_str) {
            members.entry(name.into()).or_insert_with(|| MemberSummary {
                name: name.into(),
                ..Default::default()
            });
        }
    }
    for conn in parse_conn_rows(audit) {
        let name = if conn.user.is_empty() {
            "未标注".to_owned()
        } else {
            conn.user
        };
        let tracked = ledger.is_some_and(|items| items.contains_key(&name));
        let member = members.entry(name.clone()).or_insert_with(|| MemberSummary {
            name,
            ..Default::default()
        });
        member.connections += 1;
        if !conn.source_ip.is_empty() {
            member.sources.insert(conn.source_ip);
        }
        if !tracked {
            member.upload = member.upload.saturating_add(conn.upload);
            member.download = member.download.saturating_add(conn.download);
        }
    }
    members.into_values().collect()
}
pub(crate) fn member_color(t: &ThemeTokens, index: usize) -> Color32 {
    let palette = [t.accent, t.green, t.orange, t.purple, t.teal, t.red];
    palette[index % palette.len()]
}

pub fn render(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    let nid = app.active_node_id.clone();
    if nid.is_empty() {
        if empty_state_with_cta(
            ui,
            t,
            "尚未选择节点",
            "添加或选择托管服务器后查看成员流量。",
            "前往资产管理",
        )
        .clicked()
        {
            app.tab = NavTab::Assets;
        }
        return;
    }
    ui.horizontal_wrapped(|ui| {
        if action_btn(
            ui,
            t,
            "🔄 刷新审计",
            app.is_busy(&format!("audit:{nid}")),
            ButtonStyle::Primary,
        )
        .clicked()
        {
            app.refresh_current_tab();
        }
        for (label, key) in [
            ("⚙️ 开启 clash_api 审计", "cfg_audit"),
            ("📒 安装/开启持久账本", "ledger_install"),
        ] {
            if action_btn(ui, t, label, app.is_busy(key), ButtonStyle::Secondary).clicked() {
                if app.demo_mode {
                    app.toast("演示节点审计与持久账本已启用", "green");
                } else {
                    let core = Arc::clone(&app.core);
                    let node = nid.clone();
                    app.spawn_dedup(key, async move {
                        let res = if key == "cfg_audit" {
                            core.configure_audit(&node, true).await
                        } else {
                            core.manage_node_ledger(&node, "install", None, None).await
                        }
                        .map_err(|e| e.error);
                        AsyncEvent::ActionDone {
                            key: key.into(),
                            ok_msg: Some("节点审计配置已更新".into()),
                            res,
                            refresh_tab: true,
                        }
                    });
                }
            }
        }
        ui.add(egui::TextEdit::singleline(&mut app.audit_search).hint_text("筛选成员 / 域名 / IP..."));
    });
    ui.add_space(t.gap);
    let Some(aud) = app.audit_by_node.get(&nid).cloned() else {
        if notice_box_with_action(ui, t, "blue", "审计数据尚未就绪，请刷新或重试。").clicked()
        {
            app.refresh_current_tab();
        }
        return;
    };
    let up = aud["uploadTotal"].as_u64().unwrap_or_default();
    let down = aud["downloadTotal"].as_u64().unwrap_or_default();
    let active = app.audit_recent.iter().filter(|c| !c.ended).count();
    let seconds = std::time::Duration::from_millis(AUDIT_RECENT_TTL_MS).as_secs();
    let summaries = [
        (
            "全机实时速率",
            format!("↓ {}", fmt_rate(app.audit_rates.total_down_bps)),
            format!("↑ {}", fmt_rate(app.audit_rates.total_up_bps)),
        ),
        (
            "本周期审计累计",
            fmt_bytes(down.saturating_add(up)),
            format!("↓ {}  ↑ {}", fmt_bytes(down), fmt_bytes(up)),
        ),
        (
            "活跃连接",
            active.to_string(),
            format!("最近 {seconds} 秒留存 {} 条", app.audit_recent.len()),
        ),
    ];
    let cols = responsive_cols(
        ui.available_width(),
        layout::GRID_MIN_RING_CARD_W,
        summaries.len(),
        t.gap,
    );
    equal_height_grid(
        ui,
        "audit_totals",
        cols,
        t.gap,
        summaries.len(),
        |ui, i, min_h| {
            let (title, value, detail) = &summaries[i];
            card_with_min_h(ui, t, min_h, |ui| {
                ui.label(RichText::new(*title).size(typography::SMALL).color(t.muted));
                ui.label(RichText::new(value).size(typography::HERO_NUM).strong());
                ui.label(RichText::new(detail).size(typography::SMALL).color(t.text_2));
            });
        },
    );
    ui.add_space(t.gap);
    let keyword = app.audit_search.trim().to_lowercase();
    let members: Vec<_> = member_summaries(&aud)
        .into_iter()
        .filter(|m| keyword.is_empty() || m.name.to_lowercase().contains(&keyword))
        .collect();
    card(ui, t, |ui| {
        let month = aud["ledger"]["month"].as_str().unwrap_or("本月");
        section_header(
            ui,
            t,
            &format!("成员持久流量账本 · {month}"),
            "累计双向用量与当前在线连接",
        );
        ui.add_space(layout::SPACE_SM);
        let total = members
            .iter()
            .map(MemberSummary::total)
            .fold(0u64, u64::saturating_add)
            .max(1);
        let cols = responsive_cols(
            ui.available_width(),
            monitor::MEMBER_MIN_WIDTH,
            monitor::MEMBER_MAX_COLUMNS,
            t.gap,
        );
        equal_height_grid(
            ui,
            "audit_members",
            cols,
            t.gap,
            members.len(),
            |ui, index, min_h| {
                let member = &members[index];
                card_with_min_h(ui, t, min_h, |ui| {
                    split_row(
                        ui,
                        |ui| {
                            ui.label(RichText::new(&member.name).strong());
                        },
                        |ui| {
                            pill(
                                ui,
                                t,
                                &format!("{} 连接", member.connections),
                                if member.connections == 0 { "gray" } else { "green" },
                            );
                        },
                    );
                    ui.label(
                        RichText::new(fmt_bytes(member.total()))
                            .size(typography::HERO_NUM)
                            .strong(),
                    );
                    progress_bar(
                        ui,
                        t,
                        member.total() as f32 / total as f32,
                        member_color(t, index),
                    );
                    ui.label(
                        RichText::new(format!(
                            "↓ {}  ↑ {}",
                            fmt_bytes(member.download),
                            fmt_bytes(member.upload)
                        ))
                        .size(typography::SMALL)
                        .color(t.muted),
                    );
                });
            },
        );
        if members.is_empty() {
            ui.label(RichText::new("暂无匹配成员").color(t.muted));
        }
    });
    ui.add_space(t.gap);
    render_hop(ui, app, t);
    card(ui, t, |ui| {
        section_header(
            ui,
            t,
            &format!("实时与最近 {seconds} 秒连接明细"),
            "定位上报与国内绕流按语义标色，表头固定",
        );
        ui.add_space(layout::SPACE_SM);
        let rows: Vec<_> = app
            .audit_recent
            .iter()
            .filter(|c| {
                keyword.is_empty()
                    || format!("{} {} {} {}", c.user, c.host, c.source_ip, c.dest_ip)
                        .to_lowercase()
                        .contains(&keyword)
            })
            .cloned()
            .collect();
        if rows.is_empty() {
            ui.label(RichText::new("暂无活跃或近期连接记录").color(t.muted));
            return;
        }
        let max_height =
            (ui.ctx().content_rect().bottom() - ui.cursor().top() - t.gap).max(monitor::TABLE_MIN_HEIGHT);
        egui::ScrollArea::horizontal()
            .id_salt("audit_table_scroll")
            .show(ui, |ui| {
                ui.set_min_width(monitor::TABLE_MIN_WIDTH);
                TableBuilder::new(ui)
                    .striped(true)
                    .resizable(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::exact(monitor::TABLE_STATUS_WIDTH))
                    .column(Column::initial(monitor::TABLE_MEMBER_WIDTH))
                    .column(Column::remainder())
                    .column(Column::initial(monitor::TABLE_SOURCE_WIDTH))
                    .column(Column::initial(monitor::TABLE_TRAFFIC_WIDTH))
                    .column(Column::exact(monitor::TABLE_ACTION_WIDTH))
                    .max_scroll_height(max_height)
                    .header(components::TABLE_ROW_HEIGHT, |mut row| {
                        for name in ["状态", "成员", "目标", "来源", "流量", "操作"] {
                            row.col(|ui| {
                                ui.strong(name);
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(components::TABLE_ROW_HEIGHT, rows.len(), |mut row| {
                            let c = &rows[row.index()];
                            let target = if c.host.is_empty() { &c.dest_ip } else { &c.host };
                            row.col(|ui| {
                                pill(
                                    ui,
                                    t,
                                    if c.ended { "已结束" } else { "在线" },
                                    if c.ended { "gray" } else { "green" },
                                );
                            });
                            row.col(|ui| {
                                ui.add(
                                    egui::Label::new(if c.user.is_empty() { "未标注" } else { &c.user })
                                        .truncate(),
                                );
                            });
                            row.col(|ui| {
                                let color = if is_suspicious_location_domain(target) {
                                    t.red
                                } else if is_domestic_leak_domain(target) {
                                    t.orange
                                } else {
                                    t.text
                                };
                                let response = ui.add(
                                    egui::Label::new(
                                        RichText::new(format!("{target}:{}", c.port)).color(color),
                                    )
                                    .truncate(),
                                );
                                if let Some((label, _)) = annotate_host(target, c.port) {
                                    response.on_hover_text(label);
                                }
                            });
                            row.col(|ui| {
                                ui.add(egui::Label::new(&c.source_ip).truncate());
                            });
                            row.col(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "↓{} ↑{}",
                                        fmt_bytes(c.download),
                                        fmt_bytes(c.upload)
                                    ))
                                    .size(typography::SMALL),
                                );
                            });
                            row.col(|ui| {
                                if c.ended || c.id.is_empty() {
                                    ui.label("—");
                                    return;
                                }
                                let key = format!("close_c:{}", c.id);
                                if action_btn(ui, t, "断开", app.is_busy(&key), ButtonStyle::Danger).clicked()
                                {
                                    if app.demo_mode {
                                        if let Some(current) =
                                            app.audit_recent.iter_mut().find(|r| r.id == c.id)
                                        {
                                            current.ended = true;
                                        }
                                        app.toast("演示连接已断开", "green");
                                    } else {
                                        let core = Arc::clone(&app.core);
                                        let node = nid.clone();
                                        let id = c.id.clone();
                                        app.spawn_dedup(key.clone(), async move {
                                            let res =
                                                core.close_vps_conn(&node, &id).await.map_err(|e| e.error);
                                            AsyncEvent::ActionDone {
                                                key,
                                                ok_msg: Some("已断开连接".into()),
                                                res,
                                                refresh_tab: true,
                                            }
                                        });
                                    }
                                }
                            });
                        });
                    });
            });
    });
}

fn render_hop(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    let pool = normalize_node_pool(&app.config);
    if pool.len() < 2 {
        return;
    }
    card(ui, t, |ui| {
        section_header(
            ui,
            t,
            "双机链路 TCP 三次握手透视",
            "指定前置与落地节点，实测延迟和丢包率",
        );
        ui.add_space(layout::SPACE_SM);
        if app.hop_from_id.is_empty() {
            app.hop_from_id = pool
                .iter()
                .find(|n| n.node_role == "vps")
                .map(|n| n.id.clone())
                .unwrap_or_default();
        }
        if app.hop_to_id.is_empty() {
            app.hop_to_id = pool
                .iter()
                .find(|n| n.id != app.hop_from_id)
                .map(|n| n.id.clone())
                .unwrap_or_default();
        }
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("hop_from")
                .selected_text(
                    pool.iter()
                        .find(|n| n.id == app.hop_from_id)
                        .map(|n| n.name.as_str())
                        .unwrap_or("来源 VPS"),
                )
                .show_ui(ui, |ui| {
                    for n in pool.iter().filter(|n| n.node_role == "vps") {
                        ui.selectable_value(&mut app.hop_from_id, n.id.clone(), &n.name);
                    }
                });
            ui.label("→");
            egui::ComboBox::from_id_salt("hop_to")
                .selected_text(
                    pool.iter()
                        .find(|n| n.id == app.hop_to_id)
                        .map(|n| n.name.as_str())
                        .unwrap_or("目标节点"),
                )
                .show_ui(ui, |ui| {
                    for n in &pool {
                        ui.selectable_value(&mut app.hop_to_id, n.id.clone(), &n.name);
                    }
                });
            if action_btn(
                ui,
                t,
                "⚡ 探测双跳延迟",
                app.is_busy("hop_probe"),
                ButtonStyle::Primary,
            )
            .clicked()
            {
                if app.hop_from_id == app.hop_to_id {
                    app.toast("请选择两个不同节点", "orange");
                } else if app.demo_mode {
                    let samples = monitor::DEMO_HOP_SAMPLES_MS;
                    let average = samples.iter().sum::<f64>() / samples.len() as f64;
                    app.hop_result =
                        Some(serde_json::json!({"ok":true,"avgMs":average,"lossPct":0,"samplesMs":samples}));
                    app.toast("演示双跳探测已完成", "green");
                } else {
                    let core = Arc::clone(&app.core);
                    let from = app.hop_from_id.clone();
                    let to = app.hop_to_id.clone();
                    app.spawn_dedup("hop_probe", async move {
                        AsyncEvent::HopProbed(core.probe_hop_latency(&from, &to).await.map_err(|e| e.error))
                    });
                }
            }
            if let Some(result) = &app.hop_result {
                let average = result["avgMs"]
                    .as_f64()
                    .map(|v| format!("{v:.1} ms"))
                    .unwrap_or_else(|| "超时".into());
                let loss = result["lossPct"].as_f64().unwrap_or(chart::PERCENT_MAX as f64);
                pill(
                    ui,
                    t,
                    &format!("均值 {average} · 丢包 {loss:.0}%"),
                    if loss == 0.0 { "green" } else { "orange" },
                );
            }
        });
    });
    ui.add_space(t.gap);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn monthly_ledger_and_offline_members_use_the_remote_schema() {
        let data = serde_json::json!({"configuredUsers":["Alice","Bob"],
            "ledger":{"users":{"Alice":{"monthUp":10,"monthDown":20,"todayUp":1}}}});
        let members = member_summaries(&data);
        assert_eq!(members[0].total(), 30);
        assert_eq!(members[1].name, "Bob");
        assert_eq!(members[1].connections, 0);
    }

    #[test]
    fn member_totals_use_ledger_and_keep_untracked_connections() {
        let audit = serde_json::json!({"ledger":{"users":{"Alice":{"upload":100,"download":200}}},"connections":[
            {"id":"a","user":"Alice","sourceIP":"192.0.2.1","upload":7,"download":8},
            {"id":"b","user":"Bob","sourceIP":"192.0.2.2","upload":9,"download":10},
            {"id":"c","user":"Alice","sourceIP":"192.0.2.1","upload":7,"download":8}
        ]});
        let members = member_summaries(&audit);
        assert_eq!(members[0].total(), 300);
        assert_eq!(members[0].connections, 2);
        assert_eq!(members[0].sources.len(), 1);
        assert_eq!(members[1].total(), 19);
    }
}
