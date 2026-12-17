<div align="center">
<img src="./frontend/public/app-icon.png" width="92" alt="NodeDeck Logo" />

# NodeDeck v2.2.1

**Windows-First Pure-Rust + Tauri v2 Multi-Node Ops & Tri-Carrier Probe Workbench**

[简体中文](./README.md) · [English](./README_EN.md) · [Releases](https://github.com/waterplasticstudy-bot/NodeDeck/releases/latest) · [Module index](./docs/MODULE_INDEX.md) · [SHA-256](./SHA256SUMS-source.txt)
</div>

---

## 🖼️ Interface Preview (v2.2.1 · Demo Sandbox)

> All screenshots below are captured with `NodeDeck.exe --demo` using RFC 5737 documentation IPs only.

| Light Pearl (Single-Node Overview) | Obsidian Dark (Single-Node Overview) |
| :---: | :---: |
| ![Overview Light](./docs/screenshots/overview-light.png) | ![Overview Dark](./docs/screenshots/overview-dark.png) |

| Tri-Carrier Probe (5-Segment Score · Jitter · Loss · TCP Retransmits) | All-Nodes Fleet (Multi-Node Monitoring · Live Sparklines) |
| :---: | :---: |
| ![Tri-Carrier Probe](./docs/screenshots/probe-tri-carrier.png) | ![Fleet Monitoring](./docs/screenshots/fleet-monitoring.png) |

<p align="center">
  <img src="./docs/screenshots/audit-storage.png" width="88%" alt="Traffic Audit and Unified Storage Maintenance" />
  <br />
  <sub>Traffic Audit & Unified Remote/Local Storage Maintenance Center</sub>
</p>

---

## 🚀 Overview (v2.2.1 · Pure-Rust Core + Tauri v2)

NodeDeck manages Linux VPS, Alpine NAT, and local Mihomo through a pure-Rust backend. v2.2.1 delivers a frameless Liquid Glass Tauri v2 shell, native tray, **79 typed IPC commands**, and all 10 operational views built on the [IPC contract](./frontend/src/types/ipc.ts) and [transport adapter](./frontend/src/services/api.ts):

- **Multi-Node Background Monitoring & Zero-Flash Switching**: Tiered background polling (active full + background 30s light, max concurrency 4, automatic pause when minimized/hidden), per-node `useSyncExternalStore` frame cache for gap-free zero-flash node switching, and root-cause fixes eliminating switch-time 100% CPU spikes and false throughput bursts.
- **24/7 Decoupled v3 Telemetry & Tri-Carrier Quality Probe**: Standalone Python 3 stdlib & Alpine BusyBox POSIX daemons (UTC 30s aligned sampling, 4 MiB hard disk cap, `<20 MB`/31d budget, embedded SSH stdin SHA-256 atomic deploy with zero `curl | sh`), 4-region × dual-protocol persistent presets, revision preservation on unchanged targets, deduped single-slot loss bars with focus dimming, kernel TCP retransmit charts, and remote daemon upgrade alerts.
- **Zero-Jitter Audit & Unified Storage Center**: Five-tier member anti-sharing engine (IPv4 `/24`+`/16` & IPv6 `/64`+`/48` pools, relay exclusion, CIDR allowlists, multi-frame confirmation), untruncated single-member disconnect, 4-state remote storage health, configurable retention pruning, and protected manual cleanup (`traffic_ledger.json` & `config.json` safeguarded).

## 💻 Platform Focus

- **Windows x64 (Flagship)**: Single-file portable `NodeDeck-windows-x64.exe` (~9.2 MB) and `NodeDeck-windows-x64-portable.zip` on [GitHub Releases](https://github.com/waterplasticstudy-bot/NodeDeck/releases/latest).
- **macOS (Community Build)**: Automated GitHub Actions tarballs (`arm64` / `x64`, unsigned open-source builds).
- **Mobile Roadmap**: Pure-Rust `nodedeck-domain` / `nodedeck-core` (`russh`) + responsive UI (`>=390px`) can be ported to **Android** (Tauri v2 Android) and **HarmonyOS** (`ArkWeb` + `ohos-rs`); **iOS** is intentionally out of scope.

## 🛠️ Build and Verify

Use Rust Stable, Node.js 24 and Python 3 for agent regression tests. Set `NODEDECK_TEST_PYTHON` to select an interpreter. Windows builds require MSVC, the Windows SDK and WebView2. Live server operations use system OpenSSH. See [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

~~~sh
npm --prefix frontend ci
npm --prefix frontend run typecheck
node --experimental-strip-types --test frontend/tests/probePresentation.test.mjs
npm --prefix frontend run build
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p nodedeck-desktop
~~~

Both builds embed `frontend/dist` by default. Run `.\target\release\NodeDeck.exe --demo` for a memory-only sandbox with RFC 5737 addresses. For hot reload, start `npm --prefix frontend run dev`, then `cargo run -p nodedeck-desktop --no-default-features -- --demo` in another terminal.

## 🔐 Public SHA-256 Verification

Security-critical source file hashes are published in **[`SHA256SUMS-source.txt`](./SHA256SUMS-source.txt)** covering the 4 remote agents & v3 telemetry daemons, core SSH/config/probe/tunnel/PTY/provisioning modules, domain probe policy & aggregator, offline exporter, QR generator, and stress/privacy test suite.

---

## 📄 License & Disclaimer

Released under the [MIT License](./LICENSE). See [CONTRIBUTING.md](./CONTRIBUTING.md) and [docs/ENGINEERING_RULES.md](./docs/ENGINEERING_RULES.md) for architecture and contribution rules.

> **Disclaimer**: NodeDeck is built for legitimate personal Linux server administration, local proxy tooling visualization, network diagnostics, and infrastructure tracking. Users are solely responsible for complying with applicable local laws and service provider terms.
