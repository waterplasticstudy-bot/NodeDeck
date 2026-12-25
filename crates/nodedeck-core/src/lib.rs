//! NodeDeck 纯 Rust 异步内核层（零 Tauri、零 WebView、编译器硬拒死代码与未使用导入）

#![deny(dead_code, unused_imports)]

pub mod accounts;
pub mod alpine;
pub mod config_store;
pub mod dns_check;
pub mod mihomo;
pub mod mobile_probe;
pub mod probe_service;
pub mod provision;
pub mod service;
pub mod ssh_client;
pub mod telemetry_store;
pub mod terminal;
pub mod tunnel;
mod v3_mirror;

pub use service::NodeDeckCore;
