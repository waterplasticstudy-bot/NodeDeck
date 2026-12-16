<div align="center">
<img src="./frontend/public/app-icon.png" width="92" alt="NodeDeck Logo" />

# NodeDeck 2.1

[简体中文](./README.md) · [English](./README_EN.md) · [Module index](./docs/MODULE_INDEX.md) · [SHA-256](./SHA256SUMS-source.txt)
</div>

## Desktop Ops Workbench (v2.1 · Pure-Rust Core + Tauri v2)

NodeDeck manages Linux VPS, Alpine NAT, and local Mihomo through a pure-Rust backend. v2.1 delivers a frameless Liquid Glass Tauri v2 shell, native tray, 74 typed IPC commands, and all 10 operational views built on the [IPC contract](./frontend/src/types/ipc.ts) and [transport adapter](./frontend/src/services/api.ts) — featuring **24/7 gap-free live telemetry stitching**, **denoised monotone cubic SVG & mirrored throughput charts**, and a **Tri-Carrier Quality Probe (CT / CU / CM RTT, loss, kernel TCP retransmits & NIC drops)**.

The domain crate owns node normalization, costs, expiry, rule descriptions, zero-jitter audit rates, five-tier member sharing detection, **zero-dep RFC 6234 SHA-256 & IANA SSRF probe validation**, **pure-Rust fixed UTC grid aggregation, segment-aware LTTB decimation, probe scoring, and 3s trial-vs-baseline evaluation**, offline QR, and exports. The core crate handles configuration, 4 MiB-capped sanitized local `telemetry_cache.json`, concurrent multi-node scanning, untruncated single-member disconnect, hardened multiplexed SSH, **decoupled v3 telemetry & tri-carrier probe daemons (Python 3 stdlib + Alpine BusyBox POSIX, 30s sampling, 4 MiB disk cap, <20 MB/31d budget, embedded SSH stdin SHA-256 atomic deploy with zero `curl | sh`)**, paginated v2 stitching, PTY, tunnels, provisioning, and network requests. The desktop crate owns IPC, window-visibility and deploy-progress events, runtime sessions, and native UI.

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

The local files are `config.json`, `telemetry_cache.json` (4 MiB-capped isolated snapshot/history cache), `exports/`, and per-account `profiles/`. Remote VPS/Alpine v3 telemetry daemons run decoupled from `sing-box` and member ledgers under `/var/lib/nodedeck/` with 30s continuous sampling, configurable retention (1–30 days), a 4 MiB hard disk cap, `<20 MB` 31-day probe budget, low-disk hysteresis auto-trimming, and manual cleanup controls. The tray preference `minimizeToTray` accepts the legacy key `closeToTray`. Live commands contact configured machines, local Mihomo, account portals, subscription URLs, diagnostic endpoints, DNS services or official installation sources. Link, QR and export generation run locally.

## 🔐 Public SHA-256 Verification

Security-critical source file hashes are published in **[`SHA256SUMS-source.txt`](./SHA256SUMS-source.txt)** covering the remote agents & v3 telemetry daemons (`remote_agent.py`, `remote_agent_alpine.sh`, `nodedeck_telemetry_v3.py`, `nodedeck_telemetry_alpine.sh`), core SSH/config/probe/tunnel/PTY/provisioning modules, domain probe policy & aggregator, offline exporter, QR generator, and stress/privacy test suite.

---

## 📄 License & Disclaimer

Released under the [MIT License](./LICENSE). See [CONTRIBUTING.md](./CONTRIBUTING.md) and [docs/MODULE_INDEX.md](./docs/MODULE_INDEX.md) for architecture and contribution rules.

> **Disclaimer**: NodeDeck is built for legitimate personal Linux server administration, local proxy tooling visualization, network diagnostics, and infrastructure tracking. Users are solely responsible for complying with applicable local laws and service provider terms.
