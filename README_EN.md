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

NodeDeck manages Linux VPS, Alpine NAT, and local Mihomo through a pure-Rust backend. v2.2.1 delivers a frameless Liquid Glass Tauri v2 shell, native tray, **90 typed IPC commands**, and all 10 operational views built on the [IPC contract](./frontend/src/types/ipc.ts) and [transport adapter](./frontend/src/services/api.ts):

- **Multi-Node Background Monitoring & Zero-Flash Switching**: Tiered background polling (active full + background 30s light, max concurrency 4, automatic pause when minimized/hidden), per-node `useSyncExternalStore` frame cache for gap-free zero-flash node switching, and root-cause fixes eliminating switch-time 100% CPU spikes and false throughput bursts.
- **History and navigation** show cached frames while refreshing stale windows. Users and Export share a lightweight inbound scan. Engine only queries the current node. Overview reuses the audit snapshot from its host poll.
- **Configuration export** saves reusable presets, matches member names across inbounds and supports Unicode filenames. Reorder self-hosted lines to set failover priority, select automatic latency testing, and choose direct or chained access per line. Batch templates accept `{member}` and `{device}`. Each file gets its own validation and save result. Overwrites keep up to 24 automatic backups in `exports/_backup_auto/`.
- **Two-line failover** applies to standalone YAML with two distinct direct hosts and no upstream dialer. The ordered group checks every 60 seconds with a 2-second timeout, even when idle. The optional latency group uses 250 ms tolerance. Check saved selections after reimporting. Switching affects new connections.
- **Experimental dual-stack TUN export** is opt-in under Configuration export. Select two distinct, direct public IPv4 inbounds in priority order. Enter the primary machine’s verified public IPv6 address without brackets to add it as the third route. An absent or invalid address produces a two-route preview with a warning. Failover runs every 60 seconds with a 2-second timeout. Latency checks run every 300 seconds with 250 ms tolerance. The preview masks credentials. Copy and save produce the complete configuration, with `-dual-stack-tun` appended to suggested filenames. Verify TUN permissions, DNS capture, voice calls and browser address exposure on the target device.
- **Shared egress** appears in Overview when both VPS roles have `SS-2022` in their notes and each front names a unique landing provider there. While Overview is visible with polling enabled, checks run about every five minutes. Each front uses temporary loopback forwards to compare the registered IPv4 address with two Cloudflare HTTPS responses, one requiring DNS. The landing only checks service and TCP/UDP listeners. Retry individual rows as needed. This covers the relay segment. Client selection and upstream DNS encryption need separate verification.
- Member and audit changes preserve custom routing. Configuration previews project allowed fields. Protect inbound exports because they still contain access credentials. New pause archives use `disabled_users.archive`. Legacy `disabled_users.json` stays readable and writable. Review directory contents before switching an existing installation to sing-box directory loading.
- **Tri-carrier probes** overlay solid ICMP and dashed TCPing lines on one time axis, show the handshake delta, recommend a line per carrier and support manual bidirectional traces. The 15-minute chart uses each carrier’s actual sampling interval and preserves real gaps and loss events.
- **All nodes** defaults to responsive cards. Switch to the list for local TCP, WG latency, return paths, health, sample age and monthly quota. Both views use 20-slot resource or heat indicators and distinguish pure WG gateways from lightly sampled proxies. The event drawer tracks loss, retransmission, outages, recovery, stale handshakes and rising member risk.
- **Tunnels and LAN** matches unique eight-character public-key prefixes and checks handshakes under 180 seconds, MTU 1320, TCPMSS in both directions, WG bindings for business traffic and DNS, and public-interface binding for Reality handshakes. A manual 1292-byte DF echo checks the private path.
- **Member presence** shows online counts alongside sharing alerts in Overview and Traffic Audit. Each connected member has a connection count, transfer rates and a trend line. Expand the offline group for last activity. Disabled, failed and expired samples show an unknown status.
- **Zero-Jitter Audit & Unified Storage Center**: Five-tier member anti-sharing engine (IPv4 `/24`+`/16` & IPv6 `/64`+`/48` pools, relay exclusion, CIDR allowlists, multi-frame confirmation), untruncated single-member disconnect, 4-state remote storage health, configurable retention pruning, and protected manual cleanup (`traffic_ledger.json` & `config.json` safeguarded).

The probe drawer offers ICMP and TCP presets for Nanjing (Jiangsu), Nanchang (Jiangxi), South, East, North and Southwest China. The global template can enable both protocols. Older configurations default to one protocol. Saving the global template preserves node overrides unless you select the overwrite option. A node can save independent targets or resume following the template. The cadence is global. Set `probePolicy.probeNodeIds` to limit participation by node ID. Disable a deployed node's remote probes before removing it from the list. Host telemetry runs independently.

Select a detected physical interface or system routing in the probe drawer. The East China TCP preset uses carrier websites on port 443. DNS answers vary by region. Run a three-second trial on one node or all participating nodes to compare RTT, jitter and loss with a local 24-hour baseline. Host-wide TCP retransmission statistics require at least 50 outgoing segments.

The Python v3 daemon collects metrics every 30 seconds. A separate probe thread reacts to `SIGHUP` and caches DNS answers for five minutes, preferring IPv4. The daemon validates all DNS answers. On timeout, refusal or unreachable status, the original outcome is preserved and the next scheduled round uses another same-family address if available. No extra probes are sent. DNS failures do not count as packet loss and changes of address break jitter pairs. In automatic mode the visible node detail view refreshes its summary every minute. Summaries are marked stale after 150 seconds and stop generating live alerts. Budget mode starts at 60 seconds for ICMP, 240 for IPv4 TCPing and 300 for IPv6 TCPing. Dual mode scales these intervals to fit a modeled 18.9 MB per node over 31 days. Failures before transmission incur no charge. The 60-second high-frequency mode has a separate counter. Dual sampling and explicit egress require the matching Python daemon. Alpine POSIX supports one protocol and system routing. The remote history cap is 4 MiB.

The local `telemetry_cache.json` holds up to 4 MiB of sanitized snapshots and events. `v3_mirror/` stores up to 16 MiB of compressed history keyed by node, binding and stream. Both respect `NODEDECK_DATA_DIR` and the clear-cache action. The desktop hydrates local history before requesting incremental gzip pages with a 60-second overlap. Legacy and Alpine agents retain line-based paging. Demo sessions use memory only.

Windows caches physical routes for 60 seconds and rechecks after adapter or binding changes, connection failures and manual refreshes. If the service port is unset, NodeDeck first tries a synchronized TCP inbound. It reports the count and median of successful handshakes. Switching carriers can reuse a five-minute outbound trace. The return trace uses the configured interface or the default physical adapter and can retry an unanswered UDP trace with ICMP. CN2 GIA/GT and Unicom 4837/9929 labels are offline inferences.

Export presets cover universal, operations desktop, daily desktop and domestic mobile use. The mobile preset routes captive portal checks and push services directly and disables LAN sharing, process matching and the operations channel. Direct entry domains and custom exceptions bypass Fake-IP. Private network rules are available offline.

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

Security-critical source file hashes are published in **[`SHA256SUMS-source.txt`](./SHA256SUMS-source.txt)** covering remote agents, relay checks, v3 telemetry daemons, core SSH/config/probe/tunnel/PTY/provisioning modules, domain probe policy and aggregator, offline exporter, QR generator, and stress/privacy tests.

---

## 📄 License & Disclaimer

Released under the [MIT License](./LICENSE). See [CONTRIBUTING.md](./CONTRIBUTING.md) and [docs/ENGINEERING_RULES.md](./docs/ENGINEERING_RULES.md) for architecture and contribution rules.

> **Disclaimer**: NodeDeck is built for legitimate personal Linux server administration, local proxy tooling visualization, network diagnostics, and infrastructure tracking. Users are solely responsible for complying with applicable local laws and service provider terms.
