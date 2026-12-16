<div align="center">
<img src="./frontend/public/app-icon.png" width="92" alt="NodeDeck Logo" />

# NodeDeck 2.1

[简体中文](./README.md) · [English](./README_EN.md) · [Module index](./docs/MODULE_INDEX.md) · [SHA-256](./SHA256SUMS-source.txt)
</div>

## Phase A desktop workbench

NodeDeck manages Linux VPS, Alpine NAT and local Mihomo through Rust. Phase A delivers a frameless Tauri v2 shell, native tray, 56 IPC commands and a React 19 placeholder showing the version, runtime mode and window controls. Phase B builds the application views on the [IPC contract](./frontend/src/types/ipc.ts) and [transport adapter](./frontend/src/services/api.ts).

The domain crate owns node normalization, costs, expiry, rule descriptions, audit history, offline QR and exports. The core crate handles configuration, SSH, PTY, tunnels, provisioning and network requests. The desktop crate owns IPC, runtime sessions and native UI.

## Build and verify

Use Rust Stable, Node.js 24 and Python 3 for agent regression tests. Set `NODEDECK_TEST_PYTHON` to select an interpreter. Windows builds require MSVC, the Windows SDK and WebView2. Live server operations use system OpenSSH. See [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

~~~sh
npm --prefix frontend ci
npm --prefix frontend run typecheck
npm --prefix frontend run build
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p nodedeck-desktop
cargo build --release -p nodedeck-desktop
~~~

Both builds embed `frontend/dist` by default. Run `.\target\release\NodeDeck.exe --demo` for a memory-only sandbox with RFC 5737 addresses. For hot reload, start `npm --prefix frontend run dev`, then `cargo run -p nodedeck-desktop --no-default-features -- --demo` in another terminal.

## Runtime and data

A `--demo` launch locks the process to simulated operations, including exports and terminal I/O. `NODEDECK_DATA_DIR` redirects local storage and allows live operations. Either launch option permits side-by-side instances. Normal launches use a single instance.

The local files are `config.json`, `exports/` and per-account `profiles/`. The tray preference `minimizeToTray` accepts the legacy key `closeToTray`. Live commands contact configured machines, local Mihomo, account portals, subscription URLs, diagnostic endpoints, DNS services or official installation sources. Link, QR and export generation run locally.

## 🔐 Public SHA-256 Verification

Security-critical source file hashes are published in **[`SHA256SUMS-source.txt`](./SHA256SUMS-source.txt)** covering the remote agents (`remote_agent.py`, `remote_agent_alpine.sh`), core SSH/config/tunnel/PTY/provisioning modules, offline exporter, QR generator, and stress/privacy test suite.

---

## 📄 License & Disclaimer

Released under the [MIT License](./LICENSE). See [CONTRIBUTING.md](./CONTRIBUTING.md) and [docs/MODULE_INDEX.md](./docs/MODULE_INDEX.md) for architecture and contribution rules.

> **Disclaimer**: NodeDeck is built for legitimate personal Linux server administration, local proxy tooling visualization, network diagnostics, and infrastructure tracking. Users are solely responsible for complying with applicable local laws and service provider terms.
