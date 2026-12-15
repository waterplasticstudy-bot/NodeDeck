//! 节点引擎与 10 协议入站管理视图（支持原子增删改、备份回滚、13 域防送中开关与加密远端面板）

use crate::state::{AsyncEvent, NodeDeckApp, QrModal};
use eframe::egui::{self, RichText, Ui};
use nodedeck_core::alpine::InboundMutateInput;
use nodedeck_domain::client_export::{render_single_proxy_yaml, ExportNodeCtx};
use nodedeck_domain::constants::{PROTOCOL_SPECS, TLS_INBOUND_PROTOS};
use nodedeck_domain::format::{build_standard_node_link, describe_singbox_rule, NodeLinkInput};
use nodedeck_domain::node_pool::{get_managed_node, is_monitor_only};
use nodedeck_domain::qr::encode_qr;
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
        empty_state(ui, t, "尚未选择节点", "请先在左侧选择或绑定托管服务器。");
        return;
    }
    let node = get_managed_node(&app.config, &nid);
    if node.as_ref().is_some_and(is_monitor_only) {
        empty_state(ui, t, "纯监控 / WireGuard 隧道节点", "此节点标记为纯系统与隧道监控模式，未托管 sing-box 入站配置。");
        return;
    }

    ui.horizontal_wrapped(|ui| {
        if primary_btn(ui, t, "+ 新增协议入站").clicked() {
            app.inbound_editor.open = true;
            app.inbound_editor.is_edit = false;
            app.inbound_editor.orig_tag.clear();
            app.inbound_editor.proto = "vless".into();
            app.inbound_editor.tag = "vless-reality-in".into();
            app.inbound_editor.port = 9443;
            app.inbound_editor.sni = "www.microsoft.com".into();
            app.inbound_editor.username = "user".into();
            app.inbound_editor.cert_mode = "acme_native".into();
            app.inbound_editor.ws_path = "/nodedeck".into();
        }
        if secondary_btn(ui, t, "🔄 刷新配置").clicked() {
            app.refresh_current_tab();
        }
        if secondary_btn(ui, t, "🔁 重启 sing-box").clicked() && !app.demo_mode {
            let core = Arc::clone(&app.core);
            let n1 = nid.clone();
            app.spawn_dedup(format!("svc:{nid}"), async move {
                let res = core.run_service_action(&n1, "restart").await.map_err(|e| e.error);
                AsyncEvent::ActionDone { key: format!("svc:{n1}"), ok_msg: Some("sing-box 已重启".into()), res, refresh_tab: true }
            });
        }
        if secondary_btn(ui, t, "📊 加密远端面板").clicked() {
            if app.demo_mode {
                app.toast("Demo 模式无真实远端隧道，请切回真实节点使用", "blue");
            } else {
                let core = Arc::clone(&app.core);
                let n1 = nid.clone();
                app.spawn_dedup("open_remote_panel", async move {
                    AsyncEvent::RemotePanelOpened(core.open_remote_panel(&n1).await.map_err(|e| e.error))
                });
            }
        }
        if secondary_btn(ui, t, "🚀 从零搭建向导").clicked() {
            app.wizard.reset_for(nid.clone());
        }
    });
    ui.add_space(t.gap);

    let Some(cfg_val) = app.singbox_by_node.get(&nid).cloned() else {
        notice_box(ui, t, "blue", "正在加载远端 sing-box 引擎配置...");
        return;
    };

    // 引擎信息 + 防送中开关 + 备份恢复
    card(ui, t, |ui| {
        let ver = cfg_val.get("version").and_then(Value::as_str).unwrap_or("未知");
        let path = cfg_val.get("configPath").and_then(Value::as_str).unwrap_or("/etc/sing-box/config.json");
        let anti = cfg_val.get("antichina").and_then(Value::as_bool).unwrap_or(false);
        ui.horizontal_wrapped(|ui| {
            pill(ui, t, &format!("sing-box {ver}"), "blue");
            ui.label(RichText::new(path).size(12.0).color(t.muted));
            let anti_btn = if anti { primary_btn(ui, t, "🛡️ 13域防定位：已开启") } else { secondary_btn(ui, t, "🛡️ 13域防定位：未开启") };
            if anti_btn.clicked() && !app.demo_mode {
                let core = Arc::clone(&app.core);
                let n1 = nid.clone();
                app.spawn_dedup(format!("anti:{nid}"), async move {
                    let res = core.toggle_antichina(&n1, !anti).await.map_err(|e| e.error);
                    AsyncEvent::ActionDone { key: format!("anti:{n1}"), ok_msg: Some("已切换 13 域防定位拦截".into()), res, refresh_tab: true }
                });
            }
            if let Some(baks) = cfg_val.get("backups").and_then(Value::as_array) {
                if let Some(latest) = baks.first().and_then(Value::as_str) {
                    if secondary_btn(ui, t, "⏪ 回滚最近备份").clicked() && !app.demo_mode {
                        let core = Arc::clone(&app.core);
                        let n1 = nid.clone();
                        let b = latest.to_string();
                        app.spawn_dedup(format!("restore:{nid}"), async move {
                            let res = core.restore_singbox_backup(&n1, &b).await.map_err(|e| e.error);
                            AsyncEvent::ActionDone { key: format!("restore:{n1}"), ok_msg: Some(format!("已恢复备份 {b}")), res, refresh_tab: true }
                        });
                    }
                }
            }
        });
    });
    ui.add_space(t.gap);

    // 入站列表
    let host = node.as_ref().map(|n| n.host.clone()).unwrap_or_default();
    let node_name = node.as_ref().map(|n| n.name.clone()).unwrap_or_default();
    let pbk = node.as_ref().map(|n| n.reality_public_key.clone()).unwrap_or_default();

    if let Some(inbounds) = cfg_val.get("inbounds").and_then(Value::as_array) {
        if inbounds.is_empty() {
            empty_state(ui, t, "当前节点尚无代理入站", "点击上方「+ 新增协议入站」或「🚀 从零搭建向导」快速创建。");
        }
        for inb in inbounds {
            let tag = inb.get("tag").and_then(Value::as_str).unwrap_or("");
            let proto = inb.get("type").and_then(Value::as_str).unwrap_or("");
            let port = inb.get("listenPort").and_then(Value::as_u64).unwrap_or(0) as u16;
            let sni = inb.get("sni").and_then(Value::as_str).unwrap_or("");
            let sid = inb.get("shortId").and_then(Value::as_str).unwrap_or("");
            let users = inb.get("usersDetail").and_then(Value::as_array).cloned().unwrap_or_default();
            let first_u = users.first();
            let uname = first_u.and_then(|u| u.get("name").or_else(|| u.get("username")).and_then(Value::as_str)).unwrap_or("");
            let uuid_s = first_u.and_then(|u| u.get("uuid").and_then(Value::as_str)).unwrap_or("");
            let pwd_s = first_u.and_then(|u| u.get("password").and_then(Value::as_str)).unwrap_or("");

            card(ui, t, |ui| {
                ui.horizontal_wrapped(|ui| {
                    pill(ui, t, &proto.to_ascii_uppercase(), "blue");
                    ui.label(RichText::new(tag).strong().size(14.5));
                    pill(ui, t, &format!("端口 :{port}"), "teal");
                    if !sni.is_empty() {
                        pill(ui, t, &format!("SNI {sni}"), "gray");
                    }
                    pill(ui, t, &format!("{} 位成员", users.len()), "purple");

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if danger_btn(ui, t, "删除").clicked() && !app.demo_mode {
                            let core = Arc::clone(&app.core);
                            let n1 = nid.clone();
                            let tag_s = tag.to_string();
                            let req = InboundMutateInput {
                                op: "delete_inbound".into(),
                                tag: Some(tag_s.clone()),
                                orig_tag: Some(tag_s.clone()),
                                ..Default::default()
                            };
                            app.spawn_dedup(format!("del_inb:{tag_s}"), async move {
                                let res = core.mutate_node_inbound(&n1, req).await.map_err(|e| e.error);
                                AsyncEvent::ActionDone { key: format!("del_inb:{tag_s}"), ok_msg: Some("已删除入站并重载".into()), res, refresh_tab: true }
                            });
                        }
                        if secondary_btn(ui, t, "📱 二维码 / YAML").clicked() {
                            let link = build_standard_node_link(&NodeLinkInput {
                                proto: proto.into(),
                                host: host.clone(),
                                port,
                                node_name: node_name.clone(),
                                tag: tag.into(),
                                username: uname.into(),
                                uuid: uuid_s.into(),
                                password: pwd_s.into(),
                                sni: sni.into(),
                                public_key: pbk.clone(),
                                short_id: sid.into(),
                                ..Default::default()
                            });
                            let yaml = render_single_proxy_yaml(&ExportNodeCtx {
                                node_name: node_name.clone(),
                                landing_name: format!("{node_name}-{tag}"),
                                proto: proto.into(),
                                host: host.clone(),
                                port,
                                username: uname.into(),
                                credential: if !uuid_s.is_empty() { uuid_s.into() } else { pwd_s.into() },
                                password: pwd_s.into(),
                                sni: sni.into(),
                                public_key: pbk.clone(),
                                short_id: sid.into(),
                                direct_landing: true,
                                ..Default::default()
                            });
                            app.qr_modal = Some(QrModal {
                                title: format!("{node_name} · {tag}"),
                                matrix: encode_qr(&link),
                                link,
                                yaml,
                            });
                        }
                    });
                });
            });
            ui.add_space(6.0);
        }
    }

    // 路由规则摘要
    if let Some(rules) = cfg_val.get("routeRules").and_then(Value::as_array) {
        if !rules.is_empty() {
            ui.add_space(4.0);
            card(ui, t, |ui| {
                section_header(ui, t, "生效路由防护规则", "自动语义化翻译当前 sing-box 路由表");
                ui.add_space(6.0);
                for r in rules.iter().take(12) {
                    let (title, desc, tone) = describe_singbox_rule(r);
                    ui.horizontal_wrapped(|ui| {
                        pill(ui, t, &title, tone);
                        ui.label(RichText::new(desc).size(12.0).color(t.muted));
                    });
                }
            });
        }
    }
}

pub fn render_inbound_modal(ctx: &egui::Context, app: &mut NodeDeckApp, t: &ThemeTokens) {
    if !app.inbound_editor.open {
        return;
    }
    let mut open = app.inbound_editor.open;
    egui::Window::new(if app.inbound_editor.is_edit { "编辑协议入站" } else { "新增协议入站（支持 10 协议）" })
        .open(&mut open)
        .default_width(540.0)
        .collapsible(false)
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                for spec in PROTOCOL_SPECS.iter().filter(|p| p.id != "wireguard") {
                    let active = app.inbound_editor.proto == spec.id;
                    let b = if active { primary_btn(ui, t, spec.short_label) } else { secondary_btn(ui, t, spec.short_label) };
                    if b.clicked() {
                        app.inbound_editor.proto = spec.id.into();
                        app.inbound_editor.tag = spec.default_tag.into();
                        app.inbound_editor.port = spec.default_port;
                    }
                }
            });
            ui.add_space(8.0);
            egui::Grid::new("inb_edit_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label("入站 Tag");
                ui.text_edit_singleline(&mut app.inbound_editor.tag);
                ui.end_row();
                ui.label("监听端口");
                ui.add(egui::DragValue::new(&mut app.inbound_editor.port).range(1..=65535));
                ui.end_row();
                ui.label("初始用户名");
                ui.text_edit_singleline(&mut app.inbound_editor.username);
                ui.end_row();
                ui.label("密码/留空自动生成");
                ui.text_edit_singleline(&mut app.inbound_editor.password);
                ui.end_row();
                ui.label("SNI / 域名");
                ui.text_edit_singleline(&mut app.inbound_editor.sni);
                ui.end_row();
                ui.label("跳过 UFW 自动放行");
                ui.checkbox(&mut app.inbound_editor.skip_ufw, "仅改配置，不动 UFW");
                ui.end_row();
            });

            if TLS_INBOUND_PROTOS.contains(&app.inbound_editor.proto.as_str()) {
                ui.add_space(6.0);
                sub_panel(ui, t, |ui| {
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut app.inbound_editor.cert_mode, "acme_native".into(), "ACME");
                        ui.radio_value(&mut app.inbound_editor.cert_mode, "existing_files".into(), "已有证书");
                        ui.radio_value(&mut app.inbound_editor.cert_mode, "origin_pem".into(), "Origin PEM");
                    });
                    ui.horizontal(|ui| {
                        ui.label("域名");
                        ui.text_edit_singleline(&mut app.inbound_editor.domain);
                    });
                    if app.inbound_editor.cert_mode == "acme_native" {
                        ui.horizontal(|ui| {
                            ui.label("邮箱");
                            ui.text_edit_singleline(&mut app.inbound_editor.email);
                        });
                    } else if app.inbound_editor.cert_mode == "existing_files" {
                        ui.horizontal(|ui| { ui.label("证书路径"); ui.text_edit_singleline(&mut app.inbound_editor.cert_path); });
                        ui.horizontal(|ui| { ui.label("私钥路径"); ui.text_edit_singleline(&mut app.inbound_editor.key_path); });
                    } else {
                        ui.label("Cert PEM");
                        ui.add(egui::TextEdit::multiline(&mut app.inbound_editor.cert_pem).desired_rows(2));
                        ui.label("Key PEM");
                        ui.add(egui::TextEdit::multiline(&mut app.inbound_editor.key_pem).desired_rows(2));
                    }
                });
            }

            ui.separator();
            ui.horizontal(|ui| {
                if primary_btn(ui, t, "保存并原子重载").clicked() {
                    if app.demo_mode {
                        app.inbound_editor.open = false;
                        app.toast("Demo：入站配置已保存", "green");
                    } else {
                        let req = app.build_inbound_mutate(if app.inbound_editor.is_edit { "edit_inbound" } else { "add_inbound" });
                        let core = Arc::clone(&app.core);
                        let nid = app.active_node_id.clone();
                        app.inbound_editor.open = false;
                        app.spawn_dedup("mutate_inb", async move {
                            let res = core.mutate_node_inbound(&nid, req).await.map_err(|e| e.error);
                            AsyncEvent::ActionDone { key: "mutate_inb".into(), ok_msg: Some("入站已生效并校验通过".into()), res, refresh_tab: true }
                        });
                    }
                }
                if secondary_btn(ui, t, "取消").clicked() {
                    app.inbound_editor.open = false;
                }
            });
        });
    if !open {
        app.inbound_editor.open = false;
    }
}
