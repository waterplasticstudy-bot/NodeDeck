//! Mihomo DIY 工作台：响应式节点卡片、异步测速、连接与规则表。
use crate::state::{AsyncEvent, NodeDeckApp};
use eframe::egui::{self, RichText, Ui};
use nodedeck_domain::constants::{CONNECTIVITY_PROBES, PROBE_GOOD_MS, PROBE_WARN_MS};
use nodedeck_domain::format::fmt_bytes;
use nodedeck_ui_kit::egui_extras::{Column, TableBuilder};
use nodedeck_ui_kit::layout::{equal_height_grid, responsive_cols, split_row};
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::ui_config::{components, layout, mihomo as cfg, typography};
use nodedeck_ui_kit::widgets::{
    action_btn, card, empty_state_with_cta, inline_segments, notice_box_with_action, pill, secondary_btn,
    section_header, selectable_tile, ButtonStyle,
};
use serde_json::{json, Value};
use std::sync::Arc;

pub fn render(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    toolbar(ui, app, t);
    if app.mihomo_status.is_none() && app.is_busy("mihomo_status") {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("正在读取本机 Mihomo…");
        });
        return;
    }
    let Some(status) = app.mihomo_status.clone() else {
        if empty_state_with_cta(
            ui,
            t,
            "等待本机 Mihomo",
            "读取本机代理控制端口后显示策略组与连接。",
            "连接并刷新",
        )
        .clicked()
        {
            app.refresh_current_tab();
        }
        return;
    };
    if !status
        .get("connected")
        .or_else(|| status.get("online"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        let error = status
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("请在系统设置核对本机控制端口和 Secret");
        if notice_box_with_action(ui, t, "orange", error).clicked() {
            app.refresh_current_tab();
        }
        return;
    }
    card(ui, t, |ui| {
        split_row(
            ui,
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    pill(ui, t, &format!("● 在线 · {}", text(&status, "version")), "green");
                    ui.label(
                        RichText::new(format!(
                            "↓ {}  ↑ {}",
                            fmt_bytes(number(&status, "downloadTotal")),
                            fmt_bytes(number(&status, "uploadTotal"))
                        ))
                        .size(typography::SMALL)
                        .color(t.text_2),
                    );
                });
            },
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (mode, label) in [("rule", "规则"), ("global", "全局"), ("direct", "直连")] {
                        let style = if text(&status, "mode").eq_ignore_ascii_case(mode) {
                            ButtonStyle::PillPrimary
                        } else {
                            ButtonStyle::PillSecondary
                        };
                        if action_btn(ui, t, label, app.is_busy("set_mode"), style).clicked() {
                            set_mode(app, mode);
                        }
                    }
                });
            },
        );
    });
    if let Some(probes) = app.mihomo_probes.clone() {
        if let Some(items) = probes
            .get("results")
            .or_else(|| probes.get("probes"))
            .and_then(Value::as_array)
        {
            ui.add_space(t.gap);
            card(ui, t, |ui| {
                section_header(ui, t, "外网与 AI 连通性", "通过当前代理链路并发探测");
                ui.horizontal_wrapped(|ui| {
                    for item in items {
                        let delay = number(item, "ms");
                        let ok = item["ok"].as_bool().unwrap_or(false);
                        let tone = if !ok {
                            "red"
                        } else if delay <= PROBE_GOOD_MS {
                            "green"
                        } else if delay <= PROBE_WARN_MS {
                            "orange"
                        } else {
                            "red"
                        };
                        let value = if ok {
                            format!("{delay} ms")
                        } else {
                            text(item, "error").to_owned()
                        };
                        pill(ui, t, &format!("{} · {value}", text(item, "name")), tone);
                    }
                });
            });
        }
    }
    ui.add_space(t.gap);
    match app.mihomo_subtab {
        0 => groups(ui, app, t, &status),
        1 => connections(ui, app, t, &status),
        _ => rules(ui, app, t),
    }
}

fn toolbar(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    ui.horizontal_wrapped(|ui| {
        if action_btn(ui, t, "🔄 刷新 Mihomo", app.is_busy("mihomo_status"), ButtonStyle::Primary).clicked() {
            if app.mihomo_subtab == 1 && app.mihomo_conn_paused {
                app.toast("连接刷新已暂停，请先恢复刷新", "orange");
                return;
            }
            app.refresh_current_tab();
            if app.mihomo_subtab == 2 { load_rules(app); }
            if app.demo_mode { app.toast("已刷新 Mihomo 演示数据", "green"); }
        }
        if action_btn(ui, t, "🌐 AI 并发测速", app.is_busy("probe_conn"), ButtonStyle::Secondary).clicked() {
            if app.demo_mode {
                app.mihomo_probes = Some(json!({"results": CONNECTIVITY_PROBES.iter().zip(cfg::DEMO_PROBE_DELAYS_MS).map(|((_, name, _), delay)| json!({"name":name, "ok":true, "ms":delay})).collect::<Vec<_>>()}));
                app.toast("演示 AI 并发测速完成", "green");
            } else {
                let core = Arc::clone(&app.core);
                app.spawn_dedup("probe_conn", async move { AsyncEvent::ConnectivityProbed(core.probe_connectivity().await) });
            }
        }
        if inline_segments(ui, t, "mihomo_tabs", &["策略组", "活动连接", "分流规则"], &mut app.mihomo_subtab) && app.mihomo_subtab == 2 && app.mihomo_rules.is_empty() {
            load_rules(app);
        }
    });
    ui.add_space(layout::SPACE_SM);
    ui.horizontal_wrapped(|ui| {
        if app.mihomo_subtab == 0 {
            egui::ComboBox::from_id_salt("mihomo_sort")
                .selected_text(["默认排序", "延迟升序", "名称"][app.mihomo_sort.min(2)])
                .show_ui(ui, |ui| {
                    for (idx, label) in ["默认排序", "延迟升序", "名称"].iter().enumerate() {
                        ui.selectable_value(&mut app.mihomo_sort, idx, *label);
                    }
                });
            ui.checkbox(&mut app.mihomo_hide_timeout, "隐藏超时节点");
            inline_segments(
                ui,
                t,
                "mihomo_density",
                &["标准", "紧凑", "宽松"],
                &mut app.mihomo_density,
            );
        }
        if app.mihomo_subtab == 1 {
            let label = if app.mihomo_conn_paused {
                "▶️ 恢复刷新"
            } else {
                "⏸️ 暂停刷新"
            };
            if secondary_btn(ui, t, label).clicked() {
                app.mihomo_conn_paused = !app.mihomo_conn_paused;
                if !app.mihomo_conn_paused {
                    app.refresh_current_tab();
                }
                app.toast(
                    if app.mihomo_conn_paused {
                        "连接列表已暂停刷新"
                    } else {
                        "连接列表已恢复刷新"
                    },
                    "blue",
                );
            }
            egui::ComboBox::from_id_salt("mihomo_conn_sort")
                .selected_text(["默认排序", "总流量", "域名"][app.mihomo_conn_sort.min(2)])
                .show_ui(ui, |ui| {
                    for (idx, label) in ["默认排序", "总流量", "域名"].iter().enumerate() {
                        ui.selectable_value(&mut app.mihomo_conn_sort, idx, *label);
                    }
                });
        }
        ui.add(
            egui::TextEdit::singleline(&mut app.mihomo_search)
                .hint_text("搜索节点 / 域名 / 规则")
                .desired_width(cfg::SEARCH_WIDTH),
        );
    });
    if app.mihomo_subtab == 0 {
        ui.horizontal_wrapped(|ui| {
            ui.label("测速 URL");
            ui.add(egui::TextEdit::singleline(&mut app.mihomo_test_url).desired_width(cfg::TEST_URL_WIDTH));
            ui.label("超时");
            ui.add(
                egui::DragValue::new(&mut app.mihomo_timeout_ms)
                    .suffix(" ms")
                    .range(components::MIHOMO_DELAY_MIN_MS..=components::MIHOMO_DELAY_MAX_MS),
            );
        });
    }
    ui.add_space(t.gap);
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}
fn number(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or_default()
}

fn group_nodes(group: &Value) -> &[Value] {
    group
        .get("nodes")
        .or_else(|| group.get("all"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn is_control(node: &Value) -> bool {
    matches!(text(node, "name"), "DIRECT" | "REJECT" | "REJECT-DROP")
        || matches!(
            text(node, "type"),
            "Direct" | "Reject" | "Selector" | "URLTest" | "Fallback" | "LoadBalance"
        )
}

fn filtered_nodes<'a>(group: &'a Value, keyword: &str, sort: usize, hide_timeout: bool) -> Vec<&'a Value> {
    let keyword = keyword.trim().to_lowercase();
    let mut nodes: Vec<_> = group_nodes(group)
        .iter()
        .filter(|node| {
            let matches = keyword.is_empty()
                || format!("{} {}", text(node, "name"), text(node, "type"))
                    .to_lowercase()
                    .contains(&keyword);
            matches
                && (!hide_timeout
                    || number(node, "delay") > 0
                    || text(node, "name") == text(group, "now")
                    || is_control(node))
        })
        .collect();
    match sort {
        1 => nodes.sort_by_key(|node| {
            let delay = number(node, "delay");
            if delay == 0 {
                u64::MAX
            } else {
                delay
            }
        }),
        2 => nodes.sort_by_cached_key(|node| text(node, "name").to_lowercase()),
        _ => {}
    }
    nodes
}

fn groups(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens, status: &Value) {
    let Some(groups) = status.get("groups").and_then(Value::as_array) else {
        return;
    };
    for group in groups {
        let name = text(group, "name");
        let current = text(group, "now");
        card(ui, t, |ui| {
            split_row(
                ui,
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(name).size(typography::CARD_TITLE).strong());
                        pill(
                            ui,
                            t,
                            &format!("{} · {}", text(group, "type"), group_nodes(group).len()),
                            "gray",
                        );
                        pill(ui, t, &format!("当前 · {current}"), "blue");
                    });
                },
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if action_btn(
                            ui,
                            t,
                            "测当前",
                            app.is_busy(&format!("delay:{current}")),
                            ButtonStyle::PillSecondary,
                        )
                        .clicked()
                        {
                            test_delay(app, name, Some(current));
                        }
                        if action_btn(
                            ui,
                            t,
                            "⚡ 整组测速",
                            app.is_busy(&format!("gdelay:{name}")),
                            ButtonStyle::PillSecondary,
                        )
                        .clicked()
                        {
                            test_delay(app, name, None);
                        }
                    });
                },
            );
            ui.add_space(layout::SPACE_SM);
            let nodes = filtered_nodes(
                group,
                &app.mihomo_search,
                app.mihomo_sort,
                app.mihomo_hide_timeout,
            );
            if nodes.is_empty()
                && empty_state_with_cta(
                    ui,
                    t,
                    "没有匹配节点",
                    "调整关键词或取消隐藏超时节点。",
                    "清除筛选",
                )
                .clicked()
            {
                app.mihomo_search.clear();
                app.mihomo_hide_timeout = false;
            }
            let width = layout::GRID_MIN_MIHOMO_NODE_W
                * cfg::NODE_WIDTH_RATIOS[app.mihomo_density.min(cfg::NODE_WIDTH_RATIOS.len() - 1)];
            let columns = responsive_cols(ui.available_width(), width, cfg::MAX_NODE_COLS, t.gap);
            equal_height_grid(
                ui,
                ("mihomo_nodes", name),
                columns,
                t.gap,
                nodes.len(),
                |ui, idx, min_h| {
                    let node = nodes[idx];
                    let node_name = text(node, "name");
                    let selected = node_name == current;
                    let delay = number(node, "delay");
                    let response = selectable_tile(ui, t, min_h, selected, |ui| {
                        ui.add(
                            egui::Label::new(RichText::new(node_name).strong().size(typography::BODY)).wrap(),
                        );
                        ui.horizontal_wrapped(|ui| {
                            let (label, tone) = if is_control(node) && delay == 0 {
                                (text(node, "type").to_owned(), "gray")
                            } else if delay == 0 {
                                ("超时 / 未测速".into(), "red")
                            } else {
                                (format!("{delay} ms"), crate::app::latency_tone(delay))
                            };
                            pill(ui, t, &label, tone);
                            if selected {
                                pill(ui, t, "● 当前", "blue");
                            }
                            if app.is_busy(&format!("delay:{node_name}"))
                                || app.is_busy(&format!("sel:{name}"))
                            {
                                ui.spinner();
                            }
                        });
                    })
                    .on_hover_text("单击切换 · 右键测速");
                    response.context_menu(|ui| {
                        if action_btn(
                            ui,
                            t,
                            "⚡ 测试此节点",
                            app.is_busy(&format!("delay:{node_name}")),
                            ButtonStyle::Secondary,
                        )
                        .clicked()
                        {
                            test_delay(app, name, Some(node_name));
                            ui.close();
                        }
                    });
                    if response.clicked() && !selected && !app.is_busy(&format!("sel:{name}")) {
                        if text(group, "type") == "Selector" {
                            select_node(app, name, node_name);
                        } else {
                            app.toast("该策略组由内核自动选择节点，可使用右键测试延迟", "blue");
                        }
                    }
                },
            );
        });
        ui.add_space(t.gap);
    }
}

fn set_mode(app: &mut NodeDeckApp, mode: &str) {
    if app.demo_mode {
        if let Some(status) = &mut app.mihomo_status {
            status["mode"] = json!(mode);
        }
        app.toast(format!("演示代理模式已切换为 {mode}"), "green");
    } else {
        let core = Arc::clone(&app.core);
        let mode = mode.to_owned();
        app.spawn_dedup("set_mode", async move {
            let res = core.set_mihomo_mode(&mode).await.map_err(|e| e.error);
            AsyncEvent::ActionDone {
                key: "set_mode".into(),
                ok_msg: Some(format!("代理模式已切换为 {mode}")),
                res,
                refresh_tab: true,
            }
        });
    }
}

fn select_node(app: &mut NodeDeckApp, group: &str, node: &str) {
    if app.demo_mode {
        if let Some(groups) = app
            .mihomo_status
            .as_mut()
            .and_then(|v| v.get_mut("groups"))
            .and_then(Value::as_array_mut)
        {
            for item in groups {
                if text(item, "name") == group {
                    item["now"] = json!(node);
                }
            }
        }
        app.toast(format!("演示已切换 {group} → {node}"), "green");
    } else {
        let core = Arc::clone(&app.core);
        let group = group.to_owned();
        let node = node.to_owned();
        app.spawn_dedup(format!("sel:{group}"), async move {
            let res = core.select_mihomo_node(&group, &node).await.map_err(|e| e.error);
            AsyncEvent::ActionDone {
                key: format!("sel:{group}"),
                ok_msg: Some(format!("已切换 {group} → {node}")),
                res,
                refresh_tab: true,
            }
        });
    }
}

fn test_delay(app: &mut NodeDeckApp, group: &str, node: Option<&str>) {
    if app.demo_mode {
        if let Some(groups) = app
            .mihomo_status
            .as_mut()
            .and_then(|v| v.get_mut("groups"))
            .and_then(Value::as_array_mut)
        {
            for item in groups {
                if text(item, "name") != group {
                    continue;
                }
                let key = if item.get("nodes").is_some() {
                    "nodes"
                } else {
                    "all"
                };
                if let Some(nodes) = item.get_mut(key).and_then(Value::as_array_mut) {
                    for value in nodes {
                        let name = text(value, "name");
                        if node.is_some_and(|selected| selected != name) || is_control(value) {
                            continue;
                        }
                        let seed = name.bytes().fold(0u64, |sum, b| sum.wrapping_add(b as u64));
                        let prior = number(value, "delay");
                        let delay = cfg::DEMO_DELAY_BASE_MS + (seed + prior) % cfg::DEMO_DELAY_SPREAD_MS;
                        value["delay"] = json!(delay);
                    }
                }
            }
        }
        app.toast(format!("演示测速完成 · {}", node.unwrap_or(group)), "green");
        return;
    }
    let core = Arc::clone(&app.core);
    let group = group.to_owned();
    let node = node.map(str::to_owned);
    let url = app.mihomo_test_url.clone();
    let timeout = app.mihomo_timeout_ms;
    let key = node
        .as_ref()
        .map_or_else(|| format!("gdelay:{group}"), |node| format!("delay:{node}"));
    app.spawn_dedup(key.clone(), async move {
        let res = if let Some(node) = node {
            core.test_mihomo_delay(&node, Some(&url), Some(timeout)).await
        } else {
            core.test_mihomo_group_delay(&group, Some(&url), Some(timeout))
                .await
        }
        .map_err(|e| e.error);
        AsyncEvent::ActionDone {
            key,
            ok_msg: Some("节点测速完成".into()),
            res,
            refresh_tab: true,
        }
    });
}

fn filtered_connections<'a>(status: &'a Value, keyword: &str, sort: usize) -> Vec<&'a Value> {
    let keyword = keyword.trim().to_lowercase();
    let mut values: Vec<_> = status
        .get("connections")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|item| {
            keyword.is_empty()
                || format!(
                    "{} {} {} {}",
                    text(item, "host"),
                    text(item, "process"),
                    text(item, "rule"),
                    text(item, "rulePayload")
                )
                .to_lowercase()
                .contains(&keyword)
        })
        .collect();
    match sort {
        1 => values
            .sort_by_key(|v| std::cmp::Reverse(number(v, "download").saturating_add(number(v, "upload")))),
        2 => values.sort_by_cached_key(|v| text(v, "host").to_lowercase()),
        _ => {}
    }
    values
}

fn table_height(ui: &Ui) -> f32 {
    (ui.ctx().content_rect().height() - cfg::TABLE_VIEWPORT_RESERVED).max(cfg::TABLE_MIN_HEIGHT)
}

fn connections(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens, status: &Value) {
    card(ui, t, |ui| {
        section_header(
            ui,
            t,
            "本机活动连接",
            if app.mihomo_conn_paused {
                "已暂停自动刷新，可继续搜索和排序"
            } else {
                "固定表头 · 可横向滚动查看完整链路"
            },
        );
        let values = filtered_connections(status, &app.mihomo_search, app.mihomo_conn_sort);
        let height = table_height(ui);
        egui::ScrollArea::horizontal()
            .id_salt("mihomo_connection_scroll")
            .show(ui, |ui| {
                TableBuilder::new(ui)
                    .striped(true)
                    .resizable(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .columns(
                        Column::initial(cfg::CONNECTION_COL_WIDTHS[0])
                            .at_least(cfg::CONNECTION_COL_WIDTHS[0]),
                        1,
                    )
                    .column(
                        Column::initial(cfg::CONNECTION_COL_WIDTHS[1])
                            .at_least(cfg::CONNECTION_COL_WIDTHS[1]),
                    )
                    .column(
                        Column::initial(cfg::CONNECTION_COL_WIDTHS[2])
                            .at_least(cfg::CONNECTION_COL_WIDTHS[2]),
                    )
                    .column(
                        Column::initial(cfg::CONNECTION_COL_WIDTHS[3])
                            .at_least(cfg::CONNECTION_COL_WIDTHS[3]),
                    )
                    .column(
                        Column::initial(cfg::CONNECTION_COL_WIDTHS[4])
                            .at_least(cfg::CONNECTION_COL_WIDTHS[4]),
                    )
                    .column(Column::exact(cfg::CONNECTION_COL_WIDTHS[5]))
                    .max_scroll_height(height)
                    .header(components::TABLE_ROW_HEIGHT, |mut header| {
                        for label in ["进程", "目标域名", "规则", "代理链路", "累计流量", "操作"]
                        {
                            header.col(|ui| {
                                ui.strong(label);
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(components::TABLE_ROW_HEIGHT, values.len(), |mut row| {
                            let value = values[row.index()];
                            row.col(|ui| {
                                ui.add(egui::Label::new(text(value, "process")).truncate())
                                    .on_hover_text(text(value, "process"));
                            });
                            row.col(|ui| {
                                ui.add(egui::Label::new(text(value, "host")).truncate())
                                    .on_hover_text(text(value, "host"));
                            });
                            row.col(|ui| {
                                ui.add(egui::Label::new(text(value, "rule")).truncate())
                                    .on_hover_text(text(value, "rulePayload"));
                            });
                            row.col(|ui| {
                                let chain = value
                                    .get("chains")
                                    .and_then(Value::as_array)
                                    .into_iter()
                                    .flatten()
                                    .filter_map(Value::as_str)
                                    .collect::<Vec<_>>()
                                    .join(" → ");
                                ui.add(egui::Label::new(&chain).truncate()).on_hover_text(chain);
                            });
                            row.col(|ui| {
                                ui.label(format!(
                                    "↓{} ↑{}",
                                    fmt_bytes(number(value, "download")),
                                    fmt_bytes(number(value, "upload"))
                                ));
                            });
                            row.col(|ui| {
                                let id = text(value, "id");
                                if action_btn(
                                    ui,
                                    t,
                                    "断开",
                                    app.is_busy(&format!("mclose:{id}")),
                                    ButtonStyle::Danger,
                                )
                                .clicked()
                                {
                                    close_connection(app, id);
                                }
                            });
                        });
                    });
            });
        if values.is_empty() {
            ui.label(RichText::new("当前没有匹配连接").color(t.muted));
        }
    });
}

fn close_connection(app: &mut NodeDeckApp, id: &str) {
    if app.demo_mode {
        if let Some(connections) = app
            .mihomo_status
            .as_mut()
            .and_then(|v| v.get_mut("connections"))
            .and_then(Value::as_array_mut)
        {
            connections.retain(|v| text(v, "id") != id);
        }
        app.toast("演示连接已断开", "green");
    } else {
        let core = Arc::clone(&app.core);
        let id = id.to_owned();
        app.spawn_dedup(format!("mclose:{id}"), async move {
            let res = core.close_mihomo_conn(&id).await.map_err(|e| e.error);
            AsyncEvent::ActionDone {
                key: format!("mclose:{id}"),
                ok_msg: Some("连接已断开".into()),
                res,
                refresh_tab: true,
            }
        });
    }
}

fn load_rules(app: &mut NodeDeckApp) {
    if app.demo_mode {
        app.mihomo_rules = vec![
            json!({"type":"DOMAIN-SUFFIX","payload":"example.com","proxy":"AI 服务"}),
            json!({"type":"GEOIP","payload":"CN","proxy":"DIRECT"}),
            json!({"type":"MATCH","payload":"","proxy":"前置代理"}),
        ];
        app.toast("演示分流规则已载入", "green");
    } else {
        let core = Arc::clone(&app.core);
        app.spawn_dedup("mihomo_rules", async move {
            AsyncEvent::MihomoRulesLoaded(core.get_mihomo_rules().await.map_err(|e| e.error))
        });
    }
}

fn rules(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    card(ui, t, |ui| {
        split_row(
            ui,
            |ui| {
                section_header(
                    ui,
                    t,
                    "生效分流规则",
                    "固定表头 · 按关键词检索规则类型、内容与策略",
                );
            },
            |ui| {
                if action_btn(
                    ui,
                    t,
                    "刷新规则",
                    app.is_busy("mihomo_rules"),
                    ButtonStyle::PillSecondary,
                )
                .clicked()
                {
                    load_rules(app);
                }
            },
        );
        let keyword = app.mihomo_search.trim().to_lowercase();
        let values: Vec<_> = app
            .mihomo_rules
            .iter()
            .enumerate()
            .filter(|(_, value)| {
                keyword.is_empty()
                    || ["type", "payload", "proxy"]
                        .iter()
                        .any(|field| text(value, field).to_lowercase().contains(&keyword))
            })
            .collect();
        let height = table_height(ui);
        egui::ScrollArea::horizontal()
            .id_salt("mihomo_rules_scroll")
            .show(ui, |ui| {
                TableBuilder::new(ui)
                    .striped(true)
                    .resizable(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::exact(cfg::RULE_COL_WIDTHS[0]))
                    .column(Column::initial(cfg::RULE_COL_WIDTHS[1]).at_least(cfg::RULE_COL_WIDTHS[1]))
                    .column(Column::initial(cfg::RULE_COL_WIDTHS[2]).at_least(cfg::RULE_COL_WIDTHS[2]))
                    .column(Column::initial(cfg::RULE_COL_WIDTHS[3]).at_least(cfg::RULE_COL_WIDTHS[3]))
                    .max_scroll_height(height)
                    .header(components::TABLE_ROW_HEIGHT, |mut header| {
                        for label in ["序号", "类型", "匹配内容", "策略"] {
                            header.col(|ui| {
                                ui.strong(label);
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(components::TABLE_ROW_HEIGHT, values.len(), |mut row| {
                            let (index, value) = values[row.index()];
                            for cell in [
                                (index + 1).to_string(),
                                text(value, "type").to_owned(),
                                text(value, "payload").to_owned(),
                                text(value, "proxy").to_owned(),
                            ] {
                                row.col(|ui| {
                                    ui.add(egui::Label::new(&cell).truncate()).on_hover_text(cell);
                                });
                            }
                        });
                    });
            });
        if values.is_empty() {
            ui.label(RichText::new("当前没有匹配规则").color(t.muted));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nodes_support_live_schema_sort_filter_and_control_nodes() {
        let group = json!({"now":"current","nodes":[{"name":"Z","delay":90},{"name":"A","delay":20},{"name":"timeout","delay":0},{"name":"current","delay":null},{"name":"DIRECT","type":"Direct","delay":null}]});
        let values = filtered_nodes(&group, "", 1, true);
        assert_eq!(
            values.iter().map(|v| text(v, "name")).collect::<Vec<_>>(),
            ["A", "Z", "current", "DIRECT"]
        );
        assert_eq!(filtered_nodes(&group, "time", 0, false).len(), 1);
        assert!(filtered_nodes(&group, "time", 0, true).is_empty());
        assert_eq!(filtered_nodes(&group, "", 2, false)[0]["name"], "A");
    }
    #[test]
    fn connections_sort_total_bytes_and_search_domain() {
        let status = json!({"connections":[{"host":"z.example.com","upload":500,"download":1},{"host":"a.example.com","upload":1,"download":200}]});
        assert_eq!(filtered_connections(&status, "", 1)[0]["host"], "z.example.com");
        assert_eq!(filtered_connections(&status, "", 2)[0]["host"], "a.example.com");
        assert_eq!(filtered_connections(&status, "z.example", 0).len(), 1);
    }
    #[test]
    fn node_filter_preserves_all_matches_above_old_display_limits() {
        let nodes: Vec<_> = (0..80)
            .map(|index| json!({"name":format!("node-{index}"),"delay":index+1}))
            .collect();
        let group = json!({"nodes":nodes});
        assert_eq!(filtered_nodes(&group, "", 0, false).len(), 80);
    }
    #[test]
    fn tables_and_node_grid_render_in_three_window_sizes() {
        let ctx = egui::Context::default();
        let mut app = NodeDeckApp::new(
            Arc::new(tokio::runtime::Runtime::new().unwrap()),
            Arc::new(nodedeck_core::NodeDeckCore::new()),
            ctx.clone(),
            true,
        );
        load_rules(&mut app);
        let t = ThemeTokens::build(false, nodedeck_ui_kit::tokens::AccentPreset::Blue, false);
        for size in [
            egui::vec2(860., 600.),
            egui::vec2(1280., 820.),
            egui::vec2(1920., 1080.),
        ] {
            for tab in 0..3 {
                app.mihomo_subtab = tab;
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| render(ui, &mut app, &t));
                output.textures_delta.clear();
                assert!(!output.shapes.is_empty());
            }
        }
    }
    #[test]
    fn demo_switch_delay_and_disconnect_change_visible_state() {
        let rt = Arc::new(tokio::runtime::Runtime::new().unwrap());
        let mut app = NodeDeckApp::new(
            rt,
            Arc::new(nodedeck_core::NodeDeckCore::new()),
            egui::Context::default(),
            true,
        );
        let group = app.mihomo_status.as_ref().unwrap()["groups"][0].clone();
        let group_name = text(&group, "name");
        let node = text(&group_nodes(&group)[1], "name");
        select_node(&mut app, group_name, node);
        assert_eq!(app.mihomo_status.as_ref().unwrap()["groups"][0]["now"], node);
        let before = number(&group_nodes(&group)[1], "delay");
        test_delay(&mut app, group_name, Some(node));
        assert_ne!(
            number(
                &group_nodes(&app.mihomo_status.as_ref().unwrap()["groups"][0])[1],
                "delay"
            ),
            before
        );
        close_connection(&mut app, "m1");
        assert!(app.mihomo_status.as_ref().unwrap()["connections"]
            .as_array()
            .unwrap()
            .is_empty());
        assert!(!app.toasts.is_empty());
    }
}
