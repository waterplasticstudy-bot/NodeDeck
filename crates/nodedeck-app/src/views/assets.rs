//! 续费与多机资产中心（去重月费账单、隔离浏览器多账号、按厂分组/平铺、智能粘贴导入、SSH 快填与主副互换）

use crate::state::{AsyncEvent, ConfirmAction, NodeDeckApp};
use eframe::egui::{self, RichText, Ui};
use nodedeck_core::ssh_client::SshTarget;
use nodedeck_domain::constants::{DEFAULT_SSH_PORT, DEFAULT_SSH_USER, MAIN_VPS_NODE_ID};
use nodedeck_domain::format::{billing_cycle_label, country_flag, get_expiry_meta, parse_traffic_text};
use nodedeck_domain::model::{ManagedNode, NatNodeConfig, ProviderAccountConfig};
use nodedeck_domain::node_pool::{
    calc_deduplicated_monthly_cost, filter_node_pool, find_presets_referencing_node, group_nodes_by_provider,
    normalize_node_pool, parse_quick_import_text, suggest_profile_slug,
};
use nodedeck_ui_kit::layout::{centered_modal, equal_height_grid, responsive_cols, split_row};
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::ui_config::{chart, components, layout, management, typography};
use nodedeck_ui_kit::widgets::card_with_min_h;
use nodedeck_ui_kit::widgets::{
    action_btn, card, pill, primary_btn, progress_bar, secondary_btn, section_header, sub_panel, ButtonStyle,
};
use serde_json::Value;
use std::sync::Arc;

fn parse_account_traffic(app: &mut NodeDeckApp) {
    if let Some(snapshot) = parse_traffic_text(&app.account_editor.traffic_paste_buf) {
        if !snapshot.expires_at.is_empty() {
            app.account_editor
                .form
                .expires_at
                .clone_from(&snapshot.expires_at);
        }
        app.account_editor.form.traffic_snapshot = Some(snapshot);
        app.toast("已解析流量并填入账号，保存后生效", "green");
    } else {
        app.toast("未识别到流量，请粘贴含已用与总量的完整文本", "orange");
    }
}

pub(crate) fn execute_confirm(app: &mut NodeDeckApp, action: ConfirmAction) {
    match action {
        ConfirmAction::DeleteAccount(id) => {
            let mut accounts = app.config.provider_accounts.clone();
            accounts.retain(|a| a.id != id);
            if app.demo_mode {
                app.config.provider_accounts = accounts;
                app.toast("Demo：已删除账号卡片", "green");
            } else {
                let core = Arc::clone(&app.core);
                app.spawn_dedup("del_acc", async move {
                    let res = core
                        .save_provider_accounts(accounts)
                        .await
                        .map(|_| Value::Null)
                        .map_err(|e| e.error);
                    AsyncEvent::ActionDone {
                        key: "del_acc".into(),
                        ok_msg: Some("已删除账号卡片".into()),
                        res,
                        refresh_tab: false,
                    }
                });
            }
        }
        ConfirmAction::DeleteMachine(id) => {
            let mut nodes = app.config.nat_nodes.clone();
            nodes.retain(|n| n.id != id);
            if app.demo_mode {
                app.config.nat_nodes = nodes;
                app.ensure_valid_active_node();
                app.toast("Demo：已删除托管机器", "green");
            } else {
                let core = Arc::clone(&app.core);
                app.spawn_dedup("del_node", async move {
                    let res = core
                        .save_nat_nodes(nodes)
                        .await
                        .map(|_| Value::Null)
                        .map_err(|e| e.error);
                    AsyncEvent::ActionDone {
                        key: "del_node".into(),
                        ok_msg: Some("已删除托管机器".into()),
                        res,
                        refresh_tab: true,
                    }
                });
            }
        }
        ConfirmAction::UnbindPrimary => {
            if app.demo_mode {
                app.config.host.clear();
                app.ensure_valid_active_node();
                app.toast("Demo：已解绑主 VPS", "green");
            } else {
                let core = Arc::clone(&app.core);
                app.spawn_dedup("unbind_primary", async move {
                    let res = core
                        .unbind_primary_vps()
                        .await
                        .map(|_| Value::Null)
                        .map_err(|e| e.error);
                    AsyncEvent::ActionDone {
                        key: "unbind_primary".into(),
                        ok_msg: Some("已解绑主 VPS".into()),
                        res,
                        refresh_tab: true,
                    }
                });
            }
        }
        _ => unreachable!("asset confirmation action"),
    }
}

pub fn render(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    let cost = calc_deduplicated_monthly_cost(&app.config);
    let pool = normalize_node_pool(&app.config);

    // 1. 去重账单总览四卡
    let cards = [
        (
            "月均总支出（去重）",
            cost.monthly_total,
            format!(
                "年化 ¥ {:.0} · 已去重 {} 项",
                cost.yearly_total, cost.deduped_count
            ),
        ),
        (
            "独享 VPS 月费",
            cost.vps_cost,
            format!(
                "{} 台独立 VPS",
                pool.iter().filter(|n| n.node_role == "vps").count()
            ),
        ),
        (
            "家宽 NAT 月费",
            cost.nat_cost,
            format!(
                "{} 台 NAT 节点",
                pool.iter().filter(|n| n.node_role == "nat").count()
            ),
        ),
        (
            "订阅 / 机场月费",
            cost.airport_cost,
            format!("{} 个服务商账号", app.config.provider_accounts.len()),
        ),
    ];
    let cols = responsive_cols(
        ui.available_width(),
        layout::GRID_MIN_RING_CARD_W,
        cards.len(),
        t.gap,
    );
    equal_height_grid(ui, "asset_costs", cols, t.gap, cards.len(), |ui, index, min_h| {
        let (title, amount, caption) = &cards[index];
        card_with_min_h(ui, t, min_h, |ui| {
            ui.label(RichText::new(*title).size(typography::SMALL).color(t.muted));
            let color = if index == 0 { t.accent } else { t.text };
            ui.label(
                RichText::new(format!("¥ {amount:.1}"))
                    .size(typography::HERO_NUM)
                    .strong()
                    .color(color),
            );
            ui.label(RichText::new(caption).size(typography::CAPTION).color(t.muted));
        });
    });
    ui.add_space(t.gap);

    // 2. 服务商与订阅多账号区（外置独立 Edge/Chrome 沙箱，零 WebView2 内存税）
    card(ui, t, |ui| {
        split_row(
            ui,
            |ui| {
                section_header(
                    ui,
                    t,
                    "服务商与多账号控制台",
                    "每个账号使用独立浏览器目录，登录状态相互隔离",
                );
            },
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    if primary_btn(ui, t, "+ 新增服务商账号").clicked() {
                        let existing: Vec<String> = app
                            .config
                            .provider_accounts
                            .iter()
                            .map(|a| a.profile_id.clone())
                            .collect();
                        app.account_editor.open = true;
                        app.account_editor.traffic_paste_buf.clear();
                        app.account_editor.editing_id = None;
                        app.account_editor.form = ProviderAccountConfig {
                            id: format!("acc_{}", uuid::Uuid::new_v4().simple()),
                            profile_id: suggest_profile_slug("provider", &existing),
                            ..Default::default()
                        };
                    }
                });
            },
        );
        ui.add_space(layout::SPACE_SM);
        let accounts = app.config.provider_accounts.clone();
        if accounts.is_empty() {
            ui.label(RichText::new("暂无服务商账号卡片，点击右上角新增。").color(t.muted));
        } else {
            let cols = responsive_cols(
                ui.available_width(),
                layout::GRID_MIN_PROVIDER_CARD_W,
                management::PROVIDER_MAX_COLS,
                t.gap,
            );
            equal_height_grid(
                ui,
                "provider_accounts",
                cols,
                t.gap,
                accounts.len(),
                |ui, index, min_h| {
                    let acc = &accounts[index];
                    let exp = get_expiry_meta(&acc.expires_at, acc.auto_renew);
                    card_with_min_h(ui, t, min_h, |ui| {
                        split_row(
                            ui,
                            |ui| {
                                ui.label(RichText::new(&acc.name).strong().size(typography::CARD_TITLE));
                            },
                            |ui| {
                                ui.label(RichText::new(format!("¥{:.1}", acc.price_cny)).strong());
                            },
                        );
                        ui.horizontal_wrapped(|ui| {
                            pill(
                                ui,
                                t,
                                match acc.category.as_str() {
                                    "airport" => "代理订阅",
                                    "vps" => "独享 VPS",
                                    "nat" => "家宽 NAT",
                                    _ => &acc.category,
                                },
                                "blue",
                            );
                            pill(ui, t, &exp.text, exp.tone);
                            ui.label(billing_cycle_label(&acc.billing_cycle));
                        });
                        ui.add_space(layout::SPACE_SM);
                        sub_panel(ui, t, |ui| {
                            if let Some(snap) = &acc.traffic_snapshot {
                                ui.label(format!(
                                    "{} / {} ({:.1}%)",
                                    snap.used_text, snap.total_text, snap.percent
                                ));
                                progress_bar(
                                    ui,
                                    t,
                                    snap.percent as f32 / chart::PERCENT_MAX,
                                    if snap.percent > management::TRAFFIC_WARN_PCT {
                                        t.orange
                                    } else {
                                        t.accent
                                    },
                                );
                            } else {
                                ui.label(RichText::new("尚未同步流量").color(t.muted));
                            }
                        });
                        ui.add_space(layout::SPACE_SM);
                        ui.horizontal_wrapped(|ui| {
                            if !acc.portal_url.is_empty()
                                && action_btn(ui, t, "独立登录", false, ButtonStyle::PillPrimary).clicked()
                            {
                                if app.demo_mode {
                                    app.toast("Demo：独立登录入口已就绪", "blue");
                                } else {
                                    match app.core.open_account_browser(&acc.profile_id, &acc.portal_url) {
                                        Ok(_) => app.toast("已打开独立浏览器控制台", "green"),
                                        Err(e) => app.toast(e.error, "red"),
                                    }
                                }
                            }
                            let key = format!("sub:{}", acc.id);
                            if !acc.subscription_url.is_empty()
                                && action_btn(
                                    ui,
                                    t,
                                    "同步流量",
                                    app.is_busy(&key),
                                    ButtonStyle::PillSecondary,
                                )
                                .clicked()
                            {
                                if app.demo_mode {
                                    app.toast("Demo：订阅流量已同步", "green");
                                } else {
                                    let core = Arc::clone(&app.core);
                                    let aid = acc.id.clone();
                                    let sub = acc.subscription_url.clone();
                                    app.spawn_dedup(key, async move {
                                        AsyncEvent::SubSynced {
                                            account_id: aid,
                                            res: core
                                                .sync_subscription_traffic(&sub, false)
                                                .await
                                                .map_err(|e| e.error),
                                        }
                                    });
                                }
                            }
                            if action_btn(ui, t, "粘贴流量", false, ButtonStyle::PillSecondary).clicked()
                                || action_btn(ui, t, "编辑", false, ButtonStyle::PillSecondary).clicked()
                            {
                                app.account_editor.open = true;
                                app.account_editor.traffic_paste_buf.clear();
                                app.account_editor.editing_id = Some(acc.id.clone());
                                app.account_editor.form = acc.clone();
                            }
                            if action_btn(ui, t, "删除", app.is_busy("del_acc"), ButtonStyle::Danger)
                                .clicked()
                            {
                                app.confirm(
                                    "删除服务商账号",
                                    format!("确认删除账号“{}”？", acc.name),
                                    "删除账号",
                                    ConfirmAction::DeleteAccount(acc.id.clone()),
                                );
                            }
                        });
                    });
                },
            );
        }
    });
    ui.add_space(t.gap);

    // 3. 托管机器池（按服务商分组 / 平铺切换）
    card(ui, t, |ui| {
        split_row(
            ui,
            |ui| {
                section_header(
                    ui,
                    t,
                    "托管服务器与家宽 NAT 清单",
                    "统一管理主 VPS、扩展独立 VPS 与家宽 NAT，支持主副互换与 TCP 测速",
                );
            },
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    if primary_btn(ui, t, "+ 新增机器").clicked() {
                        app.machine_editor.open = true;
                        app.machine_editor.editing_id = None;
                        app.machine_editor.is_primary = false;
                        app.machine_editor.quick_paste.clear();
                        app.machine_editor.probe_status.clear();
                        app.machine_editor.form = NatNodeConfig {
                            id: format!("node_{}", uuid::Uuid::new_v4().simple()),
                            node_role: "vps".into(),
                            ssh_port: DEFAULT_SSH_PORT,
                            ..Default::default()
                        };
                    }
                    if secondary_btn(
                        ui,
                        t,
                        if app.assets_grouped {
                            "切换平铺"
                        } else {
                            "按厂家分组"
                        },
                    )
                    .clicked()
                    {
                        app.assets_grouped = !app.assets_grouped;
                    }
                });
            },
        );
        ui.add_space(management::FORM_GAP);
        ui.horizontal_wrapped(|ui| {
            for (k, lbl) in [("all", "全部"), ("vps", "独立 VPS"), ("nat", "家宽 NAT")] {
                let b = if app.assets_filter_role == k {
                    primary_btn(ui, t, lbl)
                } else {
                    secondary_btn(ui, t, lbl)
                };
                if b.clicked() {
                    app.assets_filter_role = k.into();
                }
            }
            ui.add(
                egui::TextEdit::singleline(&mut app.assets_search)
                    .hint_text("搜索名称 / 厂家 / IP / 地区..."),
            );
        });
        ui.add_space(layout::SPACE_SM);

        let filtered = filter_node_pool(&pool, &app.assets_filter_role, "all", &app.assets_search);
        if app.assets_grouped {
            for (provider, list) in group_nodes_by_provider(&filtered) {
                ui.label(
                    RichText::new(format!("🏷️ {provider} ({} 台)", list.len()))
                        .strong()
                        .size(typography::BODY)
                        .color(t.text_2),
                );
                ui.add_space(layout::SPACE_XS);
                for n in list {
                    render_machine_row(ui, app, t, &n);
                }
                ui.add_space(management::FORM_GAP);
            }
        } else {
            for n in filtered {
                render_machine_row(ui, app, t, &n);
            }
        }
    });
}

fn render_machine_row(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens, n: &ManagedNode) {
    let exp = get_expiry_meta(&n.expires_at, n.auto_renew);
    let ping_res = app.tcp_ping_by_node.get(&n.id).cloned();
    sub_panel(ui, t, |ui| {
        split_row(
            ui,
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("{} {}", country_flag(&n.region), n.name))
                            .strong()
                            .size(typography::CARD_TITLE),
                    );
                    pill(
                        ui,
                        t,
                        if n.is_primary {
                            "主 VPS"
                        } else if n.node_role == "vps" {
                            "独立 VPS"
                        } else {
                            "家宽 NAT"
                        },
                        if n.node_role == "nat" { "purple" } else { "blue" },
                    );
                    ui.label(
                        RichText::new(format!("{}:{} (SSH:{})", n.host, n.service_port, n.ssh_port))
                            .size(typography::SMALL)
                            .color(t.muted),
                    );
                    pill(ui, t, &exp.text, exp.tone);
                    if let Some(pr) = &ping_res {
                        let ok = pr.get("reachable").and_then(Value::as_bool).unwrap_or(false);
                        let ms = pr.get("ms").and_then(Value::as_f64).unwrap_or_default();
                        let tcp_lbl = if ok {
                            format!("TCP {ms:.0}ms")
                        } else {
                            "TCP 不可达".into()
                        };
                        pill(ui, t, &tcp_lbl, if ok { "green" } else { "red" });
                    }
                });
            },
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    if n.is_primary {
                        if action_btn(
                            ui,
                            t,
                            "解绑主机",
                            app.is_busy("unbind_primary"),
                            ButtonStyle::Danger,
                        )
                        .clicked()
                        {
                            let refs = find_presets_referencing_node(&app.config, MAIN_VPS_NODE_ID);
                            let msg = if refs.is_empty() {
                                format!("确认解绑“{}”？（当前无关联导出方案）", n.name)
                            } else {
                                format!("确认解绑“{}”？关联导出方案：{}", n.name, refs.join(", "))
                            };
                            app.confirm(
                                "解绑主 VPS",
                                msg,
                                "解绑主机",
                                ConfirmAction::UnbindPrimary,
                            );
                        }
                    } else {
                        if action_btn(ui, t, "删除", app.is_busy("del_node"), ButtonStyle::Danger).clicked()
                        {
                            app.confirm(
                                "删除托管机器",
                                format!("确认移除机器“{}”？", n.name),
                                "删除机器",
                                ConfirmAction::DeleteMachine(n.id.clone()),
                            );
                        }
                        if n.node_role == "vps"
                            && action_btn(
                                ui,
                                t,
                                "设为主 VPS",
                                app.is_busy("promote_primary"),
                                ButtonStyle::PillSecondary,
                            )
                            .clicked()
                        {
                            if app.demo_mode {
                                app.toast("Demo：主副机互换已模拟", "green");
                            } else {
                                let core = Arc::clone(&app.core);
                                let nid = n.id.clone();
                                app.spawn_dedup("promote_primary", async move {
                                    let res = core
                                        .promote_node_to_primary(nid)
                                        .await
                                        .map(|_| Value::Null)
                                        .map_err(|e| e.error);
                                    AsyncEvent::ActionDone {
                                        key: "promote_primary".into(),
                                        ok_msg: Some("主副机已原子互换".into()),
                                        res,
                                        refresh_tab: true,
                                    }
                                });
                            }
                        }
                    }
                    if secondary_btn(ui, t, "编辑").clicked() {
                        app.machine_editor.open = true;
                        app.machine_editor.editing_id = Some(n.id.clone());
                        app.machine_editor.is_primary = n.is_primary;
                        app.machine_editor.quick_paste.clear();
                        app.machine_editor.probe_status.clear();
                        app.machine_editor.form = if n.is_primary {
                            NatNodeConfig {
                                id: MAIN_VPS_NODE_ID.into(),
                                name: app.config.name.clone(),
                                node_role: "vps".into(),
                                provider_name: app.config.provider_name.clone(),
                                group_name: app.config.group_name.clone(),
                                region: app.config.region.clone(),
                                topology_role: app.config.topology_role.clone(),
                                public_ip: app.config.host.clone(),
                                service_port: app.config.service_port,
                                ssh_port: app.config.ssh_port,
                                ssh_user: app.config.user.clone(),
                                ssh_key_path: app.config.key_path.clone(),
                                monthly_quota_gb: app.config.monthly_quota_gb,
                                traffic_billing_mode: app.config.traffic_billing_mode.clone(),
                                price_cny: app.config.price_cny,
                                billing_cycle: app.config.billing_cycle.clone(),
                                expires_at: app.config.expires_at.clone(),
                                auto_renew: app.config.auto_renew,
                                reality_public_key: app.config.reality_public_key.clone(),
                                engine_profile: app.config.engine_profile.clone(),
                                notes: app.config.notes.clone(),
                                ..Default::default()
                            }
                        } else {
                            app.config
                                .nat_nodes
                                .iter()
                                .find(|x| x.id == n.id)
                                .cloned()
                                .unwrap_or_default()
                        };
                    }
                    if action_btn(
                        ui,
                        t,
                        "⚡ TCP 测速",
                        app.is_busy(&format!("tcpping:{}", n.id)),
                        ButtonStyle::PillSecondary,
                    )
                    .clicked()
                    {
                        let nid = n.id.clone();
                        let host = n.host.clone();
                        let port = if n.service_port > 0 {
                            n.service_port
                        } else {
                            n.ssh_port
                        };
                        if app.demo_mode {
                            app.tcp_ping_by_node.insert(
                                nid,
                                serde_json::json!({ "reachable": true, "ms": management::DEMO_TCP_MS }),
                            );
                            app.toast("Demo：TCP 测速已完成", "green");
                        } else {
                            let core = Arc::clone(&app.core);
                            app.spawn_dedup(format!("tcpping:{nid}"), async move {
                                let res = core.tcp_ping_host(&host, port).await.map_err(|e| e.error);
                                AsyncEvent::TcpPinged { node_id: nid, res }
                            });
                        }
                    }
                });
            },
        );
    });
    ui.add_space(layout::SPACE_XS);
}

pub fn render_editors(ctx: &egui::Context, app: &mut NodeDeckApp, t: &ThemeTokens) {
    // 机器统一编辑弹窗（支持智能粘贴 + SSH 只读快填 + 免密向导）
    if app.machine_editor.open {
        let mut open = app.machine_editor.open;
        let title = if app.machine_editor.editing_id.is_some() {
            "编辑托管机器"
        } else {
            "新增托管机器"
        };
        centered_modal(
            ctx,
            t,
            "machine_editor",
            title,
            components::MODAL_WIDTH_MD,
            &mut open,
            |ui| {
                ui.horizontal(|ui| {
                    ui.label("智能粘贴 (分享链接 / ssh 命令):");
                    ui.text_edit_singleline(&mut app.machine_editor.quick_paste);
                    if secondary_btn(ui, t, "解析快填").clicked() {
                        let parsed = parse_quick_import_text(&app.machine_editor.quick_paste);
                        if parsed.matched {
                            if let Some(ip) = parsed.public_ip {
                                app.machine_editor.form.public_ip = ip;
                            }
                            if let Some(p) = parsed.service_port {
                                app.machine_editor.form.service_port = p;
                            }
                            if let Some(sp) = parsed.ssh_port {
                                app.machine_editor.form.ssh_port = sp;
                            }
                            if let Some(u) = parsed.ssh_user {
                                app.machine_editor.form.ssh_user = u;
                            }
                            if let Some(nm) = parsed.name {
                                app.machine_editor.form.name = nm;
                            }
                            if let Some(pbk) = parsed.reality_public_key {
                                app.machine_editor.form.reality_public_key = pbk;
                            }
                            app.toast(parsed.summary, "green");
                        } else {
                            app.toast(parsed.summary, "orange");
                        }
                    }
                });
                ui.separator();

                egui::Grid::new("machine_edit_grid")
                    .num_columns(2)
                    .spacing([layout::GAP_COMPACT, management::FORM_GAP])
                    .show(ui, |ui| {
                        ui.label("机器名称");
                        ui.text_edit_singleline(&mut app.machine_editor.form.name);
                        ui.end_row();
                        ui.label("机器类型");
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut app.machine_editor.form.node_role, "vps".into(), "独立 VPS");
                            ui.radio_value(&mut app.machine_editor.form.node_role, "nat".into(), "家宽 NAT");
                        });
                        ui.end_row();
                        ui.label("拓扑角色");
                        ui.horizontal(|ui| {
                            ui.radio_value(
                                &mut app.machine_editor.form.topology_role,
                                "front".into(),
                                "前置中转",
                            );
                            ui.radio_value(
                                &mut app.machine_editor.form.topology_role,
                                "landing".into(),
                                "落地出口",
                            );
                            ui.radio_value(
                                &mut app.machine_editor.form.topology_role,
                                "standalone".into(),
                                "单跳直连",
                            );
                        });
                        ui.end_row();
                        ui.label("公网 IP / 域名");
                        ui.text_edit_singleline(&mut app.machine_editor.form.public_ip);
                        ui.end_row();
                        ui.label("SSH 端口 / 用户名");
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::DragValue::new(&mut app.machine_editor.form.ssh_port)
                                    .range(components::OPTIONAL_PORT_RANGE),
                            );
                            ui.text_edit_singleline(&mut app.machine_editor.form.ssh_user);
                        });
                        ui.end_row();
                        ui.label("SSH 私钥路径 (留空继承)");
                        ui.text_edit_singleline(&mut app.machine_editor.form.ssh_key_path);
                        ui.end_row();
                        ui.label("服务端口 / 地区");
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::DragValue::new(&mut app.machine_editor.form.service_port)
                                    .range(components::OPTIONAL_PORT_RANGE),
                            );
                            ui.text_edit_singleline(&mut app.machine_editor.form.region);
                        });
                        ui.end_row();
                        ui.label("服务商 / 周期价格 (¥)");
                        ui.horizontal(|ui| {
                            ui.text_edit_singleline(&mut app.machine_editor.form.provider_name);
                            ui.add(
                                egui::DragValue::new(&mut app.machine_editor.form.price_cny)
                                    .speed(management::PRICE_DRAG_SPEED),
                            );
                        });
                        ui.end_row();
                        ui.label("到期日 (YYYY-MM-DD)");
                        ui.text_edit_singleline(&mut app.machine_editor.form.expires_at);
                        ui.end_row();
                    });

                ui.add_space(management::FORM_GAP);
                ui.horizontal_wrapped(|ui| {
                    if action_btn(
                        ui,
                        t,
                        "🔍 SSH 只读快填探测",
                        app.is_busy("quick_fill"),
                        ButtonStyle::Secondary,
                    )
                    .clicked()
                    {
                        if app.demo_mode {
                            app.toast("Demo：SSH 只读快填探测已模拟", "blue");
                        } else {
                            let target = SshTarget {
                                node_id: app.machine_editor.form.id.clone(),
                                host: app.machine_editor.form.public_ip.clone(),
                                ssh_port: app.machine_editor.form.ssh_port.max(DEFAULT_SSH_PORT),
                                user: if app.machine_editor.form.ssh_user.is_empty() {
                                    DEFAULT_SSH_USER.into()
                                } else {
                                    app.machine_editor.form.ssh_user.clone()
                                },
                                key_path: if app.machine_editor.form.ssh_key_path.is_empty() {
                                    app.config.key_path.clone()
                                } else {
                                    app.machine_editor.form.ssh_key_path.clone()
                                },
                            };
                            let core = Arc::clone(&app.core);
                            app.machine_editor.probe_status = "正在只读探测...".into();
                            app.spawn_dedup("quick_fill", async move {
                                AsyncEvent::QuickFillProbed(
                                    core.probe_ssh_quick_fill(&target).await.map_err(|e| e.error),
                                )
                            });
                        }
                    }
                    if secondary_btn(ui, t, "🔑 一键配置 SSH 免密").clicked() {
                        if app.demo_mode {
                            app.toast("Demo：免密配置向导入口已就绪", "blue");
                        } else {
                            let target = SshTarget {
                                node_id: app.machine_editor.form.id.clone(),
                                host: app.machine_editor.form.public_ip.clone(),
                                ssh_port: app.machine_editor.form.ssh_port.max(DEFAULT_SSH_PORT),
                                user: if app.machine_editor.form.ssh_user.is_empty() {
                                    DEFAULT_SSH_USER.into()
                                } else {
                                    app.machine_editor.form.ssh_user.clone()
                                },
                                key_path: if app.machine_editor.form.ssh_key_path.is_empty() {
                                    app.config.key_path.clone()
                                } else {
                                    app.machine_editor.form.ssh_key_path.clone()
                                },
                            };
                            match app.core.launch_ssh_wizard(&target) {
                                Ok(_) => app.toast("已弹出系统终端执行 SSH 公钥免密配置", "green"),
                                Err(e) => app.toast(e.error, "red"),
                            }
                        }
                    }
                    if !app.machine_editor.probe_status.is_empty() {
                        ui.label(
                            RichText::new(&app.machine_editor.probe_status)
                                .size(typography::SMALL)
                                .color(t.muted),
                        );
                    }
                });

                ui.separator();
                ui.horizontal(|ui| {
                    if action_btn(
                        ui,
                        t,
                        "保存机器",
                        app.is_busy("save_cfg") || app.is_busy("save_nodes"),
                        ButtonStyle::Primary,
                    )
                    .clicked()
                    {
                        let form = app.machine_editor.form.clone();
                        let mut next = app.config.clone();
                        if app.machine_editor.is_primary {
                            next.name = form.name;
                            next.provider_name = form.provider_name;
                            next.region = form.region;
                            next.topology_role = form.topology_role;
                            next.host = form.public_ip;
                            next.service_port = form.service_port;
                            next.ssh_port = form.ssh_port;
                            next.user = form.ssh_user;
                            next.key_path = form.ssh_key_path;
                            next.price_cny = form.price_cny;
                            next.expires_at = form.expires_at;
                            if app.demo_mode {
                                app.config = next;
                            } else {
                                let core = Arc::clone(&app.core);
                                app.spawn_dedup("save_cfg", async move {
                                    let res = core
                                        .save_config(next)
                                        .await
                                        .map(|_| Value::Null)
                                        .map_err(|e| e.error);
                                    AsyncEvent::ActionDone {
                                        key: "save_cfg".into(),
                                        ok_msg: Some("主 VPS 配置已保存".into()),
                                        res,
                                        refresh_tab: true,
                                    }
                                });
                            }
                        } else {
                            if let Some(pos) = next.nat_nodes.iter().position(|x| x.id == form.id) {
                                next.nat_nodes[pos] = form;
                            } else {
                                next.nat_nodes.push(form);
                            }
                            if app.demo_mode {
                                app.config = next;
                            } else {
                                let list = next.nat_nodes;
                                let core = Arc::clone(&app.core);
                                app.spawn_dedup("save_nodes", async move {
                                    let res = core
                                        .save_nat_nodes(list)
                                        .await
                                        .map(|_| Value::Null)
                                        .map_err(|e| e.error);
                                    AsyncEvent::ActionDone {
                                        key: "save_nodes".into(),
                                        ok_msg: Some("机器配置已保存".into()),
                                        res,
                                        refresh_tab: true,
                                    }
                                });
                            }
                        }
                        if app.demo_mode {
                            app.ensure_valid_active_node();
                            app.settings_draft = app.config.clone();
                            app.toast("Demo：机器配置已保存", "green");
                        }
                        app.machine_editor.open = false;
                    }
                    if secondary_btn(ui, t, "取消").clicked() {
                        app.machine_editor.open = false;
                    }
                });
            },
        );
        if !open {
            app.machine_editor.open = false;
        }
    }

    // 服务商账号编辑弹窗（含剪贴板流量文本一次性解析）
    if app.account_editor.open {
        let mut open = app.account_editor.open;
        centered_modal(
            ctx,
            t,
            "account_editor",
            "服务商 / 订阅账号卡片",
            components::MODAL_WIDTH_MD,
            &mut open,
            |ui| {
                egui::Grid::new("acc_edit_grid")
                    .num_columns(2)
                    .spacing([layout::GAP_COMPACT, management::FORM_GAP])
                    .show(ui, |ui| {
                        ui.label("名称");
                        ui.text_edit_singleline(&mut app.account_editor.form.name);
                        ui.end_row();
                        ui.label("分类");
                        ui.horizontal(|ui| {
                            ui.radio_value(
                                &mut app.account_editor.form.category,
                                "airport".into(),
                                "代理订阅",
                            );
                            ui.radio_value(&mut app.account_editor.form.category, "vps".into(), "独享 VPS");
                            ui.radio_value(&mut app.account_editor.form.category, "nat".into(), "家宽 NAT");
                        });
                        ui.end_row();
                        ui.label("隔离档 ID");
                        ui.text_edit_singleline(&mut app.account_editor.form.profile_id);
                        ui.end_row();
                        ui.label("控制台网址");
                        ui.text_edit_singleline(&mut app.account_editor.form.portal_url);
                        ui.end_row();
                        ui.label("订阅 URL (可选)");
                        ui.text_edit_singleline(&mut app.account_editor.form.subscription_url);
                        ui.end_row();
                        ui.label("周期价 (¥) / 到期日");
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::DragValue::new(&mut app.account_editor.form.price_cny)
                                    .speed(management::PRICE_DRAG_SPEED),
                            );
                            ui.text_edit_singleline(&mut app.account_editor.form.expires_at);
                        });
                        ui.end_row();
                        ui.label("粘贴页面流量文本");
                        ui.horizontal(|ui| {
                            ui.text_edit_singleline(&mut app.account_editor.traffic_paste_buf);
                            if secondary_btn(ui, t, "解析填入").clicked() {
                                parse_account_traffic(app);
                            }
                        });
                        ui.end_row();
                    });
                if let Some(snapshot) = &app.account_editor.form.traffic_snapshot {
                    ui.label(format!(
                        "已用 {} / {} · {:.1}%",
                        snapshot.used_text, snapshot.total_text, snapshot.percent
                    ));
                    progress_bar(ui, t, snapshot.percent as f32 / chart::PERCENT_MAX, t.accent);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if action_btn(ui, t, "保存账号", app.is_busy("save_acc"), ButtonStyle::Primary).clicked()
                    {
                        let form = app.account_editor.form.clone();
                        let mut accs = app.config.provider_accounts.clone();
                        if let Some(account) = accs.iter_mut().find(|a| a.id == form.id) {
                            *account = form;
                        } else {
                            accs.push(form);
                        }
                        if app.demo_mode {
                            app.config.provider_accounts = accs;
                            app.toast("Demo：账号卡片已保存", "green");
                        } else {
                            let core = Arc::clone(&app.core);
                            app.spawn_dedup("save_acc", async move {
                                let res = core
                                    .save_provider_accounts(accs)
                                    .await
                                    .map(|_| Value::Null)
                                    .map_err(|e| e.error);
                                AsyncEvent::ActionDone {
                                    key: "save_acc".into(),
                                    ok_msg: Some("账号卡片已保存".into()),
                                    res,
                                    refresh_tab: false,
                                }
                            });
                        }
                        app.account_editor.open = false;
                    }
                    if secondary_btn(ui, t, "取消").clicked() {
                        app.account_editor.open = false;
                    }
                });
            },
        );
        if !open {
            app.account_editor.open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasted_traffic_survives_editor_frames_and_parses_on_request() {
        let context = egui::Context::default();
        let mut app = NodeDeckApp::new(
            Arc::new(tokio::runtime::Runtime::new().unwrap()),
            Arc::new(nodedeck_core::NodeDeckCore::new()),
            context.clone(),
            true,
        );
        app.account_editor.open = true;
        app.account_editor.traffic_paste_buf = "已用 25 GB / 100 GB".into();
        let text = app.account_editor.traffic_paste_buf.clone();
        let (dark, accent, compact) = app.current_theme();
        let theme = ThemeTokens::build(dark, accent, compact);
        for _ in 0..2 {
            let mut output = context.run_ui(egui::RawInput::default(), |_| {
                render_editors(&context, &mut app, &theme)
            });
            output.textures_delta.clear();
        }
        assert_eq!(app.account_editor.traffic_paste_buf, text);
        assert!(app.account_editor.form.traffic_snapshot.is_none());
        parse_account_traffic(&mut app);
        let snapshot = app.account_editor.form.traffic_snapshot.as_ref().unwrap();
        assert!((snapshot.percent - 25.0).abs() < f64::EPSILON);
        assert_eq!(app.account_editor.traffic_paste_buf, text);
        app.account_editor.traffic_paste_buf = "无法识别的文本".into();
        parse_account_traffic(&mut app);
        assert!(
            (app.account_editor.form.traffic_snapshot.as_ref().unwrap().percent - 25.0).abs() < f64::EPSILON
        );
    }
}
