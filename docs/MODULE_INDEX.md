# NodeDeck v2.0 模块与公共能力索引（Pure-Rust Workspace 唯一真源）

> **维护准则（铁律 #3 & #5）**：本仓库为 **100% 纯 Rust 零 WebView** 四 Crate Workspace（`#![deny(dead_code, unused_imports)]`）。开发任何新功能前必须先查本索引，严禁重复造轮子；增删改公共能力后必须同次原地修订本文件。

---

## 1. 领域层 `crates/nodedeck-domain`（零 I/O · 零 GUI · 单一真源）

| 模块路径 | 职责说明 | 核心导出 |
| :--- | :--- | :--- |
| `crates/nodedeck-domain/src/constants.rs` | 全仓唯一集中常量与注册表：端口/超时/安全校验正则、11 协议元数据、DoH/CF 前缀、13 域防送中、AI 4 份规则集、MRS 镜像、健康阈值、终端快捷键与官方外链 | `MAIN_VPS_NODE_ID`, `ENV_DATA_DIR`, `PROTOCOL_SPECS`, `EXPORT_ANTI_LOCATION_DOMAINS`, `EXPORT_AI_RULE_PROVIDERS`, `MRS_MIRRORS`, `DEFAULT_TERMINAL_SNIPPETS` |
| `crates/nodedeck-domain/src/model.rs` | 与 v1.x `config.json` 100% 向后兼容的数据模型（内置 `#[serde(flatten)] extra` 无损保留任意未知字段，新增 v2.0 外观/轮询/终端偏好） | `AppConfig`, `NatNodeConfig`, `ProviderAccountConfig`, `ExportPresetConfig`, `AppRouteRuleConfig`, `TerminalSnippet`, `TrafficSnapshot`, `ManagedNode`, `CoreError` |
| `crates/nodedeck-domain/src/node_pool.rs` | 统一多机多厂家节点池归一化、筛选、按厂分组、月费账单去重、7 协议分享链接与 SSH 智能粘贴解析、导出方案引用扫描、动态出口旗帜推断 | `normalize_node_pool()`, `get_managed_node()`, `filter_node_pool()`, `group_nodes_by_provider()`, `calc_deduplicated_monthly_cost()`, `parse_quick_import_text()`, `find_presets_referencing_node()`, `suggest_profile_slug()`, `infer_exit_flag()` |
| `crates/nodedeck-domain/src/format.rs` | 字节/速率/延迟/运行时间格式化、到期评估、11 协议标准分享链接生成、根域名提取、UFW 端口/域名/sing-box 规则语义标注、剪贴板流量文本解析 | `fmt_bytes()`, `fmt_rate()`, `fmt_mbps()`, `get_expiry_meta()`, `build_standard_node_link()`, `resolve_single_node_dialer()`, `extract_root_domain()`, `annotate_port()`, `annotate_host()`, `describe_singbox_rule()`, `parse_traffic_text()` |
| `crates/nodedeck-domain/src/client_export.rs` | 纯本地三形态离线配置生成器（全平台含订阅 `.yaml` / 纯自建无订阅 `.yaml` / Bettbox 覆写 `.js`）、单节点 YAML 唯一真源、4 场景模板、草稿校验与成品结构护栏 | `render_single_proxy_yaml()`, `build_all_platform_yaml()`, `build_standalone_yaml()`, `build_bettbox_universal_js()`, `validate_export_draft()`, `lint_generated_export()`, `EXPORT_SCENARIO_TEMPLATES` |
| `crates/nodedeck-domain/src/audit_engine.rs` | 零抖动连接审计引擎：增量速率计算、60 秒有界连接留存（`select_nth_unstable`）、高风险定位上报与国内绕流检测 | `AuditTracker`, `AuditConnRow`, `AuditRates`, `parse_conn_rows()`, `is_suspicious_location_domain()`, `is_domestic_leak_domain()` |
| `crates/nodedeck-domain/src/qr.rs` | 零外网离线二维码矩阵编码器（MIT `qrcode` crate） | `encode_qr()`, `QrMatrix` |
| `crates/nodedeck-domain/src/demo_data.rs` | 纯内存 RFC-5737 演示沙箱数据（总览/引擎/审计/Mihomo/NAT 多出口） | `demo_config()`, `demo_overview()`, `demo_singbox_config()`, `demo_audit()`, `demo_mihomo_status()`, `demo_nat_exits()` |

---

## 2. 异步内核层 `crates/nodedeck-core`（零 Tauri · 零 WebView · Tokio 异步）

| 模块路径 | 职责说明 | 核心导出 |
| :--- | :--- | :--- |
| `crates/nodedeck-core/src/service.rs` | 统一纯 Rust 异步业务门面（替代旧版 2,301 行 Tauri IPC 胶水），收口全部运维、配置、引擎、成员、审计、Mihomo、隧道、终端与导出接口 | `NodeDeckCore`, `compute_net_deltas()` |
| `crates/nodedeck-core/src/config_store.rs` | `RwLock` 内存缓存 + `mtime` 校验的高性能配置存储（49µs/读）、`NODEDECK_DATA_DIR` 隔离覆盖、Windows 重试原子替换与主副机互换事务 | `load_config()`, `load_config_async()`, `update_config_async()`, `try_update_config_async()`, `promote_primary_binding()`, `clear_primary_binding()`, `preserve_inherited_ssh_keys()` |
| `crates/nodedeck-core/src/ssh_client.rs` | **并发多路复用**持久 SSH JSON-RPC 客户端（后台读任务按 `id` 异步分发，彻底消除队头阻塞）、固定 `sh -s` stdin 脚本执行、SSH 只读快填与免密向导 | `PersistentSshClient`, `SshTarget`, `exec_ssh_script()`, `validate_ssh_target()`, `probe_ssh_target_quick_fill()`, `launch_ssh_key_wizard()` |
| `crates/nodedeck-core/src/terminal.rs` | 跨平台 `portable-pty` 交互终端管理：64 KB 有界帧合并背压、Windows ConPTY 子进程退出自动回收句柄防止 EOF 挂死 | `TerminalManager`, `PtyTarget`, `PtyEvent`, `PtySessionInfo` |
| `crates/nodedeck-core/src/accounts.rs` | 外置原生 Edge/Chrome 独立 `--user-data-dir --app` 浏览器沙箱、单次 `subscription-userinfo` 订阅头查询与原生异步 TCP 测速 | `open_isolated_browser()`, `clear_isolated_session()`, `fetch_subscription_snapshot()`, `tcp_ping()` |
| `crates/nodedeck-core/src/tunnel.rs` | 零公网暴露远端 sing-box 面板加密 SSH `-L` 回环隧道管理与实时 HTTP 轮询 | `TunnelManager`, `TunnelTarget`, `TunnelInfo` |
| `crates/nodedeck-core/src/provision.rs` | 空白机 POSIX 预检 + 官方 APT / GitHub SHA-256 `sing-box` 安装与初始化配置生成 | `preflight_machine()`, `install_singbox_official()`, `PreflightReport`, `InstallReport` |
| `crates/nodedeck-core/src/dns_check.rs` | 阿里/Cloudflare DoH Fake-IP 免疫域名解析、CF 橙云段预警与并发 TCP 端口验证 | `verify_domain_dns()`, `DnsVerifyReport` |
| `crates/nodedeck-core/src/mihomo.rs` | 本机 `127.0.0.1` Mihomo/Clash API 客户端与 5 目标并发外网/AI 连通性探针 | `MihomoClient` |
| `crates/nodedeck-core/src/alpine/{mod,ssh,config,exits,audit}.rs` | 无 Python VPS 与 Alpine NAT 零依赖 POSIX SSH 深度适配器（10 协议入站原子事务、UFW SSH 保护、动态出口发现切换与持久化账本） | `fetch_alpine_overview()`, `mutate_alpine_inbound()`, `fetch_nat_exit_status()`, `switch_nat_exit()`, `fetch_alpine_audit()`, `InboundMutateInput` |
| `crates/nodedeck-core/assets/remote_agent.py` & `remote_agent_alpine.sh` | 远端采集与配置探针（强制 LF）；Python 端已升级 `ThreadPoolExecutor(4)` + `_STDOUT_LOCK` 消除慢请求队头阻塞 | 内嵌 `include_str!` |

---

## 3. 原生 UI 组件库 `crates/nodedeck-ui-kit`（Apple HIG Design Tokens）

| 模块路径 | 职责说明 | 核心导出 |
| :--- | :--- | :--- |
| `crates/nodedeck-ui-kit/src/tokens.rs` | 全站唯一 Apple HIG Design Tokens（浅色/深色 + 6 强调色 + 紧凑密度 + eframe 0.38 零拷贝系统字体） | `ThemeTokens`, `AccentPreset`, `apply_theme()`, `install_cjk_fonts()` |
| `crates/nodedeck-ui-kit/src/widgets.rs` | 统一卡片、嵌套面板、语义胶囊、主/次/危险按钮、Apple Activity Ring 圆环仪表、自适应面积折线图、像素锐利原生二维码画布、空态与提示条 | `card()`, `sub_panel()`, `pill()`, `primary_btn()`, `secondary_btn()`, `danger_btn()`, `ring_card()`, `area_chart()`, `qr_matrix_widget()`, `notice_box()`, `empty_state()` |
| `crates/nodedeck-ui-kit/src/terminal_view.rs` | 基于 `vt100` crate 的纯 Rust ANSI/256色/真彩色终端画布（键盘编码、光标、动态缩放与粘贴拦截钩子） | `TerminalEmulator`, `render_terminal_canvas()`, `TerminalUiOutput` |

---

## 4. 原生桌面应用 `crates/nodedeck-app`（单文件零 WebView 二进制 `NodeDeck.exe`）

| 模块路径 | 职责说明 |
| :--- | :--- |
| `crates/nodedeck-app/src/main.rs` | 应用入口、Windows 单实例命名互斥量守护、Tokio 多线程运行时、`--demo` 隔离沙箱开关与 `eframe` 窗口装配 |
| `crates/nodedeck-app/src/app.rs` | 侧边栏导航、顶部状态条与节点快速切换、低功耗自动轮询调度、全部全局弹窗与 Toast 浮层 |
| `crates/nodedeck-app/src/state.rs` | 全局应用状态、`AsyncEvent` 异步回传通道、请求防重入去重（`in_flight`）与演示缓存种子 |
| `crates/nodedeck-app/src/tray.rs` | 原生 Windows 系统托盘（最小化常驻、Rule/Global/Direct 快捷切换、刷新与安全退出） |
| `crates/nodedeck-app/src/views/{overview,setup_wizard,singbox,users,audit,mihomo,terminal,logs,assets,exporter,settings,remote_panel}.rs` | 全部 10 大功能视图 + 5 步新手向导 + 加密远端 sing-box 面板弹窗 |

---

## 5. 自动化测试、压力基准与隐私门禁

| 测试入口 | 验证内容 |
| :--- | :--- |
| `cargo test --workspace` | 全量领域单测（config 无损往返、11 协议链接/QR、3 形态导出护栏、节点池与月费去重、有界审计）+ 内核单测（10 协议事务、UFW SSH 保护、DoH/CF、官方源安装、Mihomo 链式拓扑、Alpine 账单） |
| `crates/nodedeck-core/tests/stress_and_privacy.rs` | 50 并发原子写 + 500 缓存读压测、ConPTY 高吞吐突发背压测试、1,000 节点三形态导出 / 2,001 节点池 / 200 QR / 5,000×50 审计规模基准、远端脚本严禁 CRLF 与并发池校验、`config.example.json` 兼容校验与全仓零密钥/零私配隐私门禁 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 全 Workspace 零警告与 `#![deny(dead_code, unused_imports)]` 硬门禁 |
