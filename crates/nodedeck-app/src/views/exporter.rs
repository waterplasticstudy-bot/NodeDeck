//! 纯本地三形态离线客户端配置导出器（YAML 全平台 / 纯自建无订阅 / Bettbox JS + 4 场景模板 + 结构护栏自检）

use crate::state::NodeDeckApp;
use eframe::egui::{self, RichText, Ui};
use nodedeck_domain::client_export::{
    build_all_platform_yaml, build_bettbox_universal_js, build_standalone_yaml,
    lint_generated_export, validate_export_draft, ExportNodeCtx, EXPORT_SCENARIO_TEMPLATES,
};
use nodedeck_domain::constants::MRS_MIRRORS;
use nodedeck_domain::node_pool::normalize_node_pool;
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::widgets::{
    card, notice_box, pill, primary_btn, secondary_btn, section_header,
};

pub fn render(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    // 1. 场景一键快填模板栏
    card(ui, t, |ui| {
        section_header(ui, t, "场景一键快填模板", "覆盖纯自建极简、纯自建双落地、双直连家宽+机场分流及 80/20 覆写脚本");
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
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

    // 2. 从节点池自动收集候选节点
    let pool = normalize_node_pool(&app.config);
    let mut candidates: Vec<(String, ExportNodeCtx)> = Vec::new();
    for n in &pool {
        if let Some(sb) = app.singbox_by_node.get(&n.id) {
            if let Some(inbs) = sb.get("inbounds").and_then(|v| v.as_array()) {
                for inb in inbs {
                    let tag = inb.get("tag").and_then(|v| v.as_str()).unwrap_or("in");
                    let proto = inb.get("type").and_then(|v| v.as_str()).unwrap_or("vless");
                    let port = inb.get("listenPort").and_then(|v| v.as_u64()).unwrap_or(n.service_port as u64) as u16;
                    let sni = inb.get("sni").and_then(|v| v.as_str()).unwrap_or("");
                    let sid = inb.get("shortId").and_then(|v| v.as_str()).unwrap_or("");
                    let first = inb.get("usersDetail").and_then(|v| v.as_array()).and_then(|a| a.first());
                    let uname = first.and_then(|u| u.get("name").or_else(|| u.get("username")).and_then(|v| v.as_str())).unwrap_or("user");
                    let uuid_s = first.and_then(|u| u.get("uuid").and_then(|v| v.as_str())).unwrap_or("");
                    let pwd_s = first.and_then(|u| u.get("password").and_then(|v| v.as_str())).unwrap_or("");
                    let key = format!("{}::{tag}", n.id);
                    candidates.push((
                        key,
                        ExportNodeCtx {
                            node_id: n.id.clone(),
                            node_name: n.name.clone(),
                            landing_name: format!("{}-{tag}", n.name),
                            proto: proto.into(),
                            host: n.host.clone(),
                            port,
                            username: uname.into(),
                            credential: if !uuid_s.is_empty() { uuid_s.into() } else { pwd_s.into() },
                            password: pwd_s.into(),
                            flow: "xtls-rprx-vision".into(),
                            sni: sni.into(),
                            public_key: n.reality_public_key.clone(),
                            short_id: sid.into(),
                            ..Default::default()
                        },
                    ));
                }
            }
        } else if !n.host.is_empty() {
            let key = format!("{}::default", n.id);
            candidates.push((
                key,
                ExportNodeCtx {
                    node_id: n.id.clone(),
                    node_name: n.name.clone(),
                    landing_name: n.name.clone(),
                    proto: if n.node_role == "nat" { "socks5".into() } else { "vless".into() },
                    host: n.host.clone(),
                    port: if n.service_port > 0 { n.service_port } else { 443 },
                    sni: "www.microsoft.com".into(),
                    public_key: n.reality_public_key.clone(),
                    ..Default::default()
                },
            ));
        }
    }

    // 默认自动勾选首个节点避免空态
    if app.exporter.selected_landing_keys.is_empty() && !candidates.is_empty() {
        app.exporter.selected_landing_keys.insert(candidates[0].0.clone());
    }

    // 3. 左右双栏：左配置表单，右实时预览与校验
    ui.columns(2, |cols| {
        card(&mut cols[0], t, |ui| {
            section_header(ui, t, "导出形态与节点勾选", "所有配置纯本机内存生成，零云端托管");
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.radio_value(&mut app.exporter.opts.format, "standalone_yaml".into(), "纯自建 (.yaml)");
                ui.radio_value(&mut app.exporter.opts.format, "all_platform_yaml".into(), "全平台含订阅 (.yaml)");
                ui.radio_value(&mut app.exporter.opts.format, "bettbox_js".into(), "Bettbox 覆写 (.js)");
            });

            if app.exporter.opts.format == "standalone_yaml" {
                ui.horizontal_wrapped(|ui| {
                    ui.label("布局：");
                    ui.radio_value(&mut app.exporter.opts.standalone_layout, "minimal".into(), "极简");
                    ui.radio_value(&mut app.exporter.opts.standalone_layout, "standard".into(), "标准分流");
                    ui.radio_value(&mut app.exporter.opts.standalone_layout, "dual_landing".into(), "双落地分流");
                });
            } else {
                ui.horizontal(|ui| {
                    ui.label("机场订阅 URL:");
                    ui.text_edit_singleline(&mut app.exporter.opts.front_sub_url);
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("落地接入：");
                    ui.radio_value(&mut app.exporter.opts.landing_access_mode, "chained".into(), "链式");
                    ui.radio_value(&mut app.exporter.opts.landing_access_mode, "direct".into(), "直连");
                    ui.radio_value(&mut app.exporter.opts.landing_access_mode, "direct_with_chain_backup".into(), "直连+链式应急");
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
            for (k, c) in &candidates {
                let mut checked = app.exporter.selected_landing_keys.contains(k);
                if ui.checkbox(&mut checked, format!("{} [{} {}:{}]", c.landing_name, c.proto.to_ascii_uppercase(), c.host, c.port)).changed() {
                    if checked {
                        app.exporter.selected_landing_keys.insert(k.clone());
                    } else {
                        app.exporter.selected_landing_keys.remove(k);
                    }
                }
            }
            if candidates.len() >= 2 {
                ui.add_space(4.0);
                ui.label(RichText::new("选择直连前置节点（可选）：").strong());
                for (k, c) in &candidates {
                    let mut checked = app.exporter.selected_front_keys.contains(k);
                    if ui.checkbox(&mut checked, format!("前置 · {} ({})", c.node_name, c.host)).changed() {
                        if checked {
                            app.exporter.selected_front_keys.insert(k.clone());
                        } else {
                            app.exporter.selected_front_keys.remove(k);
                        }
                    }
                }
            }
        });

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
        let generated = if draft.ok {
            match opts.format.as_str() {
                "all_platform_yaml" => build_all_platform_yaml(&landings, &opts),
                "bettbox_js" => build_bettbox_universal_js(&landings, &opts),
                _ => build_standalone_yaml(&landings, &opts),
            }
        } else {
            String::new()
        };
        let lint = if generated.is_empty() {
            draft.clone()
        } else {
            lint_generated_export(&generated, &opts.format)
        };

        card(&mut cols[1], t, |ui| {
            ui.horizontal_wrapped(|ui| {
                section_header(ui, t, "实时成品与护栏自检", "");
                if draft.ok && lint.ok {
                    pill(ui, t, &format!("✓ 护栏通过 · {:.1} KB", generated.len() as f64 / 1024.0), "green");
                } else {
                    pill(ui, t, "⚠️ 存在拦截项", "red");
                }
            });
            for e in draft.errors.iter().chain(lint.errors.iter()) {
                notice_box(ui, t, "red", e);
            }
            for w in &draft.warnings {
                notice_box(ui, t, "orange", w);
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut app.exporter.filename_input).desired_width(180.0));
                if primary_btn(ui, t, "📋 复制成品").clicked() && !generated.is_empty() {
                    ui.ctx().copy_text(generated.clone());
                    app.toast("已复制完整离线配置到剪贴板", "green");
                }
                if secondary_btn(ui, t, "💾 保存到 exports/").clicked() && !generated.is_empty() {
                    match app.core.save_export_file(&app.exporter.filename_input, &generated) {
                        Ok(p) => app.toast(format!("已保存至 {}", p.display()), "green"),
                        Err(e) => app.toast(e.error, "red"),
                    }
                }
                if secondary_btn(ui, t, "📂 另存为...").clicked() && !generated.is_empty() {
                    if let Some(path) = rfd::FileDialog::new().set_file_name(&app.exporter.filename_input).save_file() {
                        match std::fs::write(&path, generated.as_bytes()) {
                            Ok(_) => app.toast(format!("已另存为 {}", path.display()), "green"),
                            Err(e) => app.toast(format!("保存失败：{e}"), "red"),
                        }
                    }
                }
                if secondary_btn(ui, t, "打开导出目录").clicked() {
                    let _ = app.core.open_export_folder();
                }
            });
            ui.add_space(6.0);
            egui::ScrollArea::both().max_height(380.0).show(ui, |ui| {
                ui.add(
                    egui::Label::new(RichText::new(&generated).monospace().size(11.5).color(t.text_2))
                        .selectable(true),
                );
            });
        });
    });
}
