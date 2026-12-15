//! 全节点用户归属矩阵与门禁管理（支持角色筛选、前置/落地凭证缺口检测、增删改、二维码与单节点导出）

use crate::state::{AsyncEvent, NodeDeckApp, QrModal};
use eframe::egui::{self, RichText, Ui};
use nodedeck_domain::client_export::{render_single_proxy_yaml, ExportNodeCtx};
use nodedeck_domain::format::{build_standard_node_link, NodeLinkInput};
use nodedeck_domain::qr::encode_qr;
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::widgets::{
    card, danger_btn, empty_state, notice_box, pill, primary_btn, secondary_btn, sub_panel,
};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::Arc;

pub fn render(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    ui.horizontal_wrapped(|ui| {
        if primary_btn(ui, t, "🔄 扫描全部节点成员").clicked() {
            app.refresh_current_tab();
        }
        ui.separator();
        for (k, lbl) in [("all", "全部"), ("primary", "主 VPS"), ("vps", "独立 VPS"), ("nat", "家宽 NAT")] {
            let active = app.users_filter_role == k;
            let b = if active { primary_btn(ui, t, lbl) } else { secondary_btn(ui, t, lbl) };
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
                ui.add(egui::TextEdit::singleline(&mut app.new_user_name).hint_text("成员名 (1-24字)").desired_width(150.0));
                ui.add(egui::TextEdit::singleline(&mut app.new_user_flow).hint_text("flow").desired_width(140.0));
                if primary_btn(ui, t, "+ 添加成员").clicked() && !app.new_user_name.trim().is_empty() {
                    if app.demo_mode {
                        app.toast(format!("Demo：已添加成员 {}", app.new_user_name), "green");
                        app.new_user_name.clear();
                    } else {
                        let core = Arc::clone(&app.core);
                        let nid = app.active_node_id.clone();
                        let name = app.new_user_name.trim().to_string();
                        let flow = app.new_user_flow.trim().to_string();
                        app.new_user_name.clear();
                        app.spawn_dedup("add_user", async move {
                            let f = if flow.is_empty() { None } else { Some(flow.as_str()) };
                            let res = core.mutate_vps_user(&nid, "add", &name, None, f, None).await.map_err(|e| e.error);
                            AsyncEvent::ActionDone { key: "add_user".into(), ok_msg: Some(format!("已添加成员 {name}")), res, refresh_tab: true }
                        });
                    }
                }
            });
        });
        ui.add_space(t.gap);
    }

    let Some(matrix) = app.users_matrix.clone() else {
        notice_box(ui, t, "blue", "正在跨节点并发扫描成员矩阵...");
        return;
    };
    let nodes = matrix.get("nodes").and_then(Value::as_array).cloned().unwrap_or_default();
    if nodes.is_empty() {
        empty_state(ui, t, "暂无托管节点", "请先绑定主 VPS 或添加扩展节点。");
        return;
    }

    // 计算前置与落地成员缺口
    let mut front_users = HashSet::new();
    let mut landing_users = HashSet::new();
    for n in &nodes {
        let topo = n.get("topologyRole").and_then(Value::as_str).unwrap_or("");
        if let Some(inbs) = n.get("inbounds").and_then(Value::as_array) {
            for inb in inbs {
                if let Some(us) = inb.get("usersDetail").and_then(Value::as_array) {
                    for u in us {
                        if let Some(name) = u.get("name").or_else(|| u.get("username")).and_then(Value::as_str) {
                            if topo == "front" { front_users.insert(name.to_string()); }
                            if topo == "landing" { landing_users.insert(name.to_string()); }
                        }
                    }
                }
            }
        }
    }
    if !front_users.is_empty() && !landing_users.is_empty() {
        let missing: Vec<_> = front_users.difference(&landing_users).cloned().collect();
        if !missing.is_empty() {
            notice_box(ui, t, "orange", &format!("⚠️ 跨节点凭证差异：成员 [{}] 存在于前置节点，但尚未在落地节点开户。", missing.join(", ")));
            ui.add_space(t.gap);
        }
    }

    let kw = app.users_search.trim().to_ascii_lowercase();
    for n in &nodes {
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
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(nname).strong().size(14.5));
                pill(ui, t, match kind { "primary" => "主 VPS", "vps" => "独立 VPS", _ => "家宽 NAT" }, if kind == "nat" { "purple" } else { "blue" });
                ui.label(RichText::new(host).size(12.0).color(t.muted));
                if !ok {
                    let err = n.get("error").and_then(Value::as_str).unwrap_or("读取失败");
                    pill(ui, t, err, "red");
                }
            });
            if let Some(inbs) = n.get("inbounds").and_then(Value::as_array) {
                for inb in inbs {
                    let proto = inb.get("type").and_then(Value::as_str).unwrap_or("");
                    let tag = inb.get("tag").and_then(Value::as_str).unwrap_or("");
                    let port = inb.get("listenPort").and_then(Value::as_u64).unwrap_or(0) as u16;
                    let sni = inb.get("sni").and_then(Value::as_str).unwrap_or("");
                    let sid = inb.get("shortId").and_then(Value::as_str).unwrap_or("");
                    let users = inb.get("usersDetail").and_then(Value::as_array).cloned().unwrap_or_default();
                    for u in users {
                        let uname = u.get("name").or_else(|| u.get("username")).and_then(Value::as_str).unwrap_or("default");
                        if !kw.is_empty() && !format!("{nname} {proto} {tag} {uname}").to_ascii_lowercase().contains(&kw) {
                            continue;
                        }
                        let uuid_s = u.get("uuid").and_then(Value::as_str).unwrap_or("");
                        let pwd_s = u.get("password").and_then(Value::as_str).unwrap_or("");
                        let enabled = u.get("enabled").and_then(Value::as_bool).unwrap_or(true);

                        ui.add_space(4.0);
                        sub_panel(ui, t, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                pill(ui, t, &proto.to_ascii_uppercase(), "teal");
                                ui.label(RichText::new(uname).strong());
                                ui.label(RichText::new(format!(":{port} ({tag})")).size(12.0).color(t.muted));
                                pill(ui, t, if enabled { "启用" } else { "已停用" }, if enabled { "green" } else { "gray" });

                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if kind != "nat" && danger_btn(ui, t, "删除").clicked() && !app.demo_mode {
                                        let core = Arc::clone(&app.core);
                                        let nid_s = nid.to_string();
                                        let un_s = uname.to_string();
                                        app.spawn_dedup(format!("delu:{nid_s}:{un_s}"), async move {
                                            let res = core.mutate_vps_user(&nid_s, "delete", &un_s, None, None, None).await.map_err(|e| e.error);
                                            AsyncEvent::ActionDone { key: format!("delu:{nid_s}:{un_s}"), ok_msg: Some(format!("已删除成员 {un_s}")), res, refresh_tab: true }
                                        });
                                    }
                                    if kind != "nat" && secondary_btn(ui, t, if enabled { "停用" } else { "启用" }).clicked() && !app.demo_mode {
                                        let core = Arc::clone(&app.core);
                                        let nid_s = nid.to_string();
                                        let un_s = uname.to_string();
                                        app.spawn_dedup(format!("togu:{nid_s}:{un_s}"), async move {
                                            let res = core.mutate_vps_user(&nid_s, "toggle", &un_s, None, None, None).await.map_err(|e| e.error);
                                            AsyncEvent::ActionDone { key: format!("togu:{nid_s}:{un_s}"), ok_msg: Some(format!("已切换 {un_s} 状态")), res, refresh_tab: true }
                                        });
                                    }
                                    if secondary_btn(ui, t, "📱 二维码 / YAML").clicked() {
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
                                            credential: if !uuid_s.is_empty() { uuid_s.into() } else { pwd_s.into() },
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
                            });
                        });
                    }
                }
            }
        });
        ui.add_space(6.0);
    }
}
