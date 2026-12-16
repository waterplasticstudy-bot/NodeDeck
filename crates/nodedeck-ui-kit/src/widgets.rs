//! Apple HIG 公共控件。所有颜色来自主题，尺寸与交互参数来自 ui_config。
mod charts;
pub use charts::*;

use crate::layout::{record_card_height, split_row};
use crate::tokens::ThemeTokens;
use crate::ui_config::{components as c, layout as l, typography as font};
use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, Frame, Margin, Rect, Response, RichText, Sense, Stroke, Ui, Vec2,
};
use nodedeck_domain::qr::QrMatrix;
use std::hash::Hash;

pub fn card<R>(ui: &mut Ui, t: &ThemeTokens, add: impl FnOnce(&mut Ui) -> R) -> R {
    card_with_min_h(ui, t, 0.0, add)
}

/// min_h 是卡片外框高度。先记录自然高度，再补足空白，避免缓存只能增高。
pub fn card_with_min_h<R>(ui: &mut Ui, t: &ThemeTokens, min_h: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = Frame::NONE
        .fill(t.bg_elev)
        .stroke(Stroke::new(l::BORDER, t.border))
        .shadow(t.card_shadow)
        .corner_radius(t.radius_md)
        .inner_margin(Margin::same(t.pad_card as i8));
    frame
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let result = add(ui);
            record_card_height(ui, frame.outer_rect(ui.min_rect()).height());
            // egui 0.38 的 set_min_height 从当前光标开始，必须改用内容原点。
            let target = (min_h - frame.total_margin().sum().y).max(0.0);
            ui.expand_to_include_rect(Rect::from_min_size(ui.min_rect().min, Vec2::new(0.0, target)));
            result
        })
        .inner
}

fn panel_frame(t: &ThemeTokens) -> Frame {
    Frame::NONE
        .fill(t.bg_sub)
        .stroke(Stroke::new(l::BORDER, t.border))
        .corner_radius(t.radius_sm)
        .inner_margin(Margin::same(l::SUB_PANEL_PAD))
}

pub fn sub_panel<R>(ui: &mut Ui, t: &ThemeTokens, add: impl FnOnce(&mut Ui) -> R) -> R {
    panel_frame(t)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn sub_panel_interactive<R>(
    ui: &mut Ui,
    t: &ThemeTokens,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    interactive_panel(ui, t, 0.0, false, add)
}

/// 整块可点击的网格选项，同时支持键盘焦点、右键和当前项高亮。
pub fn selectable_tile(
    ui: &mut Ui,
    t: &ThemeTokens,
    min_h: f32,
    selected: bool,
    add_contents: impl FnOnce(&mut Ui),
) -> Response {
    interactive_panel(ui, t, min_h, selected, add_contents).response
}

fn interactive_panel<R>(
    ui: &mut Ui,
    t: &ThemeTokens,
    min_h: f32,
    selected: bool,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    let mut panel = panel_frame(t).begin(ui);
    let body = &mut panel.content_ui;
    body.set_width(body.available_width());
    let inner = add(body);
    record_card_height(body, panel.frame.outer_rect(body.min_rect()).height());
    let height = (min_h - panel.frame.total_margin().sum().y).max(0.0);
    body.expand_to_include_rect(Rect::from_min_size(body.min_rect().min, Vec2::new(0.0, height)));
    if selected {
        panel.frame.stroke.color = t.accent;
        panel.frame.fill = t.accent.gamma_multiply(c::ACTIVE_TINT);
    }
    let response = panel
        .allocate_space(ui)
        .interact(Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if response.hovered() || response.has_focus() || response.is_pointer_button_down_on() {
        panel.frame.stroke.color = t.accent;
        panel.frame.fill = if response.is_pointer_button_down_on() {
            t.sub_active
        } else {
            t.sub_hover
        };
    }
    panel.paint(ui);
    egui::InnerResponse { inner, response }
}

pub fn pill(ui: &mut Ui, t: &ThemeTokens, text: &str, tone: &str) {
    let (fg, bg) = t.tone_colors(tone);
    Frame::NONE
        .fill(bg)
        .corner_radius(CornerRadius::same(u8::MAX))
        .inner_margin(Margin::symmetric(c::PILL_PAD_X, c::PILL_PAD_Y))
        .show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(text).color(fg).size(font::CAPTION).strong()).truncate())
                .on_hover_text(text);
        });
}

#[derive(Clone, Copy)]
pub enum ButtonStyle {
    Primary,
    Secondary,
    Danger,
    PillPrimary,
    PillSecondary,
}

pub fn primary_btn(ui: &mut Ui, t: &ThemeTokens, text: &str) -> Response {
    action_btn(ui, t, text, false, ButtonStyle::Primary)
}

pub fn secondary_btn(ui: &mut Ui, t: &ThemeTokens, text: &str) -> Response {
    action_btn(ui, t, text, false, ButtonStyle::Secondary)
}

pub fn danger_btn(ui: &mut Ui, t: &ThemeTokens, text: &str) -> Response {
    action_btn(ui, t, text, false, ButtonStyle::Danger)
}

pub fn pill_primary_btn(ui: &mut Ui, t: &ThemeTokens, text: &str) -> Response {
    action_btn(ui, t, text, false, ButtonStyle::PillPrimary)
}

pub fn pill_secondary_btn(ui: &mut Ui, t: &ThemeTokens, text: &str) -> Response {
    action_btn(ui, t, text, false, ButtonStyle::PillSecondary)
}

/// 通过局部 WidgetVisuals 保留 egui 的按下、键盘焦点、无障碍与禁用语义。
pub fn action_btn(ui: &mut Ui, t: &ThemeTokens, label: &str, busy: bool, style: ButtonStyle) -> Response {
    let (fg, fills, borders) = match style {
        ButtonStyle::Primary | ButtonStyle::PillPrimary => (
            t.on_accent,
            [t.accent, t.accent_hover, t.accent_active],
            [t.accent, t.accent_active, t.accent_hover],
        ),
        ButtonStyle::Secondary | ButtonStyle::PillSecondary => (
            t.text,
            [t.bg_elev, t.sub_hover, t.sub_active],
            [t.border_strong, t.accent, t.accent_active],
        ),
        ButtonStyle::Danger => (
            t.red,
            [t.red_bg, t.danger_hover, t.danger_active],
            [t.red.gamma_multiply(c::TONE_BORDER_OPACITY), t.red, t.red],
        ),
    };
    let radius = if matches!(style, ButtonStyle::PillPrimary | ButtonStyle::PillSecondary) {
        CornerRadius::same(u8::MAX)
    } else {
        CornerRadius::same(t.radius_sm)
    };
    let text = RichText::new(label)
        .text_style(egui::TextStyle::Button)
        .strong()
        .color(if busy { Color32::TRANSPARENT } else { fg });
    let compact = matches!(style, ButtonStyle::PillPrimary | ButtonStyle::PillSecondary)
        || ui.available_height() <= c::TABLE_ROW_HEIGHT;
    let height = if compact { c::BTN_HEIGHT_SM } else { c::BTN_HEIGHT };
    let pad_x = ui.spacing().button_padding.x;
    let pad_y = if compact {
        f32::from(c::PILL_PAD_Y)
    } else {
        ui.spacing().button_padding.y
    };
    let galley = egui::WidgetText::from(text.clone()).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Button,
    );
    let natural_w = (galley.size().x + pad_x * 2.0 + l::BORDER * 2.0).ceil();
    let max_w = ui.max_rect().width().max(0.0);
    let target_w = if ui.layout().horizontal_justify() {
        ui.available_width().max(natural_w)
    } else if max_w > 0.0 {
        natural_w.min(max_w)
    } else {
        natural_w
    };
    let target_h = (galley.size().y + pad_y * 2.0).max(height).ceil();
    ui.allocate_ui(Vec2::new(target_w, target_h), |ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        for (index, visual) in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active]
            .into_iter()
            .enumerate()
        {
            visual.bg_fill = fills[index];
            visual.weak_bg_fill = fills[index];
            visual.bg_stroke = Stroke::new(l::BORDER, borders[index]);
            visual.fg_stroke.color = fg;
            visual.corner_radius = radius;
            visual.expansion = 0.0;
        }
        if compact {
            ui.spacing_mut().button_padding.y = pad_y;
            ui.spacing_mut().interact_size.y = height;
        }
        let button = egui::Button::new(text)
            .corner_radius(radius)
            .min_size(Vec2::new(target_w, height));
        let response = ui.add_enabled(!busy, button);
        if busy {
            let mut overlay = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(response.rect)
                    .layout(egui::Layout::centered_and_justified(egui::Direction::TopDown)),
            );
            overlay.visuals_mut().override_text_color = Some(fg);
            overlay.spinner();
            response
        } else {
            response.on_hover_cursor(CursorIcon::PointingHand)
        }
    })
    .inner
}

/// 工具条按最长标签预留等分宽度，整组空间不足时由父行折行。
pub fn inline_segments<S: AsRef<str>>(
    ui: &mut Ui,
    t: &ThemeTokens,
    id: impl Hash + std::fmt::Debug,
    items: &[S],
    selected: &mut usize,
) -> bool {
    let segment = items
        .iter()
        .map(|item| {
            let text = ui.painter().layout_no_wrap(
                item.as_ref().to_owned(),
                egui::FontId::proportional(font::SMALL),
                t.text,
            );
            text.size().x + c::BTN_PAD_X * 2.0
        })
        .fold(c::SEGMENT_MIN_W, f32::max);
    let padding = (f32::from(c::SEGMENT_INSET) + l::BORDER) * 2.0;
    let size = Vec2::new(segment * items.len() as f32 + padding, c::BTN_HEIGHT_SM + padding);
    ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
        segmented_toggle(ui, t, id, items, selected)
    })
    .inner
}

/// 返回选项是否发生变化。容器宽度由调用方分配，各段平均分配可用空间。
pub fn segmented_toggle<S: AsRef<str>>(
    ui: &mut Ui,
    t: &ThemeTokens,
    id: impl Hash + std::fmt::Debug,
    items: &[S],
    selected: &mut usize,
) -> bool {
    if items.is_empty() {
        return false;
    }
    let original = *selected;
    ui.push_id(id, |ui| {
        Frame::NONE
            .fill(t.bg_sub)
            .stroke(Stroke::new(l::BORDER, t.border))
            .inner_margin(Margin::same(c::SEGMENT_INSET))
            .corner_radius(CornerRadius::same(u8::MAX))
            .show(ui, |ui| {
                let width = ui.available_width() / items.len() as f32;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (i, item) in items.iter().enumerate() {
                        let label = item.as_ref();
                        let (rect, response) =
                            ui.allocate_exact_size(Vec2::new(width, c::BTN_HEIGHT_SM), Sense::click());
                        response.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::Role::RadioButton,
                                ui.is_enabled(),
                                i == *selected,
                                label,
                            )
                        });
                        if response.clicked() {
                            *selected = i;
                        }
                        let fill = if response.is_pointer_button_down_on() {
                            t.sub_active
                        } else if response.hovered() {
                            t.sub_hover
                        } else if *selected == i {
                            t.bg_elev
                        } else {
                            Color32::TRANSPARENT
                        };
                        let border = if response.has_focus() {
                            Stroke::new(l::BORDER, t.accent)
                        } else {
                            Stroke::NONE
                        };
                        ui.painter().rect(
                            rect,
                            CornerRadius::same(u8::MAX),
                            fill,
                            border,
                            egui::StrokeKind::Inside,
                        );
                        let color = if *selected == i { t.text } else { t.text_2 };
                        ui.painter_at(rect).text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            label,
                            egui::FontId::proportional(font::SMALL),
                            color,
                        );
                        response.on_hover_cursor(CursorIcon::PointingHand);
                    }
                });
            });
    });
    *selected != original
}

pub fn section_header(ui: &mut Ui, t: &ThemeTokens, title: &str, subtitle: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = l::SPACE_XS;
        ui.label(
            RichText::new(title)
                .size(font::SECTION_TITLE)
                .strong()
                .color(t.text),
        );
        if !subtitle.is_empty() {
            ui.label(RichText::new(subtitle).size(font::SMALL).color(t.muted));
        }
    });
}

fn notice_frame(t: &ThemeTokens, tone: &str) -> Frame {
    let (fg, bg) = t.tone_colors(tone);
    Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(l::BORDER, fg.gamma_multiply(c::TONE_BORDER_OPACITY)))
        .corner_radius(t.radius_sm)
        .inner_margin(Margin::symmetric(l::SUB_PANEL_PAD, l::SPACE_SM as i8))
}

pub fn notice_box(ui: &mut Ui, t: &ThemeTokens, tone: &str, text: &str) {
    notice_frame(t, tone).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(text).color(t.text_2).size(font::SMALL));
    });
}

pub fn notice_box_with_action(ui: &mut Ui, t: &ThemeTokens, tone: &str, text: &str) -> Response {
    notice_frame(t, tone)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            split_row(
                ui,
                |ui| ui.label(RichText::new(text).color(t.text_2).size(font::SMALL)),
                |ui| pill_secondary_btn(ui, t, "重试"),
            )
            .1
        })
        .inner
}

fn empty_content(
    ui: &mut Ui,
    t: &ThemeTokens,
    title: &str,
    desc: &str,
    action: Option<&str>,
) -> Option<Response> {
    card(ui, t, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(t.gap);
            section_header(ui, t, title, desc);
            let response = action.map(|text| primary_btn(ui, t, text));
            ui.add_space(t.gap);
            response
        })
        .inner
    })
}

pub fn empty_state(ui: &mut Ui, t: &ThemeTokens, title: &str, desc: &str) {
    empty_content(ui, t, title, desc, None);
}

pub fn empty_state_with_cta(ui: &mut Ui, t: &ThemeTokens, title: &str, desc: &str, label: &str) -> Response {
    empty_content(ui, t, title, desc, Some(label)).expect("CTA label supplied")
}

pub fn progress_bar(ui: &mut Ui, t: &ThemeTokens, fraction: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), c::PROGRESS_HEIGHT),
        Sense::hover(),
    );
    ui.painter()
        .rect_filled(rect, CornerRadius::same(u8::MAX), t.ring_track);
    let mut filled = rect;
    filled.set_width(rect.width() * fraction.clamp(0.0, 1.0));
    if filled.is_positive() {
        ui.painter()
            .rect_filled(filled, CornerRadius::same(u8::MAX), color);
    }
}

/// 返回关闭请求，消息生命周期由应用持有。
pub fn toast_card(ui: &mut Ui, t: &ThemeTokens, text: &str, tone: &str, remaining: f32) -> bool {
    let color = t.tone_colors(tone).0;
    let icon = match tone {
        "green" => "✓",
        "red" => "×",
        "orange" => "!",
        _ => "ⓘ",
    };
    let frame = Frame::NONE
        .fill(t.bg_elev)
        .stroke(Stroke::new(l::BORDER, t.border))
        .shadow(t.toast_shadow)
        .corner_radius(t.radius_md)
        .inner_margin(l::SUB_PANEL_PAD);
    let shown = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let close = ui
            .horizontal(|ui| {
                ui.label(
                    RichText::new(icon)
                        .color(color)
                        .strong()
                        .size(font::SECTION_TITLE),
                );
                let width = (ui.available_width() - c::BTN_HEIGHT_SM - ui.spacing().item_spacing.x).max(0.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(width, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(width);
                        ui.label(RichText::new(text).color(t.text).size(font::BODY));
                    },
                );
                ui.add_sized(Vec2::splat(c::BTN_HEIGHT_SM), egui::Button::new("×").frame(false))
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("关闭")
                    .clicked()
            })
            .inner;
        progress_bar(ui, t, remaining, color);
        close
    });
    let stripe = shown.response.rect.shrink2(Vec2::new(l::SPACE_XS, l::SPACE_SM));
    let stripe = Rect::from_min_size(stripe.min, Vec2::new(c::TOAST_STRIPE, stripe.height()));
    ui.painter()
        .rect_filled(stripe, CornerRadius::same(u8::MAX), color);
    shown.inner
}

/// 黑白二维码保留标准静区，模块边缘共用物理像素边界。
pub fn qr_matrix_widget(ui: &mut Ui, matrix: &QrMatrix, size_px: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size_px), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::ZERO, Color32::WHITE);
    let quiet = c::QR_QUIET_MODULES;
    let cell = size_px / (matrix.width + quiet * 2) as f32;
    let pixel =
        |i: usize| ((i + quiet) as f32 * cell * ui.pixels_per_point()).round() / ui.pixels_per_point();
    for y in 0..matrix.width {
        for x in 0..matrix.width {
            if matrix.modules[y * matrix.width + x] {
                let r = Rect::from_min_max(
                    rect.min + Vec2::new(pixel(x), pixel(y)),
                    rect.min + Vec2::new(pixel(x + 1), pixel(y + 1)),
                );
                painter.rect_filled(r, CornerRadius::ZERO, Color32::BLACK);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_buttons_paint_pointer_states_and_reject_busy_clicks() {
        use egui::{Event, PointerButton, RawInput, Shape};
        let ctx = egui::Context::default();
        let t = ThemeTokens::build(false, crate::tokens::AccentPreset::Blue, false);
        crate::tokens::apply_theme(&ctx, &t);
        for style in [
            ButtonStyle::Primary,
            ButtonStyle::PillPrimary,
            ButtonStyle::Secondary,
            ButtonStyle::PillSecondary,
            ButtonStyle::Danger,
        ] {
            let draw = |events, busy| {
                let mut rect = Rect::NOTHING;
                let mut clicked = false;
                let mut output = ctx.run_ui(
                    RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let response = action_btn(ui, &t, "Action", busy, style);
                        rect = response.rect;
                        clicked = response.clicked();
                        assert_eq!(response.enabled(), !busy);
                    },
                );
                output.textures_delta.clear();
                let fill = output.shapes.iter().find_map(|shape| match &shape.shape {
                    Shape::Rect(r) if r.rect.contains(rect.center()) => Some(r.fill),
                    _ => None,
                });
                (rect, fill, clicked)
            };
            let (rect, idle, _) = draw(vec![Event::PointerGone], false);
            let pos = rect.center();
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let (_, hover, _) = draw(vec![Event::PointerMoved(pos)], false);
            let (_, down, _) = draw(vec![button(true)], false);
            assert_ne!(idle, hover);
            assert_ne!(hover, down);
            let (busy_rect, _, clicked) = draw(vec![button(false)], true);
            assert_eq!(busy_rect.size(), rect.size());
            assert!(!clicked);
        }
    }
}
