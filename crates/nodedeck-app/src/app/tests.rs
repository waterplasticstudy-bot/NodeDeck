use super::*;
use egui::{Event, Key, Modifiers, Rect, Shape};

fn demo() -> NodeDeckShell {
    let ctx = egui::Context::default();
    ctx.add_font_provider(Arc::new(egui_system_font_provider::SystemFontProvider::new()));
    let app = NodeDeckApp::new(
        Arc::new(tokio::runtime::Runtime::new().unwrap()),
        Arc::new(nodedeck_core::NodeDeckCore::new()),
        ctx.clone(),
        true,
    );
    let last_theme = app.current_theme();
    apply_theme(
        &ctx,
        &ThemeTokens::build(last_theme.0, last_theme.1, last_theme.2),
    );
    NodeDeckShell {
        app,
        tray: None,
        icon: load_icon(&ctx),
        last_theme,
    }
}

fn frame(shell: &mut NodeDeckShell, size: Vec2, events: Vec<Event>) -> Vec<(String, Rect)> {
    let ctx = shell.app.egui_ctx.clone();
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| shell.render(ui));
    output.textures_delta.clear();
    output
        .shapes
        .iter()
        .filter_map(|shape| {
            if let Shape::Text(text) = &shape.shape {
                Some((
                    text.galley.text().to_owned(),
                    Rect::from_min_size(text.pos, text.galley.size()),
                ))
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn demo_shell_resizes_in_both_themes() {
    let mut shell = demo();
    for theme in ["light", "dark"] {
        shell.app.config.ui_theme = theme.to_owned();
        for (w, h) in [
            (860., 600.),
            (1280., 820.),
            (1920., 1080.),
            (2560., 1440.),
            (3840., 2160.),
            (860., 600.),
        ] {
            let size = Vec2::new(w, h);
            for _ in 0..3 {
                frame(&mut shell, size, vec![]);
            }
            let labels = frame(&mut shell, size, vec![]);
            let find = |name: &str| {
                labels
                    .iter()
                    .find(|(text, _)| text == name)
                    .unwrap_or_else(|| panic!("missing {name} at {size:?}"))
                    .1
            };
            let title = find("节点总览");
            let refresh = find("↻ 刷新");
            let sidebar = if w < l::BREAKPOINT_COMPACT_SIDEBAR {
                l::SIDEBAR_WIDTH_COMPACT
            } else {
                l::SIDEBAR_WIDTH_NORMAL
            };
            assert!(title.left() >= sidebar && title.right() < refresh.left());
            assert!(refresh.right() <= w && find("手动").right() < refresh.left());
            assert!(find("NodeDeck").right() <= sidebar);
            assert!(find("账号隔离，数据仅存本机").bottom() <= h);
            assert!(find("健康余量").right() <= w);
            assert!(find("余量充足").right() <= w);
            assert!(find("处理器 · CPU").top() < h);
            assert_eq!(find("处理器 · CPU").top(), find("运行内存 · RAM").top());
            let columns = if w == 860. { 2 } else { 4 };
            assert_eq!(
                find("系统存储 · 磁盘").top() == find("处理器 · CPU").top(),
                columns == 4
            );
        }
    }
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn shell_shortcuts_and_overlay_lifecycle() {
    let mut shell = demo();
    let size = Vec2::new(860., 600.);
    frame(&mut shell, size, vec![]);
    frame(&mut shell, size, vec![key(Key::R, Modifiers::CTRL)]);
    assert_eq!(shell.app.toasts.len(), 1);
    shell.app.request_demo_toggle();
    for _ in 0..2 {
        frame(&mut shell, size, vec![]);
    }
    frame(&mut shell, size, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(shell.app.demo_mode && shell.app.confirm_dialog.is_none());
    shell.app.qr_modal = Some(crate::state::QrModal {
        title: "Demo".into(),
        link: "https://example.com".into(),
        yaml: "name: demo".into(),
        matrix: nodedeck_domain::qr::encode_qr("https://example.com"),
    });
    for _ in 0..2 {
        frame(&mut shell, size, vec![]);
    }
    frame(&mut shell, size, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(shell.app.qr_modal.is_none());
}

fn click(shell: &mut NodeDeckShell, size: Vec2, name: &str) {
    frame(shell, size, vec![]);
    let labels = frame(shell, size, vec![]);
    let pos = labels
        .iter()
        .find(|(text, _)| text == name)
        .unwrap_or_else(|| panic!("missing {name}"))
        .1
        .center();
    for pressed in [true, false] {
        frame(
            shell,
            size,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
}

#[test]
fn demo_controls_react_to_pointer_and_keep_manual_polling() {
    let mut shell = demo();
    let size = Vec2::new(860., 600.);
    click(&mut shell, size, "手动");
    assert_eq!(shell.app.config.poll_interval_sec, 0);
    click(&mut shell, size, "🌙 深色");
    assert_eq!(shell.app.config.ui_theme, "dark");
    click(&mut shell, size, "↻ 刷新");
    assert_eq!(shell.app.toasts.len(), 1);
    click(&mut shell, size, "×");
    assert!(shell.app.toasts.is_empty());
    click(&mut shell, size, NavTab::Settings.label());
    assert_eq!(shell.app.tab, NavTab::Settings);
    assert_eq!(shell.app.config.poll_interval_sec, 0);
    click(&mut shell, size, "演示模式  ·  退出");
    assert!(shell.app.confirm_dialog.is_some());
    click(&mut shell, size, "取消");
    assert!(shell.app.confirm_dialog.is_none() && shell.app.demo_mode);
}

const SIZES: [Vec2; 3] = [
    Vec2::new(860., 600.),
    Vec2::new(1280., 820.),
    Vec2::new(1920., 1080.),
];

fn settled(shell: &mut NodeDeckShell, size: Vec2) -> Vec<(String, Rect)> {
    for _ in 0..3 {
        frame(shell, size, vec![]);
    }
    frame(shell, size, vec![])
}

fn position(labels: &[(String, Rect)], name: &str) -> Rect {
    labels
        .iter()
        .find(|(text, _)| text == name)
        .unwrap_or_else(|| panic!("missing {name}"))
        .1
}

#[test]
fn each_demo_tab_renders_a_reachable_header_and_body_at_three_sizes() {
    let mut shell = demo();
    for nav in NavTab::ALL {
        shell.app.tab = nav;
        let action = match nav {
            NavTab::Overview => "🚀 从零搭建连接",
            NavTab::Mihomo => "🔄 刷新 Mihomo",
            NavTab::Terminal => "+ 新建 SSH",
            NavTab::Singbox => "+ 新增协议入站",
            NavTab::Audit => "🔄 刷新审计",
            NavTab::Users => "🔄 扫描全部节点成员",
            NavTab::Logs => "🔄 拉取最新日志",
            NavTab::Assets => "月均总支出（去重）",
            NavTab::Exporter => "🔄 同步全部节点协议",
            NavTab::Settings => "界面外观与桌面托盘行为",
        };
        for size in SIZES {
            let labels = settled(&mut shell, size);
            let title = position(&labels, nav.title());
            let refresh = position(&labels, "↻ 刷新");
            let body = position(&labels, action);
            assert!(
                refresh.right() <= size.x && !title.intersects(refresh),
                "{nav:?} {size:?} {title:?} {refresh:?}"
            );
            assert!(
                body.left() >= title.left()
                    && body.right() <= size.x
                    && body.top() > title.bottom()
                    && body.bottom() <= size.y,
                "{nav:?} {size:?} {body:?}"
            );
            for (text, rect) in &labels {
                if rect.top() >= 0. && rect.bottom() <= size.y {
                    assert!(rect.right() <= size.x + 1., "{nav:?} {size:?} {rect:?} {text}");
                }
            }
        }
    }
}

#[test]
fn exporter_reflows_and_only_fetches_missing_protocols_once_per_visit() {
    let mut shell = demo();
    shell.app.tab = NavTab::Exporter;
    for size in [SIZES[0], SIZES[1], SIZES[2], SIZES[0]] {
        let labels = settled(&mut shell, size);
        let form = position(&labels, "导出形态与节点勾选");
        // 窄窗预览在折叠线以下，egui 会剔除不可见文字。保持同宽扩大高度检查完整排列。
        let full = settled(&mut shell, Vec2::new(size.x, 1800.));
        let preview = position(&full, "实时成品与护栏自检");
        if size == SIZES[0] {
            assert!(form.bottom() < preview.top() && (form.left() - preview.left()).abs() < 1.);
        } else {
            assert!(form.right() < preview.left() && (form.top() - preview.top()).abs() < c::BTN_HEIGHT);
        }
    }
    assert!(shell.app.in_flight.is_empty());
    // 当前线程运行时没有进入 block_on，任务只入队，不会访问真实配置或连接 SSH。
    shell.app.rt = Arc::new(tokio::runtime::Builder::new_current_thread().build().unwrap());
    shell.app.demo_mode = false;
    let missing = shell.app.active_node_id.clone();
    shell.app.singbox_by_node.remove(&missing);
    shell.app.exporter.sync_attempted.clear();
    let key = format!("singbox:{missing}");
    settled(&mut shell, SIZES[1]);
    assert_eq!(shell.app.in_flight.len(), 1);
    assert!(shell.app.is_busy(&key));
    shell
        .app
        .tx
        .send(AsyncEvent::SingboxLoaded {
            node_id: missing.clone(),
            res: Err("offline".into()),
        })
        .unwrap();
    shell.app.drain_events();
    settled(&mut shell, SIZES[1]);
    assert!(!shell.app.is_busy(&key));
    shell.app.sync_export_protocols(true);
    assert_eq!(
        shell.app.in_flight.len(),
        normalize_node_pool(&shell.app.config).len()
    );
    assert!(shell.app.singbox_by_node.is_empty());
}

#[test]
fn demo_member_and_exit_tiles_are_clickable() {
    let mut shell = demo();
    let size = Vec2::new(2560., 1800.);
    settled(&mut shell, size);
    click(&mut shell, size, "● Alice");
    assert_eq!(shell.app.tab, NavTab::Audit);
    assert_eq!(shell.app.audit_search, "Alice");
    let id = shell
        .app
        .config
        .nat_nodes
        .iter()
        .find(|node| node.node_role == "nat")
        .unwrap()
        .id
        .clone();
    shell.app.active_node_id.clone_from(&id);
    shell.app.tab = NavTab::Overview;
    let labels = settled(&mut shell, size);
    let name = labels
        .iter()
        .find(|(s, _)| s.contains("香港 HKT"))
        .unwrap()
        .0
        .clone();
    click(&mut shell, size, &name);
    assert_eq!(shell.app.nat_exits_by_node[&id]["current"], "hk");
    assert!(shell
        .app
        .toasts
        .iter()
        .any(|toast| toast.text.contains("香港 HKT")));
}

#[test]
fn modal_cancel_and_confirm_affect_only_the_selected_account() {
    let mut shell = demo();
    let size = SIZES[1];
    shell.app.tab = NavTab::Assets;
    let before = shell.app.config.provider_accounts.len();
    let id = shell.app.config.provider_accounts[0].id.clone();
    for confirm in [false, true] {
        shell.app.confirm(
            "删除账号",
            "确认删除这张账号卡片？",
            "确认删除",
            ConfirmAction::DeleteAccount(id.clone()),
        );
        settled(&mut shell, size);
        click(&mut shell, size, if confirm { "确认删除" } else { "取消" });
        assert!(shell.app.confirm_dialog.is_none());
        assert_eq!(
            shell.app.config.provider_accounts.len(),
            before - usize::from(confirm)
        );
    }
    assert!(shell.app.config.provider_accounts.iter().all(|a| a.id != id));
}

#[test]
fn wizard_remote_panel_and_paste_guard_close_with_escape() {
    let mut shell = demo();
    let size = SIZES[0];
    let node_id = shell.app.active_node_id.clone();
    shell.app.wizard.reset_for(node_id.clone());
    for step in 0..5 {
        shell.app.wizard.step = step;
        let labels = settled(&mut shell, size);
        assert!(position(&labels, "🚀 从零搭建连接 · 5 步新手向导").right() < size.x);
    }
    frame(&mut shell, size, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(!shell.app.wizard.open);
    shell.app.remote_panel.open = true;
    shell.app.remote_panel.info = Some(nodedeck_core::tunnel::TunnelInfo {
        node_id,
        node_name: "Demo".into(),
        local_port: 19090,
        remote_port: 19091,
    });
    shell.app.remote_panel.data = Some(serde_json::json!({"connections":{"connections":[]}}));
    settled(&mut shell, size);
    frame(&mut shell, size, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(!shell.app.remote_panel.open && shell.app.remote_panel.info.is_none());
    shell.app.paste_modal = Some(crate::state::PasteGuardModal {
        session_id: "demo".into(),
        preview: "line".into(),
        full_text: "line".into(),
    });
    settled(&mut shell, size);
    frame(&mut shell, size, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(shell.app.paste_modal.is_none());
}

#[test]
fn terminal_target_is_independent_of_sidebar_selection() {
    let mut shell = demo();
    let active = shell.app.active_node_id.clone();
    let target = shell.app.config.nat_nodes.last().unwrap().clone();
    shell.app.tab = NavTab::Terminal;
    shell.app.terminal_target_node_id.clone_from(&target.id);
    settled(&mut shell, SIZES[0]);
    click(&mut shell, SIZES[0], "+ 新建 SSH");
    assert_eq!(shell.app.terminal_tabs[0].info.node_id, target.id);
    assert_eq!(shell.app.terminal_tabs[0].info.host, target.public_ip);
    assert_eq!(shell.app.active_node_id, active);
}

#[test]
fn hovering_a_chart_shows_both_values_for_the_selected_sample() {
    let mut shell = demo();
    let size = Vec2::new(1920., 1080.);
    for _ in 0..3 {
        frame(&mut shell, size, vec![]);
    }
    let labels = frame(&mut shell, size, vec![]);
    let axis = |name: &str| labels.iter().find(|(text, _)| text == name).unwrap().1;
    let pointer = egui::pos2(
        axis("CPU 与内存趋势").right(),
        (axis("0%").center().y + axis("100%").center().y) / 2.0,
    );
    let mut readout = Vec::new();
    for _ in 0..4 {
        readout = frame(&mut shell, size, vec![Event::PointerMoved(pointer)]);
    }
    for name in ["● CPU", "● 内存"] {
        assert!(
            readout.iter().any(|(text, _)| text.starts_with(name)),
            "missing hover value for {name}"
        );
    }
}

#[test]
fn three_provider_columns_collapse_and_modal_paste_updates_only_after_parse() {
    let mut shell = demo();
    shell.app.tab = NavTab::Assets;
    let seed = shell.app.config.provider_accounts[0].clone();
    shell.app.config.provider_accounts = (0..3)
        .map(|index| {
            let mut account = seed.clone();
            account.id = format!("provider-{index}");
            account.name = format!("Demo Provider {index}");
            account.traffic_snapshot = None;
            account
        })
        .collect();
    for size in [SIZES[2], Vec2::new(860., 1600.), SIZES[1]] {
        let labels = settled(&mut shell, size);
        let first = position(&labels, "Demo Provider 0");
        let third = position(&labels, "Demo Provider 2");
        if size.x >= SIZES[1].x {
            assert_eq!(first.top(), third.top());
            assert!(first.right() < third.left());
        } else {
            assert!(first.bottom() < third.top());
        }
    }
    let size = SIZES[1];
    click(&mut shell, size, "粘贴流量");
    assert!(shell.app.account_editor.open);
    shell.app.account_editor.traffic_paste_buf = "已用 25 GB / 100 GB".into();
    settled(&mut shell, size);
    click(&mut shell, size, "解析填入");
    assert_eq!(
        shell
            .app
            .account_editor
            .form
            .traffic_snapshot
            .as_ref()
            .unwrap()
            .percent,
        25.
    );
    assert!(shell.app.config.provider_accounts[0].traffic_snapshot.is_none());
    click(&mut shell, size, "保存账号");
    assert_eq!(
        shell.app.config.provider_accounts[0]
            .traffic_snapshot
            .as_ref()
            .unwrap()
            .percent,
        25.
    );
}

#[test]
fn demo_wizard_runs_all_steps_then_opens_exporter() {
    let mut shell = demo();
    let size = SIZES[1];
    click(&mut shell, size, "🚀 从零搭建连接");
    settled(&mut shell, size);
    click(&mut shell, size, "1. 远端空白机体检");
    assert!(shell.app.wizard.preflight.is_some());
    for step in 1..=3 {
        settled(&mut shell, size);
        click(&mut shell, size, "下一步 →");
        assert_eq!(shell.app.wizard.step, step);
    }
    settled(&mut shell, size);
    click(&mut shell, size, "⚡ 确认并原子创建入站");
    assert_eq!(shell.app.wizard.step, 4);
    settled(&mut shell, size);
    click(&mut shell, size, "📦 打开离线导出器");
    assert_eq!(shell.app.tab, NavTab::Exporter);
    assert!(!shell.app.wizard.open);
    assert!(shell.app.in_flight.is_empty());
}
