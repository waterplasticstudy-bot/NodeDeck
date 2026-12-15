//! 节点总览视图（统一独立 VPS + 家宽 NAT 实时仪表、WG 隧道、丢包泛洪、TCP/Conntrack、安全体检与多出口切换）

use crate::state::{AsyncEvent, NavTab, NodeDeckApp};
use eframe::egui::{self, RichText, Ui};
use nodedeck_domain::constants::{
    CONNTRACK_DANGER_PCT, CONNTRACK_WARN_PCT, CPU_DANGER_PCT, CPU_WARN_PCT, DISK_DANGER_PCT,
    EXTERNAL_IP_CHECKERS, MEM_DANGER_PCT, MEM_WARN_PCT, NIC_DROP_DANGER_DELTA, NIC_DROP_WARN_DELTA,
    TCP_RETRANS_WARN_PCT, TRAFFIC_WARN_PCT, WG_HANDSHAKE_WARN_SEC,
};
use nodedeck_domain::format::{annotate_port, country_flag, fmt_bytes, fmt_mbps, fmt_rate, fmt_uptime};
use nodedeck_domain::node_pool::{get_managed_node, infer_exit_flag, is_monitor_only};
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::widgets::{
    area_chart, card, empty_state, notice_box, pill, primary_btn, ring_card, secondary_btn,
    section_header, sub_panel,
};
use serde_json::Value;
use std::sync::Arc;

pub fn render(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    // 顶部行动栏（无论是否已绑定节点，都提供醒目蓝色「从零搭建连接」按钮）
    ui.horizontal_wrapped(|ui| {
        if primary_btn(ui, t, "🚀 从零搭建连接").clicked() {
            app.wizard.reset_for(app.active_node_id.clone());
        }
        if secondary_btn(ui, t, "🔄 立即刷新").clicked() {
            app.refresh_current_tab();
        }
        if !app.active_node_id.is_empty() {
            if secondary_btn(ui, t, "🌐 出口 IP 体检").clicked() {
                let nid = app.active_node_id.clone();
                if app.demo_mode {
                    app.ip_check_by_node.insert(
                        nid,
                        serde_json::json!({ "ip": "203.0.113.21", "country": "US", "org": "AT&T Services Residential (Demo)", "isp": "AT&T" }),
                    );
                    app.toast("Demo IP 体检已完成", "green");
                } else {
                    let core = Arc::clone(&app.core);
                    app.spawn_dedup(format!("ipcheck:{nid}"), async move {
                        let res = core.check_vps_ip(&nid).await.map_err(|e| e.error);
                        AsyncEvent::IpChecked { node_id: nid, res }
                    });
                }
            }
            if secondary_btn(ui, t, "💻 SSH 终端").clicked() {
                let nid = app.active_node_id.clone();
                app.open_terminal_tab(nid, None);
            }
            if secondary_btn(ui, t, "📦 一键导出配置").clicked() {
                app.tab = NavTab::Exporter;
            }
        }
    });
    ui.add_space(t.gap);

    if !app.has_any_node() || app.active_node_id.is_empty() {
        empty_state(
            ui,
            t,
            "尚未绑定托管服务器",
            "点击上方蓝色「🚀 从零搭建连接」走 5 步线性向导，或前往「💳 资产与续费」添加你的主 VPS / 家宽 NAT。",
        );
        return;
    }

    if !app.last_error.is_empty() {
        notice_box(ui, t, "red", &format!("节点采集异常：{}", app.last_error));
        ui.add_space(t.gap);
    }

    let nid = app.active_node_id.clone();
    let node_meta = get_managed_node(&app.config, &nid);
    let ov = app.overview_by_node.get(&nid).cloned();

    // 节点摘要横幅
    if let Some(node) = &node_meta {
        card(ui, t, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("{} {}", country_flag(&node.region), node.name)).size(17.0).strong().color(t.text));
                pill(ui, t, if node.is_primary { "主 VPS" } else if node.node_role == "vps" { "独立 VPS" } else { "家宽 NAT" }, if node.node_role == "nat" { "purple" } else { "blue" });
                if !node.topology_role.is_empty() {
                    let (lbl, tone) = match node.topology_role.as_str() {
                        "front" => ("前置中转", "blue"),
                        "landing" => ("落地出口", "teal"),
                        _ => ("单跳直连", "gray"),
                    };
                    pill(ui, t, lbl, tone);
                }
                if is_monitor_only(node) {
                    pill(ui, t, "纯监控 / WG 隧道", "teal");
                }
                ui.label(RichText::new(format!("{} · SSH:{} · {}", node.host, node.ssh_port, node.provider_name)).size(12.5).color(t.muted));
                if let Some(v) = &ov {
                    if let Some(rtt) = v.get("rttMs").and_then(Value::as_u64) {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            pill(ui, t, &format!("往返 {rtt} ms"), if rtt < 180 { "green" } else if rtt < 350 { "orange" } else { "red" });
                            if let Some(st) = v.get("service").and_then(|s| s.get("status")).and_then(Value::as_str) {
                                let ver = v.get("service").and_then(|s| s.get("version")).and_then(Value::as_str).unwrap_or("");
                                pill(ui, t, &format!("sing-box {st} {ver}"), if st == "active" || st == "running" { "green" } else { "orange" });
                            }
                        });
                    }
                }
            });
        });
        ui.add_space(t.gap);
    }

    let Some(v) = ov else {
        notice_box(ui, t, "blue", "正在通过加密 SSH 通道采集当前节点实时遥测数据...");
        return;
    };

    // 1. 四联 Apple Activity Ring 圆环指标
    let sys = v.get("system");
    let net = v.get("network");
    let cpu_pct = sys.and_then(|s| s.get("cpuPct")).and_then(Value::as_f64).unwrap_or(0.0);
    let mem_used = sys.and_then(|s| s.get("memUsedMB")).and_then(Value::as_f64).unwrap_or(0.0);
    let mem_tot = sys.and_then(|s| s.get("memTotalMB")).and_then(Value::as_f64).unwrap_or(1.0).max(1.0);
    let mem_pct = (mem_used / mem_tot * 100.0).min(100.0);
    let disk_pct = sys.and_then(|s| s.get("diskPct")).and_then(Value::as_f64).unwrap_or(0.0);
    let uptime = sys.and_then(|s| s.get("uptimeSec")).and_then(Value::as_u64).unwrap_or(0);
    let load_avg = sys.and_then(|s| s.get("loadAvg")).and_then(Value::as_str).unwrap_or("--");

    let rx_bytes = net.and_then(|n| n.get("rxBytes")).and_then(Value::as_u64).unwrap_or(0);
    let tx_bytes = net.and_then(|n| n.get("txBytes")).and_then(Value::as_u64).unwrap_or(0);
    let quota_gb = node_meta.as_ref().map(|n| n.monthly_quota_gb).unwrap_or(2000).max(1);
    let unidirectional = node_meta.as_ref().is_some_and(|n| n.traffic_billing_mode == "unidirectional");
    let used_bytes = if unidirectional { rx_bytes.max(tx_bytes) } else { rx_bytes.saturating_add(tx_bytes) };
    let used_gb = used_bytes as f64 / 1_073_741_824.0;
    let traffic_pct = (used_gb / quota_gb as f64 * 100.0).min(100.0);

    ui.columns(4, |cols| {
        let cpu_c = if cpu_pct >= CPU_DANGER_PCT { t.red } else if cpu_pct >= CPU_WARN_PCT { t.orange } else { t.accent };
        ring_card(&mut cols[0], t, "CPU 负载", &format!("{cpu_pct:.1}%"), &format!("Load {load_avg}"), cpu_pct as f32, cpu_c);

        let mem_c = if mem_pct >= MEM_DANGER_PCT { t.red } else if mem_pct >= MEM_WARN_PCT { t.orange } else { t.green };
        ring_card(&mut cols[1], t, "物理内存", &format!("{mem_used:.0} MB"), &format!("总计 {mem_tot:.0} MB"), mem_pct as f32, mem_c);

        let disk_c = if disk_pct >= DISK_DANGER_PCT { t.red } else { t.purple };
        ring_card(&mut cols[2], t, "系统磁盘", &format!("{disk_pct:.1}%"), &format!("运行 {}", fmt_uptime(uptime)), disk_pct as f32, disk_c);

        let tr_c = if traffic_pct >= TRAFFIC_WARN_PCT { t.orange } else { t.teal };
        let mode_lbl = if unidirectional { "单向" } else { "双向" };
        ring_card(&mut cols[3], t, &format!("月流量 ({mode_lbl})"), &format!("{used_gb:.1} GB"), &format!("配额 {quota_gb} GB"), traffic_pct as f32, tr_c);
    });
    ui.add_space(t.gap);

    // 2. 双栏实时曲线图
    let rx_vec: Vec<f32> = app.rx_history.get(&nid).map(|q| q.iter().copied().collect()).unwrap_or_default();
    let cpu_vec: Vec<f32> = app.cpu_history.get(&nid).map(|q| q.iter().copied().collect()).unwrap_or_default();
    ui.columns(2, |cols| {
        area_chart(&mut cols[0], t, "实时入站吞吐曲线", &rx_vec, "Mbps", t.accent, 118.0);
        area_chart(&mut cols[1], t, "CPU 使用率走势", &cpu_vec, "%", t.green, 118.0);
    });
    ui.add_space(t.gap);

    // 3. 网络遥测 + 安全体检双栏
    ui.columns(2, |cols| {
        // 左栏：网络、TCP重传、Conntrack、WireGuard
        card(&mut cols[0], t, |ui| {
            section_header(ui, t, "网络与隧道遥测", "物理网卡吞吐、TCP 重传、Conntrack 水位与 WireGuard 对端");
            ui.add_space(6.0);
            let iface = net.and_then(|n| n.get("iface")).and_then(Value::as_str).unwrap_or("eth0");
            let rx_bps = net.and_then(|n| n.get("rxBps")).and_then(Value::as_u64).unwrap_or(0);
            let tx_bps = net.and_then(|n| n.get("txBps")).and_then(Value::as_u64).unwrap_or(0);
            let drop_d = net.and_then(|n| n.get("rxDropDelta")).and_then(Value::as_u64).unwrap_or(0);
            let retrans_delta = net.and_then(|n| n.get("tcpRetrans")).and_then(|r| r.get("deltaPct")).and_then(Value::as_f64);
            let retrans_tot = net.and_then(|n| n.get("tcpRetrans")).and_then(|r| r.get("totalPct")).and_then(Value::as_f64).unwrap_or(0.0);

            ui.horizontal_wrapped(|ui| {
                pill(ui, t, &format!("网卡 {iface}"), "gray");
                pill(ui, t, &format!("↓ {}", fmt_mbps(rx_bps)), "blue");
                pill(ui, t, &format!("↑ {}", fmt_mbps(tx_bps)), "green");
                let r_val = retrans_delta.unwrap_or(retrans_tot);
                pill(ui, t, &format!("TCP 重传 {r_val:.2}%"), if r_val >= TCP_RETRANS_WARN_PCT { "orange" } else { "green" });
                let drop_tone = if drop_d >= NIC_DROP_DANGER_DELTA { "red" } else if drop_d >= NIC_DROP_WARN_DELTA { "orange" } else { "green" };
                pill(ui, t, &format!("窗口丢包 +{drop_d}"), drop_tone);
            });
            ui.add_space(6.0);
            ui.label(RichText::new(format!("累计入站 {}  |  累计出站 {}", fmt_bytes(rx_bytes), fmt_bytes(tx_bytes))).size(12.0).color(t.text_2));

            if let Some(ct) = net.and_then(|n| n.get("conntrack")).filter(|c| c.is_object()) {
                let used = ct.get("used").and_then(Value::as_u64).unwrap_or(0);
                let max = ct.get("max").and_then(Value::as_u64).unwrap_or(1);
                let pct = ct.get("pct").and_then(Value::as_f64).unwrap_or(0.0);
                let tone = if pct >= CONNTRACK_DANGER_PCT { "red" } else if pct >= CONNTRACK_WARN_PCT { "orange" } else { "green" };
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("NAT Conntrack:").size(12.0).color(t.muted));
                    pill(ui, t, &format!("{used} / {max} ({pct:.1}%)"), tone);
                });
            }

            if let Some(wg) = net.and_then(|n| n.get("wireguard")).filter(|w| w.is_object()) {
                ui.add_space(8.0);
                sub_panel(ui, t, |ui| {
                    let wg_if = wg.get("interface").and_then(Value::as_str).unwrap_or("wg0");
                    let w_rx = wg.get("rxBps").and_then(Value::as_u64).unwrap_or(0);
                    let w_tx = wg.get("txBps").and_then(Value::as_u64).unwrap_or(0);
                    ui.horizontal_wrapped(|ui| {
                        pill(ui, t, &format!("WireGuard {wg_if}"), "teal");
                        ui.label(RichText::new(format!("↓ {}  ↑ {}", fmt_rate(w_rx), fmt_rate(w_tx))).size(12.0).strong());
                    });
                    if let Some(peers) = wg.get("peers").and_then(Value::as_array) {
                        for p in peers {
                            let ep = p.get("endpoint").and_then(Value::as_str).unwrap_or("--");
                            let hs = p.get("latestHandshakeSec").and_then(Value::as_u64).unwrap_or(0);
                            let hs_tone = if hs > WG_HANDSHAKE_WARN_SEC { "orange" } else { "green" };
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(format!("Peer {ep}")).size(11.5).color(t.text_2));
                                pill(ui, t, &format!("握手 {hs}s 前"), hs_tone);
                            });
                        }
                    }
                });
            }
        });

        // 右栏：安全防入侵体检 & UFW 防火墙
        card(&mut cols[1], t, |ui| {
            section_header(ui, t, "安全防入侵与防火墙", "SSH 鉴权状态、UFW 放行规则语义标注与 Fail2Ban");
            ui.add_space(6.0);
            let sec = v.get("security");
            let pwd_auth = sec.and_then(|s| s.get("sshPasswordAuth")).and_then(Value::as_str).unwrap_or("unknown");
            let ufw_on = sec.and_then(|s| s.get("ufwActive")).and_then(Value::as_bool).unwrap_or(false);
            let f2b_on = sec.and_then(|s| s.get("fail2banActive")).and_then(Value::as_bool).unwrap_or(false);
            let banned = sec.and_then(|s| s.get("bannedCount")).and_then(Value::as_u64).unwrap_or(0);

            ui.horizontal_wrapped(|ui| {
                let (ssh_lbl, ssh_tone) = match pwd_auth {
                    "no" => ("SSH 仅密钥登录", "green"),
                    "yes" => ("⚠️ 允许密码登录", "red"),
                    _ => ("SSH 鉴权未检出", "gray"),
                };
                pill(ui, t, ssh_lbl, ssh_tone);
                pill(ui, t, if ufw_on { "UFW 防火墙已启用" } else { "UFW 未启用" }, if ufw_on { "green" } else { "orange" });
                pill(ui, t, &format!("Fail2Ban {} (已封 {banned})", if f2b_on { "运行中" } else { "未启" }), if f2b_on { "green" } else { "gray" });
            });
            ui.add_space(6.0);
            if let Some(rules) = sec.and_then(|s| s.get("ufwRules")).and_then(Value::as_array) {
                let ssh_p = node_meta.as_ref().map(|n| n.ssh_port).unwrap_or(22);
                let svc_p = node_meta.as_ref().map(|n| n.service_port).unwrap_or(443);
                ui.horizontal_wrapped(|ui| {
                    for r in rules.iter().filter_map(Value::as_str) {
                        let (port, desc, tone) = annotate_port(r, ssh_p, 51820, svc_p);
                        pill(ui, t, &format!("{port} · {desc}"), tone);
                    }
                });
            }
            if let Some(ip_res) = app.ip_check_by_node.get(&nid).cloned() {
                ui.add_space(8.0);
                sub_panel(ui, t, |ui| {
                    let ip = ip_res.get("ip").and_then(Value::as_str).unwrap_or("--");
                    let org = ip_res.get("org").or_else(|| ip_res.get("isp")).and_then(Value::as_str).unwrap_or("");
                    let cc = ip_res.get("country").and_then(Value::as_str).unwrap_or("");
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(format!("出口 IP: {} {ip} ({org})", country_flag(cc))).strong().size(12.5));
                        for (lbl, base) in EXTERNAL_IP_CHECKERS {
                            if ui.small_button(*lbl).clicked() {
                                let url = if base.ends_with('/') && !base.ends_with("ippure.com/") {
                                    format!("{base}{ip}")
                                } else {
                                    (*base).to_string()
                                };
                                let _ = app.core.open_external_url(&url);
                            }
                        }
                    });
                });
            }
        });
    });

    // 4. 家宽 NAT 动态多出口切换卡片
    if let Some(exits_val) = app.nat_exits_by_node.get(&nid).cloned() {
        ui.add_space(t.gap);
        card(ui, t, |ui| {
            ui.horizontal(|ui| {
                section_header(ui, t, "家宽 NAT 动态多出口切换", "自动发现宿主机出口并支持一键无缝切换");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if secondary_btn(ui, t, "⚡ 测全出口延迟").clicked() && !app.demo_mode {
                        let core = Arc::clone(&app.core);
                        let n1 = nid.clone();
                        app.spawn_dedup(format!("nat_lat:{nid}"), async move {
                            let res = core.get_nat_exit_latency(&n1).await.map_err(|e| e.error);
                            AsyncEvent::NatExitsLoaded { node_id: n1, res }
                        });
                    }
                });
            });
            ui.add_space(8.0);
            if let Some(arr) = exits_val.get("exits").and_then(Value::as_array) {
                ui.horizontal_wrapped(|ui| {
                    for ex in arr {
                        let code = ex.get("code").and_then(Value::as_str).unwrap_or("");
                        let label = ex.get("label").and_then(Value::as_str).unwrap_or(code);
                        let active = ex.get("active").and_then(Value::as_bool).unwrap_or(false);
                        let lat = ex.get("latencyMs").and_then(Value::as_u64).map(|m| format!(" {m}ms")).unwrap_or_default();
                        let text = format!("{} {label}{lat}", infer_exit_flag(code, label));
                        let btn = if active { primary_btn(ui, t, &text) } else { secondary_btn(ui, t, &text) };
                        if btn.clicked() && !active {
                            if app.demo_mode {
                                app.toast(format!("Demo：已切换出口至 {label}"), "green");
                            } else {
                                let core = Arc::clone(&app.core);
                                let n1 = nid.clone();
                                let c_str = code.to_string();
                                app.spawn_dedup(format!("switch_exit:{nid}"), async move {
                                    let res = core.switch_nat_exit(&n1, &c_str).await.map_err(|e| e.error);
                                    AsyncEvent::ActionDone {
                                        key: format!("switch_exit:{n1}"),
                                        ok_msg: Some(format!("已切换 NAT 出口至 {c_str}")),
                                        res,
                                        refresh_tab: true,
                                    }
                                });
                            }
                        }
                    }
                });
            }
        });
    }
}
