//! Apple HIG 统一基础组件库（卡片、圆环仪表、面积折线图、二维码画布、语义提示条与操作按钮）

use crate::tokens::ThemeTokens;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Frame, Margin, Pos2, Rect, Response, RichText,
    Sense, Shape, Stroke, Ui, Vec2,
};
use nodedeck_domain::qr::QrMatrix;
use std::f32::consts::TAU;

pub fn card<R>(ui: &mut Ui, t: &ThemeTokens, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::NONE
        .fill(t.bg_elev)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(CornerRadius::same(t.radius_md))
        .inner_margin(Margin::same(t.pad_card as i8))
        .show(ui, add)
        .inner
}

pub fn sub_panel<R>(ui: &mut Ui, t: &ThemeTokens, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::NONE
        .fill(t.bg_sub)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(CornerRadius::same(t.radius_sm))
        .inner_margin(Margin::same(10))
        .show(ui, add)
        .inner
}

pub fn pill(ui: &mut Ui, t: &ThemeTokens, text: &str, tone: &str) {
    let (fg, bg) = t.tone_colors(tone);
    Frame::NONE
        .fill(bg)
        .corner_radius(CornerRadius::same(255))
        .inner_margin(Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(fg).size(11.5).strong());
        });
}

pub fn primary_btn(ui: &mut Ui, t: &ThemeTokens, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(t.on_accent).strong())
            .fill(t.accent)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(t.radius_sm))
            .min_size(Vec2::new(0.0, 30.0)),
    )
}

pub fn secondary_btn(ui: &mut Ui, t: &ThemeTokens, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(t.text))
            .fill(t.bg_sub)
            .stroke(Stroke::new(1.0, t.border_strong))
            .corner_radius(CornerRadius::same(t.radius_sm))
            .min_size(Vec2::new(0.0, 30.0)),
    )
}

pub fn danger_btn(ui: &mut Ui, t: &ThemeTokens, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(t.red).strong())
            .fill(t.red_bg)
            .stroke(Stroke::new(1.0, t.red))
            .corner_radius(CornerRadius::same(t.radius_sm))
            .min_size(Vec2::new(0.0, 30.0)),
    )
}

pub fn notice_box(ui: &mut Ui, t: &ThemeTokens, tone: &str, text: &str) {
    let (fg, bg) = t.tone_colors(tone);
    Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0, fg.gamma_multiply(0.45)))
        .corner_radius(CornerRadius::same(t.radius_sm))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(text).color(fg).size(12.5));
        });
}

pub fn section_header(ui: &mut Ui, t: &ThemeTokens, title: &str, subtitle: &str) {
    ui.vertical(|ui| {
        ui.label(RichText::new(title).size(15.5).strong().color(t.text));
        if !subtitle.is_empty() {
            ui.label(RichText::new(subtitle).size(12.0).color(t.muted));
        }
    });
}

pub fn empty_state(ui: &mut Ui, t: &ThemeTokens, title: &str, desc: &str) {
    card(ui, t, |ui| {
        ui.set_min_width(ui.available_width());
        ui.vertical_centered(|ui| {
            ui.add_space(18.0);
            ui.label(RichText::new(title).size(16.0).strong().color(t.text));
            ui.add_space(4.0);
            ui.label(RichText::new(desc).size(12.5).color(t.muted));
            ui.add_space(18.0);
        });
    });
}

/// Apple Activity Ring 圆环进度仪表卡
pub fn ring_card(
    ui: &mut Ui,
    t: &ThemeTokens,
    title: &str,
    value_text: &str,
    sub_text: &str,
    pct: f32,
    color: Color32,
) {
    card(ui, t, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            let size = 62.0;
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
            let painter = ui.painter_at(rect);
            let center = rect.center();
            let radius = size * 0.41;
            let stroke_w = 6.5;

            // 底环
            painter.circle_stroke(center, radius, Stroke::new(stroke_w, t.ring_track));

            // 进度弧（从顶部 -90° 顺时针绘制）
            let clamped = pct.clamp(0.0, 100.0) / 100.0;
            let segs = ((clamped * 48.0).ceil() as usize).max(2);
            if clamped > 0.005 {
                let start = -std::f32::consts::FRAC_PI_2;
                let pts: Vec<Pos2> = (0..=segs)
                    .map(|i| {
                        let a = start + TAU * clamped * (i as f32 / segs as f32);
                        Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin())
                    })
                    .collect();
                painter.add(Shape::line(pts, Stroke::new(stroke_w, color)));
            }

            painter.text(
                center,
                Align2::CENTER_CENTER,
                format!("{:.0}%", pct.clamp(0.0, 100.0)),
                FontId::proportional(13.0),
                t.text,
            );

            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(title).size(12.0).color(t.muted));
                ui.label(RichText::new(value_text).size(18.0).strong().color(t.text));
                ui.label(RichText::new(sub_text).size(11.5).color(t.text_2));
            });
        });
    });
}

/// 自适应原生面积折线图（替代 SVG DOM 面积图，支持悬浮读数）
pub fn area_chart(
    ui: &mut Ui,
    t: &ThemeTokens,
    title: &str,
    values: &[f32],
    unit: &str,
    color: Color32,
    height: f32,
) {
    card(ui, t, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).size(13.0).strong().color(t.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let latest = values.last().copied().unwrap_or(0.0);
                ui.label(RichText::new(format!("{latest:.1} {unit}")).color(color).strong().size(13.0));
            });
        });
        ui.add_space(6.0);
        let avail_w = ui.available_width().max(120.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(avail_w, height), Sense::hover());
        let painter = ui.painter_at(rect);

        // 水平参考线
        for i in 0..=3 {
            let y = rect.top() + rect.height() * (i as f32 / 3.0);
            painter.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], Stroke::new(1.0, t.grid_line));
        }

        if values.len() < 2 {
            painter.text(rect.center(), Align2::CENTER_CENTER, "等待采样...", FontId::proportional(12.0), t.muted);
            return;
        }

        let max_v = values.iter().copied().fold(1.0_f32, f32::max) * 1.15;
        let step_x = rect.width() / (values.len() - 1) as f32;
        let pts: Vec<Pos2> = values
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let x = rect.left() + step_x * i as f32;
                let norm = (v / max_v).clamp(0.0, 1.0);
                let y = rect.bottom() - norm * (rect.height() - 6.0) - 3.0;
                Pos2::new(x, y)
            })
            .collect();

        // 柔和填充多边形（分段四边形）
        let fill_c = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), if t.dark { 46 } else { 32 });
        for w in pts.windows(2) {
            let poly = vec![
                w[0],
                w[1],
                Pos2::new(w[1].x, rect.bottom()),
                Pos2::new(w[0].x, rect.bottom()),
            ];
            painter.add(Shape::convex_polygon(poly, fill_c, Stroke::NONE));
        }
        painter.add(Shape::line(pts.clone(), Stroke::new(2.0, color)));

        if let Some(pos) = resp.hover_pos() {
            let idx = (((pos.x - rect.left()) / step_x).round() as usize).min(values.len() - 1);
            let pt = pts[idx];
            painter.circle_filled(pt, 4.0, color);
            let tip = format!("{:.2} {unit}", values[idx]);
            painter.text(
                Pos2::new(pt.x.clamp(rect.left() + 36.0, rect.right() - 36.0), (pt.y - 14.0).max(rect.top() + 8.0)),
                Align2::CENTER_CENTER,
                tip,
                FontId::proportional(11.5),
                t.text,
            );
        }
    });
}

/// 原生离线二维码绘制组件（像素级锐利，零 SVG 开销）
pub fn qr_matrix_widget(ui: &mut Ui, matrix: &QrMatrix, size_px: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size_px), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(8), Color32::WHITE);
    let quiet = 3usize;
    let total = matrix.width + quiet * 2;
    let cell = size_px / total as f32;
    for y in 0..matrix.width {
        for x in 0..matrix.width {
            if matrix.modules[y * matrix.width + x] {
                let r = Rect::from_min_size(
                    Pos2::new(rect.left() + (x + quiet) as f32 * cell, rect.top() + (y + quiet) as f32 * cell),
                    Vec2::splat(cell + 0.35),
                );
                painter.rect_filled(r, CornerRadius::ZERO, Color32::BLACK);
            }
        }
    }
}
