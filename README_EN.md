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

NodeDeck manages Linux VPS, Alpine NAT, and local Mihomo through a pure-Rust backend. v2.2.1 delivers a frameless Liquid Glass Tauri v2 shell, native tray, **83 typed IPC commands**, and all 10 operational views built on the [IPC contract](./frontend/src/types/ipc.ts) and [transport adapter](./frontend/src/services/api.ts):

- **Multi-Node Background Monitoring & Zero-Flash Switching**: Tiered background polling (active full + background 30s light, max concurrency 4, automatic pause when minimized/hidden), per-node `useSyncExternalStore` frame cache for gap-free zero-flash node switching, and root-cause fixes eliminating switch-time 100% CPU spikes and false throughput bursts.
- **Tri-carrier probes** offer ICMP and TCPing side by side, multi-node comparisons and manual bidirectional traces. The 15-minute chart uses each carrier’s actual sampling interval and preserves real gaps and loss events.
- **All nodes** defaults to responsive cards. Switch to the list for local TCP, WG latency, return paths, health, sample age and monthly quota. Both views use 20-slot resource or heat indicators and distinguish pure WG gateways from lightly sampled proxies. The event drawer tracks loss, retransmission, outages, recovery, stale handshakes and rising member risk.
- **Tunnels and LAN** matches unique eight-character public-key prefixes and checks handshakes under 180 seconds, MTU 1320, TCPMSS in both directions, WG bindings for business traffic and DNS, and public-interface binding for Reality handshakes. A manual 1292-byte DF echo checks the private path.
- **Member presence** shows online counts alongside sharing alerts in Overview and Traffic Audit. Each connected member has a connection count, transfer rates and a trend line. Expand the offline group for last activity. Disabled, failed and expired samples show an unknown status.
- **Zero-Jitter Audit & Unified Storage Center**: Five-tier member anti-sharing engine (IPv4 `/24`+`/16` & IPv6 `/64`+`/48` pools, relay exclusion, CIDR allowlists, multi-frame confirmation), untruncated single-member disconnect, 4-state remote storage health, configurable retention pruning, and protected manual cleanup (`traffic_ledger.json` & `config.json` safeguarded).

The probe drawer offers ICMP and TCP presets for Nanjing (Jiangsu), Nanchang (Jiangxi), South, East, North and Southwest China. The global template can enable both protocols. Older configurations default to one protocol. Saving the global template replaces target overrides for the indicated nodes. A node can save independent targets or resume following the template. The cadence is global. Set `probePolicy.probeNodeIds` to limit participation by node ID. Disable a deployed node's remote probes before removing it from the list. Host telemetry runs independently.

The drawer shows the selected node's configured egress. The East China TCP preset uses carrier websites on port 443. DNS answers can vary by region, so each sample measures the round trip to the resolved endpoint. After updating the Linux Python daemon, map each node ID to its interface in `probePolicy.egressInterfaces` in `config.json`, then save and apply the targets in the drawer. Unconfigured nodes use system routing. A failed interface binding reports an error.

The Python v3 daemon collects host metrics on 30-second UTC boundaries. Budget mode schedules ICMP every 60 seconds and TCPing every 240 seconds for IPv4 or 300 seconds for IPv6. Both protocols share a modeled 18.9 MB allowance per node over 31 days. A full dual schedule can exhaust it early. Probes that exceed the remaining allowance pause until reset. High-frequency mode uses a 60-second interval. Dual sampling and explicit egress require the matching Python daemon. Alpine POSIX supports one protocol. The 4 MiB remote limit covers history in `/var/lib/nodedeck/v3/{metrics_history.jsonl,probe_history.jsonl}` and protects the traffic ledger.

Windows verifies the route and binds the physical source address for three TCP handshakes to the service port. It reports the median or an explicit reason why direct access could not be verified. Manual diagnostics pair local `tracert` with remote `mtr` or `traceroute` on the selected interface or `eth0`. Hop signatures are offline estimates. Comparisons and fleet summaries follow the configured primary protocol.

Mesh checks reuse SSH and query individual public WireGuard fields. Remote `jq` projects only binding and detour evidence. Missing tools leave affected checks pending. Both low-frequency latency sampling and manual DF checks bind to the WG device and target a private single-host peer. The clearable event history contains only node IDs, timestamps and categories. Events and verified direct samples share the 4 MiB local cache.

## 💻 Platform Focus

- **Windows x64 (Flagship)**: Single-file portable `NodeDeck-windows-x64.exe` (~9.2 MB) and `NodeDeck-windows-x64-portable.zip` on [GitHub Releases](https://github.com/waterplasticstudy-bot/NodeDeck/releases/latest).
- **macOS (Community Build)**: Automated GitHub Actions tarballs (`arm64` / `x64`, unsigned open-source builds).
- **Mobile Roadmap**: Pure-Rust `nodedeck-domain` / `nodedeck-core` (`russh`) + responsive UI (`>=390px`) can be ported to **Android** (Tauri v2 Android) and **HarmonyOS** (`ArkWeb` + `ohos-rs`); **iOS** is intentionally out of scope.

## 🛠️ Build and Verify

Use Rust Stable, Node.js 24 and Python 3 for agent regression tests. Set `NODEDECK_TEST_PYTHON` to select an interpreter. Windows builds require MSVC, the Windows SDK and WebView2. Live server operations use system OpenSSH. See [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

~~~sh
npm --prefix frontend ci
npm --prefix frontend run typecheck
node --test frontend/tests/*.mjs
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
