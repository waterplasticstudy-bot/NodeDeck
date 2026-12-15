//! Windows 原生系统托盘（最小化常驻、代理模式一键切换与安全退出，零 WebView/Tauri 依赖）

use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use nodedeck_domain::constants::{
    TRAY_MENU_MODE_DIRECT, TRAY_MENU_MODE_GLOBAL, TRAY_MENU_MODE_RULE, TRAY_MENU_QUIT,
    TRAY_MENU_REFRESH, TRAY_MENU_SHOW, TRAY_TOOLTIP,
};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const ICON_PNG_BYTES: &[u8] = include_bytes!("../assets/icon.png");

pub enum TrayAction {
    ShowWindow,
    SetMihomoMode(&'static str),
    Refresh,
    Quit,
}

pub struct NativeTray {
    _tray: TrayIcon,
}

impl NativeTray {
    pub fn try_init() -> Option<Self> {
        let menu = Menu::new();
        let show = MenuItem::with_id(TRAY_MENU_SHOW, "显示 NodeDeck 主窗口", true, None);
        let sep1 = PredefinedMenuItem::separator();
        let rule = MenuItem::with_id(TRAY_MENU_MODE_RULE, "代理模式 · 规则 (Rule)", true, None);
        let global = MenuItem::with_id(TRAY_MENU_MODE_GLOBAL, "代理模式 · 全局 (Global)", true, None);
        let direct = MenuItem::with_id(TRAY_MENU_MODE_DIRECT, "代理模式 · 直连 (Direct)", true, None);
        let sep2 = PredefinedMenuItem::separator();
        let refresh = MenuItem::with_id(TRAY_MENU_REFRESH, "立即刷新全部状态", true, None);
        let quit = MenuItem::with_id(TRAY_MENU_QUIT, "彻底退出程序", true, None);

        let _ = menu.append_items(&[&show, &sep1, &rule, &global, &direct, &sep2, &refresh, &quit]);

        let mut builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(TRAY_TOOLTIP);

        if let Ok(img) = image::load_from_memory(ICON_PNG_BYTES) {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            if let Ok(icon) = Icon::from_rgba(rgba.into_raw(), w, h) {
                builder = builder.with_icon(icon);
            }
        }

        builder.build().ok().map(|tray| Self { _tray: tray })
    }

    pub fn poll_actions(&self) -> Vec<TrayAction> {
        let mut actions = Vec::new();
        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = ev
            {
                actions.push(TrayAction::ShowWindow);
            }
        }
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            match ev.id.0.as_str() {
                TRAY_MENU_SHOW => actions.push(TrayAction::ShowWindow),
                TRAY_MENU_MODE_RULE => actions.push(TrayAction::SetMihomoMode("rule")),
                TRAY_MENU_MODE_GLOBAL => actions.push(TrayAction::SetMihomoMode("global")),
                TRAY_MENU_MODE_DIRECT => actions.push(TrayAction::SetMihomoMode("direct")),
                TRAY_MENU_REFRESH => actions.push(TrayAction::Refresh),
                TRAY_MENU_QUIT => actions.push(TrayAction::Quit),
                _ => {}
            }
        }
        actions
    }
}

pub fn load_window_icon() -> Option<eframe::egui::IconData> {
    let img = image::load_from_memory(ICON_PNG_BYTES).ok()?;
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(eframe::egui::IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    })
}
