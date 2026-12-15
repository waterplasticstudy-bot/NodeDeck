//! 续费与多机资产中心（去重月费账单、隔离浏览器多账号、按厂分组/平铺、智能粘贴导入、SSH 快填与主副互换）

use crate::state::{AsyncEvent, NodeDeckApp};
use eframe::egui::{self, RichText, Ui};
use nodedeck_core::ssh_client::SshTarget;
use nodedeck_domain::constants::MAIN_VPS_NODE_ID;
use nodedeck_domain::format::{billing_cycle_label, country_flag, get_expiry_meta, parse_traffic_text};
use nodedeck_domain::model::{ManagedNode, NatNodeConfig, ProviderAccountConfig};
use nodedeck_domain::node_pool::{
    calc_deduplicated_monthly_cost, filter_node_pool, find_presets_referencing_node,
    group_nodes_by_provider, normalize_node_pool, parse_quick_import_text, suggest_profile_slug,
};
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::widgets::{
    card, danger_btn, pill, primary_btn, secondary_btn, section_header, sub_panel,
};
use serde_json::Value;
use std::sync::Arc;

pub fn render(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    let cost = calc_deduplicated_monthly_cost(&app.config);
    let pool = normalize_node_pool(&app.config);

    // 1. 去重账单总览四卡
    ui.columns(4, |cols| {
        card(&mut cols[0], t, |ui| {
            ui.label(RichText::new("月均总支出（去重）").size(12.0).color(t.muted));
            ui.label(RichText::new(format!("¥ {:.1} / 月", cost.monthly_total)).size(19.0).strong().color(t.accent));
            ui.label(RichText::new(format!("年化 ¥ {:.0} · 已去重 {} 项", cost.yearly_total, cost.deduped_count)).size(11.5).color(t.muted));
        });
        card(&mut cols[1], t, |ui| {
            ui.label(RichText::new("独享 VPS 月费").size(12.0).color(t.muted));
            ui.label(RichText::new(format!("¥ {:.1}", cost.vps_cost)).size(19.0).strong());
            ui.label(RichText::new(format!("{} 台独立 VPS", pool.iter().filter(|n| n.node_role == "vps").count())).size(11.5).color(t.muted));
        });
        card(&mut cols[2], t, |ui| {
            ui.label(RichText::new("家宽 NAT 月费").size(12.0).color(t.muted));
            ui.label(RichText::new(format!("¥ {:.1}", cost.nat_cost)).size(19.0).strong());
            ui.label(RichText::new(format!("{} 台 NAT 节点", pool.iter().filter(|n| n.node_role == "nat").count())).size(11.5).color(t.muted));
        });
        card(&mut cols[3], t, |ui| {
            ui.label(RichText::new("订阅 / 机场月费").size(12.0).color(t.muted));
            ui.label(RichText::new(format!("¥ {:.1}", cost.airport_cost)).size(19.0).strong());
            ui.label(RichText::new(format!("{} 个服务商账号", app.config.provider_accounts.len())).size(11.5).color(t.muted));
        });
    });
    ui.add_space(t.gap);

    // 2. 服务商与订阅多账号区（外置独立 Edge/Chrome 沙箱，零 WebView2 内存税）
    card(ui, t, |ui| {
        ui.horizontal(|ui| {
            section_header(ui, t, "服务商与多账号控制台", "使用独立浏览器沙箱 (--user-data-dir --app) 隔离 Cookie，零串号且零常驻内存");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary_btn(ui, t, "+ 新增服务商账号").clicked() {
                    let existing: Vec<String> = app.config.provider_accounts.iter().map(|a| a.profile_id.clone()).collect();
                    app.account_editor.open = true;
                    app.account_editor.editing_id = None;
                    app.account_editor.form = ProviderAccountConfig {
                        id: format!("acc_{}", &uuid::Uuid::new_v4().simple().to_string()[..8]),
                        profile_id: suggest_profile_slug("provider", &existing),
                        ..Default::default()
                    };
                }
            });
        });
        ui.add_space(8.0);
        let accounts = app.config.provider_accounts.clone();
        if accounts.is_empty() {
            ui.label(RichText::new("暂无服务商账号卡片，点击右上角新增。").color(t.muted));
        } else {
            let mut delete_acc_id = None;
            let mut paste_parse_acc_id = None;
            for acc in &accounts {
                let exp = get_expiry_meta(&acc.expires_at, acc.auto_renew);
                sub_panel(ui, t, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(&acc.name).strong().size(14.0));
                        pill(ui, t, &acc.category, "blue");
                        pill(ui, t, &format!("¥{:.1} {}", acc.price_cny, billing_cycle_label(&acc.billing_cycle)), "gray");
                        pill(ui, t, &exp.text, exp.tone);
                        if let Some(snap) = &acc.traffic_snapshot {
                            pill(ui, t, &format!("已用 {} / {} ({:.1}%)", snap.used_text, snap.total_text, snap.percent), if snap.percent > 85.0 { "orange" } else { "green" });
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if danger_btn(ui, t, "删除").clicked() {
                                delete_acc_id = Some(acc.id.clone());
                            }
                            if secondary_btn(ui, t, "编辑").clicked() {
                                app.account_editor.open = true;
                                app.account_editor.editing_id = Some(acc.id.clone());
                                app.account_editor.form = acc.clone();
                            }
                            if !acc.portal_url.is_empty() && primary_btn(ui, t, "🌐 独立浏览器登录").clicked() {
                                match app.core.open_account_browser(&acc.profile_id, &acc.portal_url) {
                                    Ok(_) => app.toast("已在独立隔离浏览器窗口打开控制台", "green"),
                                    Err(e) => app.toast(e.error, "red"),
                                }
                            }
                            if !acc.subscription_url.is_empty() && secondary_btn(ui, t, "🔄 同步订阅头").clicked() && !app.demo_mode {
                                let core = Arc::clone(&app.core);
                                let aid = acc.id.clone();
                                let sub = acc.subscription_url.clone();
                                app.spawn_dedup(format!("sub:{aid}"), async move {
                                    AsyncEvent::SubSynced {
                                        account_id: aid,
                                        res: core.sync_subscription_traffic(&sub, false).await.map_err(|e| e.error),
                                    }
                                });
                            }
                            if secondary_btn(ui, t, "📋 识别粘贴流量").clicked() {
                                paste_parse_acc_id = Some(acc.id.clone());
                            }
                        });
                    });
                });
                ui.add_space(4.0);
            }
            if let Some(aid) = paste_parse_acc_id {
                // 使用 egui 剪贴板读取或提示
                app.toast("请在编辑弹窗粘贴控制台页面文本，或点击订阅头同步", "blue");
                if let Some(acc) = app.config.provider_accounts.iter().find(|a| a.id == aid) {
                    app.account_editor.open = true;
                    app.account_editor.editing_id = Some(acc.id.clone());
                    app.account_editor.form = acc.clone();
                }
            }
            if let Some(did) = delete_acc_id {
                app.config.provider_accounts.retain(|a| a.id != did);
                if !app.demo_mode {
                    let accs = app.config.provider_accounts.clone();
                    let core = Arc::clone(&app.core);
                    app.spawn_bg(async move {
                        let res = core.save_provider_accounts(accs).await.map(|_| Value::Null).map_err(|e| e.error);
                        AsyncEvent::ActionDone { key: "del_acc".into(), ok_msg: Some("已删除账号卡片".into()), res, refresh_tab: false }
                    });
                }
            }
        }
    });
    ui.add_space(t.gap);

    // 3. 托管机器池（按服务商分组 / 平铺切换）
    card(ui, t, |ui| {
        ui.horizontal_wrapped(|ui| {
            section_header(ui, t, "托管服务器与家宽 NAT 清单", "统一管理主 VPS、扩展独立 VPS 与家宽 NAT，支持主副互换与 TCP 测速");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary_btn(ui, t, "+ 新增机器").clicked() {
                    app.machine_editor.open = true;
                    app.machine_editor.editing_id = None;
                    app.machine_editor.is_primary = false;
                    app.machine_editor.quick_paste.clear();
                    app.machine_editor.probe_status.clear();
                    app.machine_editor.form = NatNodeConfig {
                        id: format!("node_{}", &uuid::Uuid::new_v4().simple().to_string()[..8]),
                        node_role: "vps".into(),
                        ssh_port: 22,
                        ..Default::default()
                    };
                }
                if secondary_btn(ui, t, if app.assets_grouped { "切换平铺" } else { "按厂家分组" }).clicked() {
                    app.assets_grouped = !app.assets_grouped;
                }
            });
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for (k, lbl) in [("all", "全部"), ("vps", "独立 VPS"), ("nat", "家宽 NAT")] {
                let b = if app.assets_filter_role == k { primary_btn(ui, t, lbl) } else { secondary_btn(ui, t, lbl) };
                if b.clicked() {
                    app.assets_filter_role = k.into();
                }
            }
            ui.add(egui::TextEdit::singleline(&mut app.assets_search).hint_text("搜索名称 / 厂家 / IP / 地区..."));
        });
        ui.add_space(8.0);

        let filtered = filter_node_pool(&pool, &app.assets_filter_role, "all", &app.assets_search);
        if app.assets_grouped {
            for (provider, list) in group_nodes_by_provider(&filtered) {
                ui.label(RichText::new(format!("🏷️ {provider} ({} 台)", list.len())).strong().size(13.0).color(t.text_2));
                ui.add_space(3.0);
                for n in list {
                    render_machine_row(ui, app, t, &n);
                }
                ui.add_space(6.0);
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
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("{} {}", country_flag(&n.region), n.name)).strong().size(14.0));
            pill(ui, t, if n.is_primary { "主 VPS" } else if n.node_role == "vps" { "独立 VPS" } else { "家宽 NAT" }, if n.node_role == "nat" { "purple" } else { "blue" });
            ui.label(RichText::new(format!("{}:{} (SSH:{})", n.host, n.service_port, n.ssh_port)).size(12.0).color(t.muted));
            pill(ui, t, &exp.text, exp.tone);
            if let Some(pr) = &ping_res {
                let ok = pr.get("reachable").and_then(Value::as_bool).unwrap_or(false);
                let ms = pr.get("ms").and_then(Value::as_f64).unwrap_or(0.0);
                let tcp_lbl = if ok { format!("TCP {ms:.0}ms") } else { "TCP 不可达".into() };
                pill(ui, t, &tcp_lbl, if ok { "green" } else { "red" });
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if n.is_primary {
                    if danger_btn(ui, t, "解绑主机").clicked() && !app.demo_mode {
                        let refs = find_presets_referencing_node(&app.config, MAIN_VPS_NODE_ID);
                        if !refs.is_empty() {
                            app.toast(format!("提示：导出方案 {} 曾引用主 VPS", refs.join(",")), "orange");
                        }
                        let core = Arc::clone(&app.core);
                        app.spawn_dedup("unbind_primary", async move {
                            let res = core.unbind_primary_vps().await.map(|_| Value::Null).map_err(|e| e.error);
                            AsyncEvent::ActionDone { key: "unbind_primary".into(), ok_msg: Some("已解绑主 VPS".into()), res, refresh_tab: true }
                        });
                    }
                } else {
                    if danger_btn(ui, t, "删除").clicked() {
                        app.config.nat_nodes.retain(|x| x.id != n.id);
                        if !app.demo_mode {
                            let list = app.config.nat_nodes.clone();
                            let core = Arc::clone(&app.core);
                            app.spawn_bg(async move {
                                let res = core.save_nat_nodes(list).await.map(|_| Value::Null).map_err(|e| e.error);
                                AsyncEvent::ActionDone { key: "del_node".into(), ok_msg: Some("已删除节点".into()), res, refresh_tab: true }
                            });
                        }
                    }
                    if n.node_role == "vps" && secondary_btn(ui, t, "设为主 VPS").clicked() && !app.demo_mode {
                        let core = Arc::clone(&app.core);
                        let nid = n.id.clone();
                        app.spawn_dedup("promote_primary", async move {
                            let res = core.promote_node_to_primary(nid).await.map(|_| Value::Null).map_err(|e| e.error);
                            AsyncEvent::ActionDone { key: "promote_primary".into(), ok_msg: Some("主副机已原子互换".into()), res, refresh_tab: true }
                        });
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
                        app.config.nat_nodes.iter().find(|x| x.id == n.id).cloned().unwrap_or_default()
                    };
                }
                if secondary_btn(ui, t, "⚡ TCP 测速").clicked() {
                    let nid = n.id.clone();
                    let host = n.host.clone();
                    let port = if n.service_port > 0 { n.service_port } else { n.ssh_port };
                    if app.demo_mode {
                        app.tcp_ping_by_node.insert(nid, serde_json::json!({ "reachable": true, "ms": 48.0 }));
                    } else {
                        let core = Arc::clone(&app.core);
                        app.spawn_dedup(format!("tcpping:{nid}"), async move {
                            let res = core.tcp_ping_host(&host, port).await.map_err(|e| e.error);
                            AsyncEvent::TcpPinged { node_id: nid, res }
                        });
                    }
                }
            });
        });
    });
    ui.add_space(4.0);
}

pub fn render_editors(ctx: &egui::Context, app: &mut NodeDeckApp, t: &ThemeTokens) {
    // 机器统一编辑弹窗（支持智能粘贴 + SSH 只读快填 + 免密向导）
    if app.machine_editor.open {
        let mut open = app.machine_editor.open;
        egui::Window::new(if app.machine_editor.editing_id.is_some() { "编辑托管机器" } else { "新增托管机器" })
            .open(&mut open)
            .default_width(560.0)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("智能粘贴 (分享链接 / ssh 命令):");
                    ui.text_edit_singleline(&mut app.machine_editor.quick_paste);
                    if secondary_btn(ui, t, "解析快填").clicked() {
                        let parsed = parse_quick_import_text(&app.machine_editor.quick_paste);
                        if parsed.matched {
                            if let Some(ip) = parsed.public_ip { app.machine_editor.form.public_ip = ip; }
                            if let Some(p) = parsed.service_port { app.machine_editor.form.service_port = p; }
                            if let Some(sp) = parsed.ssh_port { app.machine_editor.form.ssh_port = sp; }
                            if let Some(u) = parsed.ssh_user { app.machine_editor.form.ssh_user = u; }
                            if let Some(nm) = parsed.name { app.machine_editor.form.name = nm; }
                            if let Some(pbk) = parsed.reality_public_key { app.machine_editor.form.reality_public_key = pbk; }
                            app.toast(parsed.summary, "green");
                        } else {
                            app.toast(parsed.summary, "orange");
                        }
                    }
                });
                ui.separator();

                egui::Grid::new("machine_edit_grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("机器名称"); ui.text_edit_singleline(&mut app.machine_editor.form.name); ui.end_row();
                    ui.label("机器类型");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut app.machine_editor.form.node_role, "vps".into(), "独立 VPS");
                        ui.radio_value(&mut app.machine_editor.form.node_role, "nat".into(), "家宽 NAT");
                    });
                    ui.end_row();
                    ui.label("拓扑角色");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut app.machine_editor.form.topology_role, "front".into(), "前置中转");
                        ui.radio_value(&mut app.machine_editor.form.topology_role, "landing".into(), "落地出口");
                        ui.radio_value(&mut app.machine_editor.form.topology_role, "standalone".into(), "单跳直连");
                    });
                    ui.end_row();
                    ui.label("公网 IP / 域名"); ui.text_edit_singleline(&mut app.machine_editor.form.public_ip); ui.end_row();
                    ui.label("SSH 端口 / 用户名");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut app.machine_editor.form.ssh_port).range(0..=65535));
                        ui.text_edit_singleline(&mut app.machine_editor.form.ssh_user);
                    });
                    ui.end_row();
                    ui.label("SSH 私钥路径 (留空继承)"); ui.text_edit_singleline(&mut app.machine_editor.form.ssh_key_path); ui.end_row();
                    ui.label("服务端口 / 地区");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut app.machine_editor.form.service_port).range(0..=65535));
                        ui.text_edit_singleline(&mut app.machine_editor.form.region);
                    });
                    ui.end_row();
                    ui.label("服务商 / 周期价格 (¥)");
                    ui.horizontal(|ui| {
                        ui.text_edit_singleline(&mut app.machine_editor.form.provider_name);
                        ui.add(egui::DragValue::new(&mut app.machine_editor.form.price_cny).speed(1.0));
                    });
                    ui.end_row();
                    ui.label("到期日 (YYYY-MM-DD)"); ui.text_edit_singleline(&mut app.machine_editor.form.expires_at); ui.end_row();
                });

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if secondary_btn(ui, t, "🔍 SSH 只读快填探测").clicked() && !app.demo_mode {
                        let target = SshTarget {
                            node_id: app.machine_editor.form.id.clone(),
                            host: app.machine_editor.form.public_ip.clone(),
                            ssh_port: app.machine_editor.form.ssh_port.max(22),
                            user: if app.machine_editor.form.ssh_user.is_empty() { "root".into() } else { app.machine_editor.form.ssh_user.clone() },
                            key_path: if app.machine_editor.form.ssh_key_path.is_empty() { app.config.key_path.clone() } else { app.machine_editor.form.ssh_key_path.clone() },
                        };
                        let core = Arc::clone(&app.core);
                        app.machine_editor.probe_status = "正在只读探测...".into();
                        app.spawn_dedup("quick_fill", async move {
                            AsyncEvent::QuickFillProbed(core.probe_ssh_quick_fill(&target).await.map_err(|e| e.error))
                        });
                    }
                    if secondary_btn(ui, t, "🔑 一键配置 SSH 免密").clicked() && !app.demo_mode {
                        let target = SshTarget {
                            node_id: app.machine_editor.form.id.clone(),
                            host: app.machine_editor.form.public_ip.clone(),
                            ssh_port: app.machine_editor.form.ssh_port.max(22),
                            user: if app.machine_editor.form.ssh_user.is_empty() { "root".into() } else { app.machine_editor.form.ssh_user.clone() },
                            key_path: if app.machine_editor.form.ssh_key_path.is_empty() { app.config.key_path.clone() } else { app.machine_editor.form.ssh_key_path.clone() },
                        };
                        match app.core.launch_ssh_wizard(&target) {
                            Ok(_) => app.toast("已弹出系统终端执行 SSH 公钥免密配置", "green"),
                            Err(e) => app.toast(e.error, "red"),
                        }
                    }
                    if !app.machine_editor.probe_status.is_empty() {
                        ui.label(RichText::new(&app.machine_editor.probe_status).size(12.0).color(t.muted));
                    }
                });

                ui.separator();
                ui.horizontal(|ui| {
                    if primary_btn(ui, t, "保存机器").clicked() {
                        let form = app.machine_editor.form.clone();
                        if app.machine_editor.is_primary {
                            app.config.name = form.name;
                            app.config.provider_name = form.provider_name;
                            app.config.region = form.region;
                            app.config.topology_role = form.topology_role;
                            app.config.host = form.public_ip;
                            app.config.service_port = form.service_port;
                            app.config.ssh_port = form.ssh_port;
                            app.config.user = form.ssh_user;
                            app.config.key_path = form.ssh_key_path;
                            app.config.price_cny = form.price_cny;
                            app.config.expires_at = form.expires_at;
                            if !app.demo_mode {
                                let next = app.config.clone();
                                let core = Arc::clone(&app.core);
                                app.spawn_bg(async move {
                                    let res = core.save_config(next).await.map(|_| Value::Null).map_err(|e| e.error);
                                    AsyncEvent::ActionDone { key: "save_cfg".into(), ok_msg: Some("主 VPS 配置已保存".into()), res, refresh_tab: true }
                                });
                            }
                        } else {
                            if let Some(pos) = app.config.nat_nodes.iter().position(|x| x.id == form.id) {
                                app.config.nat_nodes[pos] = form;
                            } else {
                                app.config.nat_nodes.push(form);
                            }
                            if !app.demo_mode {
                                let list = app.config.nat_nodes.clone();
                                let core = Arc::clone(&app.core);
                                app.spawn_bg(async move {
                                    let res = core.save_nat_nodes(list).await.map(|_| Value::Null).map_err(|e| e.error);
                                    AsyncEvent::ActionDone { key: "save_nodes".into(), ok_msg: Some("机器配置已保存".into()), res, refresh_tab: true }
                                });
                            }
                        }
                        app.machine_editor.open = false;
                    }
                    if secondary_btn(ui, t, "取消").clicked() {
                        app.machine_editor.open = false;
                    }
                });
            });
        if !open {
            app.machine_editor.open = false;
        }
    }

    // 服务商账号编辑弹窗（含剪贴板流量文本一次性解析）
    if app.account_editor.open {
        let mut open = app.account_editor.open;
        let mut traffic_paste_buf = String::new();
        egui::Window::new("服务商 / 订阅账号卡片")
            .open(&mut open)
            .default_width(500.0)
            .collapsible(false)
            .show(ctx, |ui| {
                egui::Grid::new("acc_edit_grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("名称"); ui.text_edit_singleline(&mut app.account_editor.form.name); ui.end_row();
                    ui.label("分类");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut app.account_editor.form.category, "airport".into(), "代理订阅");
                        ui.radio_value(&mut app.account_editor.form.category, "vps".into(), "独享 VPS");
                        ui.radio_value(&mut app.account_editor.form.category, "nat".into(), "家宽 NAT");
                    });
                    ui.end_row();
                    ui.label("隔离档 ID"); ui.text_edit_singleline(&mut app.account_editor.form.profile_id); ui.end_row();
                    ui.label("控制台网址"); ui.text_edit_singleline(&mut app.account_editor.form.portal_url); ui.end_row();
                    ui.label("订阅 URL (可选)"); ui.text_edit_singleline(&mut app.account_editor.form.subscription_url); ui.end_row();
                    ui.label("周期价 (¥) / 到期日");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut app.account_editor.form.price_cny).speed(1.0));
                        ui.text_edit_singleline(&mut app.account_editor.form.expires_at);
                    });
                    ui.end_row();
                    ui.label("粘贴页面流量文本");
                    ui.horizontal(|ui| {
                        ui.text_edit_singleline(&mut traffic_paste_buf);
                        if !traffic_paste_buf.is_empty() {
                            if let Some(snap) = parse_traffic_text(&traffic_paste_buf) {
                                if !snap.expires_at.is_empty() {
                                    app.account_editor.form.expires_at = snap.expires_at.clone();
                                }
                                app.account_editor.form.traffic_snapshot = Some(snap);
                                app.toast("已从文本解析出流量与到期日", "green");
                            }
                        }
                    });
                    ui.end_row();
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if primary_btn(ui, t, "保存账号").clicked() {
                        let form = app.account_editor.form.clone();
                        if let Some(pos) = app.config.provider_accounts.iter().position(|a| a.id == form.id) {
                            app.config.provider_accounts[pos] = form;
                        } else {
                            app.config.provider_accounts.push(form);
                        }
                        if !app.demo_mode {
                            let accs = app.config.provider_accounts.clone();
                            let core = Arc::clone(&app.core);
                            app.spawn_bg(async move {
                                let res = core.save_provider_accounts(accs).await.map(|_| Value::Null).map_err(|e| e.error);
                                AsyncEvent::ActionDone { key: "save_acc".into(), ok_msg: Some("账号卡片已保存".into()), res, refresh_tab: false }
                            });
                        }
                        app.account_editor.open = false;
                    }
                    if secondary_btn(ui, t, "取消").clicked() {
                        app.account_editor.open = false;
                    }
                });
            });
        if !open {
            app.account_editor.open = false;
        }
    }
}
