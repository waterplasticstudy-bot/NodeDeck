//! 节点运行日志与服务运维视图（journalctl / POSIX 自动回退 + 关键词过滤 + 出口 IP 体检）

use crate::state::{AsyncEvent, NavTab, NodeDeckApp};
use eframe::egui::{self, RichText, Ui};
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::ui_config::{components, layout, typography};
use nodedeck_ui_kit::widgets::{
    action_btn, card, empty_state_with_cta, inline_segments, notice_box_with_action, secondary_btn,
    section_header, ButtonStyle,
};
use std::sync::Arc;

pub fn render(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    let nid = app.active_node_id.clone();
    if nid.is_empty() {
        if empty_state_with_cta(
            ui,
            t,
            "尚未选择节点",
            "请先选择托管服务器以查看运行日志。",
            "管理节点",
        )
        .clicked()
        {
            app.tab = NavTab::Assets;
        }
        return;
    }

    let busy = app.refresh_busy();
    ui.horizontal_wrapped(|ui| {
        if action_btn(ui, t, "🔄 拉取最新日志", busy, ButtonStyle::Primary).clicked() {
            app.refresh_current_tab();
            if app.demo_mode {
                app.toast("演示日志已刷新", "green");
            }
        }
        let mut index = components::LOG_LINES
            .iter()
            .position(|&n| n == app.logs_lines)
            .unwrap_or_default();
        let labels = components::LOG_LINES.map(|n| format!("{n} 行"));
        ui.add_enabled_ui(!busy, |ui| {
            if inline_segments(ui, t, "log_lines", &labels, &mut index) {
                app.logs_lines = components::LOG_LINES[index];
                app.refresh_current_tab();
            }
        });
        if action_btn(
            ui,
            t,
            "🔁 重启服务",
            app.is_busy("logs_restart"),
            ButtonStyle::Secondary,
        )
        .clicked()
        {
            if app.demo_mode {
                app.toast("Demo：已模拟重启服务", "green");
                return;
            }
            let core = Arc::clone(&app.core);
            let n1 = nid.clone();
            app.spawn_dedup("logs_restart", async move {
                let res = core.run_service_action(&n1, "restart").await.map_err(|e| e.error);
                AsyncEvent::ActionDone {
                    key: "logs_restart".into(),
                    ok_msg: Some("服务已重启".into()),
                    res,
                    refresh_tab: true,
                }
            });
        }
        ui.add(egui::TextEdit::singleline(&mut app.logs_search).hint_text("过滤日志关键字..."));
        if let Some(raw) = app.logs_by_node.get(&nid) {
            if secondary_btn(ui, t, "📋 复制日志").clicked() {
                ui.ctx().copy_text(raw.clone());
                app.toast("已复制节点日志", "green");
            }
        }
    });
    ui.add_space(t.gap);

    if let Some(message) = app.logs_errors.get(&nid) {
        if notice_box_with_action(ui, t, "red", message).clicked() && !busy {
            app.refresh_current_tab();
        }
    }
    let raw = app.logs_by_node.get(&nid).cloned().unwrap_or_default();
    let kw = app.logs_search.trim().to_ascii_lowercase();
    let filtered: String = if kw.is_empty() {
        raw
    } else {
        raw.lines()
            .filter(|l| l.to_ascii_lowercase().contains(&kw))
            .collect::<Vec<_>>()
            .join("\n")
    };

    card(ui, t, |ui| {
        section_header(
            ui,
            t,
            "sing-box / 系统实时日志",
            "自动适配 systemd journalctl 与 OpenRC / POSIX 日志文件",
        );
        ui.add_space(layout::SPACE_SM);
        egui::ScrollArea::vertical()
            .max_height((ui.available_height() - t.gap).max(components::TEXT_PANEL_MIN_H))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if filtered.is_empty() {
                    ui.label(RichText::new("暂无日志输出（点击「拉取最新日志」）").color(t.muted));
                } else {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&filtered)
                                .monospace()
                                .size(typography::MONO)
                                .color(t.text_2),
                        )
                        .wrap()
                        .selectable(true),
                    );
                }
            });
    });
}
