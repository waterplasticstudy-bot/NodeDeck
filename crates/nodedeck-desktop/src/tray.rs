use crate::{state::DesktopState, wire::MihomoMode};
use nodedeck_domain::constants::{
    MAIN_WINDOW, TRAY_MENU_MODE_DIRECT, TRAY_MENU_MODE_GLOBAL, TRAY_MENU_MODE_RULE, TRAY_MENU_QUIT,
    TRAY_MENU_SHOW, TRAY_TOOLTIP, WINDOW_VISIBILITY_EVENT,
};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    App, AppHandle, Emitter, Manager, Runtime,
};

pub fn show<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        let _ = window.emit(
            WINDOW_VISIBILITY_EVENT,
            serde_json::json!({"visible": true}),
        );
    }
}

pub fn install(app: &App) -> tauri::Result<()> {
    let item = |id, label| MenuItem::with_id(app, id, label, true, None::<&str>);
    let show_item = item(TRAY_MENU_SHOW, "显示 NodeDeck")?;
    let rule = item(TRAY_MENU_MODE_RULE, "Mihomo · 规则")?;
    let global = item(TRAY_MENU_MODE_GLOBAL, "Mihomo · 全局")?;
    let direct = item(TRAY_MENU_MODE_DIRECT, "Mihomo · 直连")?;
    let quit = item(TRAY_MENU_QUIT, "退出 NodeDeck")?;
    let menu = Menu::with_items(
        app,
        &[
            &show_item,
            &PredefinedMenuItem::separator(app)?,
            &rule,
            &global,
            &direct,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    TrayIconBuilder::new()
        .icon(
            app.default_window_icon()
                .expect("bundled NodeDeck icon")
                .clone(),
        )
        .tooltip(TRAY_TOOLTIP)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                show(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| {
            let mode = match event.id().as_ref() {
                TRAY_MENU_SHOW => return show(app),
                TRAY_MENU_QUIT => return app.exit(0),
                TRAY_MENU_MODE_RULE => MihomoMode::Rule,
                TRAY_MENU_MODE_GLOBAL => MihomoMode::Global,
                TRAY_MENU_MODE_DIRECT => MihomoMode::Direct,
                _ => return,
            };
            let handle = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) = handle
                    .state::<DesktopState>()
                    .set_mihomo_mode(mode.as_str())
                    .await
                {
                    eprintln!("Mihomo: {error}");
                }
            });
        })
        .build(app)?;
    Ok(())
}
