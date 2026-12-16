//! NodeDeck v2.0 入口：100% 纯 Rust 零 WebView 原生桌面工作台（支持单实例守护、Tokio 异步内核与 --demo 沙箱）

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![deny(dead_code, unused_imports)]

mod app;
mod state;
mod tray;
mod views;

use app::NodeDeckShell;
use eframe::egui;
use nodedeck_core::NodeDeckCore;
use nodedeck_domain::constants::ENV_DATA_DIR;
use nodedeck_ui_kit::ui_config::window;
use std::sync::Arc;

#[cfg(target_os = "windows")]
struct SingleInstanceGuard {
    handle: isize,
}

#[cfg(target_os = "windows")]
impl SingleInstanceGuard {
    fn acquire(name: &str) -> Option<Self> {
        #[link(name = "kernel32")]
        extern "system" {
            fn CreateMutexW(lp_mutex_attributes: *const std::ffi::c_void, b_initial_owner: i32, lp_name: *const u16) -> isize;
            fn GetLastError() -> u32;
            fn CloseHandle(h_object: isize) -> i32;
        }
        const ERROR_ALREADY_EXISTS: u32 = 183;
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: CreateMutexW receives a valid null-terminated UTF-16 string and null security attrs.
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
        if handle == 0 {
            return None;
        }
        // SAFETY: Immediately queries last error on current thread.
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            unsafe { CloseHandle(handle) };
            return None;
        }
        Some(Self { handle })
    }
}

#[cfg(target_os = "windows")]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        #[link(name = "kernel32")]
        extern "system" {
            fn CloseHandle(h_object: isize) -> i32;
        }
        if self.handle != 0 {
            // SAFETY: Releases the valid mutex handle acquired by CreateMutexW.
            unsafe { CloseHandle(self.handle) };
        }
    }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let demo_mode = args.iter().any(|a| a == "--demo");
    let isolated = demo_mode || std::env::var(ENV_DATA_DIR).is_ok();

    #[cfg(target_os = "windows")]
    let _instance_guard = if !isolated {
        match SingleInstanceGuard::acquire("Local\\NodeDeckNativeV2SingleInstanceMutex") {
            Some(g) => Some(g),
            None => return Ok(()),
        }
    } else {
        None
    };

    let rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .expect("init tokio runtime"),
    );
    let core = Arc::new(NodeDeckCore::new());

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(if demo_mode { "NodeDeck v2.0 (Pure Rust · Demo)" } else { "NodeDeck" })
        .with_inner_size([window::DEFAULT_WIDTH, window::DEFAULT_HEIGHT])
        .with_min_inner_size([window::MIN_WIDTH, window::MIN_HEIGHT]);
    if let Some(icon) = tray::load_window_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "NodeDeck",
        options,
        Box::new(move |cc| Ok(Box::new(NodeDeckShell::new(cc, rt, core, demo_mode)))),
    )
}
