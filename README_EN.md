<div align="center">

<img src="./crates/nodedeck-app/assets/app-icon.png" width="92" alt="NodeDeck Logo" />

# NodeDeck

**A 100% Pure-Rust, Zero-WebView, Zero-Telemetry, Serverless Portable Desktop Workbench**  
Manage your **local Mihomo / Clash API (Zashboard-style DIY)**, **Linux VPS & Alpine NAT fleet**, **`sing-box` 11-protocol users & zero-to-connected setup wizard**, **pure-offline client configs & QR codes**, and **isolated multi-account sandboxes** in one ~8 MB native Rust binary.

[简体中文](./README.md) · [English](./README_EN.md) · [🔐 Source SHA-256 Checksums](./SHA256SUMS-source.txt) · [📐 Module Index](./docs/MODULE_INDEX.md)

![Version](https://img.shields.io/badge/Version-v2.0.0-007aff)
![Rust](https://img.shields.io/badge/100%25%20Pure%20Rust-eframe%20%2F%20egui%20%2F%20tokio-orange?logo=rust)
![WebView](https://img.shields.io/badge/WebView2-Zero%20%7C%20Native%20GPU-brightgreen)
![Memory](https://img.shields.io/badge/RAM-~67%20MB%20WS-blueviolet)
![Privacy](https://img.shields.io/badge/Telemetry-Zero%20%7C%20100%25%20Local-brightgreen)
![License](https://img.shields.io/badge/License-MIT-green)

</div>

---

## ✨ What's New in v2.0 (100% Pure Rust, Zero WebView)

**NodeDeck v2.0** eliminates Tauri, WebView2, JavaScript, HTML/CSS, and Node.js completely, adopting a decoupled **4-crate pure-Rust desktop workspace** (`nodedeck-domain`, `nodedeck-core`, `nodedeck-ui-kit`, `nodedeck-app`) while remaining **100% backward-compatible with v1.x `config.json`**:

| Metric | v1.4 (Tauri + WebView2) | v2.0 (100% Pure Rust) | Improvement |
| :--- | :---: | :---: | :---: |
| **Working Set RAM** | `570.7 MB` (6× WebView2) | **`~67 MB`** (0× WebView2) | **-88.3% (8.5× lower)** |
| **Private Bytes RAM** | `421.3 MB` | **`~96 MB`** | **-77.2% (4.4× lower)** |
| **OS Handles / Threads** | `3,937` handles / `240` threads | **`~380` handles / `~19` threads** | **-90%+** |
| **1,000-Node YAML Export + Lint** | `23.5 ms` (JS) | **`~6.3 ms`** (Rust) | **3.7× faster** |
| **Persistent SSH JSON-RPC** | Single-threaded HoL blocking | **ID-multiplexed + 4-worker pool** | **Zero HoL (`<3 ms` fast RPCs)** |
| **Total Codebase Size** | `40,243` LOC | **`19,638` LOC** | **-51.2% leaner** |

### Core Capabilities
- 🎭 **Instant Zero-Privacy Demo Sandbox**: Click **「🧪 演示沙箱」** (or run `NodeDeck.exe --demo`) to explore all 12 native views with RFC 5737 fictional data — zero network calls, zero disk writes.
- 🚀 **5-Step Zero-to-Connected Setup Wizard**: Remote OS/port preflight → official `sing-box` install → DoH A/AAAA verification → 11-protocol inbound provisioning (VLESS-Reality, Hysteria2, TUIC, AnyTLS, Trojan, VLESS-WS-TLS, SS-2022 EIH, etc.) → instant offline QR & YAML export.
- 💻 **Native VT100 SSH Terminal + Zero-Exposure Remote Panel**: Multi-tab `portable-pty` + `vt100` terminal with bounded 64 KB / 8 ms coalescing backpressure and paste guard, plus encrypted SSH `-L` loopback remote `sing-box` monitor.
- 📦 **Pure-Offline 3-Format Config Exporter**: All-platform `.yaml`, Standalone `.yaml`, and Bettbox/Clash Verge `.js` with Go RE2 syntax lint, per-APP anti-risk routing, and offline QR matrix rendering.
- 🔒 **Zero Telemetry & Strict Local Storage**: All state lives in `config.json`, `exports/`, and isolated `profiles/` directories (supports `NODEDECK_DATA_DIR` isolation override). Local Mihomo control is hard-locked to `127.0.0.1` / `localhost`.

---

## 📦 Build & Verify from Source (Rust Only — Zero Node.js)

Prerequisites: [Rust Stable](https://rustup.rs/) and native OpenSSH.

```bash
git clone https://github.com/waterplasticstudy-bot/NodeDeck.git
cd NodeDeck

# Strict zero-warning lint gate (#![deny(dead_code, unused_imports)])
cargo clippy --workspace --all-targets -- -D warnings

# Unit tests + concurrent config / ConPTY backpressure / 1,000-node domain stress / privacy guard
cargo test --workspace -- --nocapture

# Build single-file portable Release binary
cargo build --release -p nodedeck-app
```

Output binary: `target/release/NodeDeck.exe` (~8 MB single-file executable on Windows; launch with `--demo` for isolated preview).

---

## 🔐 Public SHA-256 Verification

Security-critical source file hashes are published in **[`SHA256SUMS-source.txt`](./SHA256SUMS-source.txt)** covering the remote agents (`remote_agent.py`, `remote_agent_alpine.sh`), core SSH/config/tunnel/PTY/provisioning modules, offline exporter, QR generator, and stress/privacy test suite.

---

## 📄 License & Disclaimer

Released under the [MIT License](./LICENSE). See [CONTRIBUTING.md](./CONTRIBUTING.md) and [docs/MODULE_INDEX.md](./docs/MODULE_INDEX.md) for architecture and contribution rules.

> **Disclaimer**: NodeDeck is built for legitimate personal Linux server administration, local proxy tooling visualization, network diagnostics, and infrastructure tracking. Users are solely responsible for complying with applicable local laws and service provider terms.
