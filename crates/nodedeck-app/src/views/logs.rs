//! 节点运行日志与服务运维视图（journalctl / POSIX 自动回退 + 关键词过滤 + 出口 IP 体检）

use crate::state::{AsyncEvent, NodeDeckApp};
use eframe::egui::{self, RichText, Ui};
use nodedeck_ui_kit::tokens::ThemeTokens;
use nodedeck_ui_kit::widgets::{card, empty_state, primary_btn, secondary_btn, section_header};
use std::sync::Arc;

pub fn render(ui: &mut Ui, app: &mut NodeDeckApp, t: &ThemeTokens) {
    let nid = app.active_node_id.clone();
    if nid.is_empty() {
        empty_state(ui, t, "尚未选择节点", "请先选择托管服务器以查看运行日志。");
        return;
    }

    ui.horizontal_wrapped(|ui| {
        if primary_btn(ui, t, "🔄 拉取最新日志").clicked() {
            app.refresh_current_tab();
        }
        for cnt in [60u64, 120, 300] {
            let b = if app.logs_lines == cnt { primary_btn(ui, t, &format!("{cnt} 行")) } else { secondary_btn(ui, t, &format!("{cnt} 行")) };
            if b.clicked() {
                app.logs_lines = cnt;
                app.refresh_current_tab();
            }
        }
        if secondary_btn(ui, t, "🔁 重启服务").clicked() && !app.demo_mode {
            let core = Arc::clone(&app.core);
            let n1 = nid.clone();
            app.spawn_dedup("logs_restart", async move {
                let res = core.run_service_action(&n1, "restart").await.map_err(|e| e.error);
                AsyncEvent::ActionDone { key: "logs_restart".into(), ok_msg: Some("服务已重启".into()), res, refresh_tab: true }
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
        section_header(ui, t, "sing-box / 系统实时日志", "自动适配 systemd journalctl 与 OpenRC / POSIX 日志文件");
        ui.add_space(6.0);
        egui::ScrollArea::both().max_height((ui.available_height() - 24.0).max(320.0)).show(ui, |ui| {
            if filtered.is_empty() {
                ui.label(RichText::new("暂无日志输出（点击「拉取最新日志」）").color(t.muted));
            } else {
                ui.add(
                    egui::Label::new(RichText::new(&filtered).monospace().size(12.0).color(t.text_2))
                        .selectable(true),
                );
            }
        });
    });
}
