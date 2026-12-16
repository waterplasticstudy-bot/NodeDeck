//! 纯本地三形态离线客户端配置导出器（YAML 全平台 / 纯自建无订阅 / Bettbox JS + 4 场景模板 + 结构护栏自检）

use crate::state::NodeDeckApp;
use eframe::egui::{self, RichText, Ui};
use nodedeck_domain::client_export::{
    build_all_platform_yaml, build_bettbox_universal_js, build_standalone_yaml, lint_generated_export,
    validate_export_draft, ExportNodeCtx, EXPORT_SCENARIO_TEMPLATES,
};
use nodedeck_domain::constants::MRS_MIRRORS;
use nodedeck_domain::model::ManagedNode;
use nodedeck_domain::node_pool::normalize_node_pool;
use nodedeck_ui_kit::layout::responsive_pair;
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::ui_config::{components, layout, typography};
use nodedeck_ui_kit::widgets::card_with_min_h;
use nodedeck_ui_kit::widgets::{
    action_btn, card, notice_box, pill, primary_btn, secondary_btn, section_header, ButtonStyle,
};
use serde_json::Value;

pub fn render(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    app.sync_export_protocols(false);
    let pool = normalize_node_pool(&app.config);
    let syncing = app.is_any_prefix_busy("singbox:");
    let missing = pool
        .iter()
        .filter(|n| !app.singbox_by_node.contains_key(&n.id))
        .map(|n| n.name.as_str())
        .collect::<Vec<_>>();
    // 1. 场景一键快填模板栏
    card(ui, t, |ui| {
        section_header(
            ui,
            t,
            "场景一键快填模板",
            "覆盖纯自建极简、纯自建双落地、双直连家宽+机场分流及 80/20 覆写脚本",
        );
        ui.add_space(layout::SPACE_SM);
        ui.horizontal_wrapped(|ui| {
            if action_btn(ui, t, "🔄 同步全部节点协议", syncing, ButtonStyle::Primary).clicked() {
                app.sync_export_protocols(true);
            }
            for tpl in EXPORT_SCENARIO_TEMPLATES {
                if secondary_btn(ui, t, tpl.label).clicked() {
                    app.exporter.opts.format = tpl.format.into();
                    app.exporter.opts.standalone_layout = tpl.standalone_layout.into();
                    app.exporter.opts.landing_access_mode = tpl.landing_access_mode.into();
                    app.exporter.opts.default_outbound_mode = tpl.default_outbound_mode.into();
                    app.exporter.opts.allow_group_airport_select = tpl.allow_group_airport_select;
                    app.exporter.filename_input = if tpl.format == "bettbox_js" {
                        "nodedeck-override.js".into()
                    } else {
                        format!("{}.yaml", tpl.id)
                    };
                    app.toast(format!("已套用模板：{}", tpl.label), "blue");
                }
            }
        });
    });
    ui.add_space(t.gap);

    if !syncing && !missing.is_empty() {
        let message = format!("未能同步 {}，仅已同步的协议可用。", missing.join("、"));
        if nodedeck_ui_kit::widgets::notice_box_with_action(ui, t, "orange", &message).clicked() {
            app.exporter.sync_attempted.clear();
            app.sync_export_protocols(false);
        }
    }

    // 只使用真实入站。同步期间保留已有选择，禁止导出缺少已选节点的半成品。
    let candidates = candidates(app, &pool);
    let syncing = app.is_any_prefix_busy("singbox:");
    if !syncing {
        let available = |key: &String| candidates.iter().any(|(k, _)| k == key);
        app.exporter.selected_landing_keys.retain(available);
        app.exporter.selected_front_keys.retain(available);
        if !app.exporter.selection_initialized {
            if let Some((key, _)) = candidates.first() {
                app.exporter.selected_landing_keys.insert(key.clone());
                app.exporter.selection_initialized = true;
            }
        }
    }

    // 3. 左右双栏：左配置表单，右实时预览与校验
    responsive_pair(
        ui,
        "export_preview",
        t.gap,
        layout::EXPORTER_SPLIT_MIN_W,
        layout::EXPORTER_LEFT_RATIO,
        |ui, index, min_h| {
            if index == 0 {
                return card_with_min_h(ui, t, min_h, |ui| {
                    section_header(ui, t, "导出形态与节点勾选", "所有配置纯本机内存生成，零云端托管");
                    ui.add_space(layout::SPACE_SM);
                    ui.horizontal_wrapped(|ui| {
                        ui.radio_value(
                            &mut app.exporter.opts.format,
                            "standalone_yaml".into(),
                            "纯自建 (.yaml)",
                        );
                        ui.radio_value(
                            &mut app.exporter.opts.format,
                            "all_platform_yaml".into(),
                            "全平台含订阅 (.yaml)",
                        );
                        ui.radio_value(
                            &mut app.exporter.opts.format,
                            "bettbox_js".into(),
                            "Bettbox 覆写 (.js)",
                        );
                    });

                    if app.exporter.opts.format == "standalone_yaml" {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("布局：");
                            ui.radio_value(
                                &mut app.exporter.opts.standalone_layout,
                                "minimal".into(),
                                "极简",
                            );
                            ui.radio_value(
                                &mut app.exporter.opts.standalone_layout,
                                "standard".into(),
                                "标准分流",
                            );
                            ui.radio_value(
                                &mut app.exporter.opts.standalone_layout,
                                "dual_landing".into(),
                                "双落地分流",
                            );
                        });
                    } else {
                        ui.horizontal(|ui| {
                            ui.label("机场订阅 URL:");
                            ui.add(
                                egui::TextEdit::singleline(&mut app.exporter.opts.front_sub_url)
                                    .desired_width(ui.available_width()),
                            );
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label("落地接入：");
                            ui.radio_value(
                                &mut app.exporter.opts.landing_access_mode,
                                "chained".into(),
                                "链式",
                            );
                            ui.radio_value(
                                &mut app.exporter.opts.landing_access_mode,
                                "direct".into(),
                                "直连",
                            );
                            ui.radio_value(
                                &mut app.exporter.opts.landing_access_mode,
                                "direct_with_chain_backup".into(),
                                "直连+链式应急",
                            );
                        });
                    }

                    ui.horizontal_wrapped(|ui| {
                        ui.label("规则集镜像：");
                        for (id, lbl, _) in MRS_MIRRORS {
                            ui.radio_value(&mut app.exporter.opts.mrs_mirror_id, (*id).into(), *lbl);
                        }
                    });

                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut app.exporter.opts.exclude_high_mult, "排除 >1x 高倍率");
                        ui.checkbox(&mut app.exporter.opts.prefer_apac, "亚太前置优选");
                        ui.checkbox(&mut app.exporter.opts.include_ops_channel, "🔧 运维通道");
                        ui.checkbox(&mut app.exporter.opts.include_cn_fallback_direct, "国内兜底直连");
                    });

                    ui.separator();
                    ui.label(RichText::new("选择落地节点：").strong());
                    if syncing {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("正在读取节点入站…");
                        });
                    } else if candidates.is_empty() {
                        notice_box(ui, t, "orange", "没有可导出的入站，请检查节点协议与启用的成员。");
                    }
                    for (k, c) in &candidates {
                        let mut checked = app.exporter.selected_landing_keys.contains(k);
                        if ui
                            .checkbox(
                                &mut checked,
                                format!(
                                    "{} [{} {}:{}]",
                                    c.landing_name,
                                    c.proto.to_ascii_uppercase(),
                                    c.host,
                                    c.port
                                ),
                            )
                            .changed()
                        {
                            if checked {
                                app.exporter.selected_landing_keys.insert(k.clone());
                            } else {
                                app.exporter.selected_landing_keys.remove(k);
                            }
                        }
                    }
                    if candidates.len() > 1 {
                        ui.add_space(layout::SPACE_XS);
                        ui.label(RichText::new("选择直连前置节点（可选）：").strong());
                        for (k, c) in &candidates {
                            let mut checked = app.exporter.selected_front_keys.contains(k);
                            if ui
                                .checkbox(
                                    &mut checked,
                                    format!(
                                        "前置 · {} [{} {}:{}]",
                                        c.landing_name,
                                        c.proto.to_ascii_uppercase(),
                                        c.host,
                                        c.port
                                    ),
                                )
                                .changed()
                            {
                                if checked {
                                    app.exporter.selected_front_keys.insert(k.clone());
                                } else {
                                    app.exporter.selected_front_keys.remove(k);
                                }
                            }
                        }
                    }
                });
            }

            // 实时构建、校验与预览
            let landings: Vec<ExportNodeCtx> = candidates
                .iter()
                .filter(|(k, _)| app.exporter.selected_landing_keys.contains(k))
                .map(|(_, c)| c.clone())
                .collect();
            let fronts: Vec<ExportNodeCtx> = candidates
                .iter()
                .filter(|(k, _)| app.exporter.selected_front_keys.contains(k))
                .map(|(_, c)| c.clone())
                .collect();
            let mut opts = app.exporter.opts.clone();
            opts.front_ctxs = fronts;

            let draft = validate_export_draft(&landings, &opts);
            let generated = if draft.ok && !syncing {
                match opts.format.as_str() {
                    "all_platform_yaml" => build_all_platform_yaml(&landings, &opts),
                    "bettbox_js" => build_bettbox_universal_js(&landings, &opts),
                    _ => build_standalone_yaml(&landings, &opts),
                }
            } else {
                String::new()
            };
            let lint = (!generated.is_empty()).then(|| lint_generated_export(&generated, &opts.format));
            let ready = lint.as_ref().is_some_and(|check| check.ok);

            card_with_min_h(ui, t, min_h, |ui| {
                ui.horizontal_wrapped(|ui| {
                    section_header(ui, t, "实时成品与护栏自检", "");
                    if syncing {
                        pill(ui, t, "同步中", "blue");
                    } else if ready {
                        pill(
                            ui,
                            t,
                            &format!(
                                "✓ 护栏通过 · {}",
                                nodedeck_domain::format::fmt_bytes(generated.len() as u64)
                            ),
                            "green",
                        );
                    } else {
                        pill(ui, t, "⚠️ 存在拦截项", "red");
                    }
                });
                for e in draft
                    .errors
                    .iter()
                    .chain(lint.iter().flat_map(|check| &check.errors))
                    .filter(|_| !syncing)
                {
                    notice_box(ui, t, "red", e);
                }
                for w in &draft.warnings {
                    notice_box(ui, t, "orange", w);
                }
                ui.add_space(layout::SPACE_SM);
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut app.exporter.filename_input)
                            .desired_width(components::EXPORT_FILENAME_W),
                    );
                    ui.add_enabled_ui(ready, |ui| {
                        if primary_btn(ui, t, "📋 复制成品").clicked() {
                            ui.ctx().copy_text(generated.clone());
                            app.toast("已复制完整离线配置到剪贴板", "green");
                        }
                        if secondary_btn(ui, t, "💾 保存到 exports/").clicked() {
                            match app
                                .core
                                .save_export_file(&app.exporter.filename_input, &generated)
                            {
                                Ok(p) => app.toast(format!("已保存至 {}", p.display()), "green"),
                                Err(e) => app.toast(e.error, "red"),
                            }
                        }
                        if secondary_btn(ui, t, "📂 另存为...").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .set_file_name(&app.exporter.filename_input)
                                .save_file()
                            {
                                match std::fs::write(&path, generated.as_bytes()) {
                                    Ok(_) => app.toast(format!("已另存为 {}", path.display()), "green"),
                                    Err(e) => app.toast(format!("保存失败：{e}"), "red"),
                                }
                            }
                        }
                    });
                    if secondary_btn(ui, t, "打开导出目录").clicked() {
                        if let Err(err) = app.core.open_export_folder() {
                            app.toast(err.error, "red");
                        }
                    }
                });
                ui.add_space(layout::SPACE_SM);
                let height = (ui.ctx().content_rect().height() * components::EXPORT_PREVIEW_RATIO)
                    .max(components::TEXT_PANEL_MIN_H);
                egui::ScrollArea::both()
                    .max_height(height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&generated)
                                    .monospace()
                                    .size(typography::MONO)
                                    .color(t.text_2),
                            )
                            .selectable(true),
                        );
                    });
            });
        },
    );
}

fn candidates(app: &NodeDeckApp, pool: &[ManagedNode]) -> Vec<(String, ExportNodeCtx)> {
    let mut options = Vec::new();
    for node in pool {
        let Some(config) = app.singbox_by_node.get(&node.id) else {
            continue;
        };
        let Some(inbounds) = config["inbounds"].as_array() else {
            continue;
        };
        for inbound in inbounds {
            if let Some(candidate) = export_inbound(node, inbound) {
                options.push(candidate);
            }
        }
    }
    options
}

pub(super) fn export_inbound(node: &ManagedNode, inbound: &Value) -> Option<(String, ExportNodeCtx)> {
    let tag = inbound["tag"].as_str()?.trim();
    let proto = inbound["type"].as_str()?.trim();
    let port = u16::try_from(inbound["listenPort"].as_u64()?).ok()?;
    if tag.is_empty() || proto.is_empty() || port == 0 || node.host.trim().is_empty() {
        return None;
    }
    let members = inbound["usersDetail"].as_array()?;
    let user = members.iter().find(|u| u["enabled"] != false)?;
    let field = |name: &str| inbound[name].as_str().unwrap_or_default().to_owned();
    let username = user["username"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| user["name"].as_str())
        .unwrap_or_default();
    let password = user["password"].as_str().unwrap_or_default();
    let uuid = user["uuid"].as_str().unwrap_or_default();
    let credential = match proto {
        "tuic" if password.is_empty() => return None,
        "vless" | "vmess" | "tuic" => uuid,
        _ => password,
    };
    if credential.is_empty() || credential.starts_with("***") {
        return None;
    }
    Some((
        format!("{}::{tag}", node.id),
        ExportNodeCtx {
            node_id: node.id.clone(),
            node_name: node.name.clone(),
            landing_name: format!("{}-{tag}", node.name),
            proto: proto.into(),
            host: node.host.clone(),
            port,
            username: username.into(),
            credential: credential.into(),
            password: password.into(),
            flow: user["flow"].as_str().unwrap_or_default().into(),
            sni: field("sni"),
            public_key: node.reality_public_key.clone(),
            short_id: field("shortId"),
            method: field("method"),
            transport: field("transport"),
            ws_path: field("wsPath"),
            ws_host: field("wsHost"),
            ..Default::default()
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_requires_real_protocol_port_and_active_credentials() {
        let node = normalize_node_pool(&nodedeck_domain::demo_data::demo_config()).remove(0);
        let mut inbound = serde_json::json!({
            "tag":"ws","type":"vmess","transport":"ws","wsPath":"/example",
            "usersDetail":[{"enabled":false,"uuid":"disabled"},{"name":"Demo","uuid":"active"}]
        });
        assert!(export_inbound(&node, &inbound).is_none());
        inbound["listenPort"] = 8443.into();
        let (_, ctx) = export_inbound(&node, &inbound).unwrap();
        assert_eq!(ctx.credential, "active");
        assert_eq!(ctx.ws_path, "/example");
        assert!(ctx.flow.is_empty());
        inbound["usersDetail"] = serde_json::json!([]);
        assert!(export_inbound(&node, &inbound).is_none());
    }
}
