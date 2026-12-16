//! 全站响应式布局、同行自然高度缓存和阻断式居中弹窗。

use crate::tokens::ThemeTokens;
use crate::ui_config::{components, layout as config};
use eframe::egui::{self, Align, Align2, Frame, Id, Layout, Margin, Rect, Ui, UiBuilder, Vec2};
use std::hash::Hash;

/// 根据可用宽度与最小卡片宽度计算列数，窄窗始终保留一列。
pub fn responsive_cols(avail_w: f32, min_item_w: f32, max_cols: usize, gap: f32) -> usize {
    if !avail_w.is_finite() || !min_item_w.is_finite() || min_item_w <= 0.0 {
        return 1;
    }
    let gap = gap.max(0.0);
    (((avail_w.max(0.0) + gap) / (min_item_w + gap)).floor() as usize).clamp(1, max_cols.max(1))
}

#[derive(Clone, Default)]
struct GridCache {
    width: f32,
    heights: Vec<f32>,
}

#[derive(Clone, Default)]
struct Measurements(Vec<Option<f32>>);

fn measurement_id() -> Id {
    Id::unique("nodedeck_grid_measurement_stack")
}

/// 由公共卡片报告施加 min_h 之前的自然外框高度，允许内容缩短时同步收缩。
pub(crate) fn record_card_height(ui: &Ui, natural_outer_height: f32) {
    ui.data_mut(|data| {
        if let Some(measurements) = data
            .get_temp_mut_or_default::<Measurements>(measurement_id())
            .0
            .last_mut()
        {
            *measurements = Some(measurements.unwrap_or_default().max(natural_outer_height));
        }
    });
}

/// 同排卡片共享真实最大自然高度。每个卡片闭包在一次布局传递中只调用一次。
///
/// 调用方应把 min_h 交给 card_with_min_h。宽度变化立即失效缓存，避免同一 16px
/// 分桶内的文本折行沿用旧高度。布局改变请求 egui 重算并重绘。
pub fn equal_height_grid(
    ui: &mut Ui,
    id_salt: impl Hash + std::fmt::Debug,
    cols: usize,
    gap: f32,
    count: usize,
    add_contents: impl FnMut(&mut Ui, usize, f32),
) {
    let cols = cols.max(1).min(count.max(1));
    grid(ui, id_salt, cols, gap, count, None, add_contents);
}

/// 双栏表单与预览共用等高缓存，窄窗按原顺序纵向排布。
pub fn responsive_pair(
    ui: &mut Ui,
    id_salt: impl Hash + std::fmt::Debug,
    gap: f32,
    split_min_width: f32,
    left_ratio: f32,
    add_contents: impl FnMut(&mut Ui, usize, f32),
) {
    let cols = if ui.available_width() >= split_min_width {
        2
    } else {
        1
    };
    let ratio = (cols == 2).then_some(left_ratio.clamp(0.0, 1.0));
    grid(ui, id_salt, cols, gap, 2, ratio, add_contents);
}

fn grid(
    ui: &mut Ui,
    id_salt: impl Hash + std::fmt::Debug,
    cols: usize,
    gap: f32,
    count: usize,
    left_ratio: Option<f32>,
    mut add_contents: impl FnMut(&mut Ui, usize, f32),
) {
    if count == 0 {
        return;
    }
    let gap = gap.max(0.0);
    let available = ui.available_width().max(0.0);
    let bucket = (available / config::WIDTH_BUCKET).floor() as i64;
    let base_id = ui.make_persistent_id(id_salt);
    let cache_id = base_id.with((cols, bucket));
    let prior_id = ui.data_mut(|data| data.get_temp::<Id>(base_id));
    if let Some(prior_id) = prior_id.filter(|prior| *prior != cache_id) {
        ui.data_mut(|data| data.remove::<GridCache>(prior_id));
    }
    ui.data_mut(|data| data.insert_temp(base_id, cache_id));
    let cache = ui
        .data_mut(|data| data.get_temp::<GridCache>(cache_id))
        .unwrap_or_default();
    let same_width = cache.width.to_bits() == available.to_bits();
    let usable = (available - gap * cols.saturating_sub(1) as f32).max(0.0);
    let rows = count.div_ceil(cols);
    let mut heights = Vec::with_capacity(rows);

    for row in 0..rows {
        let origin = ui.cursor().min;
        let min_height = if same_width {
            cache.heights.get(row).copied().unwrap_or_default()
        } else {
            0.0
        };
        let mut natural_height = 0.0_f32;
        let mut rendered_height = 0.0_f32;
        let mut x = origin.x;
        for column in 0..cols {
            let index = row * cols + column;
            if index >= count {
                break;
            }
            let position = egui::pos2(x, origin.y);
            let item_width = match left_ratio {
                Some(ratio) if column == 0 => usable * ratio,
                Some(ratio) => usable * (1.0 - ratio),
                None => usable / cols as f32,
            };
            x += item_width + gap;
            let max_rect =
                Rect::from_min_size(position, Vec2::new(item_width, ui.available_height().max(0.0)));
            let mut child = ui.new_child(
                UiBuilder::new()
                    .id_salt(base_id.with(index))
                    .max_rect(max_rect)
                    .layout(Layout::top_down(Align::Min)),
            );
            child.set_width(item_width);
            ui.data_mut(|data| {
                data.get_temp_mut_or_default::<Measurements>(measurement_id())
                    .0
                    .push(None)
            });
            add_contents(&mut child, index, min_height);
            let measured = ui.data_mut(|data| {
                data.get_temp_mut_or_default::<Measurements>(measurement_id())
                    .0
                    .pop()
                    .flatten()
            });
            let height = child.min_rect().height();
            natural_height = natural_height.max(measured.unwrap_or(height));
            rendered_height = rendered_height.max(height);
        }
        heights.push(natural_height);
        ui.advance_cursor_after_rect(Rect::from_min_size(origin, Vec2::new(available, rendered_height)));
        if row + 1 < rows {
            ui.add_space((gap - ui.spacing().item_spacing.y).max(0.0));
        }
    }

    if !same_width || heights != cache.heights {
        ui.data_mut(|data| {
            data.insert_temp(
                cache_id,
                GridCache {
                    width: available,
                    heights,
                },
            )
        });
        ui.ctx().request_repaint();
        ui.ctx().request_discard("同行卡片自然高度变化");
    }
}

#[derive(Clone, Copy, Default)]
struct SplitMeasure {
    left: f32,
    right: f32,
}

/// 左右两端对齐，依据两组内容的实际宽度折行，保持控件的原始顺序。
pub fn split_row<L, R>(
    ui: &mut Ui,
    left: impl FnOnce(&mut Ui) -> L,
    right: impl FnOnce(&mut Ui) -> R,
) -> (L, R) {
    let available = ui.available_rect_before_wrap();
    let gap = ui.spacing().item_spacing.x;
    let id = ui.next_auto_id().with("split_measure");
    let cached = ui.data_mut(|data| data.get_temp::<SplitMeasure>(id));
    let stacked = cached.is_some_and(|size| size.left + size.right + gap > available.width());
    let (left_result, left_rect, right_result, right_rect) = if stacked {
        let left = ui.vertical(left);
        let right = ui.vertical(right);
        (left.inner, left.response.rect, right.inner, right.response.rect)
    } else {
        let right_width = cached.map_or((available.width() - gap) * config::SPLIT_ROW_LEFT_RATIO, |size| {
            size.right
        });
        let boundary = available.right() - right_width - gap;
        let left_rect = Rect::from_min_max(available.min, egui::pos2(boundary, available.bottom()));
        let right_rect = Rect::from_min_max(egui::pos2(boundary + gap, available.top()), available.max);
        let mut left_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(left_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        let left_result = left(&mut left_ui);
        let mut right_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(right_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        let right_result = right(&mut right_ui);
        let left_rect = left_ui.min_rect();
        let right_rect = right_ui.min_rect();
        ui.advance_cursor_after_rect(left_rect.union(right_rect));
        (left_result, left_rect, right_result, right_rect)
    };
    let mut measured = SplitMeasure {
        left: left_rect.width(),
        right: right_rect.width(),
    };
    if stacked {
        if let Some(old) = cached {
            measured.left = measured.left.min(old.left);
            measured.right = measured.right.min(old.right);
        }
    }
    if cached.is_none_or(|old| old.left != measured.left || old.right != measured.right) {
        ui.data_mut(|data| data.insert_temp(id, measured));
        ui.ctx().request_repaint();
        ui.ctx().request_discard("两端内容宽度变化");
    }
    (left_result, right_result)
}
/// 原生 Modal 阻断背景输入，限制到视口内部，并只让最上层弹窗消费 Esc。
pub fn centered_modal<R>(
    ctx: &egui::Context,
    t: &ThemeTokens,
    id: impl Hash + std::fmt::Debug,
    title: &str,
    preferred_w: f32,
    open: &mut bool,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    if !*open {
        return None;
    }
    let viewport = ctx.content_rect();
    let width = preferred_w
        .min(viewport.width() * components::MODAL_MAX_WIDTH_RATIO)
        .max(0.0);
    let height = (viewport.height() * components::MODAL_MAX_HEIGHT_RATIO).max(0.0);
    let margin = Margin::same(t.pad_card as i8);
    let frame = Frame::NONE
        .fill(t.bg_elev)
        .stroke(egui::Stroke::new(config::BORDER, t.border))
        .corner_radius(t.radius_lg)
        .shadow(t.modal_shadow)
        .inner_margin(margin);
    let inner_width = (width - frame.total_margin().sum().x).max(0.0);
    let inner_height = (height - frame.total_margin().sum().y).max(0.0);
    let mut close_button = false;
    let id = Id::unique(id);
    let response = egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .constrain(true),
        )
        .backdrop_color(t.backdrop_dim)
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(inner_width);
            // Area 沿用上帧尺寸。解析结果或步骤变化后，允许内容重新长到视口上限。
            ui.set_max_height(inner_height);
            egui::ScrollArea::vertical()
                .max_height(inner_height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let title_width =
                            (ui.available_width() - components::BTN_HEIGHT - ui.spacing().item_spacing.x)
                                .max(0.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(title_width, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(title_width);
                                ui.label(
                                    egui::RichText::new(title)
                                        .size(crate::ui_config::typography::SECTION_TITLE)
                                        .strong()
                                        .color(t.text),
                                );
                            },
                        );
                        close_button = ui
                            .add_sized(Vec2::splat(components::BTN_HEIGHT), egui::Button::new("×"))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("关闭")
                            .clicked();
                    });
                    ui.separator();
                    add_contents(ui)
                })
                .inner
        });
    if close_button || response.should_close() {
        *open = false;
    }
    Some(response.inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_frame(ctx: &egui::Context, input: egui::RawInput, draw: impl FnMut(&mut Ui)) {
        ctx.run_ui(input, draw).textures_delta.clear();
    }

    fn render_grid(ctx: &egui::Context, width: f32, natural: &[f32]) -> Vec<Rect> {
        let mut rectangles = Vec::new();
        run_frame(ctx, egui::RawInput::default(), |ui| {
            rectangles.clear();
            ui.set_width(width);
            equal_height_grid(
                ui,
                "height_regression",
                2,
                12.0,
                natural.len(),
                |ui, index, minimum| {
                    let t = ThemeTokens::build(false, crate::tokens::AccentPreset::Blue, false);
                    let margin = (t.pad_card + config::BORDER) * 2.0;
                    crate::widgets::card_with_min_h(ui, &t, minimum, |ui| {
                        ui.allocate_space(Vec2::new(ui.available_width(), natural[index] - margin));
                    });
                    rectangles.push(ui.min_rect());
                },
            );
        });
        rectangles
    }

    #[test]
    fn responsive_columns_handle_narrow_and_invalid_widths() {
        assert_eq!(responsive_cols(860.0, 230.0, 4, 14.0), 3);
        assert_eq!(responsive_cols(960.0, 230.0, 4, 14.0), 3);
        assert_eq!(responsive_cols(962.0, 230.0, 4, 14.0), 4);
        assert_eq!(responsive_cols(1.0, 230.0, 4, 14.0), 1);
        assert_eq!(responsive_cols(f32::NAN, 230.0, 4, 14.0), 1);
        assert_eq!(responsive_cols(860.0, 0.0, 0, 14.0), 1);
    }

    #[test]
    fn row_heights_converge_and_shrink_after_content_or_width_changes() {
        let ctx = egui::Context::default();
        let _ = render_grid(&ctx, 600.0, &[80.0, 140.0, 40.0]);
        let rectangles = render_grid(&ctx, 600.0, &[80.0, 140.0, 40.0]);
        assert_eq!(rectangles[0].height(), rectangles[1].height());
        assert_eq!(rectangles[0].bottom(), rectangles[1].bottom());
        assert_eq!(rectangles[2].height(), 40.0);
        let _ = render_grid(&ctx, 600.0, &[38.0, 50.0, 40.0]);
        let rectangles = render_grid(&ctx, 600.0, &[38.0, 50.0, 40.0]);
        assert_eq!(rectangles[0].height(), 50.0);
        assert_eq!(rectangles[0].bottom(), rectangles[1].bottom());
        let _ = render_grid(&ctx, 601.0, &[36.0, 45.0, 40.0]);
        let rectangles = render_grid(&ctx, 601.0, &[36.0, 45.0, 40.0]);
        assert_eq!(rectangles[0].height(), 45.0);
        assert_eq!(rectangles[0].bottom(), rectangles[1].bottom());
    }

    #[test]
    fn nested_grids_keep_independent_measurements() {
        let ctx = egui::Context::default();
        let mut minimums = Vec::new();
        for _ in 0..2 {
            run_frame(&ctx, egui::RawInput::default(), |ui| {
                ui.set_width(600.0);
                minimums.clear();
                equal_height_grid(ui, "outer", 2, 12.0, 2, |ui, _, minimum| {
                    equal_height_grid(ui, "inner", 1, 12.0, 1, |ui, _, _| {
                        ui.allocate_space(Vec2::new(10.0, 20.0));
                        record_card_height(ui, 20.0);
                    });
                    record_card_height(ui, 80.0);
                    ui.set_min_height(minimum);
                    minimums.push(minimum);
                });
            });
        }
        assert_eq!(minimums, vec![80.0, 80.0]);
    }

    #[test]
    fn split_row_aligns_edges_and_wraps_without_reversing_content() {
        let ctx = egui::Context::default();
        let mut positions = (Rect::NOTHING, Rect::NOTHING);
        for width in [600.0, 350.0, 600.0] {
            for _ in 0..2 {
                run_frame(&ctx, egui::RawInput::default(), |ui| {
                    ui.set_width(width);
                    positions = split_row(
                        ui,
                        |ui| {
                            ui.allocate_exact_size(Vec2::new(200.0, 20.0), egui::Sense::hover())
                                .0
                        },
                        |ui| {
                            ui.allocate_exact_size(Vec2::new(200.0, 20.0), egui::Sense::hover())
                                .0
                        },
                    );
                });
            }
            if width == 350.0 {
                assert!(positions.1.top() >= positions.0.bottom());
            } else {
                assert_eq!(positions.0.top(), positions.1.top());
                assert!(positions.0.right() < positions.1.left());
                assert_eq!(positions.1.right() - positions.0.left(), width);
            }
        }
    }

    #[test]
    fn modal_clamps_width_and_escape_closes_it() {
        let ctx = egui::Context::default();
        let tokens = ThemeTokens::build(false, crate::tokens::AccentPreset::Blue, false);
        let mut open = true;
        let mut content_width = 0.0;
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(860.0, 600.0))),
                ..Default::default()
            };
            run_frame(&ctx, input, |_| {
                centered_modal(&ctx, &tokens, "modal_test", "Test", 2000.0, &mut open, |ui| {
                    content_width = ui.available_width();
                    ui.label("Modal content");
                });
            });
        }
        assert!(open);
        assert!(content_width <= 860.0 * components::MODAL_MAX_WIDTH_RATIO);
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: Some(egui::Key::Escape),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        run_frame(&ctx, input, |_| {
            centered_modal(&ctx, &tokens, "modal_test", "Test", 2000.0, &mut open, |ui| {
                ui.label("Modal content");
            });
        });
        assert!(!open);
    }
}
