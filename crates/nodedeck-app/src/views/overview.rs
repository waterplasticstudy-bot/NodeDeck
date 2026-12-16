//! 节点总览视图（统一独立 VPS + 家宽 NAT 实时仪表、WG 隧道、丢包泛洪、TCP/Conntrack、安全体检与多出口切换）

use super::audit::{member_color, member_summaries, MemberSummary};
use crate::state::{AsyncEvent, NavTab, NodeDeckApp};
use eframe::egui::{self, RichText, Ui};
use nodedeck_domain::constants::{
    CONNTRACK_DANGER_PCT, CONNTRACK_WARN_PCT, CPU_DANGER_PCT, CPU_WARN_PCT, DISK_DANGER_PCT,
    EXTERNAL_IP_CHECKERS, MEM_DANGER_PCT, MEM_WARN_PCT, NIC_DROP_DANGER_DELTA, NIC_DROP_WARN_DELTA,
    TCP_RETRANS_WARN_PCT, TRAFFIC_WARN_PCT, WG_HANDSHAKE_WARN_SEC,
};
use nodedeck_domain::format::{annotate_port, country_flag, fmt_bytes, fmt_mbps, fmt_rate, fmt_uptime};
use nodedeck_domain::node_pool::{get_managed_node, infer_exit_flag, is_monitor_only};
use nodedeck_ui_kit::layout::{equal_height_grid, responsive_cols, split_row};
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::ui_config::{chart, components, layout, monitor, typography};
use nodedeck_ui_kit::widgets::{
    action_btn, card, card_with_min_h, dual_area_chart, empty_state_with_cta, notice_box,
    notice_box_with_action, pill, primary_btn, ring_card_with_min_h, secondary_btn, section_header,
    selectable_tile, sub_panel, ButtonStyle, ChartSeries, ChartSpec, RingCardSpec,
};
use serde_json::Value;
use std::sync::Arc;

pub fn render(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    // 顶部行动栏（无论是否已绑定节点，都提供醒目蓝色「从零搭建连接」按钮）
    ui.horizontal_wrapped(|ui| {
        if primary_btn(ui, t, "🚀 从零搭建连接").clicked() {
            app.wizard.reset_for(app.active_node_id.clone());
        }
        if !app.active_node_id.is_empty() {
            if action_btn(ui,t,"🌐 出口 IP 体检",app.is_busy(&format!("ipcheck:{}",app.active_node_id)),ButtonStyle::Secondary).clicked() {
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
        if empty_state_with_cta(
            ui,
            t,
            "尚未绑定托管服务器",
            "添加主 VPS 或家宽 NAT 后即可查看节点状态。",
            "前往资产与续费",
        )
        .clicked()
        {
            app.tab = NavTab::Assets;
        }
        return;
    }

    if !app.last_error.is_empty() {
        if notice_box_with_action(ui, t, "red", &format!("节点采集异常：{}", app.last_error)).clicked()
        {
            app.refresh_current_tab();
        }
        ui.add_space(t.gap);
    }

    let nid = app.active_node_id.clone();
    let node_meta = get_managed_node(&app.config, &nid);
    let ov = app.overview_by_node.get(&nid).cloned();

    // 节点摘要横幅
    if let Some(node) = &node_meta {
        card(ui, t, |ui| {
            ui.horizontal_wrapped(|ui| {
                pill(
                    ui,
                    t,
                    if node.is_primary {
                        "主 VPS"
                    } else if node.node_role == "vps" {
                        "独立 VPS"
                    } else {
                        "家宽 NAT"
                    },
                    if node.node_role == "nat" { "purple" } else { "blue" },
                );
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
                ui.label(
                    RichText::new(format!(
                        "{} {} · SSH {}",
                        country_flag(&node.region),
                        node.provider_name,
                        node.ssh_port
                    ))
                    .size(typography::BODY)
                    .color(t.muted),
                );
            });
        });
        ui.add_space(t.gap);
    }

    let Some(v) = ov else {
        if !app.last_error.is_empty() {
            return;
        }
        notice_box(ui, t, "blue", "正在通过加密 SSH 通道采集当前节点实时遥测数据...");
        return;
    };

    // 1. 四联 Apple Activity Ring 圆环指标
    let sys = v.get("system");
    let net = v.get("network");
    let cpu_pct = sys
        .and_then(|s| s.get("cpuPct"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let mem_used = sys
        .and_then(|s| s.get("memUsedMB"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let mem_tot = sys
        .and_then(|s| s.get("memTotalMB"))
        .and_then(Value::as_f64)
        .unwrap_or(1.0)
        .max(1.0);
    let mem_pct = v["system"]["memPct"]
        .as_f64()
        .unwrap_or_default()
        .min(chart::PERCENT_MAX as f64);
    let disk_pct = sys
        .and_then(|s| s.get("diskPct"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let uptime = sys
        .and_then(|s| s.get("uptimeSec"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let load_avg = sys
        .and_then(|s| s.get("loadAvg"))
        .and_then(Value::as_str)
        .unwrap_or("--");

    let rx_bytes = net
        .and_then(|n| n.get("rxBytes"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let tx_bytes = net
        .and_then(|n| n.get("txBytes"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let quota_gb = node_meta
        .as_ref()
        .map(|n| n.monthly_quota_gb)
        .unwrap_or(nodedeck_domain::constants::DEFAULT_MONTHLY_QUOTA_GB)
        .max(1);
    let unidirectional = node_meta
        .as_ref()
        .is_some_and(|n| n.traffic_billing_mode == "unidirectional");
    let used_bytes = if unidirectional {
        rx_bytes.max(tx_bytes)
    } else {
        rx_bytes.saturating_add(tx_bytes)
    };
    let used_gb = used_bytes as f64 / monitor::BYTES_PER_GIB;
    let traffic_pct = (used_gb / quota_gb as f64 * chart::PERCENT_MAX as f64).min(chart::PERCENT_MAX as f64);

    let cpu_c = if cpu_pct >= CPU_DANGER_PCT {
        t.red
    } else if cpu_pct >= CPU_WARN_PCT {
        t.orange
    } else {
        t.accent
    };
    let mem_c = if mem_pct >= MEM_DANGER_PCT {
        t.red
    } else if mem_pct >= MEM_WARN_PCT {
        t.orange
    } else {
        t.purple
    };
    let disk_c = if disk_pct >= DISK_DANGER_PCT {
        t.red
    } else {
        t.teal
    };
    let traffic_c = if traffic_pct >= TRAFFIC_WARN_PCT {
        t.orange
    } else {
        t.green
    };
    let mode_label = if unidirectional { "单向" } else { "双向" };
    let metrics = [
        (
            "处理器 · CPU".to_owned(),
            format!("{cpu_pct:.1}%"),
            format!("负载 {load_avg}\n运行 {}", fmt_uptime(uptime)),
            cpu_pct,
            cpu_c,
            if cpu_pct >= CPU_WARN_PCT {
                "负载偏高"
            } else {
                "极轻负载"
            },
        ),
        (
            "运行内存 · RAM".to_owned(),
            format!("{mem_pct:.1}%"),
            format!(
                "{mem_used:.0} MB / {mem_tot:.0} MB\n可用 {:.0} MB",
                (mem_tot - mem_used).max(0.0)
            ),
            mem_pct,
            mem_c,
            if mem_pct >= MEM_WARN_PCT {
                "内存偏高"
            } else {
                "健康余量"
            },
        ),
        (
            "系统存储 · 磁盘".to_owned(),
            format!("{disk_pct:.1}%"),
            format!(
                "已用 {disk_pct:.1}%\n可用 {:.1}%",
                (chart::PERCENT_MAX as f64 - disk_pct).max(0.0)
            ),
            disk_pct,
            disk_c,
            if disk_pct >= DISK_DANGER_PCT {
                "空间紧张"
            } else {
                "空间充裕"
            },
        ),
        (
            format!("月流量 · {mode_label}计费"),
            format!("{used_gb:.1} GB"),
            format!("配额 {quota_gb} GB\n已用 {traffic_pct:.1}%"),
            traffic_pct,
            traffic_c,
            if traffic_pct >= TRAFFIC_WARN_PCT {
                "接近配额"
            } else {
                "余量充足"
            },
        ),
    ];
    let cols = responsive_cols(
        ui.available_width(),
        layout::GRID_MIN_RING_CARD_W,
        metrics.len(),
        t.gap,
    );
    equal_height_grid(
        ui,
        "overview_metrics",
        cols,
        t.gap,
        metrics.len(),
        |ui, index, min_h| {
            let (title, value, detail, percent, color, status) = &metrics[index];
            let tone = if *color == t.red {
                "red"
            } else if *color == t.orange {
                "orange"
            } else {
                "green"
            };
            ring_card_with_min_h(
                ui,
                t,
                min_h,
                RingCardSpec {
                    title,
                    value,
                    detail,
                    status,
                    tone,
                    percent: *percent as f32,
                    color: *color,
                },
            );
        },
    );
    ui.add_space(t.gap);

    // CPU / 内存与入站 / 出站使用相同时间采样，保持同排图表齐底。
    let rx_vec: Vec<f32> = app
        .rx_history
        .get(&nid)
        .map(|q| q.iter().copied().collect())
        .unwrap_or_default();
    let tx_vec: Vec<f32> = app
        .tx_history
        .get(&nid)
        .map(|q| q.iter().copied().collect())
        .unwrap_or_default();
    let cpu_vec: Vec<f32> = app
        .cpu_history
        .get(&nid)
        .map(|q| q.iter().copied().collect())
        .unwrap_or_default();
    let mem_vec: Vec<f32> = app
        .mem_history
        .get(&nid)
        .map(|q| q.iter().copied().collect())
        .unwrap_or_default();
    let times: Vec<String> = app
        .time_history
        .get(&nid)
        .map(|q| q.iter().cloned().collect())
        .unwrap_or_default();
    let chart_cols = responsive_cols(ui.available_width(), layout::GRID_MIN_CHART_CARD_W, 2, t.gap);
    equal_height_grid(ui, "overview_charts", chart_cols, t.gap, 2, |ui, index, min_h| {
        let (title, subtitle, unit, series) = if index == 0 {
            (
                "CPU 与内存趋势",
                "百分比，显示当前节点连续采样",
                "%",
                [
                    ChartSeries {
                        label: "CPU",
                        values: &cpu_vec,
                        color: t.accent,
                    },
                    ChartSeries {
                        label: "内存",
                        values: &mem_vec,
                        color: t.purple,
                    },
                ],
            )
        } else {
            (
                "实时网络吞吐 (Mbps)",
                "当前物理网卡入站与出站速率",
                "Mbps",
                [
                    ChartSeries {
                        label: "下行 RX",
                        values: &rx_vec,
                        color: t.green,
                    },
                    ChartSeries {
                        label: "上行 TX",
                        values: &tx_vec,
                        color: t.orange,
                    },
                ],
            )
        };
        dual_area_chart(
            ui,
            t,
            ChartSpec {
                title,
                subtitle,
                unit,
                times: &times,
                series: &series,
                height: if ui.available_width() >= components::WIDE_CHART_WIDTH {
                    components::CHART_HEIGHT_WIDE
                } else {
                    components::CHART_HEIGHT_NORMAL
                },
                min_h,
            },
        );
    });
    ui.add_space(t.gap);

    render_members(ui, app, t, &nid);

    // 3. 网络遥测 + 安全体检双栏
    let info_cols = responsive_cols(ui.available_width(), layout::GRID_MIN_INFO_CARD_W, 2, t.gap);
    equal_height_grid(ui, "overview_info", info_cols, t.gap, 2, |ui, index, min_h| {
        card_with_min_h(ui, t, min_h, |ui| {
            if index == 0 {
                split_row(
                    ui,
                    |ui| {
                        section_header(
                            ui,
                            t,
                            "网络与隧道遥测",
                            "物理网卡、TCP 重传、Conntrack 与 WireGuard",
                        );
                    },
                    |ui| {
                        if action_btn(
                            ui,
                            t,
                            "刷新遥测",
                            app.is_busy(&format!("overview:{nid}")),
                            ButtonStyle::PillSecondary,
                        )
                        .clicked()
                        {
                            app.refresh_current_tab();
                            if app.demo_mode {
                                app.toast("演示检查已完成", "green");
                            }
                        }
                    },
                );
                ui.add_space(layout::SPACE_SM);
                let iface = net
                    .and_then(|n| n.get("iface"))
                    .and_then(Value::as_str)
                    .unwrap_or("—");
                let rx_bps = net
                    .and_then(|n| n.get("rxBps"))
                    .and_then(Value::as_f64)
                    .unwrap_or_default()
                    .round() as u64;
                let tx_bps = net
                    .and_then(|n| n.get("txBps"))
                    .and_then(Value::as_f64)
                    .unwrap_or_default()
                    .round() as u64;
                let drop_d = net
                    .and_then(|n| n.get("rxDropDelta"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let retrans_delta = net
                    .and_then(|n| n.get("tcpRetrans"))
                    .and_then(|r| r.get("deltaPct"))
                    .and_then(Value::as_f64);
                let retrans_tot = net
                    .and_then(|n| n.get("tcpRetrans"))
                    .and_then(|r| r.get("totalPct"))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);

                ui.horizontal_wrapped(|ui| {
                    pill(ui, t, &format!("网卡 {iface}"), "gray");
                    pill(ui, t, &format!("↓ {}", fmt_mbps(rx_bps)), "blue");
                    pill(ui, t, &format!("↑ {}", fmt_mbps(tx_bps)), "green");
                    let r_val = retrans_delta.unwrap_or(retrans_tot);
                    pill(
                        ui,
                        t,
                        &format!("TCP 重传 {r_val:.2}%"),
                        if r_val >= TCP_RETRANS_WARN_PCT {
                            "orange"
                        } else {
                            "green"
                        },
                    );
                    let drop_tone = if drop_d >= NIC_DROP_DANGER_DELTA {
                        "red"
                    } else if drop_d >= NIC_DROP_WARN_DELTA {
                        "orange"
                    } else {
                        "green"
                    };
                    pill(ui, t, &format!("窗口丢包 +{drop_d}"), drop_tone);
                });
                ui.add_space(layout::SPACE_SM);
                ui.label(
                    RichText::new(format!(
                        "累计入站 {}  |  累计出站 {}",
                        fmt_bytes(rx_bytes),
                        fmt_bytes(tx_bytes)
                    ))
                    .size(typography::SMALL)
                    .color(t.text_2),
                );

                if let Some(ct) = net.and_then(|n| n.get("conntrack")).filter(|c| c.is_object()) {
                    let used = ct.get("used").and_then(Value::as_u64).unwrap_or(0);
                    let max = ct.get("max").and_then(Value::as_u64).unwrap_or(1);
                    let pct = ct.get("pct").and_then(Value::as_f64).unwrap_or(0.0);
                    let tone = if pct >= CONNTRACK_DANGER_PCT {
                        "red"
                    } else if pct >= CONNTRACK_WARN_PCT {
                        "orange"
                    } else {
                        "green"
                    };
                    ui.add_space(layout::SPACE_XS);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("NAT Conntrack:")
                                .size(typography::SMALL)
                                .color(t.muted),
                        );
                        pill(ui, t, &format!("{used} / {max} ({pct:.1}%)"), tone);
                    });
                }

                if let Some(wg) = net.and_then(|n| n.get("wireguard")).filter(|w| w.is_object()) {
                    ui.add_space(layout::SPACE_SM);
                    sub_panel(ui, t, |ui| {
                        let wg_if = wg.get("interface").and_then(Value::as_str).unwrap_or("wg0");
                        let w_rx = wg.get("rxBps").and_then(Value::as_u64).unwrap_or(0);
                        let w_tx = wg.get("txBps").and_then(Value::as_u64).unwrap_or(0);
                        ui.horizontal_wrapped(|ui| {
                            pill(ui, t, &format!("WireGuard {wg_if}"), "teal");
                            ui.label(
                                RichText::new(format!("↓ {}  ↑ {}", fmt_rate(w_rx), fmt_rate(w_tx)))
                                    .size(typography::SMALL)
                                    .strong(),
                            );
                        });
                        if let Some(peers) = wg.get("peers").and_then(Value::as_array) {
                            for p in peers {
                                let ep = p.get("endpoint").and_then(Value::as_str).unwrap_or("--");
                                let hs = p.get("latestHandshakeSec").and_then(Value::as_u64).unwrap_or(0);
                                let hs_tone = if hs > WG_HANDSHAKE_WARN_SEC {
                                    "orange"
                                } else {
                                    "green"
                                };
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(format!("Peer {ep}"))
                                            .size(typography::CAPTION)
                                            .color(t.text_2),
                                    );
                                    pill(ui, t, &format!("握手 {hs}s 前"), hs_tone);
                                });
                            }
                        }
                    });
                }
            } else {
                // 右栏：安全防入侵体检 & UFW 防火墙
                split_row(
                    ui,
                    |ui| {
                        section_header(ui, t, "安全防入侵与防火墙", "SSH 鉴权、UFW 规则与 Fail2Ban");
                    },
                    |ui| {
                        if action_btn(
                            ui,
                            t,
                            "立即复检",
                            app.is_busy(&format!("overview:{nid}")),
                            ButtonStyle::PillSecondary,
                        )
                        .clicked()
                        {
                            app.refresh_current_tab();
                            if app.demo_mode {
                                app.toast("演示检查已完成", "green");
                            }
                        }
                    },
                );
                ui.add_space(layout::SPACE_SM);
                let sec = v.get("security");
                let pwd_auth = sec
                    .and_then(|s| s.get("sshPasswordAuth"))
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                let ufw_on = sec
                    .and_then(|s| s.get("ufwActive"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let f2b_on = sec
                    .and_then(|s| s.get("fail2banActive"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let banned = sec
                    .and_then(|s| s.get("bannedCount"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0);

                ui.horizontal_wrapped(|ui| {
                    let (ssh_lbl, ssh_tone) = match pwd_auth {
                        "no" => ("SSH 仅密钥登录", "green"),
                        "yes" => ("⚠️ 允许密码登录", "red"),
                        _ => ("SSH 鉴权未检出", "gray"),
                    };
                    pill(ui, t, ssh_lbl, ssh_tone);
                    pill(
                        ui,
                        t,
                        if ufw_on {
                            "UFW 防火墙已启用"
                        } else {
                            "UFW 未启用"
                        },
                        if ufw_on { "green" } else { "orange" },
                    );
                    pill(
                        ui,
                        t,
                        &format!(
                            "Fail2Ban {} (已封 {banned})",
                            if f2b_on { "运行中" } else { "未启" }
                        ),
                        if f2b_on { "green" } else { "gray" },
                    );
                });
                ui.add_space(layout::SPACE_SM);
                if let Some(rules) = sec.and_then(|s| s.get("ufwRules")).and_then(Value::as_array) {
                    let ssh_p = node_meta
                        .as_ref()
                        .map(|n| n.ssh_port)
                        .unwrap_or(nodedeck_domain::constants::DEFAULT_SSH_PORT);
                    let svc_p = node_meta
                        .as_ref()
                        .map(|n| n.service_port)
                        .unwrap_or(nodedeck_domain::constants::STANDARD_TLS_PORT);
                    ui.horizontal_wrapped(|ui| {
                        for r in rules.iter().filter_map(Value::as_str) {
                            let wg_port = nodedeck_domain::constants::protocol_spec("wireguard")
                                .map_or(0, |spec| spec.default_port);
                            let (port, desc, tone) = annotate_port(r, ssh_p, wg_port, svc_p);
                            pill(ui, t, &format!("{port} · {desc}"), tone);
                        }
                    });
                }
                if let Some(ip_res) = app.ip_check_by_node.get(&nid).cloned() {
                    ui.add_space(layout::SPACE_SM);
                    sub_panel(ui, t, |ui| {
                        let ip = ip_res.get("ip").and_then(Value::as_str).unwrap_or("--");
                        let org = ip_res
                            .get("org")
                            .or_else(|| ip_res.get("isp"))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let cc = ip_res.get("country").and_then(Value::as_str).unwrap_or("");
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!("出口 IP: {} {ip} ({org})", country_flag(cc)))
                                    .strong()
                                    .size(typography::BODY),
                            );
                            for (lbl, base) in EXTERNAL_IP_CHECKERS {
                                if action_btn(ui, t, lbl, false, ButtonStyle::PillSecondary).clicked() {
                                    let url = if base.ends_with('/') && !base.ends_with("ippure.com/") {
                                        format!("{base}{ip}")
                                    } else {
                                        (*base).to_string()
                                    };
                                    if let Err(error) = app.core.open_external_url(&url) {
                                        app.toast(error.error, "red");
                                    }
                                }
                            }
                        });
                    });
                }
            }
        });
    });

    // 4. 家宽 NAT 动态多出口切换卡片
    if let Some(exits_val) = app.nat_exits_by_node.get(&nid).cloned() {
        ui.add_space(t.gap);
        card(ui, t, |ui| {
            let mut test_latency = false;
            split_row(
                ui,
                |ui| {
                    section_header(
                        ui,
                        t,
                        "家宽 NAT 动态多出口切换",
                        "自动发现宿主机出口并支持一键无缝切换",
                    );
                },
                |ui| {
                    test_latency = action_btn(
                        ui,
                        t,
                        "⚡ 测全出口延迟",
                        app.is_busy(&format!("exits:{nid}")),
                        ButtonStyle::Secondary,
                    )
                    .clicked();
                },
            );
            if test_latency && app.demo_mode {
                if let Some(exits) = app
                    .nat_exits_by_node
                    .get_mut(&nid)
                    .and_then(|v| v["exits"].as_array_mut())
                {
                    for exit in exits {
                        let previous = exit["latencyMs"].as_u64().unwrap_or_default();
                        exit["latencyMs"] = (previous + monitor::DEMO_EXIT_STEP_MS).into();
                    }
                }
                app.toast("演示出口延迟已更新", "green");
            }
            if test_latency && !app.demo_mode {
                let core = Arc::clone(&app.core);
                let n1 = nid.clone();
                app.spawn_dedup(format!("exits:{nid}"), async move {
                    let res = core.get_nat_exit_latency(&n1).await.map_err(|e| e.error);
                    AsyncEvent::NatExitsLoaded { node_id: n1, res }
                });
            }
            ui.add_space(layout::SPACE_SM);
            if let Some(arr) = exits_val.get("exits").and_then(Value::as_array) {
                let cols = responsive_cols(
                    ui.available_width(),
                    layout::GRID_MIN_EXIT_TILE_W,
                    monitor::EXIT_MAX_COLUMNS,
                    t.gap,
                );
                let current = exits_val["currentExitCode"]
                    .as_str()
                    .or_else(|| exits_val["current"].as_str())
                    .unwrap_or_default();
                equal_height_grid(
                    ui,
                    "nat_exit_tiles",
                    cols,
                    t.gap,
                    arr.len(),
                    |ui, index, min_h| {
                        let ex = &arr[index];
                        let code = ex["code"].as_str().unwrap_or_default();
                        let label = ex["label"].as_str().unwrap_or(code);
                        let active = if current.is_empty() {
                            ex["active"].as_bool().unwrap_or(false)
                        } else {
                            current == code
                        };
                        let latency = ex["latencyMs"].as_f64();
                        let response = selectable_tile(ui, t, min_h, active, |ui| {
                            split_row(
                                ui,
                                |ui| {
                                    ui.label(
                                        RichText::new(format!("{} {label}", infer_exit_flag(code, label)))
                                            .strong(),
                                    );
                                },
                                |ui| {
                                    if active {
                                        pill(ui, t, "● 当前", "blue");
                                    }
                                },
                            );
                            ui.add_space(layout::SPACE_XS);
                            let (text, tone) = match latency {
                                Some(ms) if ms <= components::RTT_GOOD_MS as f64 => {
                                    (format!("{ms} ms"), "green")
                                }
                                Some(ms) if ms <= components::RTT_WARN_MS as f64 => {
                                    (format!("{ms} ms"), "orange")
                                }
                                Some(ms) => (format!("{ms} ms"), "red"),
                                None if ex.get("latencyMs").is_some() => ("不可达".into(), "red"),
                                None => ("待测速".into(), "gray"),
                            };
                            pill(ui, t, &text, tone);
                            if app.is_busy(&format!("switch_exit:{nid}")) {
                                ui.spinner();
                            }
                        });
                        if response.clicked() && !active && !app.is_busy(&format!("switch_exit:{nid}")) {
                            if app.demo_mode {
                                if let Some(value) = app.nat_exits_by_node.get_mut(&nid) {
                                    select_demo_exit(value, code);
                                }
                                app.toast(format!("已切换演示出口至 {label}"), "green");
                            } else {
                                let core = Arc::clone(&app.core);
                                let node = nid.clone();
                                let selected = code.to_owned();
                                app.spawn_dedup(format!("switch_exit:{nid}"), async move {
                                    let res =
                                        core.switch_nat_exit(&node, &selected).await.map_err(|e| e.error);
                                    AsyncEvent::ActionDone {
                                        key: format!("switch_exit:{node}"),
                                        ok_msg: Some(format!("已切换 NAT 出口至 {selected}")),
                                        res,
                                        refresh_tab: true,
                                    }
                                });
                            }
                        }
                    },
                );
            }
        });
    }
}

/// 演示模式只修改当前沙箱内的选中状态。
fn select_demo_exit(value: &mut Value, code: &str) {
    value["current"] = code.into();
    if let Some(exits) = value["exits"].as_array_mut() {
        for exit in exits {
            exit["active"] = (exit["code"].as_str() == Some(code)).into();
        }
    }
}

fn render_members(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens, node_id: &str) {
    let audit = app.audit_by_node.get(node_id).cloned().unwrap_or_default();
    let members = member_summaries(&audit);
    card(ui, t, |ui| {
        split_row(
            ui,
            |ui| {
                section_header(
                    ui,
                    t,
                    "成员实时在线与流量分布",
                    "按成员汇总累计流量、实时连接与来源 IP",
                );
            },
            |ui| {
                if action_btn(
                    ui,
                    t,
                    "查看全部审计 ›",
                    app.is_busy(&format!("audit:{node_id}")),
                    ButtonStyle::PillSecondary,
                )
                .clicked()
                {
                    app.audit_search.clear();
                    app.tab = NavTab::Audit;
                    app.refresh_current_tab();
                }
            },
        );
        ui.add_space(layout::SPACE_SM);
        if members.is_empty() && app.is_busy(&format!("audit:{node_id}")) {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("正在采集成员流量…");
            });
            return;
        }
        if members.is_empty() {
            if notice_box_with_action(ui, t, "blue", "暂无成员审计数据，点击重试采集。").clicked()
            {
                app.refresh_current_tab();
            }
            return;
        }
        let total = members
            .iter()
            .map(MemberSummary::total)
            .fold(0u64, u64::saturating_add)
            .max(1);
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), components::PROGRESS_HEIGHT),
            egui::Sense::hover(),
        );
        ui.painter().rect_filled(rect, t.radius_sm, t.ring_track);
        let mut left = rect.left();
        for (index, member) in members.iter().enumerate() {
            let width = rect.width() * member.total() as f32 / total as f32;
            let segment =
                egui::Rect::from_min_size(egui::pos2(left, rect.top()), egui::vec2(width, rect.height()));
            ui.painter()
                .rect_filled(segment, egui::CornerRadius::ZERO, member_color(t, index));
            left += width;
        }
        ui.add_space(layout::SPACE_SM);
        let cols = responsive_cols(
            ui.available_width(),
            monitor::MEMBER_MIN_WIDTH,
            monitor::MEMBER_MAX_COLUMNS,
            t.gap,
        );
        equal_height_grid(
            ui,
            "overview_members",
            cols,
            t.gap,
            members.len(),
            |ui, index, min_h| {
                let member = &members[index];
                if selectable_tile(ui, t, min_h, false, |ui| {
                    split_row(
                        ui,
                        |ui| {
                            ui.label(
                                RichText::new(format!("● {}", member.name))
                                    .color(member_color(t, index))
                                    .strong(),
                            );
                        },
                        |ui| {
                            pill(
                                ui,
                                t,
                                &format!("{} 连接", member.connections),
                                if member.connections == 0 { "gray" } else { "green" },
                            );
                        },
                    );
                    ui.label(
                        RichText::new(fmt_bytes(member.total()))
                            .size(typography::HERO_NUM)
                            .strong(),
                    );
                    ui.label(
                        RichText::new(format!(
                            "↓ {}  ↑ {}",
                            fmt_bytes(member.download),
                            fmt_bytes(member.upload)
                        ))
                        .size(typography::SMALL)
                        .color(t.muted),
                    );
                    ui.label(
                        RichText::new(format!("来源 IP · {}", member.sources.len()))
                            .size(typography::CAPTION)
                            .color(t.muted),
                    );
                })
                .clicked()
                {
                    app.audit_search.clone_from(&member.name);
                    app.tab = NavTab::Audit;
                    app.refresh_current_tab();
                }
            },
        );
    });
    ui.add_space(t.gap);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn demo_exit_selection_is_exclusive_and_persistent() {
        let mut value = nodedeck_domain::demo_data::demo_nat_exits();
        select_demo_exit(&mut value, "hk");
        assert_eq!(value["current"], "hk");
        let exits = value["exits"].as_array().unwrap();
        assert_eq!(exits.iter().filter(|e| e["active"] == true).count(), 1);
        assert!(exits.iter().any(|e| e["code"] == "hk" && e["active"] == true));
    }
}
