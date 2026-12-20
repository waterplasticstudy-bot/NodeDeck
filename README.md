<div align="center">
<img src="./frontend/public/app-icon.png" width="92" alt="NodeDeck Logo" />

# NodeDeck v2.2.1

**面向 Windows 桌面端主推的纯 Rust + Tauri v2 多节点运维与三网探针工作台**

[简体中文](./README.md) · [English](./README_EN.md) · [下载发行版](https://github.com/waterplasticstudy-bot/NodeDeck/releases/latest) · [模块索引](./docs/MODULE_INDEX.md) · [SHA-256](./SHA256SUMS-source.txt)
</div>

---

## 🖼️ 界面演示（v2.2.1 · 演示沙箱实拍）

> 以下全部截图均使用 `NodeDeck.exe --demo` 内置 RFC 5737 虚构演示数据实拍，不含任何真实服务器地址。

### 单节点实时概览（浅色晶透 / 深色曜石 Liquid Glass）

| 浅色晶透模式（Light Pearl） | 深色曜石模式（Obsidian Dark） |
| :---: | :---: |
| ![单节点概览浅色](./docs/screenshots/overview-light.png) | ![单节点概览深色](./docs/screenshots/overview-dark.png) |

### 三网质量探针 · 全部节点多机监测 · 统一存储维护中心

| 三网质量探针（5 段评分 · 抖动 · 丢包 · TCP 重传） | 全部节点一览（多节点并发监测 · 实时 Sparkline） |
| :---: | :---: |
| ![三网质量探针](./docs/screenshots/probe-tri-carrier.png) | ![全部节点一览](./docs/screenshots/fleet-monitoring.png) |

<p align="center">
  <img src="./docs/screenshots/audit-storage.png" width="88%" alt="流量审计与统一存储维护中心" />
  <br />
  <sub>流量与审计 · 远端 v3 历史与本机缓存统一存储维护中心</sub>
</p>

---

## 🚀 核心特性（v2.2.1 · 全 Rust 核心 + Tauri v2）

NodeDeck 通过纯 Rust 内核管理 Linux VPS、Alpine NAT 与本机 Mihomo。当前版本提供 Tauri v2 无边框极简晶透 Liquid Glass 界面、系统托盘、83 个强类型 IPC 命令与 10 个业务视图。

- **多节点同步监测与零闪烁切机**：支持全节点后台分级监测（活跃节点全量采集、后台节点 30s 轻量轮询、并发≤4、托盘/最小化自动停询与恢复回填）；基于 `useSyncExternalStore` + per-node 帧缓存实现切机零闪烁与曲线连贯，根治切 VPS CPU 100% 假峰与瞬时吞吐假峰。
- **三网探针**支持六大区预设、ICMP 与 TCPing 双协议对照、多机同屏和按需双向路由。15 分钟曲线按实际探测周期连接，缺测与丢包保留断点。线路标签由本地跳点特征推断。
- **全部节点一览**默认显示自适应卡片墙，可切换双视角列表。资源、流量、三网延迟和丢包使用 20 槽分格。纯 WireGuard 网关显示对端活跃度，代理节点区分轻采和采集失败。事件日志记录丢包、重传、离线与恢复、握手超时及成员风险升级。
- **隧道与内网**按 8 位公钥前缀关联节点，检查握手是否小于 180 秒、MTU 是否为 1320、双向 TCPMSS、业务出站和 DNS 的 WG 绑定、Reality 握手的公网网卡绑定。可手动对内网对端执行 1292 B DF 回显测试。
- **成员在线**：总览和流量审计同时显示在线人数与共用提醒。在线成员展示连接数、上下行速率和趋势，展开离线组可查看上次活动。审计关闭、采集失败或样本过期时显示「状态未知」。
- **零抖动流量审计与统一存储治理**：五级成员防共用判定（IPv4 `/24`+`/16` & IPv6 `/64`+`/48` 地址池分层、中转 IP 排除、CIDR 白名单与多帧持续确认）、单成员全量精准断连；远端 v3/v2 四态存储健康检查、按保留天数滚动裁剪与一键安全清理（硬保护 `traffic_ledger.json` 与 `config.json`）。
- **三 Crate 清晰解耦架构**：
  - `nodedeck-domain`：节点池、账单到期、路由规则语义化、防共用判定、零依赖 RFC 6234 SHA-256 / IANA SSRF 防护、纯 Rust 固定 UTC 网格聚合 / LTTB 抽稀 / 三网评分与 3 秒测速裁决、离线分享链接、QR 与三种客户端配置导出。
  - `nodedeck-core`：并发多路复用 SSH、配置事务、严格 4 MiB 上限脱敏 `telemetry_cache.json`、v3 探针编排、旧 v2 分页直读无缝缝合、Mihomo 联动、隧道与 PTY。
  - `nodedeck-desktop`：Tauri v2 桌面壳、系统托盘、窗口可见性停询、真实与 `--demo` 沙箱会话及 83 条强类型 IPC（契约见 [IPC 契约](./frontend/src/types/ipc.ts) 与 [API](./frontend/src/services/api.ts)）。

## 💻 下载与平台支持

| 平台 | 当前状态 | 说明 |
| :--- | :--- | :--- |
| **Windows x64** | **主推 · 正式发行** | 前往 [GitHub Releases](https://github.com/waterplasticstudy-bot/NodeDeck/releases/latest) 下载 `NodeDeck-windows-x64.exe`（单文件约 9.2 MB）或便携包 `NodeDeck-windows-x64-portable.zip`，双击即可运行；加 `--demo` 参数免配置体验演示沙箱 |
| **macOS (arm64 / x64)** | 社区构建 | 随 Releases 附带自动化打包产物（开源未付费公证，首次运行按系统提示放行） |
| **Android / 鸿蒙** | 可行规划中 | 核心 `nodedeck-domain` / `nodedeck-core`（纯 Rust + `russh`）与响应式前端已预留移动端解耦，后续优先评估 Android（Tauri v2 Android）与鸿蒙（ArkWeb + `ohos-rs`）侧载方案 |
| **iOS** | 不计划适配 | 受 Apple 签名与后台限制，不投入 iOS 适配，专注打磨 Windows 主力桌面体验 |

## 🛠️ 构建与检查

使用 Rust Stable、Node.js 24 和 Python 3。Windows 需要 MSVC、Windows SDK 与 WebView2。实际运维使用系统 OpenSSH。Python 用于本地探针回归测试，可用 `NODEDECK_TEST_PYTHON` 指定解释器。平台依赖见 [Tauri 开发环境](https://v2.tauri.app/start/prerequisites/)。

~~~sh
npm --prefix frontend ci
npm --prefix frontend run typecheck
node --test frontend/tests/*.mjs
npm --prefix frontend run build
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p nodedeck-desktop
~~~

默认构建将 `frontend/dist` 嵌入 Debug 和 Release 程序。Windows 演示启动命令为 `.\target\release\NodeDeck.exe --demo`。开发热更新使用两个终端，先运行 `npm --prefix frontend run dev`，再运行 `cargo run -p nodedeck-desktop --no-default-features -- --demo`。

## 📂 本机数据与网络

在“节点总览 → 三网探针 → 目标设置与测速”选择江苏 · 南京、江西 · 南昌、华南、华东、华北或西南，再选 ICMP 或 TCPing。全局模板可开启双协议同测，旧配置默认单协议。“全局模板”保存时会替换提示范围内的单机目标。“仅当前节点”可单独保存或选择“跟随全局”。采样档位由全局模板管理。可通过 `probePolicy.probeNodeIds` 限定参与的节点 ID。移除已部署节点前，先在该节点停用三网目标；主机遥测可持续运行。

三网探针抽屉显示当前节点的探测出口。华东 TCPing 预设使用三家运营商网站的 443 端口，实际目的地址随 DNS 调度变化。数值为线路机到该端点的 TCP 握手往返时间。Linux Python 守护升级后可在 `config.json` 的 `probePolicy.egressInterfaces` 中按节点 ID 指定网卡，再到抽屉保存并应用。未指定时跟随系统路由，指定网卡不可用时报告失败。

Python v3 守护每 30 秒采集主机指标。省流档下，ICMP 每 60 秒一次，TCPing 在 IPv4 上每 240 秒一次，在 IPv6 上每 300 秒一次。两种协议共享每节点 31 天 18.9 MB 主动探测模型额度，预留其余空间给解析等开销。全三网同测可能提前用完额度，余量不足的探测暂停至重置。高频档按 60 秒运行。Alpine POSIX 守护支持单协议。启用双协议或指定出口前需要匹配当前 Python 守护版本。

链路条区分本机直连、线路机和 WG 隧道。Windows 绑定物理网卡源地址，对业务端口做三次 TCP 握手取中位数。发现虚拟路由或无法验证时显示原因。手动路由体检使用本机 `tracert`，回程由线路机绑定指定网卡或 `eth0` 运行 `mtr` 或 `traceroute`。三线对比和一览使用策略主协议。

隧道体检复用 SSH，按字段读取 WG 公共信息。远端 `jq` 仅投影接口和转发关系，缺少工具时相关检查显示待核。低频延迟和 DF 测试均限定 WG 接口与单主机私网对端。健康事件仅记录节点标识、时间与类别，可在一览页清空。事件和直连历史共同计入本机 4 MiB 缓存上限。

启动参数 `--demo` 将进程锁定为内存沙箱，使用 RFC 5737 示例地址。单独设置 `NODEDECK_DATA_DIR` 会覆盖配置、导出和浏览器资料目录，该模式可执行真实运维。两种启动方式均允许与常规单实例并行。

常规模式读取既有 `config.json`，支持 UTF-8 BOM、旧字段和扩展数据。`minimizeToTray` 兼容旧的 `closeToTray`。启用时关闭主窗会隐藏到托盘并自动暂停后台轮询，可从托盘恢复窗口、切换 Mihomo 模式或退出。

| 功能 | 数据位置或通信目标 |
| :--- | :--- |
| 节点、账号、偏好及导出方案 | 本地 `config.json`（历史快照独立存于 `telemetry_cache.json`），默认导出写入 `exports/`，另存为使用原生对话框 |
| VPS 硬盘持久化历史、三网探针与防共用账本 | 远端 `/var/lib/nodedeck/{traffic_ledger.json,v3/metrics_history.jsonl,v3/probe_history.jsonl,probe_targets.json,storage_policy.json}`（默认 7 天滚动清理、4 MiB 磁盘硬上限、月探针省流预算 `<20 MB`、低盘自动裁剪，保留原账本零覆盖） |
| 账号独立窗口和订阅更新 | 本地 `profiles/`，用户指定的网址和订阅地址 |
| VPS、NAT、面板与终端 | OpenSSH 连接用户配置的节点，面板隧道绑定回环地址 |
| Mihomo、IP 体检、DNS 与安装 | 本机控制器，按操作访问诊断端点、DNS 服务或官方软件源 |
| 分享、QR、导出预览 | Rust 本地计算，应用资源随安装包提供 |

## 🔐 公开 SHA-256 哈希校验

- **关键安全模块与远端脚本源码哈希**：见 **[`SHA256SUMS-source.txt`](./SHA256SUMS-source.txt)**，覆盖 4 份远端采集与 v3 探针脚本、核心通信/配置/遥测探针编排/隧道/终端/安装模块以及离线导出与隐私门禁测试源码。
  ```powershell
  Get-Content .\SHA256SUMS-source.txt | Where-Object { $_ -and $_ -notlike '#*' } | ForEach-Object {
    $expected, $file = $_ -split '\s+', 2
    $actual = (Get-FileHash $file.Trim() -Algorithm SHA256).Hash.ToLower()
    "{0}  {1}" -f ($(if ($actual -eq $expected.ToLower()) { 'OK  ' } else { 'FAIL' }), $file.Trim())
  }
  ```

---

## 🤝 参与贡献与免责声明

欢迎提交 Issue 与 Pull Request，工程与隐私规范请参阅 [CONTRIBUTING.md](./CONTRIBUTING.md) 与 [docs/ENGINEERING_RULES.md](./docs/ENGINEERING_RULES.md)。

> **免责声明**：本项目仅用于个人合法合规的 Linux 服务器运维、本机网络工具可视化管理、连通性诊断与多节点资产台账记录，请严格遵守所在国家与地区的法律法规。

## 📄 开源协议

本项目基于 [MIT License](./LICENSE) 开源。
