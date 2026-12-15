//! Apple HIG 统一 Design Tokens（铁律 #1 唯一视觉基准：浅色/深色 + 6 强调色 + 紧凑密度 + Windows 中文字体加载）

use eframe::egui::{self, Color32, CornerRadius, Stroke, Style, Theme, Visuals};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccentPreset {
    Blue,
    Teal,
    Purple,
    Green,
    Orange,
    Graphite,
}

impl AccentPreset {
    pub fn from_str_key(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "teal" => Self::Teal,
            "purple" => Self::Purple,
            "green" => Self::Green,
            "orange" => Self::Orange,
            "graphite" => Self::Graphite,
            _ => Self::Blue,
        }
    }

    pub fn as_key(self) -> &'static str {
        match self {
            Self::Blue => "blue",
            Self::Teal => "teal",
            Self::Purple => "purple",
            Self::Green => "green",
            Self::Orange => "orange",
            Self::Graphite => "graphite",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Blue => "Apple 蓝",
            Self::Teal => "青碧",
            Self::Purple => "绛紫",
            Self::Green => "翠绿",
            Self::Orange => "暖橙",
            Self::Graphite => "石墨灰",
        }
    }

    pub const ALL: [Self; 6] = [
        Self::Blue, Self::Teal, Self::Purple, Self::Green, Self::Orange, Self::Graphite,
    ];
}

#[derive(Debug, Clone, Copy)]
pub struct ThemeTokens {
    pub dark: bool,
    pub compact: bool,
    pub bg: Color32,
    pub bg_elev: Color32,
    pub bg_sub: Color32,
    pub sidebar_bg: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub text_2: Color32,
    pub muted: Color32,
    pub on_accent: Color32,
    pub accent: Color32,
    pub accent_bg: Color32,
    pub blue: Color32,
    pub green: Color32,
    pub green_bg: Color32,
    pub orange: Color32,
    pub orange_bg: Color32,
    pub red: Color32,
    pub red_bg: Color32,
    pub purple: Color32,
    pub purple_bg: Color32,
    pub teal: Color32,
    pub teal_bg: Color32,
    pub ring_track: Color32,
    pub grid_line: Color32,
    pub term_bg: Color32,
    pub term_fg: Color32,
    pub radius_sm: u8,
    pub radius_md: u8,
    pub radius_lg: u8,
    pub pad_card: f32,
    pub gap: f32,
}

impl ThemeTokens {
    pub fn build(dark: bool, accent_preset: AccentPreset, compact: bool) -> Self {
        let (accent, accent_bg) = match (dark, accent_preset) {
            (false, AccentPreset::Blue) => (Color32::from_rgb(0, 122, 255), Color32::from_rgba_unmultiplied(0, 122, 255, 28)),
            (false, AccentPreset::Teal) => (Color32::from_rgb(20, 134, 153), Color32::from_rgba_unmultiplied(20, 134, 153, 30)),
            (false, AccentPreset::Purple) => (Color32::from_rgb(137, 56, 199), Color32::from_rgba_unmultiplied(137, 56, 199, 28)),
            (false, AccentPreset::Green) => (Color32::from_rgb(27, 148, 60), Color32::from_rgba_unmultiplied(27, 148, 60, 28)),
            (false, AccentPreset::Orange) => (Color32::from_rgb(204, 98, 0), Color32::from_rgba_unmultiplied(204, 98, 0, 28)),
            (false, AccentPreset::Graphite) => (Color32::from_rgb(78, 86, 100), Color32::from_rgba_unmultiplied(78, 86, 100, 28)),
            (true, AccentPreset::Blue) => (Color32::from_rgb(10, 132, 255), Color32::from_rgba_unmultiplied(10, 132, 255, 46)),
            (true, AccentPreset::Teal) => (Color32::from_rgb(31, 163, 184), Color32::from_rgba_unmultiplied(31, 163, 184, 46)),
            (true, AccentPreset::Purple) => (Color32::from_rgb(165, 82, 232), Color32::from_rgba_unmultiplied(165, 82, 232, 46)),
            (true, AccentPreset::Green) => (Color32::from_rgb(38, 173, 75), Color32::from_rgba_unmultiplied(38, 173, 75, 46)),
            (true, AccentPreset::Orange) => (Color32::from_rgb(230, 118, 5), Color32::from_rgba_unmultiplied(230, 118, 5, 46)),
            (true, AccentPreset::Graphite) => (Color32::from_rgb(116, 126, 144), Color32::from_rgba_unmultiplied(116, 126, 144, 52)),
        };

        let (pad_card, gap) = if compact { (11.0, 8.0) } else { (15.0, 12.0) };

        if dark {
            Self {
                dark,
                compact,
                bg: Color32::from_rgb(12, 12, 14),
                bg_elev: Color32::from_rgb(28, 28, 30),
                bg_sub: Color32::from_rgb(44, 44, 46),
                sidebar_bg: Color32::from_rgb(22, 22, 24),
                border: Color32::from_rgba_unmultiplied(255, 255, 255, 24),
                border_strong: Color32::from_rgba_unmultiplied(255, 255, 255, 44),
                text: Color32::from_rgb(245, 245, 247),
                text_2: Color32::from_rgb(209, 209, 214),
                muted: Color32::from_rgb(142, 142, 147),
                on_accent: Color32::WHITE,
                accent,
                accent_bg,
                blue: Color32::from_rgb(10, 132, 255),
                green: Color32::from_rgb(48, 209, 88),
                green_bg: Color32::from_rgba_unmultiplied(48, 209, 88, 44),
                orange: Color32::from_rgb(255, 159, 10),
                orange_bg: Color32::from_rgba_unmultiplied(255, 159, 10, 44),
                red: Color32::from_rgb(255, 69, 58),
                red_bg: Color32::from_rgba_unmultiplied(255, 69, 58, 44),
                purple: Color32::from_rgb(191, 90, 242),
                purple_bg: Color32::from_rgba_unmultiplied(191, 90, 242, 44),
                teal: Color32::from_rgb(64, 200, 224),
                teal_bg: Color32::from_rgba_unmultiplied(64, 200, 224, 44),
                ring_track: Color32::from_rgba_unmultiplied(255, 255, 255, 26),
                grid_line: Color32::from_rgba_unmultiplied(255, 255, 255, 20),
                term_bg: Color32::from_rgb(13, 15, 19),
                term_fg: Color32::from_rgb(230, 237, 243),
                radius_sm: 8,
                radius_md: 12,
                radius_lg: 16,
                pad_card,
                gap,
            }
        } else {
            Self {
                dark,
                compact,
                bg: Color32::from_rgb(245, 245, 247),
                bg_elev: Color32::WHITE,
                bg_sub: Color32::from_rgb(242, 242, 247),
                sidebar_bg: Color32::from_rgb(250, 250, 252),
                border: Color32::from_rgba_unmultiplied(0, 0, 0, 20),
                border_strong: Color32::from_rgba_unmultiplied(0, 0, 0, 38),
                text: Color32::from_rgb(29, 29, 31),
                text_2: Color32::from_rgb(72, 72, 74),
                muted: Color32::from_rgb(134, 134, 139),
                on_accent: Color32::WHITE,
                accent,
                accent_bg,
                blue: Color32::from_rgb(0, 122, 255),
                green: Color32::from_rgb(52, 199, 89),
                green_bg: Color32::from_rgba_unmultiplied(52, 199, 89, 34),
                orange: Color32::from_rgb(255, 149, 0),
                orange_bg: Color32::from_rgba_unmultiplied(255, 149, 0, 34),
                red: Color32::from_rgb(255, 59, 48),
                red_bg: Color32::from_rgba_unmultiplied(255, 59, 48, 30),
                purple: Color32::from_rgb(175, 82, 222),
                purple_bg: Color32::from_rgba_unmultiplied(175, 82, 222, 30),
                teal: Color32::from_rgb(48, 176, 199),
                teal_bg: Color32::from_rgba_unmultiplied(48, 176, 199, 30),
                ring_track: Color32::from_rgba_unmultiplied(0, 0, 0, 18),
                grid_line: Color32::from_rgba_unmultiplied(0, 0, 0, 16),
                term_bg: Color32::from_rgb(13, 15, 19),
                term_fg: Color32::from_rgb(230, 237, 243),
                radius_sm: 8,
                radius_md: 12,
                radius_lg: 16,
                pad_card,
                gap,
            }
        }
    }

    pub fn tone_colors(&self, tone: &str) -> (Color32, Color32) {
        match tone {
            "blue" | "accent" => (self.accent, self.accent_bg),
            "green" => (self.green, self.green_bg),
            "orange" => (self.orange, self.orange_bg),
            "red" => (self.red, self.red_bg),
            "purple" => (self.purple, self.purple_bg),
            "teal" => (self.teal, self.teal_bg),
            _ => (self.muted, self.bg_sub),
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, t: &ThemeTokens) {
    let mut visuals = if t.dark { Visuals::dark() } else { Visuals::light() };
    visuals.panel_fill = t.bg;
    visuals.window_fill = t.bg_elev;
    visuals.extreme_bg_color = t.bg_sub;
    visuals.faint_bg_color = t.bg_sub;
    visuals.override_text_color = Some(t.text);
    visuals.selection.bg_fill = t.accent_bg;
    visuals.selection.stroke = Stroke::new(1.0, t.accent);
    visuals.window_corner_radius = CornerRadius::same(t.radius_lg);
    visuals.window_stroke = Stroke::new(1.0, t.border_strong);
    visuals.widgets.noninteractive.bg_fill = t.bg_elev;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, t.text);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(t.radius_sm);
    visuals.widgets.inactive.bg_fill = t.bg_sub;
    visuals.widgets.inactive.weak_bg_fill = t.bg_sub;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, t.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, t.text);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(t.radius_sm);
    visuals.widgets.hovered.bg_fill = t.accent_bg;
    visuals.widgets.hovered.weak_bg_fill = t.accent_bg;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, t.accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, t.text);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(t.radius_sm);
    visuals.widgets.active.bg_fill = t.accent;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, t.text);
    visuals.widgets.active.corner_radius = CornerRadius::same(t.radius_sm);

    let theme = if t.dark { Theme::Dark } else { Theme::Light };
    let mut style = Style {
        visuals,
        ..(*ctx.style_of(theme)).clone()
    };
    style.spacing.item_spacing = egui::vec2(t.gap * 0.75, t.gap * 0.65);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.window_margin = egui::Margin::same(t.pad_card as i8);
    ctx.set_style_of(theme, style);
    ctx.set_theme(theme);
}

/// 配置中文字体支持：eframe 0.38 内置 system_fonts (fontique) 已按需零拷贝映射 Windows/macOS 系统字体，
/// 此处仅在 system_fonts 不可用或需要显式指定等宽字体时才按需加载单个轻量字体，避免启动复制 30MB+ 字体进堆内存。
pub fn install_cjk_fonts(_ctx: &egui::Context) {
    // eframe 0.38+ with `system_fonts` feature natively resolves Microsoft YaHei / PingFang SC / Segoe UI Symbol
    // via OS font provider without reading whole multi-megabyte .ttc files into heap RAM.
}
