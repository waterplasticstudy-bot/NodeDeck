//! NodeDeck v2.0 统一原生 UI 组件库（Apple HIG Design Tokens + 图表 + 二维码 + VT100 终端）

#![deny(dead_code, unused_imports)]

pub mod layout;
pub mod terminal_view;
pub mod tokens;
pub mod ui_config;
pub mod widgets;

pub use eframe::egui;
pub use egui_extras;
