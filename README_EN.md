<div align="center">
<img src="./frontend/public/app-icon.png" width="92" alt="NodeDeck Logo" />

# NodeDeck 2.1

[简体中文](./README.md) · [English](./README_EN.md) · [Module index](./docs/MODULE_INDEX.md) · [SHA-256](./SHA256SUMS-source.txt)
</div>

## Desktop Ops Workbench (v2.1 · Pure-Rust Core + Tauri v2)

NodeDeck manages Linux VPS, Alpine NAT, and local Mihomo through a pure-Rust backend. v2.1 delivers a frameless Liquid Glass Tauri v2 shell, native tray, 63 typed IPC commands, and all 10 operational views built on the [IPC contract](./frontend/src/types/ipc.ts) and [transport adapter](./frontend/src/services/api.ts).

The domain crate owns node normalization, costs, expiry, rule descriptions, zero-jitter audit rates, and five-tier member sharing detection (IPv4 `/24`+`/16` & IPv6 `/64`+`/48` carrier-pool tiering, managed relay IP exclusion, per-member CIDR whitelisting, and sustained multi-frame confirmation to eliminate CGNAT and dual-stack false positives), offline QR, and exports. The core crate handles configuration, sanitized local `telemetry_cache.json` persistence, concurrent multi-node overview scanning, untruncated single-member disconnect, hardened multiplexed SSH (read-only retry, per-node backoff, idle reaping), VPS/Alpine v2 disk history & IP tracking daemons (with configurable retention auto-pruning, 2 MB cap, low-disk guard, `restart`, `reset_member_month`, and manual cleanup), PTY, tunnels, provisioning, and network requests. The desktop crate owns IPC, window-visibility polling pause events, runtime sessions, and native UI.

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

The local files are `config.json`, `telemetry_cache.json` (isolated snapshot/history cache), `exports/`, and per-account `profiles/`. Remote VPS/Alpine v2 history daemons store bounded ring-buffered metrics and member IP concurrency logs under `/var/lib/nodedeck/` with configurable retention days (1–30 days), a 2 MB hard cap, low-disk auto-trimming, and manual cleanup controls. The tray preference `minimizeToTray` accepts the legacy key `closeToTray`. Live commands contact configured machines, local Mihomo, account portals, subscription URLs, diagnostic endpoints, DNS services or official installation sources. Link, QR and export generation run locally.

## 🔐 Public SHA-256 Verification

Security-critical source file hashes are published in **[`SHA256SUMS-source.txt`](./SHA256SUMS-source.txt)** covering the remote agents (`remote_agent.py`, `remote_agent_alpine.sh`), core SSH/config/tunnel/PTY/provisioning modules, offline exporter, QR generator, and stress/privacy test suite.

---

## 📄 License & Disclaimer

Released under the [MIT License](./LICENSE). See [CONTRIBUTING.md](./CONTRIBUTING.md) and [docs/MODULE_INDEX.md](./docs/MODULE_INDEX.md) for architecture and contribution rules.

> **Disclaimer**: NodeDeck is built for legitimate personal Linux server administration, local proxy tooling visualization, network diagnostics, and infrastructure tracking. Users are solely responsible for complying with applicable local laws and service provider terms.
