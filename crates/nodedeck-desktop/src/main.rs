#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![deny(dead_code, unused_imports)]

mod commands;
mod demo_state;
mod state;
mod tray;
mod wire;

#[cfg(test)]
mod tests;

use nodedeck_domain::constants::{DEMO_ARG, ENV_DATA_DIR, MAIN_WINDOW, WINDOW_VISIBILITY_EVENT};
use state::DesktopState;
use tauri::{Emitter, Manager, RunEvent, WindowEvent};

fn window_title(demo: bool) -> String {
    if demo {
        format!(
            "NodeDeck v{}.{} (Demo)",
            env!("CARGO_PKG_VERSION_MAJOR"),
            env!("CARGO_PKG_VERSION_MINOR")
        )
    } else {
        "NodeDeck".into()
    }
}

fn single_instance(demo: bool, isolated: bool) -> bool {
    !demo && !isolated
}

fn main() {
    let demo = std::env::args_os().any(|arg| arg == DEMO_ARG);
    let isolated = std::env::var_os(ENV_DATA_DIR).is_some();
    let mut builder = tauri::Builder::default();
    if single_instance(demo, isolated) {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            tray::show(app)
        }));
    }
    let mut context = tauri::generate_context!();
    if let Some(main) = context
        .config_mut()
        .app
        .windows
        .iter_mut()
        .find(|w| w.label == MAIN_WINDOW)
    {
        main.incognito = demo || isolated;
        main.title = window_title(demo);
    }
    let app = builder
        .plugin(tauri_plugin_dialog::init())
        .manage(DesktopState::new(demo))
        .invoke_handler(commands::handler())
        .setup(|app| {
            tray::install(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != MAIN_WINDOW {
                return;
            }
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    if window.state::<DesktopState>().should_hide() && window.hide().is_ok() {
                        api.prevent_close();
                        let _ = window.emit(
                            WINDOW_VISIBILITY_EVENT,
                            serde_json::json!({"visible": false}),
                        );
                    }
                }
                WindowEvent::Resized(_) => {
                    if window.is_minimized().unwrap_or(false) {
                        let _ = window.emit(
                            WINDOW_VISIBILITY_EVENT,
                            serde_json::json!({"visible": false}),
                        );
                    }
                }
                WindowEvent::Focused(true) => {
                    let _ = window.emit(
                        WINDOW_VISIBILITY_EVENT,
                        serde_json::json!({"visible": true}),
                    );
                }
                _ => {}
            }
        })
        .build(context)
        .expect("NodeDeck desktop startup failed");
    app.run(|app, event| {
        if matches!(event, RunEvent::Exit) {
            let state = app.state::<DesktopState>();
            tauri::async_runtime::block_on(async {
                state.session.read().await.shutdown().await;
            });
        }
    });
}
