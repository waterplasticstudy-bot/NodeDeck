//! 新手 0→连通 5 步线性搭建向导弹窗（零内置网页，全系统浏览器跳转，支持 7 协议 + 3 证书模式 + DoH 校验）

use crate::state::{AsyncEvent, NavTab, NodeDeckApp};
use eframe::egui::{self, RichText};
use nodedeck_core::alpine::InboundMutateInput;
use nodedeck_core::provision::InstallSingboxRequest;
use nodedeck_domain::constants::{
    ACME_HTTP_PORT, DEFAULT_SSH_PORT, DEFAULT_VPS_SINGBOX_CONFIG, EXTERNAL_CLIENT_LINKS, EXTERNAL_DNS_LINKS,
    EXTERNAL_FIREWALL_LINKS, PROTOCOL_SPECS, STANDARD_TLS_PORT, TLS_INBOUND_PROTOS,
};
use nodedeck_domain::format::{build_standard_node_link, NodeLinkInput};
use nodedeck_domain::node_pool::{get_managed_node, normalize_node_pool};
use nodedeck_domain::qr::encode_qr;
use nodedeck_ui_kit::layout::{centered_modal, split_row};
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::ui_config::{components, layout};
use nodedeck_ui_kit::widgets::{
    action_btn, notice_box, pill, primary_btn, qr_matrix_widget, secondary_btn, sub_panel, ButtonStyle,
};
use std::sync::Arc;

const STEPS: [&str; 5] = [
    "1. 机器体检与安装",
    "2. 协议与证书",
    "3. DNS 与防火墙",
    "4. 确认并执行",
    "5. 连接与导出",
];

pub fn render_modal(ctx: &egui::Context, app: &mut NodeDeckApp, t: &ThemeTokens) {
    if !app.wizard.open {
        return;
    }
    let mut open = app.wizard.open;
    centered_modal(
        ctx,
        t,
        "setup_wizard",
        "🚀 从零搭建连接 · 5 步新手向导",
        components::MODAL_WIDTH_LG,
        &mut open,
        |ui| {
            let busy = !app.wizard.busy_msg.is_empty();
            // 步骤进度条
            ui.horizontal_wrapped(|ui| {
                for (idx, title) in STEPS.iter().enumerate() {
                    let tone = if idx == app.wizard.step {
                        "blue"
                    } else if idx < app.wizard.step {
                        "green"
                    } else {
                        "gray"
                    };
                    pill(ui, t, title, tone);
                }
            });
            ui.separator();

            if !app.wizard.busy_msg.is_empty() {
                notice_box(ui, t, "blue", &format!("⏳ {}", app.wizard.busy_msg));
                ui.add_space(layout::SPACE_SM);
            }
            if !app.wizard.last_error.is_empty() {
                notice_box(ui, t, "red", &app.wizard.last_error);
                ui.add_space(layout::SPACE_SM);
            }

            let pool = normalize_node_pool(&app.config);
            let vps_nodes: Vec<_> = pool.iter().filter(|n| n.node_role == "vps").collect();

            ui.add_enabled_ui(!busy, |ui| match app.wizard.step {
                0 => {
                    ui.label(RichText::new("选择搭建拓扑与目标 VPS：").strong());
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut app.wizard.mode, "single".into(), "单机直连");
                        ui.radio_value(&mut app.wizard.mode, "chain".into(), "双机客户端链式");
                    });
                    ui.add_space(layout::SPACE_SM);

                    if vps_nodes.is_empty() {
                        notice_box(ui, t, "orange", "尚未添加独立 VPS。请先点击下方按钮新增 VPS。");
                        if primary_btn(ui, t, "+ 新增独立 VPS").clicked() {
                            app.machine_editor.open = true;
                            app.machine_editor.editing_id = None;
                            app.machine_editor.is_primary = false;
                            app.machine_editor.form = nodedeck_domain::model::NatNodeConfig {
                                id: format!("node_{}", uuid::Uuid::new_v4().simple()),
                                node_role: "vps".into(),
                                ssh_port: DEFAULT_SSH_PORT,
                                ..Default::default()
                            };
                        }
                    } else {
                        if !vps_nodes.iter().any(|n| n.id == app.wizard.node_id) {
                            app.wizard.node_id = vps_nodes[0].id.clone();
                        }
                        let previous = app.wizard.node_id.clone();
                        egui::ComboBox::from_label("目标 VPS 机器").truncate()
                            .selected_text(
                                vps_nodes
                                    .iter()
                                    .find(|n| n.id == app.wizard.node_id)
                                    .map(|n| format!("{} ({})", n.name, n.host))
                                    .unwrap_or_default(),
                            )
                            .show_ui(ui, |ui| {
                                for n in &vps_nodes {
                                    ui.selectable_value(&mut app.wizard.node_id, n.id.clone(), format!("{} ({})", n.name, n.host));
                                }
                            });

                        if previous != app.wizard.node_id {
                            app.wizard.preflight = None;
                            app.wizard.install = None;
                            app.wizard.dns_report = None;
                            app.wizard.last_error.clear();
                        }
                        ui.add_space(layout::SPACE_SM);
                        ui.horizontal_wrapped(|ui| {
                            if action_btn(ui, t, "1. 远端空白机体检", app.is_busy("wizard:preflight"), ButtonStyle::Primary).clicked() {
                                if app.demo_mode {
                                    app.toast("Demo：机器体检完成", "green");
                                    app.wizard.preflight = Some(nodedeck_core::provision::PreflightReport {
                                        os: "Linux".into(),
                                        distro: "debian".into(),
                                        arch: "amd64".into(),
                                        init: "systemd".into(),
                                        singbox_path: "/usr/bin/sing-box".into(),
                                        singbox_version: app.singbox_by_node.get(&app.wizard.node_id).and_then(|v|v["version"].as_str()).unwrap_or("Demo").into(),
                                        supports_anytls: true,
                                        wg_installed: true,
                                        wireguard_kernel: true,
                                        ssh_ports: vec![DEFAULT_SSH_PORT],
                                        listeners: Vec::new(),
                                        ufw_status: "Status: active".into(),
                                        config_path: DEFAULT_VPS_SINGBOX_CONFIG.into(),
                                        config_exists: true,
                                    });
                                } else {
                                    app.wizard.busy_msg = "正在执行 POSIX 空白机只读体检...".into();
                                    let core = Arc::clone(&app.core);
                                    let nid = app.wizard.node_id.clone();
                                    app.spawn_dedup("wizard:preflight", async move {
                                        AsyncEvent::WizardPreflight(core.preflight_setup_node(&nid).await.map_err(|e| e.error))
                                    });
                                }
                            }
                            if action_btn(ui, t, "2. 官方源安装 / 升级 sing-box", app.is_busy("wizard:install"), ButtonStyle::Secondary).clicked() {
                                if app.demo_mode {
                                    app.toast("Demo：sing-box 已就绪", "green");
                                } else {
                                    app.wizard.busy_msg = "正在从官方 APT / GitHub SHA-256 源安装 sing-box...".into();
                                    let core = Arc::clone(&app.core);
                                    let nid = app.wizard.node_id.clone();
                                    app.spawn_dedup("wizard:install", async move {
                                        let req = InstallSingboxRequest { upgrade: true };
                                        AsyncEvent::WizardInstalled(core.install_singbox_node(&nid, req).await.map_err(|e| e.error))
                                    });
                                }
                            }
                        });

                        if let Some(pf) = &app.wizard.preflight {
                            ui.add_space(layout::SPACE_SM);
                            sub_panel(ui, t, |ui| {
                                ui.label(RichText::new(format!("系统：{} / {} ({}) · 初始化：{} · UFW：{}", pf.os, pf.distro, pf.arch, pf.init, pf.ufw_status)).strong());
                                ui.horizontal_wrapped(|ui| {
                                    let installed = !pf.singbox_path.is_empty();
                                    let sb_lbl = if installed { format!("sing-box: {}", pf.singbox_version) } else { "sing-box: 未安装".into() };
                                    pill(ui, t, &sb_lbl, if installed { "green" } else { "orange" });
                                    pill(ui, t, &format!("SSH 端口: {:?}", pf.ssh_ports), "blue");
                                    if pf.supports_anytls {
                                        pill(ui, t, "支持 AnyTLS", "teal");
                                    }
                                    if pf.wireguard_kernel {
                                        pill(ui, t, "内核 WireGuard 就绪", "green");
                                    }
                                });
                            });
                        }
                    }
                }
                1 => {
                    ui.label(RichText::new("选择接入协议与参数（7 种向导协议）：").strong());
                    ui.add_space(layout::SPACE_XS);
                    ui.horizontal_wrapped(|ui| {
                        for spec in PROTOCOL_SPECS.iter().filter(|p| p.wizard_category != "extra") {
                            let selected = app.wizard.protocol == spec.id;
                            let btn = if selected { primary_btn(ui, t, spec.label) } else { secondary_btn(ui, t, spec.label) };
                            if btn.clicked() {
                                app.wizard.protocol = spec.id.into();
                                app.wizard.tag = spec.default_tag.into();
                                app.wizard.port = spec.default_port;
                            }
                        }
                    });
                    ui.add_space(layout::SPACE_SM);
                    egui::Grid::new("wiz_p1_grid").num_columns(2).spacing([t.gap, layout::SPACE_SM]).show(ui, |ui| {
                        ui.label("入站标签 (Tag)");
                        ui.text_edit_singleline(&mut app.wizard.tag);
                        ui.end_row();
                        ui.label("监听端口");
                        ui.add(egui::DragValue::new(&mut app.wizard.port).range(components::PORT_RANGE));
                        ui.end_row();
                        ui.label("初始用户名");
                        ui.text_edit_singleline(&mut app.wizard.username);
                        ui.end_row();
                    });

                    if TLS_INBOUND_PROTOS.contains(&app.wizard.protocol.as_str()) {
                        ui.add_space(layout::SPACE_SM);
                        sub_panel(ui, t, |ui| {
                            ui.label(RichText::new("TLS 证书配置（仅本次会话内存传递，不落盘日志）：").strong());
                            ui.horizontal_wrapped(|ui| {
                                ui.radio_value(&mut app.wizard.cert_mode, "acme_native".into(), format!("ACME 自动签发 (需 {ACME_HTTP_PORT}/{STANDARD_TLS_PORT})"));
                                ui.radio_value(&mut app.wizard.cert_mode, "existing_files".into(), "远端已有证书路径");
                                ui.radio_value(&mut app.wizard.cert_mode, "origin_pem".into(), "粘贴 Origin PEM");
                            });
                            egui::Grid::new("wiz_tls_grid").num_columns(2).spacing([t.gap, layout::SPACE_SM]).show(ui, |ui| {
                                ui.label("域名 (Domain)");
                                ui.text_edit_singleline(&mut app.wizard.domain);
                                ui.end_row();
                                if app.wizard.cert_mode == "acme_native" {
                                    ui.label("ACME 邮箱");
                                    ui.text_edit_singleline(&mut app.wizard.email);
                                    ui.end_row();
                                } else if app.wizard.cert_mode == "existing_files" {
                                    ui.label("证书绝对路径");
                                    ui.text_edit_singleline(&mut app.wizard.cert_path);
                                    ui.end_row();
                                    ui.label("私钥绝对路径");
                                    ui.text_edit_singleline(&mut app.wizard.key_path);
                                    ui.end_row();
                                } else {
                                    ui.label("Certificate PEM");
                                    ui.add(egui::TextEdit::multiline(&mut app.wizard.cert_pem).desired_rows(components::WIZARD_PEM_ROWS));
                                    ui.end_row();
                                    ui.label("Private Key PEM");
                                    ui.add(egui::TextEdit::multiline(&mut app.wizard.key_pem).desired_rows(components::WIZARD_PEM_ROWS));
                                    ui.end_row();
                                }
                                if app.wizard.protocol == "vmess" {
                                    ui.label("WebSocket 路径");
                                    ui.text_edit_singleline(&mut app.wizard.ws_path);
                                    ui.end_row();
                                }
                            });
                        });
                    }
                }
                2 => {
                    let needs_tls = TLS_INBOUND_PROTOS.contains(&app.wizard.protocol.as_str());
                    let node_ip = get_managed_node(&app.config, &app.wizard.node_id)
                        .map(|n| n.host)
                        .unwrap_or_default();
                    ui.label(RichText::new("DNS 生效核验与云安全组外链（统一系统浏览器打开）：").strong());
                    ui.add_space(layout::SPACE_SM);
                    ui.horizontal_wrapped(|ui| {
                        ui.label("DNS 控制台：");
                        for (lbl, url) in EXTERNAL_DNS_LINKS {
                            if secondary_btn(ui, t, lbl).clicked() {
                                if let Err(e) = app.core.open_external_url(url) { app.toast(e.error, "red"); }
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label("云厂商安全组：");
                        for (lbl, url) in EXTERNAL_FIREWALL_LINKS {
                            if secondary_btn(ui, t, lbl).clicked() {
                                if let Err(e) = app.core.open_external_url(url) { app.toast(e.error, "red"); }
                            }
                        }
                    });
                    ui.add_space(layout::SPACE_SM);
                    if needs_tls {
                        let require_gray = app.wizard.protocol != "vmess";
                        if action_btn(ui, t, "🔍 DoH 免疫 DNS + 端口校验", app.is_busy("wizard:dns"), ButtonStyle::Primary).clicked() {
                            if app.demo_mode {
                                app.toast("Demo：DNS A 记录与端口检测通过", "green");
                            } else {
                                app.wizard.busy_msg = "正在通过阿里/CF DoH 验证真实解析与端口...".into();
                                let core = Arc::clone(&app.core);
                                let dom = app.wizard.domain.clone();
                                let ip = node_ip.clone();
                                let ports = if app.wizard.cert_mode == "acme_native" {
                                    vec![ACME_HTTP_PORT, STANDARD_TLS_PORT, app.wizard.port]
                                } else {
                                    vec![app.wizard.port]
                                };
                                app.spawn_dedup("wizard:dns", async move {
                                    AsyncEvent::WizardDnsVerified(
                                        core.verify_domain_dns(&dom, &ip, require_gray, &ports)
                                            .await
                                            .map_err(|e| e.error),
                                    )
                                });
                            }
                        }
                        if let Some(dns) = &app.wizard.dns_report {
                            ui.add_space(layout::SPACE_SM);
                            sub_panel(ui, t, |ui| {
                                ui.label(format!("解析地址：{:?}", dns.ips));
                                pill(ui, t, if dns.matches { "IP 匹配成功" } else { "IP 未匹配" }, if dns.matches { "green" } else { "orange" });
                                if dns.cloudflare {
                                    pill(ui, t, "检测到 Cloudflare 段", "orange");
                                }
                                if !dns.warning.is_empty() {
                                    notice_box(ui, t, "orange", &dns.warning);
                                }
                            });
                        }
                    } else {
                        notice_box(ui, t, "green", "当前协议（VLESS Reality / SS-2022）免域名免证书，只需确保云安全组放行目标端口即可。");
                    }
                }
                3 => {
                    let node_name = get_managed_node(&app.config, &app.wizard.node_id)
                        .map(|n| format!("{} ({})", n.name, n.host))
                        .unwrap_or_default();
                    sub_panel(ui, t, |ui| {
                        ui.label(RichText::new("变更摘要确认（原子备份 + sing-box check + UFW SSH 保护 + 失败自动回滚）").strong());
                        ui.label(format!("目标机器：{node_name}"));
                        ui.label(format!("协议：{}  |  标签：{}  |  端口：{}", app.wizard.protocol, app.wizard.tag, app.wizard.port));
                        ui.label(format!("初始用户：{}", app.wizard.username));
                        if TLS_INBOUND_PROTOS.contains(&app.wizard.protocol.as_str()) {
                            ui.label(format!("证书模式：{}  |  域名：{}", app.wizard.cert_mode, app.wizard.domain));
                        }
                    });
                    ui.add_space(layout::SPACE_SM);
                    if action_btn(ui, t, "⚡ 确认并原子创建入站", app.is_busy("wizard:apply"), ButtonStyle::Primary).clicked() {
                        if app.demo_mode {
                            let incoming = serde_json::json!({
                                "type":app.wizard.protocol, "tag":app.wizard.tag, "listenPort":app.wizard.port,
                                "sni":app.wizard.domain, "shortId":"a1b2c3d4",
                                "transport": if app.wizard.protocol=="vmess" { "ws" } else { "tcp" },
                                "wsPath":app.wizard.ws_path,
                                "usersDetail":[{"name":app.wizard.username, "uuid":uuid::Uuid::new_v4().to_string(),
                                    "password":"demo-password","flow":nodedeck_domain::constants::DEFAULT_VLESS_FLOW}]
                            });
                            let config = app.singbox_by_node.entry(app.wizard.node_id.clone())
                                .or_insert_with(|| serde_json::json!({"inbounds":[]}));
                            if let Some(inbounds) = config["inbounds"].as_array_mut() {
                                inbounds.retain(|inb| inb["tag"] != app.wizard.tag);
                                inbounds.push(incoming);
                            }
                            app.sync_demo_inbounds(&app.wizard.node_id.clone());
                            app.wizard.step = 4;
                            app.toast("Demo：入站创建并校验通过", "green");
                        } else {
                            app.wizard.busy_msg = "正在原子写入 sing-box 配置并校验重载...".into();
                            let req = InboundMutateInput {
                                op: "add".into(),
                                orig_tag: None,
                                tag: Some(app.wizard.tag.clone()),
                                proto: Some(app.wizard.protocol.clone()),
                                port: Some(app.wizard.port),
                                sni: if app.wizard.domain.is_empty() { None } else { Some(app.wizard.domain.clone()) },
                                method: None,
                                username: Some(app.wizard.username.clone()),
                                password: None,
                                orig_name: None,
                                skip_ufw: Some(false),
                                cert_mode: if TLS_INBOUND_PROTOS.contains(&app.wizard.protocol.as_str()) { Some(app.wizard.cert_mode.clone()) } else { None },
                                domain: if app.wizard.domain.is_empty() { None } else { Some(app.wizard.domain.clone()) },
                                email: if app.wizard.email.is_empty() { None } else { Some(app.wizard.email.clone()) },
                                provider: Some(app.wizard.acme_provider.clone()),
                                certificate_path: if app.wizard.cert_path.is_empty() { None } else { Some(app.wizard.cert_path.clone()) },
                                key_path: if app.wizard.key_path.is_empty() { None } else { Some(app.wizard.key_path.clone()) },
                                certificate_pem: if app.wizard.cert_pem.is_empty() { None } else { Some(app.wizard.cert_pem.replace("\r\n", "\n")) },
                                key_pem: if app.wizard.key_pem.is_empty() { None } else { Some(app.wizard.key_pem.replace("\r\n", "\n")) },
                                ws_path: if app.wizard.ws_path.is_empty() { None } else { Some(app.wizard.ws_path.clone()) },
                                ws_host: if app.wizard.ws_host.is_empty() { None } else { Some(app.wizard.ws_host.clone()) },
                                setup: true,
                                public_key: None,
                            };
                            let core = Arc::clone(&app.core);
                            let nid = app.wizard.node_id.clone();
                            app.spawn_dedup("wizard:apply", async move {
                                AsyncEvent::WizardApplied(core.mutate_node_inbound(&nid, req).await.map_err(|e| e.error))
                            });
                        }
                    }
                }
                _ => {
                    let id = &app.wizard.node_id;
                    if app.is_busy(&format!("singbox:{id}")) {
                        ui.spinner();
                        ui.label("入站已创建，正在读取实际连接参数…");
                        return;
                    }
                    let selected = get_managed_node(&app.config, id).and_then(|node| {
                        let inbounds = app.singbox_by_node.get(id)?["inbounds"].as_array()?;
                        let inbound = inbounds.iter().find(|v| v["tag"] == app.wizard.tag)?;
                        super::exporter::export_inbound(&node,inbound)
                    });
                    let Some((_, protocol)) = selected else {
                        if nodedeck_ui_kit::widgets::notice_box_with_action(ui,t,"orange","入站已创建，但尚未读到可用的连接参数。").clicked() {
                            if app.demo_mode { app.toast("请返回上一步生成演示入站", "blue"); }
                            else { app.fetch_protocols(id.clone()); }
                        }
                        return;
                    };
                    notice_box(ui, t, "green", "入站已生效，可扫码或复制下方分享链接。");
                    let link = build_standard_node_link(&NodeLinkInput {
                        proto: protocol.proto, host: protocol.host, port: protocol.port,
                        node_name: protocol.node_name, tag: app.wizard.tag.clone(),
                        username: protocol.username, uuid: protocol.credential, password: protocol.password,
                        flow:Some(protocol.flow), sni:protocol.sni, public_key:protocol.public_key,
                        short_id:protocol.short_id, method:protocol.method, transport:protocol.transport,
                        ws_path:protocol.ws_path, ws_host:protocol.ws_host, ..Default::default()
                    });
                    ui.add_space(layout::SPACE_SM);
                    ui.horizontal(|ui| {
                        if let Ok(mat) = encode_qr(&link) {
                            qr_matrix_widget(ui, &mat, components::QR_SIZE_PX);
                        }
                        ui.vertical(|ui| {
                            ui.label(RichText::new("标准客户端分享链接：").strong());
                            let mut preview = link.clone();
                            ui.add(egui::TextEdit::multiline(&mut preview).desired_rows(components::WIZARD_LINK_ROWS));
                            ui.horizontal(|ui| {
                                if primary_btn(ui, t, "📋 复制链接").clicked() {
                                    ui.ctx().copy_text(link.clone());
                                    app.toast("已复制节点分享链接", "green");
                                }
                                if secondary_btn(ui, t, "📦 打开离线导出器").clicked() {
                                    app.wizard.open = false;
                                    app.tab = NavTab::Exporter;
                                }
                            });
                            ui.add_space(layout::SPACE_XS);
                            ui.horizontal_wrapped(|ui| {
                                ui.label("官方客户端：");
                                for (lbl, url) in EXTERNAL_CLIENT_LINKS {
                                    if secondary_btn(ui, t, lbl).clicked() {
                                        if let Err(e) = app.core.open_external_url(url) { app.toast(e.error, "red"); }
                                    }
                                }
                            });
                        });
                    });
                }
            });

            ui.separator();
            let (back, next) = split_row(
                ui,
                |ui| {
                    app.wizard.step > 0
                        && ui
                            .add_enabled_ui(!busy, |ui| secondary_btn(ui, t, "← 上一步").clicked())
                            .inner
                },
                |ui| {
                    if app.wizard.step == 3 {
                        return false;
                    }
                    let label = if app.wizard.step == 4 {
                        "完成关闭"
                    } else {
                        "下一步 →"
                    };
                    ui.add_enabled_ui(!busy, |ui| primary_btn(ui, t, label).clicked())
                        .inner
                },
            );
            if back {
                app.wizard.step -= 1;
                app.wizard.last_error.clear();
            } else if next {
                if app.wizard.step == 4 {
                    app.wizard.open = false;
                } else if !vps_nodes.iter().any(|n| n.id == app.wizard.node_id) {
                    app.toast("请先添加并选择目标 VPS", "orange");
                } else if app.wizard.step == 1
                    && (app.wizard.tag.trim().is_empty() || app.wizard.username.trim().is_empty())
                {
                    app.toast("请填写入站标签和初始用户名", "orange");
                } else {
                    app.wizard.step += 1;
                    app.wizard.last_error.clear();
                }
            }
        },
    );
    if !open {
        if app.wizard.busy_msg.is_empty() {
            app.wizard.open = false;
        } else {
            app.toast("正在处理当前步骤，完成后即可关闭", "orange");
        }
    }
}
