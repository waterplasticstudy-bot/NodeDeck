//! 纯 Rust 原生 VT100/ANSI 交互式 SSH 终端组件（基于 vt100 crate，支持 256 色/真彩色、光标、快捷键与粘贴护栏）

use crate::tokens::ThemeTokens;
use eframe::egui::{self, Color32, CornerRadius, Event, FontId, Frame, Key, Margin, Modifiers, Pos2, Sense, Stroke, TextFormat, Ui, Vec2};
use eframe::egui::text::LayoutJob;
use nodedeck_domain::constants::PTY_SCROLLBACK_LINES;
use std::num::NonZeroU16;

pub struct TerminalEmulator {
    parser: vt100::Parser,
    pub cols: u16,
    pub rows: u16,
    pub scroll_offset: usize,
}

impl TerminalEmulator {
    pub fn new(cols: u16, rows: u16) -> Self {
        let c = cols.clamp(40, 300);
        let r = rows.clamp(10, 120);
        Self {
            parser: vt100::Parser::new(
                NonZeroU16::new(r).expect("non-zero rows"),
                NonZeroU16::new(c).expect("non-zero cols"),
                PTY_SCROLLBACK_LINES,
            ),
            cols: c,
            rows: r,
            scroll_offset: 0,
        }
    }

    pub fn process_bytes(&mut self, bytes: &[u8]) {
        self.parser.process(bytes);
    }

    pub fn resize(&mut self, cols: u16, rows: u16) -> bool {
        let c = cols.clamp(40, 300);
        let r = rows.clamp(10, 120);
        if c == self.cols && r == self.rows {
            return false;
        }
        self.cols = c;
        self.rows = r;
        self.parser.screen_mut().set_size(
            NonZeroU16::new(r).expect("non-zero rows"),
            NonZeroU16::new(c).expect("non-zero cols"),
        );
        true
    }

    pub fn visible_text(&self) -> String {
        self.parser.screen().contents()
    }
}

fn vt_color_to_egui(c: vt100::Color, is_fg: bool, t: &ThemeTokens) -> Color32 {
    match c {
        vt100::Color::Default => if is_fg { t.term_fg } else { t.term_bg },
        vt100::Color::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
        vt100::Color::Idx(i) => match i {
            0 => Color32::from_rgb(28, 33, 40),
            1 => Color32::from_rgb(255, 107, 107),
            2 => Color32::from_rgb(63, 185, 80),
            3 => Color32::from_rgb(227, 179, 65),
            4 => Color32::from_rgb(88, 166, 255),
            5 => Color32::from_rgb(188, 140, 255),
            6 => Color32::from_rgb(57, 208, 216),
            7 => Color32::from_rgb(208, 215, 222),
            8 => Color32::from_rgb(110, 118, 129),
            9 => Color32::from_rgb(255, 161, 152),
            10 => Color32::from_rgb(86, 211, 100),
            11 => Color32::from_rgb(242, 204, 96),
            12 => Color32::from_rgb(121, 192, 255),
            13 => Color32::from_rgb(210, 168, 255),
            14 => Color32::from_rgb(86, 212, 221),
            15 => Color32::from_rgb(240, 246, 252),
            16..=231 => {
                let n = i - 16;
                let r = (n / 36) * 51;
                let g = ((n / 6) % 6) * 51;
                let b = (n % 6) * 51;
                Color32::from_rgb(r, g, b)
            }
            232..=255 => {
                let gray = 8 + (i - 232) * 10;
                Color32::from_rgb(gray, gray, gray)
            }
        },
    }
}

#[derive(Default)]
pub struct TerminalUiOutput {
    pub bytes_to_send: Vec<u8>,
    pub pasted_text: Option<String>,
    pub resized: Option<(u16, u16)>,
}

/// 渲染交互式终端画布并收集键盘/粘贴输入与动态缩放尺寸
pub fn render_terminal_canvas(
    ui: &mut Ui,
    t: &ThemeTokens,
    emu: &mut TerminalEmulator,
    font_size: f32,
    height: f32,
) -> TerminalUiOutput {
    let mut out = TerminalUiOutput::default();
    let font_id = FontId::monospace(font_size);

    Frame::NONE
        .fill(t.term_bg)
        .stroke(Stroke::new(1.0, t.border_strong))
        .corner_radius(CornerRadius::same(t.radius_md))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            let avail = Vec2::new(ui.available_width().max(320.0), height.max(220.0));
            let char_w = ui.fonts_mut(|f| f.glyph_width(&font_id, 'W')).max(7.0);
            let line_h = ui.fonts_mut(|f| f.row_height(&font_id)).max(font_size * 1.25);

            let new_cols = (avail.x / char_w).floor() as u16;
            let new_rows = (avail.y / line_h).floor() as u16;
            if emu.resize(new_cols, new_rows) {
                out.resized = Some((emu.cols, emu.rows));
            }

            let (rect, resp) = ui.allocate_exact_size(avail, Sense::click_and_drag());
            if resp.clicked() {
                resp.request_focus();
            }

            if resp.has_focus() {
                ui.input(|i| {
                    for ev in &i.events {
                        match ev {
                            Event::Paste(text) => {
                                out.pasted_text = Some(text.clone());
                            }
                            Event::Text(s) => {
                                if !i.modifiers.ctrl && !i.modifiers.command {
                                    out.bytes_to_send.extend_from_slice(s.as_bytes());
                                }
                            }
                            Event::Key { key, pressed: true, modifiers, .. } => {
                                encode_key(*key, *modifiers, &mut out.bytes_to_send);
                            }
                            _ => {}
                        }
                    }
                });
            }

            let painter = ui.painter_at(rect);
            let screen = emu.parser.screen();
            let (cur_row, cur_col) = screen.cursor_position();

            for row in 0..emu.rows {
                let mut job = LayoutJob::default();
                let mut run_text = String::new();
                let mut run_fg = t.term_fg;
                let mut run_bg = t.term_bg;

                let flush_run = |job: &mut LayoutJob, txt: &mut String, fg: Color32, bg: Color32| {
                    if !txt.is_empty() {
                        job.append(
                            txt,
                            0.0,
                            TextFormat {
                                font_id: font_id.clone(),
                                color: fg,
                                background: if bg == t.term_bg { Color32::TRANSPARENT } else { bg },
                                ..Default::default()
                            },
                        );
                        txt.clear();
                    }
                };

                for col in 0..emu.cols {
                    if let Some(cell) = screen.cell(row, col) {
                        let (mut fg, mut bg) = (
                            vt_color_to_egui(cell.fgcolor(), true, t),
                            vt_color_to_egui(cell.bgcolor(), false, t),
                        );
                        if cell.inverse() {
                            std::mem::swap(&mut fg, &mut bg);
                        }
                        if fg != run_fg || bg != run_bg {
                            flush_run(&mut job, &mut run_text, run_fg, run_bg);
                            run_fg = fg;
                            run_bg = bg;
                        }
                        let ch = cell.contents();
                        if ch.is_empty() {
                            run_text.push(' ');
                        } else {
                            run_text.push_str(ch);
                        }
                    }
                }
                flush_run(&mut job, &mut run_text, run_fg, run_bg);
                let galley = ui.fonts_mut(|f| f.layout_job(job));
                painter.galley(Pos2::new(rect.left(), rect.top() + row as f32 * line_h), galley, t.term_fg);
            }

            // 光标渲染
            if !screen.hide_cursor() {
                let cx = rect.left() + cur_col as f32 * char_w;
                let cy = rect.top() + cur_row as f32 * line_h;
                let cursor_rect = egui::Rect::from_min_size(Pos2::new(cx, cy), Vec2::new(char_w.max(2.0), line_h));
                let cursor_color = if resp.has_focus() {
                    Color32::from_rgba_unmultiplied(45, 212, 191, 180)
                } else {
                    Color32::from_rgba_unmultiplied(45, 212, 191, 70)
                };
                painter.rect_filled(cursor_rect, CornerRadius::same(1), cursor_color);
            }
        });

    out
}

fn encode_key(key: Key, mods: Modifiers, out: &mut Vec<u8>) {
    if mods.ctrl && !mods.alt {
        let ctrl_byte = match key {
            Key::A => Some(1), Key::B => Some(2), Key::C => Some(3), Key::D => Some(4),
            Key::E => Some(5), Key::F => Some(6), Key::K => Some(11), Key::L => Some(12),
            Key::N => Some(14), Key::P => Some(16), Key::R => Some(18), Key::U => Some(21),
            Key::W => Some(23), Key::Z => Some(26),
            _ => None,
        };
        if let Some(b) = ctrl_byte {
            out.push(b);
            return;
        }
    }
    match key {
        Key::Enter => out.push(b'\r'),
        Key::Backspace => out.push(0x7f),
        Key::Tab => out.push(b'\t'),
        Key::Escape => out.push(0x1b),
        Key::ArrowUp => out.extend_from_slice(b"\x1b[A"),
        Key::ArrowDown => out.extend_from_slice(b"\x1b[B"),
        Key::ArrowRight => out.extend_from_slice(b"\x1b[C"),
        Key::ArrowLeft => out.extend_from_slice(b"\x1b[D"),
        Key::Home => out.extend_from_slice(b"\x1b[H"),
        Key::End => out.extend_from_slice(b"\x1b[F"),
        Key::Delete => out.extend_from_slice(b"\x1b[3~"),
        Key::PageUp => out.extend_from_slice(b"\x1b[5~"),
        Key::PageDown => out.extend_from_slice(b"\x1b[6~"),
        _ => {}
    }
}
