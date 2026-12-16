//! 节点引擎与 10 协议入站管理视图（支持原子增删改、备份回滚、13 域防送中开关与加密远端面板）

use crate::state::{AsyncEvent, ConfirmAction, NodeDeckApp, QrModal};
use eframe::egui::{self, RichText, Ui};
use nodedeck_core::alpine::InboundMutateInput;
use nodedeck_domain::client_export::{render_single_proxy_yaml, ExportNodeCtx};
use nodedeck_domain::constants::{
    DEFAULT_SNI, DEFAULT_VPS_SINGBOX_CONFIG, DEFAULT_WS_PATH, PROTOCOL_SPECS, TLS_INBOUND_PROTOS,
};
use nodedeck_domain::format::{build_standard_node_link, describe_singbox_rule, NodeLinkInput};
use nodedeck_domain::node_pool::{get_managed_node, is_monitor_only};
use nodedeck_domain::qr::encode_qr;
use nodedeck_ui_kit::layout::{centered_modal, split_row};
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::ui_config::{components, layout, management, typography};
use nodedeck_ui_kit::widgets::{
    action_btn, card, empty_state, notice_box_with_action, pill, primary_btn, secondary_btn, section_header,
    sub_panel, ButtonStyle,
};
use serde_json::Value;
use std::sync::Arc;

pub(crate) fn execute_confirm(app: &mut NodeDeckApp, action: ConfirmAction) {
    let ConfirmAction::DeleteInbound { node_id, tag } = action else {
        unreachable!("inbound confirmation action");
    };
    if app.demo_mode {
        if let Some(inbounds) = app
            .singbox_by_node
            .get_mut(&node_id)
            .and_then(|v| v["inbounds"].as_array_mut())
        {
            inbounds.retain(|i| i["tag"].as_str() != Some(&tag));
        }
        app.sync_demo_inbounds(&node_id);
        app.toast("Demo：已删除协议入站", "green");
    } else {
        let core = Arc::clone(&app.core);
        let request = InboundMutateInput {
            op: "delete".into(),
            tag: Some(tag.clone()),
            orig_tag: Some(tag.clone()),
            ..Default::default()
        };
        app.spawn_dedup(format!("del_inb:{node_id}:{tag}"), async move {
            let res = core
                .mutate_node_inbound(&node_id, request)
                .await
                .map_err(|e| e.error);
            AsyncEvent::ActionDone {
                key: format!("del_inb:{node_id}:{tag}"),
                ok_msg: Some("已删除入站并重载".into()),
                res,
                refresh_tab: true,
            }
        });
    }
}

pub fn render(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    let nid = app.active_node_id.clone();
    if nid.is_empty() {
        empty_state(ui, t, "尚未选择节点", "请先在左侧选择或绑定托管服务器。");
        return;
    }
    let node = get_managed_node(&app.config, &nid);
    if node.as_ref().is_some_and(is_monitor_only) {
        empty_state(
            ui,
            t,
            "纯监控 / WireGuard 隧道节点",
            "此节点标记为纯系统与隧道监控模式，未托管 sing-box 入站配置。",
        );
        return;
    }

    ui.horizontal_wrapped(|ui| {
        if primary_btn(ui, t, "+ 新增协议入站").clicked() {
            app.inbound_editor = Default::default();
            app.inbound_editor.open = true;
            app.inbound_editor.is_edit = false;
            app.inbound_editor.orig_tag.clear();
            app.inbound_editor.proto = PROTOCOL_SPECS[0].id.into();
            app.inbound_editor.tag = PROTOCOL_SPECS[0].default_tag.into();
            app.inbound_editor.port = PROTOCOL_SPECS[0].default_port;
            app.inbound_editor.sni = DEFAULT_SNI.into();
            app.inbound_editor.username = "user".into();
            app.inbound_editor.cert_mode = "acme_native".into();
            app.inbound_editor.ws_path = DEFAULT_WS_PATH.into();
        }
        if action_btn(
            ui,
            t,
            "🔄 刷新配置",
            app.is_busy(&format!("singbox:{nid}")),
            ButtonStyle::Secondary,
        )
        .clicked()
        {
            app.refresh_current_tab();
            if app.demo_mode {
                app.toast("演示协议已刷新", "green");
            }
        }
        if action_btn(
            ui,
            t,
            "🔁 重启 sing-box",
            app.is_busy(&format!("svc:{nid}")),
            ButtonStyle::Secondary,
        )
        .clicked()
        {
            if app.demo_mode {
                app.toast("Demo：sing-box 已重启", "green");
            } else {
                let core = Arc::clone(&app.core);
                let n1 = nid.clone();
                app.spawn_dedup(format!("svc:{nid}"), async move {
                    let res = core.run_service_action(&n1, "restart").await.map_err(|e| e.error);
                    AsyncEvent::ActionDone {
                        key: format!("svc:{n1}"),
                        ok_msg: Some("sing-box 已重启".into()),
                        res,
                        refresh_tab: true,
                    }
                });
            }
        }
        if action_btn(
            ui,
            t,
            "📊 加密远端面板",
            app.is_busy("open_remote_panel"),
            ButtonStyle::Secondary,
        )
        .clicked()
        {
            if app.demo_mode {
                let port = nodedeck_domain::constants::DEFAULT_CLASH_API_PORT;
                app.remote_panel.info = Some(nodedeck_core::tunnel::TunnelInfo {
                    node_id: nid.clone(),
                    node_name: node.as_ref().map(|n| n.name.clone()).unwrap_or_default(),
                    local_port: port,
                    remote_port: port,
                });
                let connections = app
                    .audit_by_node
                    .get(&nid)
                    .and_then(|audit| audit["connections"].as_array())
                    .into_iter()
                    .flatten()
                    .map(|conn| {
                        serde_json::json!({"metadata":{"host":conn["host"]}, "id":conn["id"],
                        "download":conn["download"], "upload":conn["upload"]})
                    })
                    .collect::<Vec<_>>();
                let rules = app
                    .singbox_by_node
                    .get(&nid)
                    .and_then(|v| v["routeRules"].as_array())
                    .into_iter()
                    .flatten()
                    .map(|rule| {
                        let (title, description, _) = describe_singbox_rule(rule);
                        serde_json::json!({"type":title,"payload":description,"proxy":rule["action"]})
                    })
                    .collect::<Vec<_>>();
                app.remote_panel.data = Some(
                    serde_json::json!({"connections":{"connections":connections},"rules":{"rules":rules}}),
                );
                app.remote_panel.open = true;
                app.toast("已打开离线演示面板", "blue");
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
        if notice_box_with_action(ui, t, "blue", "尚未获取 sing-box 配置，可等待加载或重试。").clicked()
        {
            app.refresh_current_tab();
        }
        return;
    };

    // 引擎信息 + 防送中开关 + 备份恢复
    card(ui, t, |ui| {
        let ver = cfg_val.get("version").and_then(Value::as_str).unwrap_or("未知");
        let path = cfg_val
            .get("configPath")
            .and_then(Value::as_str)
            .unwrap_or(DEFAULT_VPS_SINGBOX_CONFIG);
        let anti = cfg_val.get("antichina").and_then(Value::as_bool).unwrap_or(false);
        ui.horizontal_wrapped(|ui| {
            pill(ui, t, &format!("sing-box {ver}"), "blue");
            ui.label(RichText::new(path).size(typography::SMALL).color(t.muted));
            let anti_btn = action_btn(
                ui,
                t,
                if anti {
                    "🛡️ 13域防定位：已开启"
                } else {
                    "🛡️ 13域防定位：未开启"
                },
                app.is_busy(&format!("anti:{nid}")),
                ButtonStyle::Secondary,
            );
            if anti_btn.clicked() {
                if app.demo_mode {
                    if let Some(config) = app.singbox_by_node.get_mut(&nid) {
                        config["antichina"] = Value::Bool(!anti);
                    }
                    app.toast("Demo：已切换防定位开关", "green");
                } else {
                    let core = Arc::clone(&app.core);
                    let n1 = nid.clone();
                    app.spawn_dedup(format!("anti:{nid}"), async move {
                        let res = core.toggle_antichina(&n1, !anti).await.map_err(|e| e.error);
                        AsyncEvent::ActionDone {
                            key: format!("anti:{n1}"),
                            ok_msg: Some("已切换 13 域防定位拦截".into()),
                            res,
                            refresh_tab: true,
                        }
                    });
                }
            }
            if let Some(baks) = cfg_val.get("backups").and_then(Value::as_array) {
                if let Some(latest) = baks.first().and_then(Value::as_str) {
                    if action_btn(
                        ui,
                        t,
                        "⏪ 回滚最近备份",
                        app.is_busy(&format!("restore:{nid}")),
                        ButtonStyle::Secondary,
                    )
                    .clicked()
                    {
                        if app.demo_mode {
                            app.toast("Demo：已恢复最近备份", "green");
                        } else {
                            let core = Arc::clone(&app.core);
                            let n1 = nid.clone();
                            let b = latest.to_string();
                            app.spawn_dedup(format!("restore:{nid}"), async move {
                                let res = core.restore_singbox_backup(&n1, &b).await.map_err(|e| e.error);
                                AsyncEvent::ActionDone {
                                    key: format!("restore:{n1}"),
                                    ok_msg: Some(format!("已恢复备份 {b}")),
                                    res,
                                    refresh_tab: true,
                                }
                            });
                        }
                    }
                }
            }
        });
    });
    ui.add_space(t.gap);

    // 入站列表
    let host = node.as_ref().map(|n| n.host.clone()).unwrap_or_default();
    let node_name = node.as_ref().map(|n| n.name.clone()).unwrap_or_default();
    let pbk = node
        .as_ref()
        .map(|n| n.reality_public_key.clone())
        .unwrap_or_default();

    if let Some(inbounds) = cfg_val.get("inbounds").and_then(Value::as_array) {
        if inbounds.is_empty() {
            empty_state(
                ui,
                t,
                "当前节点尚无代理入站",
                "点击上方「+ 新增协议入站」或「🚀 从零搭建向导」快速创建。",
            );
        }
        for inb in inbounds {
            let tag = inb.get("tag").and_then(Value::as_str).unwrap_or("");
            let proto = inb.get("type").and_then(Value::as_str).unwrap_or("");
            let port = inb.get("listenPort").and_then(Value::as_u64).unwrap_or(0) as u16;
            let sni = inb.get("sni").and_then(Value::as_str).unwrap_or("");
            let sid = inb.get("shortId").and_then(Value::as_str).unwrap_or("");
            let users = inb
                .get("usersDetail")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let first_u = users.iter().find(|user| user["enabled"] != false);
            let uname = first_u
                .and_then(|u| {
                    u.get("name")
                        .or_else(|| u.get("username"))
                        .and_then(Value::as_str)
                })
                .unwrap_or("");
            let uuid_s = first_u
                .and_then(|u| u.get("uuid").and_then(Value::as_str))
                .unwrap_or("");
            let pwd_s = first_u
                .and_then(|u| u.get("password").and_then(Value::as_str))
                .unwrap_or("");

            card(ui, t, |ui| {
                split_row(
                    ui,
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            pill(ui, t, &proto.to_ascii_uppercase(), "blue");
                            ui.label(RichText::new(tag).strong().size(typography::CARD_TITLE));
                            pill(ui, t, &format!("端口 :{port}"), "teal");
                            if !sni.is_empty() {
                                pill(ui, t, &format!("SNI {sni}"), "gray");
                            }
                            pill(ui, t, &format!("{} 位成员", users.len()), "purple");
                        });
                    },
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if action_btn(
                                ui,
                                t,
                                "删除",
                                app.is_busy(&format!("del_inb:{nid}:{tag}")),
                                ButtonStyle::Danger,
                            )
                            .clicked()
                            {
                                app.confirm(
                                    "删除协议入站",
                                    format!("确认删除入站“{tag}”并重载节点配置？"),
                                    "删除入站",
                                    ConfirmAction::DeleteInbound {
                                        node_id: nid.clone(),
                                        tag: tag.into(),
                                    },
                                );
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
                                    credential: if !uuid_s.is_empty() {
                                        uuid_s.into()
                                    } else {
                                        pwd_s.into()
                                    },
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
                    },
                );
            });
            ui.add_space(management::FORM_GAP);
        }
    }

    // 路由规则摘要
    if let Some(rules) = cfg_val.get("routeRules").and_then(Value::as_array) {
        if !rules.is_empty() {
            ui.add_space(layout::SPACE_XS);
            card(ui, t, |ui| {
                section_header(ui, t, "生效路由防护规则", "自动语义化翻译当前 sing-box 路由表");
                ui.add_space(management::FORM_GAP);
                for r in rules.iter() {
                    let (title, desc, tone) = describe_singbox_rule(r);
                    ui.horizontal_wrapped(|ui| {
                        pill(ui, t, &title, tone);
                        ui.label(RichText::new(desc).size(typography::SMALL).color(t.muted));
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
    let title = if app.inbound_editor.is_edit {
        "编辑协议入站"
    } else {
        "新增协议入站（支持 10 协议）"
    };
    centered_modal(
        ctx,
        t,
        "inbound_editor",
        title,
        components::MODAL_WIDTH_MD,
        &mut open,
        |ui| {
            ui.horizontal_wrapped(|ui| {
                for spec in PROTOCOL_SPECS.iter().filter(|p| p.id != "wireguard") {
                    let active = app.inbound_editor.proto == spec.id;
                    let b = if active {
                        primary_btn(ui, t, spec.short_label)
                    } else {
                        secondary_btn(ui, t, spec.short_label)
                    };
                    if b.clicked() {
                        app.inbound_editor.proto = spec.id.into();
                        app.inbound_editor.tag = spec.default_tag.into();
                        app.inbound_editor.port = spec.default_port;
                    }
                }
            });
            ui.add_space(layout::SPACE_SM);
            egui::Grid::new("inb_edit_grid")
                .num_columns(2)
                .spacing([layout::SUB_PANEL_PAD as f32, layout::SPACE_SM])
                .show(ui, |ui| {
                    ui.label("入站 Tag");
                    ui.text_edit_singleline(&mut app.inbound_editor.tag);
                    ui.end_row();
                    ui.label("监听端口");
                    ui.add(egui::DragValue::new(&mut app.inbound_editor.port).range(components::PORT_RANGE));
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
                ui.add_space(management::FORM_GAP);
                sub_panel(ui, t, |ui| {
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut app.inbound_editor.cert_mode, "acme_native".into(), "ACME");
                        ui.radio_value(
                            &mut app.inbound_editor.cert_mode,
                            "existing_files".into(),
                            "已有证书",
                        );
                        ui.radio_value(
                            &mut app.inbound_editor.cert_mode,
                            "origin_pem".into(),
                            "Origin PEM",
                        );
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
                        ui.horizontal(|ui| {
                            ui.label("证书路径");
                            ui.text_edit_singleline(&mut app.inbound_editor.cert_path);
                        });
                        ui.horizontal(|ui| {
                            ui.label("私钥路径");
                            ui.text_edit_singleline(&mut app.inbound_editor.key_path);
                        });
                    } else {
                        ui.label("Cert PEM");
                        ui.add(
                            egui::TextEdit::multiline(&mut app.inbound_editor.cert_pem)
                                .desired_rows(management::PEM_ROWS),
                        );
                        ui.label("Key PEM");
                        ui.add(
                            egui::TextEdit::multiline(&mut app.inbound_editor.key_pem)
                                .desired_rows(management::PEM_ROWS),
                        );
                    }
                });
            }

            ui.separator();
            ui.horizontal(|ui| {
                if action_btn(
                    ui,
                    t,
                    "保存并原子重载",
                    app.is_busy("mutate_inb"),
                    ButtonStyle::Primary,
                )
                .clicked()
                {
                    if app.demo_mode {
                        let ed = &app.inbound_editor;
                        let id = app.active_node_id.clone();
                        let config = app.singbox_by_node.entry(id.clone()).or_insert_with(|| serde_json::json!({"inbounds":[]}));
                        let Some(inbounds) = config["inbounds"].as_array_mut() else { return; };
                        if ed.tag.trim().is_empty() || inbounds.iter().any(|i|i["tag"] == ed.tag || i["listenPort"] == ed.port) {
                            app.toast("请填写唯一的入站标签并选择空闲端口", "orange");
                            return;
                        }
                        inbounds.push(serde_json::json!({
                            "type":ed.proto, "tag": ed.tag, "listenPort":ed.port, "sni":ed.sni,
                            "usersDetail":[{"name":ed.username, "uuid":uuid::Uuid::new_v4().to_string(),
                                "password":if ed.password.is_empty() { "demo-password" } else { &ed.password }}]
                        }));
                        app.sync_demo_inbounds(&id);
                        app.inbound_editor.open = false;
                        app.toast("Demo：入站配置已保存", "green");
                    } else {
                        let req = app.build_inbound_mutate(if app.inbound_editor.is_edit {
                            "edit"
                        } else {
                            "add"
                        });
                        let core = Arc::clone(&app.core);
                        let nid = app.active_node_id.clone();
                        app.inbound_editor.open = false;
                        app.spawn_dedup("mutate_inb", async move {
                            let res = core
                                .mutate_node_inbound(&nid, req)
                                .await
                                .map_err(|e| e.error);
                            AsyncEvent::ActionDone {
                                key: "mutate_inb".into(),
                                ok_msg: Some("入站已生效并校验通过".into()),
                                res,
                                refresh_tab: true,
                            }
                        });
                    }
                }
                if secondary_btn(ui, t, "取消").clicked() {
                    app.inbound_editor.open = false;
                }
            });
        },
    );
    if !open {
        app.inbound_editor.open = false;
    }
}
