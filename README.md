<div align="center">

<img src="./crates/nodedeck-app/assets/app-icon.png" width="92" alt="NodeDeck Logo" />

# NodeDeck

**100% 纯 Rust · 零 WebView · 零遥测 · 无服务端的原生轻量桌面节点工作台**  
一站式管好你的 **本机 Mihomo / Clash（Zashboard 级 DIY）**、**Linux VPS / Alpine 家宽 NAT**、**`sing-box` 11 协议用户与从零一键搭建**、**纯离线全平台配置与二维码导出** 与 **多账号防串号续费中心**

[简体中文](./README.md) · [English](./README_EN.md) · [🔐 源码 SHA-256 校验清单](./SHA256SUMS-source.txt) · [📐 模块与架构索引](./docs/MODULE_INDEX.md)

![Version](https://img.shields.io/badge/Version-v2.0.0-007aff)
![Rust](https://img.shields.io/badge/100%25%20Pure%20Rust-eframe%20%2F%20egui%20%2F%20tokio-orange?logo=rust)
![WebView](https://img.shields.io/badge/WebView2-Zero%20%7C%20Native%20GPU-brightgreen)
![Memory](https://img.shields.io/badge/RAM-~67%20MB%20WS-blueviolet)
![Privacy](https://img.shields.io/badge/Telemetry-Zero%20%7C%20100%25%20Local-brightgreen)
![License](https://img.shields.io/badge/License-MIT-green)

</div>

---

## ✨ v2.0 全 Rust 零 WebView 架构亮点

**NodeDeck v2.0** 已彻底剥离 Tauri、WebView2、JavaScript、HTML/CSS 与 Node.js 构建链，全面重构为 **4-Crate 纯 Rust 原生桌面架构**（`nodedeck-domain` + `nodedeck-core` + `nodedeck-ui-kit` + `nodedeck-app`），Windows 仅需单个 ~8 MB 可执行文件，零外部运行时依赖：

| 核心指标 | v1.4 (Tauri + WebView2) | v2.0 (100% Pure Rust) | 实测提升 |
| :--- | :---: | :---: | :---: |
| **常驻物理内存 (Working Set)** | `570.7 MB` (含 6× WebView2) | **`~67 MB`** (0× WebView2) | **↓ 88.3% (8.5× 更省)** |
| **私有内存 (Private Bytes)** | `421.3 MB` | **`~96 MB`** | **↓ 77.2% (4.4× 更省)** |
| **OS 句柄 / 线程数** | `3,937` 句柄 / `240` 线程 | **`~380` 句柄 / `~19` 线程** | **↓ 90%+** |
| **1,000 节点 YAML 离线导出 + 校验** | `23.5 ms` (V8/JS) | **`~6.3 ms`** (Native Rust) | **3.7× 加速** |
| **主 VPS 长连接并发 RPC** | 单线程同步（慢操作阻塞 2.7s） | **ID 多路复用 + 线程池并发** | **慢请求不阻塞快请求 (`<3 ms`)** |
| **代码体量（含消除胶水与前端依赖）** | `40,243` 行 (双栈重复) | **`19,638` 行** (纯 Rust 4-Crate) | **精简 51.2%** |

无论你是刚入门的新手，还是同时维护多台机器的老玩家，**都不需要配齐“全家桶”才能用**：

- 🎭 **零基础先体验**：右上角随时点击 **「🧪 演示沙箱」**（或启动参数 `--demo`），不用任何服务器即可完整试用全部界面、图表与离线导出（内置 RFC 5737 虚构数据，绝不触碰真实配置）。
- 🚀 **从零搭建连接向导**：内置 5 步向导（环境体检 → 官方 `sing-box` 安装 → DoH 域名 A/AAAA 校验 → 11 协议含 Reality / Hysteria2 / TUIC / AnyTLS / Trojan / VLESS-WS-TLS 一键落地 → 即刻生成二维码与离线配置）。
- 💻 **只有本机 Clash / Mihomo**：直连 `127.0.0.1:9090`，原生低延迟管理策略组、延迟测速、连接监控与实时分流规则检索。
- 🖥️ **混合多机运维（主 VPS + Alpine NAT）**：原生 `vt100` + `portable-pty` 多标签 SSH 终端（含 64 KB/8 ms 帧合并背压与防误粘贴护栏）、零公网暴露 SSH `-L` 回环隧道面板、持久化成员流量与多出口一键切换。

---

## 🔒 零遥测 · 纯本地 · 不走任何服务端（透明声明）

> [!IMPORTANT]
> **NodeDeck 没有任何作者后端服务器、云端中转、订阅托管或数据收集接口。**  
> 你在软件中录入的 IP、密钥、订阅链接、导出的配置与账号沙箱 **100% 仅保存在你自己的电脑本地**，全程完全开源可审计，且 100% 向后兼容 v1.x `config.json`（含 UTF-8 BOM / 缺失或空字段容错 / 未知扩展字段无损保留）。

### 1. 本机数据落盘清单（支持 `NODEDECK_DATA_DIR` 环境变量隔离）
| 本地路径 | 存了什么 | 隐私保护机制 |
| :--- | :--- | :--- |
| `config.json` | 节点连接档案、NAT 清单、账号卡片、导出方案预设与原生外观偏好 | 仅存程序同目录；严格 `.gitignore`；**绝不保存 SSH 密码或网站登录密码** |
| `exports/` | 纯本机离线生成的 `.yaml` / `.js` 客户端配置 | 100% 离线拼装并原子落盘，**零云端托管** |
| `profiles/` | 多账号独立隔离浏览器目录（调用系统 Edge/Chrome `--user-data-dir --app`） | 每个 `profileId` 物理隔离，支持一键彻底清除登录态 |

### 2. 完整网络流向公开审计表
| 功能模块 | 目标地址 | 触发时机 | 说明 |
| :--- | :--- | :--- | :--- |
| 主 VPS / NAT 运维 | **你自己的服务器 IP** | 切换节点 / 手动点击操作 | 调用系统原生 OpenSSH 公钥直连，无任何中间服务器 |
| 本机 Mihomo 控制 | **仅限 `127.0.0.1` / `localhost`** | 停留在 Mihomo 页或手动操作 | 代码级硬限制禁止连接非本机回环地址 |
| 离线配置导出 / 二维码 / 演示沙箱 | **无（0 网络请求）** | 随时 | 纯 Rust 本地计算（内置 MIT `qrcode` 矩阵编码与全栈 Lint） |
| 账号独立窗口 / 订阅头查流 | **你自己填写的官网 / 订阅 URL** | 仅在你主动点击时 | 无后台静默轮询 |
| 出口 IP 体检 / DoH 校验 / 连通性测速 | `ipinfo.io` / Cloudflare & Google DoH / 探测点 | 仅在你主动点击诊断按钮时 | 按需触发，绝不静默上报 |

---

## 🏗️ 4-Crate 纯 Rust 解耦架构

```mermaid
flowchart LR
    APP["nodedeck-app (eframe / egui / tray-icon · 12 原生视图)"] --> UIKIT["nodedeck-ui-kit (Apple HIG Design Tokens · 图表 · VT100 终端)"]
    APP --> CORE["nodedeck-core (并发多路复用 SSH · RwLock 缓存配置 · ConPTY · Mihomo · Tunnel)"]
    APP --> DOMAIN["nodedeck-domain (零 I/O 纯逻辑 · 模型 · 导出器 · 审计 · QR)"]
    CORE --> DOMAIN
    UIKIT --> DOMAIN
    CORE -->|原生 OpenSSH 多路复用 RPC| VPS["主 VPS (systemd · sing-box · 并发 remote_agent.py)"]
    CORE -->|单次 SSH 无 Python POSIX| NAT["Alpine LXC NAT (OpenRC · sing-box · 多出口)"]
    CORE -->|严锁 127.0.0.1 Loopback| MIHOMO["本机 Mihomo / Clash API"]
    CORE -->|原子临时文件 + 重试| LOCAL["本机 config.json & exports/"]
```

---

## 📦 从源码构建与自动化验收入口（零 Node.js 依赖）

仅需安装 [Rust Stable](https://rustup.rs/)（Windows 需 MSVC 工具链与系统自带 OpenSSH）：

```bash
# 1. 克隆仓库
git clone https://github.com/waterplasticstudy-bot/NodeDeck.git
cd NodeDeck

# 2. 严格静态门禁（含 #![deny(dead_code, unused_imports)] 与 0 warnings）
cargo clippy --workspace --all-targets -- -D warnings

# 3. 全量单元测试 + 并发配置/ConPTY 背压/千节点导出压测/仓库隐私门禁
cargo test --workspace -- --nocapture

# 4. 编译单文件 Release 可执行程序
cargo build --release -p nodedeck-app
```

Windows 产物位于 `target/release/NodeDeck.exe`（约 **8 MB** 绿色单文件，直接与既有 `config.json` 同目录双击运行，或加 `--demo` 进入零隐私演示沙箱）。

---

## 🔐 公开 SHA-256 哈希校验

- **关键安全模块与远端脚本源码哈希**：见 **[`SHA256SUMS-source.txt`](./SHA256SUMS-source.txt)**，覆盖远端采集脚本（`crates/nodedeck-core/assets/remote_agent.{py,sh}`）、核心通信/配置/隧道/终端/安装模块以及离线导出与隐私门禁测试源码。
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
