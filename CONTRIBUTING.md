# Contributing to NodeDeck (v2.0 Pure Rust)

Thank you for your interest in contributing to **NodeDeck**!

## Development Prerequisites
- **Rust Stable** (MSVC toolchain on Windows; Xcode CLT on macOS)
- **Native OpenSSH** (`ssh` / `ssh-keygen`)
- Zero Node.js, Electron, or WebView2 build dependencies!

## Architecture & Coding Standards
1. **4-Crate Workspace Separation**:
   - `crates/nodedeck-domain`: Pure data models, constants, protocol formatters, offline exporter, audit engine, QR encoder (zero I/O, zero GUI).
   - `crates/nodedeck-core`: Async SSH RPC multiplexing, cached atomic config store, ConPTY/PTY terminal, SSH loopback tunnels, Mihomo loopback client, provisioning & DoH check.
   - `crates/nodedeck-ui-kit`: Single-source Apple HIG Design Tokens (`tokens.rs`), reusable native widgets (`widgets.rs`), and `vt100` terminal canvas (`terminal_view.rs`).
   - `crates/nodedeck-app`: Native `eframe`/`egui` desktop shell, 12 views, and OS tray integration.
2. **Zero Dead Code & Warnings**: Every crate enforces `#![deny(dead_code, unused_imports)]`. Always pass:
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `cargo test --workspace`
3. **Design Tokens & Constants First**: Put all visual tokens in `nodedeck-ui-kit/src/tokens.rs` and all defaults/limits/timeouts in `nodedeck-domain/src/constants.rs`. Never scatter magic literals in views or services.
4. **Privacy & Security Boundaries**:
   - Never commit `config.json`, private keys, `exports/`, or personal server screenshots (automatically enforced by `repository_privacy_and_config_example_guard`).
   - Never expose local HTTP ports to non-loopback interfaces or persist SSH/website passwords in plain text.
   - Always update `docs/MODULE_INDEX.md` in the same commit when adding, moving, or removing public modules.
