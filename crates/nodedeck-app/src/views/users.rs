//! 全节点用户归属矩阵与门禁管理（支持角色筛选、前置/落地凭证缺口检测、增删改、二维码与单节点导出）

use crate::state::{AsyncEvent, ConfirmAction, NodeDeckApp, QrModal};
use eframe::egui::{self, RichText, Ui};
use nodedeck_core::alpine::InboundMutateInput;
use nodedeck_domain::client_export::{render_single_proxy_yaml, ExportNodeCtx};
use nodedeck_domain::format::{build_standard_node_link, NodeLinkInput};
use nodedeck_domain::qr::encode_qr;
use nodedeck_ui_kit::layout::split_row;
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::ui_config::{layout, management, typography};
use nodedeck_ui_kit::widgets::{
    action_btn, card, empty_state_with_cta, notice_box, notice_box_with_action, pill, primary_btn,
    secondary_btn, sub_panel, ButtonStyle,
};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::Arc;

fn mutate_demo_user(app: &mut NodeDeckApp, node_id: &str, tag: &str, name: &str, delete: bool) {
    if let Some(nodes) = app.users_matrix.as_mut().and_then(|v| v["nodes"].as_array_mut()) {
        for node in nodes.iter_mut().filter(|n| n["nodeId"].as_str() == Some(node_id)) {
            if let Some(inbounds) = node["inbounds"].as_array_mut() {
                for inbound in inbounds.iter_mut().filter(|v| v["tag"].as_str() == Some(tag)) {
                    if let Some(users) = inbound["usersDetail"].as_array_mut() {
                        if delete {
                            users.retain(|u| u["name"].as_str().or(u["username"].as_str()) != Some(name));
                        } else {
                            for user in users
                                .iter_mut()
                                .filter(|u| u["name"].as_str().or(u["username"].as_str()) == Some(name))
                            {
                                user["enabled"] = Value::Bool(!user["enabled"].as_bool().unwrap_or(true));
                            }
                        }
                    }
                }
            }
        }
    }
    if let Some(node) = app
        .users_matrix
        .as_ref()
        .and_then(|matrix| matrix["nodes"].as_array())
        .and_then(|nodes| nodes.iter().find(|n| n["nodeId"] == node_id))
    {
        if let Some(config) = app.singbox_by_node.get_mut(node_id) {
            config["inbounds"] = node["inbounds"].clone();
        }
    }
}

pub(crate) fn execute_confirm(app: &mut NodeDeckApp, action: ConfirmAction) {
    let ConfirmAction::DeleteUser {
        node_id,
        tag,
        name,
        paused_uuid,
    } = action
    else {
        unreachable!("user confirmation action");
    };
    if app.demo_mode {
        mutate_demo_user(app, &node_id, &tag, &name, true);
        app.toast(format!("Demo：已删除成员 {name}"), "green");
    } else {
        let core = Arc::clone(&app.core);
        app.spawn_dedup(format!("delu:{node_id}:{name}"), async move {
            let request = InboundMutateInput {
                op: "delete_user".into(),
                tag: Some(tag),
                username: Some(name.clone()),
                ..Default::default()
            };
            let res = if let Some(uuid) = paused_uuid {
                core.mutate_vps_user(&node_id, "delete", &name, Some(&uuid), None, None)
                    .await
            } else {
                core.mutate_node_inbound(&node_id, request).await
            }
            .map_err(|e| e.error);
            AsyncEvent::ActionDone {
                key: format!("delu:{node_id}:{name}"),
                ok_msg: Some(format!("已删除成员 {name}")),
                res,
                refresh_tab: true,
            }
        });
    }
}

fn add_member(app: &mut NodeDeckApp) {
    if app.new_user_name.trim().is_empty() {
        app.toast("请先填写成员名", "orange");
        return;
    }
    if app.demo_mode {
        let node_id = app.active_node_id.clone();
        let Some(users) = app
            .singbox_by_node
            .get_mut(&node_id)
            .and_then(|config| config.pointer_mut("/inbounds/0/usersDetail"))
            .and_then(Value::as_array_mut)
        else {
            app.toast("请先为此节点添加入站", "orange");
            return;
        };
        if users.iter().any(|user| user["name"] == app.new_user_name.trim()) {
            app.toast("成员名已存在", "orange");
            return;
        }
        users.push(serde_json::json!({
            "name":app.new_user_name.trim(), "enabled":true, "uuid":uuid::Uuid::new_v4().to_string()
        }));
        app.sync_demo_inbounds(&node_id);
        app.toast(format!("Demo：已添加成员 {}", app.new_user_name), "green");
        app.new_user_name.clear();
    } else {
        let core = Arc::clone(&app.core);
        let nid = app.active_node_id.clone();
        let name = app.new_user_name.trim().to_string();
        let flow = app.new_user_flow.trim().to_string();
        let is_nat = app
            .config
            .nat_nodes
            .iter()
            .any(|n| n.id == nid && n.node_role != "vps");
        let nat_tag = if is_nat {
            let tag = app
                .users_matrix
                .as_ref()
                .and_then(|matrix| matrix["nodes"].as_array())
                .and_then(|nodes| nodes.iter().find(|n| n["nodeId"] == nid))
                .and_then(|node| node.pointer("/inbounds/0/tag"))
                .and_then(Value::as_str)
                .filter(|tag| !tag.trim().is_empty());
            let Some(tag) = tag else {
                app.toast(
                    "未找到当前 NAT 节点的入站，请先刷新成员矩阵并检查入站配置",
                    "orange",
                );
                return;
            };
            Some(tag.to_owned())
        } else {
            None
        };
        app.new_user_name.clear();
        app.spawn_dedup("add_user", async move {
            let res = if let Some(tag) = nat_tag {
                let request = InboundMutateInput {
                    op: "upsert_user".into(),
                    tag: Some(tag),
                    username: Some(name.clone()),
                    ..Default::default()
                };
                core.mutate_node_inbound(&nid, request).await
            } else {
                let flow = (!flow.is_empty()).then_some(flow.as_str());
                core.mutate_vps_user(&nid, "add", &name, None, flow, None).await
            }
            .map_err(|e| e.error);
            AsyncEvent::ActionDone {
                key: "add_user".into(),
                ok_msg: Some(format!("已添加成员 {name}")),
                res,
                refresh_tab: true,
            }
        });
    }
}

pub fn render(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    ui.horizontal_wrapped(|ui| {
        if action_btn(
            ui,
            t,
            "🔄 扫描全部节点成员",
            app.is_busy("users_matrix"),
            ButtonStyle::Primary,
        )
        .clicked()
        {
            app.refresh_current_tab();
            if app.demo_mode {
                app.toast("演示成员矩阵已刷新", "green");
            }
        }
        ui.separator();
        for (k, lbl) in [
            ("all", "全部"),
            ("primary", "主 VPS"),
            ("vps", "独立 VPS"),
            ("nat", "家宽 NAT"),
        ] {
            let active = app.users_filter_role == k;
            let b = if active {
                primary_btn(ui, t, lbl)
            } else {
                secondary_btn(ui, t, lbl)
            };
            if b.clicked() {
                app.users_filter_role = k.into();
            }
        }
        ui.add(egui::TextEdit::singleline(&mut app.users_search).hint_text("搜索成员 / 节点 / 协议..."));
    });
    ui.add_space(t.gap);

    // 快捷新增成员到当前节点
    if !app.active_node_id.is_empty() {
        card(ui, t, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("快捷添加成员至当前节点：").strong());
                ui.add(
                    egui::TextEdit::singleline(&mut app.new_user_name)
                        .hint_text("成员名 (1-24字)")
                        .desired_width(management::USER_NAME_W),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut app.new_user_flow)
                        .hint_text("flow")
                        .desired_width(management::USER_FLOW_W),
                );
                if action_btn(ui, t, "+ 添加成员", app.is_busy("add_user"), ButtonStyle::Primary).clicked()
                {
                    add_member(app);
                }
            });
        });
        ui.add_space(t.gap);
    }

    let Some(matrix) = app.users_matrix.clone() else {
        if notice_box_with_action(ui, t, "blue", "尚未获取成员矩阵，可等待当前扫描或重试。").clicked()
        {
            app.refresh_current_tab();
        }
        return;
    };
    let nodes = matrix
        .get("nodes")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    if nodes.is_empty() {
        if empty_state_with_cta(
            ui,
            t,
            "暂无托管节点",
            "请先绑定主 VPS 或添加扩展节点。",
            "管理节点",
        )
        .clicked()
        {
            app.tab = crate::state::NavTab::Assets;
        }
        return;
    }

    // 计算前置与落地成员缺口
    let mut front_users = HashSet::new();
    let mut landing_users = HashSet::new();
    for n in nodes {
        let topo = n.get("topologyRole").and_then(Value::as_str).unwrap_or("");
        if let Some(inbs) = n.get("inbounds").and_then(Value::as_array) {
            for inb in inbs {
                if let Some(us) = inb.get("usersDetail").and_then(Value::as_array) {
                    for u in us {
                        if let Some(name) = u
                            .get("name")
                            .or_else(|| u.get("username"))
                            .and_then(Value::as_str)
                        {
                            if topo == "front" {
                                front_users.insert(name.to_string());
                            }
                            if topo == "landing" {
                                landing_users.insert(name.to_string());
                            }
                        }
                    }
                }
            }
        }
    }
    if !front_users.is_empty() && !landing_users.is_empty() {
        let missing: Vec<_> = front_users.difference(&landing_users).cloned().collect();
        if !missing.is_empty() {
            notice_box(
                ui,
                t,
                "orange",
                &format!(
                    "⚠️ 跨节点凭证差异：成员 [{}] 存在于前置节点，但尚未在落地节点开户。",
                    missing.join(", ")
                ),
            );
            ui.add_space(t.gap);
        }
    }

    let kw = app.users_search.trim().to_ascii_lowercase();
    for n in nodes {
        let kind = n.get("nodeKind").and_then(Value::as_str).unwrap_or("nat");
        if app.users_filter_role != "all" && app.users_filter_role != kind {
            continue;
        }
        let nid = n.get("nodeId").and_then(Value::as_str).unwrap_or("");
        let nname = n.get("nodeName").and_then(Value::as_str).unwrap_or(nid);
        let host = n.get("host").and_then(Value::as_str).unwrap_or("");
        let pbk = n.get("publicKey").and_then(Value::as_str).unwrap_or("");
        let ok = n.get("ok").and_then(Value::as_bool).unwrap_or(false);

        card(ui, t, |ui| {
            split_row(
                ui,
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(nname).strong().size(typography::CARD_TITLE));
                        pill(
                            ui,
                            t,
                            match kind {
                                "primary" => "主 VPS",
                                "vps" => "独立 VPS",
                                _ => "家宽 NAT",
                            },
                            if kind == "nat" { "purple" } else { "blue" },
                        );
                        ui.label(RichText::new(host).size(typography::SMALL).color(t.muted));
                    });
                },
                |ui| {
                    if !ok {
                        let error = n.get("error").and_then(Value::as_str).unwrap_or("读取失败");
                        if action_btn(
                            ui,
                            t,
                            error,
                            app.is_busy("users_matrix"),
                            ButtonStyle::PillSecondary,
                        )
                        .clicked()
                        {
                            app.refresh_current_tab();
                        }
                    } else if action_btn(ui, t, "选择此节点添加", false, ButtonStyle::PillPrimary).clicked()
                    {
                        app.active_node_id = nid.to_owned();
                        app.toast(format!("已选择 {nname}，在顶部填写新成员"), "blue");
                    }
                },
            );
            if let Some(inbs) = n.get("inbounds").and_then(Value::as_array) {
                for (index, inb) in inbs.iter().enumerate() {
                    let proto = inb.get("type").and_then(Value::as_str).unwrap_or("");
                    let tag = inb.get("tag").and_then(Value::as_str).unwrap_or("");
                    let port = inb.get("listenPort").and_then(Value::as_u64).unwrap_or(0) as u16;
                    let sni = inb.get("sni").and_then(Value::as_str).unwrap_or("");
                    let sid = inb.get("shortId").and_then(Value::as_str).unwrap_or("");
                    let users = inb
                        .get("usersDetail")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    for u in users {
                        let uname = u
                            .get("name")
                            .or_else(|| u.get("username"))
                            .and_then(Value::as_str)
                            .unwrap_or("default");
                        if !kw.is_empty()
                            && !format!("{nname} {proto} {tag} {uname}")
                                .to_ascii_lowercase()
                                .contains(&kw)
                        {
                            continue;
                        }
                        let uuid_s = u.get("uuid").and_then(Value::as_str).unwrap_or("");
                        let pwd_s = u.get("password").and_then(Value::as_str).unwrap_or("");
                        let enabled = u.get("enabled").and_then(Value::as_bool).unwrap_or(true);

                        ui.add_space(layout::SPACE_XS);
                        sub_panel(ui, t, |ui| {
                            split_row(
                                ui,
                                |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        pill(ui, t, &proto.to_ascii_uppercase(), "teal");
                                        ui.label(RichText::new(uname).strong());
                                        ui.label(
                                            RichText::new(format!(":{port} ({tag})"))
                                                .size(typography::SMALL)
                                                .color(t.muted),
                                        );
                                        pill(
                                            ui,
                                            t,
                                            if enabled { "启用" } else { "已停用" },
                                            if enabled { "green" } else { "gray" },
                                        );
                                    });
                                },
                                |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        if action_btn(
                                            ui,
                                            t,
                                            "删除",
                                            app.is_busy(&format!("delu:{nid}:{uname}")),
                                            ButtonStyle::Danger,
                                        )
                                        .clicked()
                                        {
                                            app.confirm(
                                                "删除成员",
                                                format!("确认从 {} 删除成员“{}”？", nname, uname),
                                                "删除成员",
                                                ConfirmAction::DeleteUser {
                                                    node_id: nid.into(),
                                                    tag: tag.into(),
                                                    name: uname.into(),
                                                    paused_uuid: (!enabled && !uuid_s.is_empty())
                                                        .then(|| uuid_s.to_owned()),
                                                },
                                            );
                                        }
                                        if kind != "nat"
                                            && index == 0
                                            && proto == "vless"
                                            && !uuid_s.is_empty()
                                            && action_btn(
                                                ui,
                                                t,
                                                if enabled { "停用" } else { "启用" },
                                                app.is_busy(&format!("togu:{nid}:{uname}")),
                                                ButtonStyle::PillSecondary,
                                            )
                                            .clicked()
                                        {
                                            if app.demo_mode {
                                                mutate_demo_user(app, nid, tag, uname, false);
                                                app.toast(format!("Demo：已切换 {uname} 状态"), "green");
                                            } else {
                                                let core = Arc::clone(&app.core);
                                                let nid_s = nid.to_owned();
                                                let un_s = uname.to_owned();
                                                let uid = uuid_s.to_owned();
                                                let op = if enabled { "pause" } else { "resume" };
                                                app.spawn_dedup(format!("togu:{nid_s}:{un_s}"), async move {
                                                    let res = core
                                                        .mutate_vps_user(
                                                            &nid_s,
                                                            op,
                                                            &un_s,
                                                            Some(&uid),
                                                            None,
                                                            None,
                                                        )
                                                        .await
                                                        .map_err(|e| e.error);
                                                    AsyncEvent::ActionDone {
                                                        key: format!("togu:{nid_s}:{un_s}"),
                                                        ok_msg: Some(format!("已切换 {un_s} 状态")),
                                                        res,
                                                        refresh_tab: true,
                                                    }
                                                });
                                            }
                                        }
                                        if nodedeck_ui_kit::widgets::pill_secondary_btn(
                                            ui,
                                            t,
                                            "📱 二维码 / YAML",
                                        )
                                        .clicked()
                                        {
                                            let link = build_standard_node_link(&NodeLinkInput {
                                                proto: proto.into(),
                                                host: host.into(),
                                                port,
                                                node_name: nname.into(),
                                                tag: tag.into(),
                                                username: uname.into(),
                                                uuid: uuid_s.into(),
                                                password: pwd_s.into(),
                                                sni: sni.into(),
                                                public_key: pbk.into(),
                                                short_id: sid.into(),
                                                ..Default::default()
                                            });
                                            let yaml = render_single_proxy_yaml(&ExportNodeCtx {
                                                node_name: nname.into(),
                                                landing_name: format!("{nname}-{uname}"),
                                                proto: proto.into(),
                                                host: host.into(),
                                                port,
                                                username: uname.into(),
                                                credential: if !uuid_s.is_empty() {
                                                    uuid_s.into()
                                                } else {
                                                    pwd_s.into()
                                                },
                                                password: pwd_s.into(),
                                                sni: sni.into(),
                                                public_key: pbk.into(),
                                                short_id: sid.into(),
                                                direct_landing: true,
                                                ..Default::default()
                                            });
                                            app.qr_modal = Some(QrModal {
                                                title: format!("{nname} · {uname}"),
                                                matrix: encode_qr(&link),
                                                link,
                                                yaml,
                                            });
                                        }
                                    });
                                },
                            );
                        });
                    }
                }
            }
        });
        ui.add_space(management::FORM_GAP);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_nat_inbound_keeps_input_and_skips_dispatch() {
        let mut app = NodeDeckApp::new(
            Arc::new(tokio::runtime::Builder::new_current_thread().build().unwrap()),
            Arc::new(nodedeck_core::NodeDeckCore::new()),
            egui::Context::default(),
            true,
        );
        app.demo_mode = false;
        app.active_node_id = app
            .config
            .nat_nodes
            .iter()
            .find(|node| node.node_role == "nat")
            .unwrap()
            .id
            .clone();
        app.users_matrix = None;
        app.new_user_name = "Alice".to_owned();
        add_member(&mut app);
        assert_eq!(app.new_user_name, "Alice");
        assert!(!app.is_busy("add_user"));
    }

    #[test]
    fn confirmed_demo_delete_only_changes_the_selected_inbound() {
        let mut app = NodeDeckApp::new(
            Arc::new(tokio::runtime::Runtime::new().unwrap()),
            Arc::new(nodedeck_core::NodeDeckCore::new()),
            egui::Context::default(),
            true,
        );
        app.users_matrix = Some(serde_json::json!({"nodes":[{
            "nodeId":"demo", "inbounds":[
                {"tag":"one","usersDetail":[{"name":"Alice"},{"name":"Bob"}]},
                {"tag":"two","usersDetail":[{"name":"Alice"}]}
            ]
        }]}));
        app.confirm(
            "删除成员",
            "确认删除 Alice？",
            "删除",
            ConfirmAction::DeleteUser {
                node_id: "demo".into(),
                tag: "one".into(),
                name: "Alice".into(),
                paused_uuid: None,
            },
        );
        assert_eq!(
            app.users_matrix.as_ref().unwrap()["nodes"][0]["inbounds"][0]["usersDetail"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        let dialog = app.confirm_dialog.take().unwrap();
        execute_confirm(&mut app, dialog.action);
        let inbounds = &app.users_matrix.as_ref().unwrap()["nodes"][0]["inbounds"];
        assert_eq!(inbounds[0]["usersDetail"].as_array().unwrap().len(), 1);
        assert_eq!(inbounds[0]["usersDetail"][0]["name"], "Bob");
        assert_eq!(inbounds[1]["usersDetail"][0]["name"], "Alice");
    }
}
