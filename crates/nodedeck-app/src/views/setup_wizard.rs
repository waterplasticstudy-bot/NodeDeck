//! 新手 0→连通 5 步线性搭建向导弹窗（零内置网页，全系统浏览器跳转，支持 7 协议 + 3 证书模式 + DoH 校验）

use crate::state::{AsyncEvent, NavTab, NodeDeckApp};
use eframe::egui::{self, RichText};
use nodedeck_core::alpine::InboundMutateInput;
use nodedeck_core::provision::InstallSingboxRequest;
use nodedeck_domain::constants::{
    EXTERNAL_CLIENT_LINKS, EXTERNAL_DNS_LINKS, EXTERNAL_FIREWALL_LINKS, PROTOCOL_SPECS,
    TLS_INBOUND_PROTOS,
};
use nodedeck_domain::format::{build_standard_node_link, NodeLinkInput};
use nodedeck_domain::node_pool::{get_managed_node, normalize_node_pool};
use nodedeck_domain::qr::encode_qr;
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::widgets::{
    notice_box, pill, primary_btn, qr_matrix_widget, secondary_btn, sub_panel,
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
    egui::Window::new("🚀 从零搭建连接 · 5 步新手向导")
        .open(&mut open)
        .resizable(true)
        .default_width(720.0)
        .min_width(600.0)
        .collapsible(false)
        .show(ctx, |ui| {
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
                ui.add_space(6.0);
            }
            if !app.wizard.last_error.is_empty() {
                notice_box(ui, t, "red", &app.wizard.last_error);
                ui.add_space(6.0);
            }

            let pool = normalize_node_pool(&app.config);
            let vps_nodes: Vec<_> = pool.iter().filter(|n| n.node_role == "vps").collect();

            egui::ScrollArea::vertical().max_height(460.0).show(ui, |ui| match app.wizard.step {
                0 => {
                    ui.label(RichText::new("选择搭建拓扑与目标 VPS：").strong());
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut app.wizard.mode, "single".into(), "单机直连");
                        ui.radio_value(&mut app.wizard.mode, "chain".into(), "双机客户端链式");
                    });
                    ui.add_space(6.0);

                    if vps_nodes.is_empty() {
                        notice_box(ui, t, "orange", "尚未添加独立 VPS。请先点击下方按钮新增 VPS。");
                        if primary_btn(ui, t, "+ 新增独立 VPS").clicked() {
                            app.machine_editor.open = true;
                            app.machine_editor.editing_id = None;
                            app.machine_editor.is_primary = false;
                            app.machine_editor.form = nodedeck_domain::model::NatNodeConfig {
                                node_role: "vps".into(),
                                ssh_port: 22,
                                ..Default::default()
                            };
                        }
                    } else {
                        if !vps_nodes.iter().any(|n| n.id == app.wizard.node_id) {
                            app.wizard.node_id = vps_nodes[0].id.clone();
                        }
                        egui::ComboBox::from_label("目标 VPS 机器")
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

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if primary_btn(ui, t, "1. 远端空白机体检").clicked() && app.wizard.busy_msg.is_empty() {
                                if app.demo_mode {
                                    app.wizard.preflight = Some(nodedeck_core::provision::PreflightReport {
                                        os: "Linux".into(),
                                        distro: "debian".into(),
                                        arch: "amd64".into(),
                                        init: "systemd".into(),
                                        singbox_path: "/usr/bin/sing-box".into(),
                                        singbox_version: "1.12.14".into(),
                                        supports_anytls: true,
                                        wg_installed: true,
                                        wireguard_kernel: true,
                                        ssh_ports: vec![22],
                                        listeners: Vec::new(),
                                        ufw_status: "Status: active".into(),
                                        config_path: "/etc/sing-box/config.json".into(),
                                        config_exists: true,
                                    });
                                } else {
                                    app.wizard.busy_msg = "正在执行 POSIX 空白机只读体检...".into();
                                    let core = Arc::clone(&app.core);
                                    let nid = app.wizard.node_id.clone();
                                    app.spawn_bg(async move {
                                        AsyncEvent::WizardPreflight(core.preflight_setup_node(&nid).await.map_err(|e| e.error))
                                    });
                                }
                            }
                            if secondary_btn(ui, t, "2. 官方源安装 / 升级 sing-box").clicked() && app.wizard.busy_msg.is_empty() {
                                if app.demo_mode {
                                    app.toast("Demo：sing-box 1.12.14 已就绪", "green");
                                } else {
                                    app.wizard.busy_msg = "正在从官方 APT / GitHub SHA-256 源安装 sing-box...".into();
                                    let core = Arc::clone(&app.core);
                                    let nid = app.wizard.node_id.clone();
                                    app.spawn_bg(async move {
                                        let req = InstallSingboxRequest { upgrade: true };
                                        AsyncEvent::WizardInstalled(core.install_singbox_node(&nid, req).await.map_err(|e| e.error))
                                    });
                                }
                            }
                        });

                        if let Some(pf) = &app.wizard.preflight {
                            ui.add_space(8.0);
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
                    ui.add_space(4.0);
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
                    ui.add_space(8.0);
                    egui::Grid::new("wiz_p1_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                        ui.label("入站标签 (Tag)");
                        ui.text_edit_singleline(&mut app.wizard.tag);
                        ui.end_row();
                        ui.label("监听端口");
                        ui.add(egui::DragValue::new(&mut app.wizard.port).range(1..=65535));
                        ui.end_row();
                        ui.label("初始用户名");
                        ui.text_edit_singleline(&mut app.wizard.username);
                        ui.end_row();
                    });

                    if TLS_INBOUND_PROTOS.contains(&app.wizard.protocol.as_str()) {
                        ui.add_space(8.0);
                        sub_panel(ui, t, |ui| {
                            ui.label(RichText::new("TLS 证书配置（仅本次会话内存传递，不落盘日志）：").strong());
                            ui.horizontal(|ui| {
                                ui.radio_value(&mut app.wizard.cert_mode, "acme_native".into(), "ACME 自动签发 (需 80/443)");
                                ui.radio_value(&mut app.wizard.cert_mode, "existing_files".into(), "远端已有证书路径");
                                ui.radio_value(&mut app.wizard.cert_mode, "origin_pem".into(), "粘贴 Origin PEM");
                            });
                            egui::Grid::new("wiz_tls_grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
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
                                    ui.add(egui::TextEdit::multiline(&mut app.wizard.cert_pem).desired_rows(3));
                                    ui.end_row();
                                    ui.label("Private Key PEM");
                                    ui.add(egui::TextEdit::multiline(&mut app.wizard.key_pem).desired_rows(3));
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
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label("DNS 控制台：");
                        for (lbl, url) in EXTERNAL_DNS_LINKS {
                            if ui.small_button(*lbl).clicked() {
                                let _ = app.core.open_external_url(url);
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label("云厂商安全组：");
                        for (lbl, url) in EXTERNAL_FIREWALL_LINKS {
                            if ui.small_button(*lbl).clicked() {
                                let _ = app.core.open_external_url(url);
                            }
                        }
                    });
                    ui.add_space(8.0);
                    if needs_tls {
                        let require_gray = app.wizard.protocol != "vmess";
                        if primary_btn(ui, t, "🔍 DoH 免疫 DNS + 端口校验").clicked() && app.wizard.busy_msg.is_empty() {
                            if app.demo_mode {
                                app.toast("Demo：DNS A 记录与端口检测通过", "green");
                            } else {
                                app.wizard.busy_msg = "正在通过阿里/CF DoH 验证真实解析与端口...".into();
                                let core = Arc::clone(&app.core);
                                let dom = app.wizard.domain.clone();
                                let ip = node_ip.clone();
                                let ports = if app.wizard.cert_mode == "acme_native" {
                                    vec![80, 443, app.wizard.port]
                                } else {
                                    vec![app.wizard.port]
                                };
                                app.spawn_bg(async move {
                                    AsyncEvent::WizardDnsVerified(
                                        core.verify_domain_dns(&dom, &ip, require_gray, &ports)
                                            .await
                                            .map_err(|e| e.error),
                                    )
                                });
                            }
                        }
                        if let Some(dns) = &app.wizard.dns_report {
                            ui.add_space(6.0);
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
                    ui.add_space(10.0);
                    if primary_btn(ui, t, "⚡ 确认并原子创建入站").clicked() && app.wizard.busy_msg.is_empty() {
                        if app.demo_mode {
                            app.wizard.apply_result = Some(serde_json::json!({
                                "ok": true,
                                "publicKey": "DemoPublicKeyX25519Placeholder1234567890ABCD",
                                "shortId": "a1b2c3d4",
                                "uuid": "11111111-4444-4aaa-8bbb-000000000001"
                            }));
                            app.wizard.step = 4;
                            app.toast("Demo：入站创建并校验通过", "green");
                        } else {
                            app.wizard.busy_msg = "正在原子写入 sing-box 配置并校验重载...".into();
                            let req = InboundMutateInput {
                                op: "add_inbound".into(),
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
                            app.spawn_bg(async move {
                                AsyncEvent::WizardApplied(core.mutate_node_inbound(&nid, req).await.map_err(|e| e.error))
                            });
                        }
                    }
                }
                _ => {
                    notice_box(ui, t, "green", "🎉 入站已创建并生效！请使用下方二维码或分享链接在客户端扫码导入。");
                    let node = get_managed_node(&app.config, &app.wizard.node_id);
                    let host = node.as_ref().map(|n| n.host.clone()).unwrap_or_default();
                    let pbk = app
                        .wizard
                        .apply_result
                        .as_ref()
                        .and_then(|v| v.get("publicKey").and_then(|x| x.as_str()))
                        .map(String::from)
                        .or_else(|| node.as_ref().map(|n| n.reality_public_key.clone()))
                        .unwrap_or_default();
                    let link = build_standard_node_link(&NodeLinkInput {
                        proto: app.wizard.protocol.clone(),
                        host,
                        port: app.wizard.port,
                        node_name: node.map(|n| n.name).unwrap_or_else(|| "NodeDeck".into()),
                        tag: app.wizard.tag.clone(),
                        username: app.wizard.username.clone(),
                        uuid: app.wizard.apply_result.as_ref().and_then(|v| v.get("uuid").and_then(|x| x.as_str())).unwrap_or("11111111-4444-4aaa-8bbb-000000000001").into(),
                        sni: app.wizard.domain.clone(),
                        public_key: pbk,
                        short_id: app.wizard.apply_result.as_ref().and_then(|v| v.get("shortId").and_then(|x| x.as_str())).unwrap_or("").into(),
                        transport: if app.wizard.protocol == "vmess" { "ws".into() } else { "tcp".into() },
                        ws_path: app.wizard.ws_path.clone(),
                        ..Default::default()
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if let Ok(mat) = encode_qr(&link) {
                            qr_matrix_widget(ui, &mat, 180.0);
                        }
                        ui.vertical(|ui| {
                            ui.label(RichText::new("标准客户端分享链接：").strong());
                            let mut preview = link.clone();
                            ui.add(egui::TextEdit::multiline(&mut preview).desired_rows(4));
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
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label("官方客户端：");
                                for (lbl, url) in EXTERNAL_CLIENT_LINKS {
                                    if ui.small_button(*lbl).clicked() {
                                        let _ = app.core.open_external_url(url);
                                    }
                                }
                            });
                        });
                    });
                }
            });

            ui.separator();
            ui.horizontal(|ui| {
                if app.wizard.step > 0 && secondary_btn(ui, t, "← 上一步").clicked() {
                    app.wizard.step -= 1;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if app.wizard.step < 3 && primary_btn(ui, t, "下一步 →").clicked() {
                        app.wizard.step += 1;
                    }
                    if app.wizard.step == 4 && primary_btn(ui, t, "完成关闭").clicked() {
                        app.wizard.open = false;
                    }
                });
            });
        });
    if !open {
        app.wizard.open = false;
    }
}
