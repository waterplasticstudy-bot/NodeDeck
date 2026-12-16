<div align="center">
<img src="./frontend/public/app-icon.png" width="92" alt="NodeDeck Logo" />

# NodeDeck 2.1

[简体中文](./README.md) · [English](./README_EN.md) · [模块索引](./docs/MODULE_INDEX.md) · [SHA-256](./SHA256SUMS-source.txt)
</div>

## 桌面运维工作台（v2.1 · 全 Rust 核心 + Tauri v2）

NodeDeck 通过纯 Rust 内核管理 Linux VPS、Alpine NAT 与本机 Mihomo。当前版本提供 Tauri v2 无边框极简晶透 Liquid Glass 界面、系统托盘、74 个强类型 IPC 命令与全部 10 个业务视图，内置 **24/7 独立遥测零断档无缝缝合**、**纯 SVG 单调样条降噪与镜面吞吐图**，以及 **三网质量探针（电信/联通/移动延迟、丢包、Linux 内核 TCP 重传与网卡丢弃）**。

- `nodedeck-domain` 负责节点池、去重账单、到期评估、导入、路由规则语义标注、零抖动连接审计与五级成员防共用判定（IPv4 `/24`+`/16` & IPv6 `/64`+`/48` 地址池分层、中转 IP 排除、CIDR 白名单与多帧持续确认）、**零依赖 RFC 6234 SHA-256 / IANA SSRF 防护策略**、**纯 Rust 固定 UTC 网格聚合 / 分断感知 LTTB 抽稀 / 三网质量评分与 3 秒基线对比裁决**、离线分享链接、二维码与三种客户端配置导出。
- `nodedeck-core` 负责并发多路复用 SSH（只读重试/节点退避/空闲回收）、配置事务、严格 4 MiB 上限脱敏 `telemetry_cache.json`、全节点并发巡检、单成员全量精准断连、**独立于 sing-box 与成员账本的 v3 遥测/三网探针守护（Python 3 stdlib + Alpine BusyBox 双引擎、30s 连续采样、4 MiB 磁盘硬上限、31 天 < 20 MB 省流预算、嵌入式 SSH stdin SHA-256 原子部署，零 `curl | sh`）**、旧 v2 分页直读无缝缝合、网络请求、远端安装、隧道和 PTY。
- `nodedeck-desktop` 负责桌面生命周期、托盘隐藏停询事件、真实与演示会话、IPC、托盘与保存对话框。
- 前端通过 `api` 调用 Rust。命令参数、结果、事件和传输适配器见 [IPC 契约](./frontend/src/types/ipc.ts) 和 [API](./frontend/src/services/api.ts)。

## 构建与检查

使用 Rust Stable、Node.js 24 和 Python 3。Windows 需要 MSVC、Windows SDK 与 WebView2。实际运维使用系统 OpenSSH。Python 用于本地探针回归测试，可用 `NODEDECK_TEST_PYTHON` 指定解释器。平台依赖见 [Tauri 开发环境](https://v2.tauri.app/start/prerequisites/)。

~~~sh
npm --prefix frontend ci
npm --prefix frontend run typecheck
npm --prefix frontend run build
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p nodedeck-desktop
cargo build --release -p nodedeck-desktop
~~~

默认构建将 `frontend/dist` 嵌入 Debug 和 Release 程序。Windows 演示启动命令为 `.\target\release\NodeDeck.exe --demo`。开发热更新使用两个终端，先运行 `npm --prefix frontend run dev`，再运行 `cargo run -p nodedeck-desktop --no-default-features -- --demo`。

## 本机数据与网络

启动参数 `--demo` 将进程锁定为内存沙箱，使用 RFC 5737 示例地址。模拟配置、导出、向导与终端仅在本次会话内有效。单独设置 `NODEDECK_DATA_DIR` 会覆盖配置、导出和浏览器资料目录，该模式可执行真实运维。两种启动方式均允许与常规单实例并行。

常规模式读取既有 `config.json`，支持 UTF-8 BOM、旧字段和扩展数据。`minimizeToTray` 兼容旧的 `closeToTray`。启用时关闭主窗会隐藏到托盘，可从托盘显示窗口、切换 Mihomo 模式或退出。

| 功能 | 数据位置或通信目标 |
| --- | --- |
| 节点、账号、偏好及导出方案 | 本地 `config.json`（历史快照独立存于 `telemetry_cache.json`），默认导出写入 `exports/`，另存为使用原生对话框 |
| VPS 硬盘持久化历史、三网探针与防共用账本 | 远端 `/var/lib/nodedeck/{traffic_ledger.json,metrics_v3.jsonl,probe_v3.jsonl,probe_targets.json,storage_policy.json}`（默认 7 天滚动清理、4 MiB 磁盘硬上限、月探针省流预算 `<20 MB`、低盘自动裁剪，保留原账本零覆盖） |
| 账号独立窗口和订阅更新 | 本地 `profiles/`，用户指定的网址和订阅地址 |
| VPS、NAT、面板与终端 | OpenSSH 连接用户配置的节点，面板隧道绑定回环地址 |
| Mihomo、IP 体检、DNS 与安装 | 本机控制器，按操作访问诊断端点、DNS 服务或官方软件源 |
| 分享、QR、导出预览 | Rust 本地计算，应用资源随安装包提供 |

## 🔐 公开 SHA-256 哈希校验

- **关键安全模块与远端脚本源码哈希**：见 **[`SHA256SUMS-source.txt`](./SHA256SUMS-source.txt)**，覆盖远端采集与 v3 探针脚本（`crates/nodedeck-core/assets/{remote_agent.py,remote_agent_alpine.sh,nodedeck_telemetry_v3.py,nodedeck_telemetry_alpine.sh}`）、核心通信/配置/遥测探针编排/隧道/终端/安装模块以及离线导出与隐私门禁测试源码。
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
