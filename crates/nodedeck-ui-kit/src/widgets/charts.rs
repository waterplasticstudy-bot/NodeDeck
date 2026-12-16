//! 统一圆环与面积图，采用真实采样时间、共享坐标轴和悬浮读数。

use super::{card_with_min_h, pill, section_header};
use crate::layout::split_row;
use crate::tokens::ThemeTokens;
use crate::ui_config::{chart as cfg, components, typography};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, Vec2};
use std::f32::consts::{FRAC_PI_2, TAU};

pub struct RingCardSpec<'a> {
    pub title: &'a str,
    pub value: &'a str,
    pub detail: &'a str,
    pub status: &'a str,
    pub tone: &'a str,
    pub percent: f32,
    pub color: Color32,
}

pub fn ring_card(
    ui: &mut Ui,
    t: &ThemeTokens,
    title: &str,
    value_text: &str,
    sub_text: &str,
    pct: f32,
    color: Color32,
) {
    ring_card_with_min_h(
        ui,
        t,
        0.0,
        RingCardSpec {
            title,
            value: value_text,
            detail: sub_text,
            status: "使用率",
            tone: "gray",
            percent: pct,
            color,
        },
    );
}

pub fn ring_card_with_min_h(ui: &mut Ui, t: &ThemeTokens, min_h: f32, spec: RingCardSpec<'_>) {
    card_with_min_h(ui, t, min_h, |ui| {
        split_row(
            ui,
            |ui| {
                ui.label(RichText::new(spec.title).size(typography::SMALL).color(t.text_2));
            },
            |ui| {
                pill(ui, t, spec.status, spec.tone);
            },
        );
        ui.add_space(cfg::RING_BODY_GAP);
        let body_h = components::RING_SIZE.max(cfg::RING_BODY_MIN_H);
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, body_h), Sense::hover());
        let text_rect = Rect::from_min_max(
            rect.min,
            Pos2::new(
                (rect.right() - components::RING_SIZE - t.gap).max(rect.left()),
                rect.bottom(),
            ),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(text_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.label(
            RichText::new(spec.value)
                .size(typography::HERO_NUM)
                .strong()
                .color(t.text),
        );
        child.label(
            RichText::new(spec.detail)
                .size(typography::CAPTION)
                .color(t.text_2),
        );
        // 窄列长读数可能多占一行，实际文本高度也参与同行测量。
        ui.expand_to_include_rect(child.min_rect());
        let center = Pos2::new(rect.right() - components::RING_SIZE / 2.0, rect.center().y);
        let radius = (components::RING_SIZE - components::RING_STROKE) / 2.0;
        let painter = ui.painter();
        painter.circle_stroke(center, radius, Stroke::new(components::RING_STROKE, t.ring_track));
        let progress = finite_value(spec.percent).clamp(0.0, cfg::PERCENT_MAX) / cfg::PERCENT_MAX;
        if progress > 0.0 {
            let segments = (progress * cfg::RING_SEGMENTS as f32).ceil().max(1.0) as usize;
            let points: Vec<_> = (0..=segments)
                .map(|i| {
                    let angle = -FRAC_PI_2 + TAU * progress * i as f32 / segments as f32;
                    center + Vec2::angled(angle) * radius
                })
                .collect();
            painter.circle_filled(points[0], components::RING_STROKE / 2.0, spec.color);
            painter.circle_filled(
                *points.last().unwrap_or(&center),
                components::RING_STROKE / 2.0,
                spec.color,
            );
            painter.add(Shape::line(
                points,
                Stroke::new(components::RING_STROKE, spec.color),
            ));
        }
    });
}

#[derive(Clone, Copy)]
pub struct ChartSeries<'a> {
    pub label: &'a str,
    pub values: &'a [f32],
    pub color: Color32,
}

pub struct ChartSpec<'a> {
    pub title: &'a str,
    pub subtitle: &'a str,
    pub unit: &'a str,
    pub times: &'a [String],
    pub series: &'a [ChartSeries<'a>],
    pub height: f32,
    pub min_h: f32,
}

pub fn area_chart(
    ui: &mut Ui,
    t: &ThemeTokens,
    title: &str,
    values: &[f32],
    unit: &str,
    color: Color32,
    height: f32,
) {
    dual_area_chart(
        ui,
        t,
        ChartSpec {
            title,
            subtitle: "实时采样",
            unit,
            times: &[],
            series: &[ChartSeries {
                label: title,
                values,
                color,
            }],
            height,
            min_h: 0.0,
        },
    );
}

pub fn dual_area_chart(ui: &mut Ui, t: &ThemeTokens, spec: ChartSpec<'_>) {
    card_with_min_h(ui, t, spec.min_h, |ui| {
        split_row(
            ui,
            |ui| {
                section_header(ui, t, spec.title, spec.subtitle);
            },
            |ui| {
                for series in spec.series {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("●").color(series.color).size(typography::CAPTION));
                        let value = series.values.last().copied().map(finite_value).unwrap_or(0.0);
                        ui.label(
                            RichText::new(format!("{} {value:.1} {}", series.label, spec.unit))
                                .size(typography::CAPTION)
                                .color(t.text_2),
                        );
                    });
                }
            },
        );
        ui.add_space(cfg::HEADER_GAP);
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), spec.height.max(cfg::MIN_HEIGHT)),
            Sense::hover(),
        );
        let plot = Rect::from_min_max(
            rect.min + Vec2::new(cfg::AXIS_LEFT, cfg::AXIS_TOP),
            rect.max - Vec2::new(cfg::AXIS_RIGHT, cfg::AXIS_BOTTOM),
        );
        let painter = ui.painter_at(rect);
        let count = spec.series.iter().map(|s| s.values.len()).max().unwrap_or(0);
        let peak = spec
            .series
            .iter()
            .flat_map(|s| s.values)
            .copied()
            .map(finite_value)
            .fold(cfg::MIN_Y_MAX, f32::max);
        let max = if spec.unit == "%" && peak <= cfg::PERCENT_MAX {
            cfg::PERCENT_MAX
        } else {
            peak * cfg::Y_HEADROOM
        };
        let font = FontId::proportional(typography::CAPTION);
        for tick in 0..=cfg::Y_INTERVALS {
            let fraction = tick as f32 / cfg::Y_INTERVALS as f32;
            let y = plot.bottom() - fraction * plot.height();
            painter.line_segment(
                [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
                Stroke::new(cfg::GRID_STROKE, t.grid_line),
            );
            painter.text(
                Pos2::new(plot.left() - cfg::AXIS_LABEL_GAP, y),
                Align2::RIGHT_CENTER,
                if spec.unit == "%" {
                    format!("{:.0}%", max * fraction)
                } else {
                    format!("{:.1}", max * fraction)
                },
                font.clone(),
                t.muted,
            );
        }
        if count == 0 {
            painter.text(plot.center(), Align2::CENTER_CENTER, "等待采样…", font, t.muted);
            return;
        }
        let ticks = cfg::TIME_TICKS.min(count);
        for tick in 0..ticks {
            let fraction = if ticks == 1 {
                1.0
            } else {
                tick as f32 / (ticks - 1) as f32
            };
            let index = ((count - 1) as f32 * fraction).round() as usize;
            let align = if tick + 1 == ticks {
                Align2::RIGHT_TOP
            } else if tick == 0 {
                Align2::LEFT_TOP
            } else {
                Align2::CENTER_TOP
            };
            painter.text(
                Pos2::new(
                    plot.left() + plot.width() * fraction,
                    plot.bottom() + cfg::AXIS_LABEL_GAP,
                ),
                align,
                sample_time(spec.times, count, index),
                font.clone(),
                t.muted,
            );
        }
        for series in spec.series {
            let offset = count - series.values.len();
            let points: Vec<_> = series
                .values
                .iter()
                .enumerate()
                .map(|(index, &value)| sample_point(plot, count, index + offset, finite_value(value), max))
                .collect();
            let top_alpha = if t.dark {
                cfg::FILL_ALPHA_DARK
            } else {
                cfg::FILL_ALPHA_LIGHT
            };
            let fill = Color32::from_rgba_unmultiplied(
                series.color.r(),
                series.color.g(),
                series.color.b(),
                top_alpha,
            );
            let transparent =
                Color32::from_rgba_unmultiplied(series.color.r(), series.color.g(), series.color.b(), 0);
            let mut mesh = egui::Mesh::default();
            for pair in points.windows(2) {
                let start = mesh.vertices.len() as u32;
                for (pos, color) in [
                    (pair[0], fill),
                    (pair[1], fill),
                    (Pos2::new(pair[1].x, plot.bottom()), transparent),
                    (Pos2::new(pair[0].x, plot.bottom()), transparent),
                ] {
                    mesh.colored_vertex(pos, color);
                }
                mesh.add_triangle(start, start + 1, start + 2);
                mesh.add_triangle(start, start + 2, start + 3);
            }
            painter.add(Shape::mesh(mesh));
            let endpoint = points.last().copied();
            if points.len() > 1 {
                painter.add(Shape::line(points, Stroke::new(cfg::LINE_STROKE, series.color)));
            }
            if let Some(end) = endpoint {
                painter.circle_filled(end, cfg::END_DOT_RADIUS + cfg::DOT_BORDER, t.bg_elev);
                painter.circle_filled(end, cfg::END_DOT_RADIUS, series.color);
            }
        }
        if let Some(pointer) = response.hover_pos().filter(|pos| plot.contains(*pos)) {
            let index = (((pointer.x - plot.left()) / plot.width()) * (count - 1) as f32).round() as usize;
            let x = sample_point(plot, count, index, 0.0, max).x;
            painter.line_segment(
                [Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())],
                Stroke::new(cfg::CROSSHAIR_STROKE, t.muted),
            );
            for series in spec.series {
                if let Some(value) = index
                    .checked_sub(count - series.values.len())
                    .and_then(|i| series.values.get(i))
                {
                    let point = sample_point(plot, count, index, finite_value(*value), max);
                    painter.circle_filled(point, cfg::HOVER_DOT_RADIUS, series.color);
                }
            }
            egui::Tooltip::for_widget(&response).at_pointer().show(|ui| {
                ui.label(
                    RichText::new(sample_time(spec.times, count, index))
                        .size(typography::SMALL)
                        .strong(),
                );
                for series in spec.series {
                    if let Some(value) = index
                        .checked_sub(count - series.values.len())
                        .and_then(|i| series.values.get(i))
                    {
                        ui.label(
                            RichText::new(format!(
                                "● {}  {:.2} {}",
                                series.label,
                                finite_value(*value),
                                spec.unit
                            ))
                            .color(series.color)
                            .size(typography::SMALL),
                        );
                    }
                }
            });
        }
    });
}

fn finite_value(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

fn sample_point(rect: Rect, count: usize, index: usize, value: f32, max: f32) -> Pos2 {
    let x = if count < 2 {
        rect.right()
    } else {
        rect.left() + rect.width() * index as f32 / (count - 1) as f32
    };
    Pos2::new(x, rect.bottom() - (value / max).clamp(0.0, 1.0) * rect.height())
}

fn sample_time(times: &[String], count: usize, index: usize) -> String {
    let offset = count.saturating_sub(times.len());
    index
        .checked_sub(offset)
        .and_then(|i| times.get(i))
        .cloned()
        .unwrap_or_else(|| format!("样本 {}", index + 1))
}
