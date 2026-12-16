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

Stage 1 与 Stage 2 以 `3d2469a` 的 tokens、layout、components 和 `docs/screenshots/` 五张原版截图为视觉基线。Mihomo 的工具条、排序和暂停交互参考同版本 `src/pages/mihomo.js`。表格复用 [egui 官方 egui_extras 0.38.1](https://docs.rs/egui_extras/0.38.1/egui_extras/)（MIT 或 Apache-2.0，发布包 75,152 字节），与 eframe 共用 egui 0.38.1，由 UI Kit 重导出。等高卡片需要逐行自然高度和同桶缩放失效，使用 egui 原生子布局与临时缓存。

| 模块路径 | 职责说明 | 核心导出 |
| :--- | :--- | :--- |
| `crates/nodedeck-ui-kit/src/ui_config.rs` | 全站 UI 参数入口，窗口、主壳、视图与公共组件共用。Toast 时长与上限只改 timing。模型默认字号及内核共用的测速范围引用 domain/constants，避免两份默认值 | `timing`, `window`, `layout`, `typography`, `components`, `chart`, `demo`, `elevation`, `monitor`, `management`, `mihomo` |
| `crates/nodedeck-ui-kit/src/layout.rs` | 总览、审计、Mihomo 和资产按总宽、列数及 16px 宽度桶缓存各行自然高度，同桶宽度变化或内容变短时重新测量。导出器按比例分栏，窄窗纵向排列。确认、二维码、机器与账号编辑、入站、向导、终端粘贴和隧道面板共用居中阻断式模态框 | `responsive_cols()`, `equal_height_grid()`, `responsive_pair()`, `split_row()`, `centered_modal()` |
| `crates/nodedeck-ui-kit/src/tokens.rs` | 全站唯一 Apple HIG Design Tokens（浅色/深色 + 6 强调色 + 紧凑密度 + eframe 0.38 零拷贝系统字体） | `ThemeTokens`, `AccentPreset`, `apply_theme()`, `install_cjk_fonts()` |
| `crates/nodedeck-ui-kit/src/widgets.rs` | 通栏卡片、子面板、语义徽标、四态按钮、分段选项、进度、提示、重试和空态行动 | `card()`, `card_with_min_h()`, `sub_panel()`, `sub_panel_interactive()`, `selectable_tile()`, `pill()`, `primary_btn()`, `secondary_btn()`, `danger_btn()`, `pill_primary_btn()`, `pill_secondary_btn()`, `action_btn()`, `ButtonStyle`, `segmented_toggle()`, `inline_segments()`, `progress_bar()`, `toast_card()`, `qr_matrix_widget()`, `notice_box()`, `notice_box_with_action()`, `empty_state()`, `empty_state_with_cta()` |
| `crates/nodedeck-ui-kit/src/widgets/charts.rs` | 由 widgets 重导出，供总览渲染等高仪表、CPU 与内存、双向吞吐历史，支持时间轴及悬浮读数 | `ring_card()`, `ring_card_with_min_h()`, `RingCardSpec`, `area_chart()`, `dual_area_chart()`, `ChartSpec`, `ChartSeries` |
| `crates/nodedeck-ui-kit/src/terminal_view.rs` | 基于 `vt100` crate 的纯 Rust ANSI/256色/真彩色终端画布（键盘编码、光标、动态缩放与粘贴拦截钩子） | `TerminalEmulator`, `render_terminal_canvas()`, `TerminalUiOutput` |

---

## 4. 原生桌面应用 `crates/nodedeck-app`（单文件零 WebView 二进制 `NodeDeck.exe`）

| 模块路径 | 职责说明 |
| :--- | :--- |
| `crates/nodedeck-app/src/main.rs` | 应用入口、Windows 单实例命名互斥量守护、Tokio 多线程运行时、`--demo` 隔离沙箱开关与 `eframe` 窗口装配 |
| `crates/nodedeck-app/src/app.rs` | 响应式分组侧栏、画布统一页头、节点与主题切换。Ctrl+R 刷新，Esc 关闭浮层。轮询 0 表示手动，选择即时生效，随设置保存。远端隧道面板独立轮询 |
| `crates/nodedeck-app/src/state.rs` | `AsyncEvent` 回传与演示模式切换隔离、`is_busy()` / `is_any_prefix_busy()` / `refresh_busy()` 防重入、`ConfirmDialog` / `ConfirmAction`、限量 Toast、Mihomo 偏好、终端目标、按节点同步的 CPU / 内存 / 双向吞吐及采集时刻的本机时间轴（Windows GetLocalTime，其他平台 UTC 回退）。`sync_export_protocols()` 按节点去重同步，`merge_exit_status()` 合并 NAT 状态与独立延迟回包 |
| `crates/nodedeck-app/src/tray.rs` | 原生 Windows 系统托盘（最小化常驻、Rule/Global/Direct 快捷切换、刷新与安全退出） |
| `crates/nodedeck-app/src/views/{overview,audit}.rs` | 总览四仪表、双图、成员分布、NAT 出口选择、网络与安全体检。共用 `member_summaries()` 汇总本月账本和当前连接，成员卡跳转审计并预填搜索。审计用 TableBuilder 展示有界近期连接 |
| `crates/nodedeck-app/src/views/mihomo.rs` | 策略组完整网格、三档密度、节点过滤排序、单节点与整组测速、暂停刷新和连接排序。活动连接与分流规则采用固定表头虚拟行 |
| `crates/nodedeck-app/src/views/{assets,users,singbox}.rs` | 服务商等高网格、流量输入缓冲和解析预览、成员矩阵、协议入站。删除账号、移除机器、解绑主机、删除成员或入站由主壳统一确认后派发至各页 `execute_confirm()` |
| `crates/nodedeck-app/src/views/{exporter,setup_wizard}.rs` | 真实模式按需读取缺失协议，手动全量同步，失败可重试。向导与导出器共用 `export_inbound()` 读取启用成员与真实传输参数。预览区按视口调高，窄窗上下排列 |
| `crates/nodedeck-app/src/views/{terminal,logs,settings,remote_panel}.rs` | 独立 SSH 目标、按会话确认粘贴、可调日志行数和视口高度、铺展设置表单、隧道独立轮询与连接表 |


---

## 5. 自动化测试、压力基准与隐私门禁

| 测试入口 | 验证内容 |
| :--- | :--- |
| `cargo test -p nodedeck-ui-kit --lib` | 布局断点、真实卡片齐底与缩小、嵌套网格、两端折行、模态框与按钮指针状态 |
| `cargo test -p nodedeck-app` | `src/app/tests.rs` 在隔离 Demo 中使用系统字体和 egui 布局输出，覆盖明暗主题、860 / 1280 / 1920 / 2560 / 3840 窗宽、全部 10 个 Tab 的 860×600 / 1280×820 / 1920×1080 页头及操作区、成员与出口点击、终端选点、三列账号布局、删除确认、粘贴解析、导出同步与折行、向导和浮层。`state.rs` 检查本地时钟、历史采样、NAT 测速合并、模式隔离、Toast 及配置边界。`views` 单测覆盖 Mihomo 排序与隐藏超时、账本兼容、成员删除范围、粘贴缓冲与导出参数 |
| `cargo test --workspace` | 全量领域单测（config 无损往返、11 协议链接/QR、3 形态导出护栏、节点池与月费去重、有界审计）+ 内核单测（10 协议事务、UFW SSH 保护、DoH/CF、官方源安装、Mihomo 链式拓扑、Alpine 账单） |
| `crates/nodedeck-core/tests/stress_and_privacy.rs` | 50 并发原子写 + 500 缓存读压测、ConPTY 高吞吐突发背压测试、1,000 节点三形态导出 / 2,001 节点池 / 200 QR / 5,000×50 审计规模基准、远端脚本严禁 CRLF 与并发池校验、`config.example.json` 兼容校验与全仓零密钥/零私配隐私门禁 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 全 Workspace 零警告与 `#![deny(dead_code, unused_imports)]` 硬门禁 |
