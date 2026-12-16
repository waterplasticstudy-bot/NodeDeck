# NodeDeck v2.1 模块与公共能力索引

开发前按职责查阅本索引。Rust Workspace 包含三个 crate，NodeDeck 桌面应用由 Tauri v2 承载本地 React 资源。新增、迁移或删除公共能力时同步修订本页。

活跃文档为中英文 README（使用、网络与构建入口）、CONTRIBUTING.md（开发依赖与门禁）、docs/ENGINEERING_RULES.md（工程铁律）和本索引（架构、接口与验证）。安全相关源文件改动后同步 SHA256SUMS-source.txt。

## 1. 领域层 `crates/nodedeck-domain`（零 I/O · 零 GUI · 单一真源）

| 模块路径 | 职责说明 | 核心导出 |
| :--- | :--- | :--- |
| `crates/nodedeck-domain/src/constants.rs` | 全仓唯一集中常量与注册表：端口/超时/安全校验正则、11 协议元数据、DoH/CF 前缀、13 域防送中、AI 4 份规则集、MRS 镜像、健康阈值、本机缓存/断档阈值、远端硬盘保留策略与成员共用判定阈值 | `MAIN_VPS_NODE_ID`, `ENV_DATA_DIR`, `PROTOCOL_SPECS`, `EXPORT_ANTI_LOCATION_DOMAINS`, `TELEMETRY_CACHE_FILE_NAME`, `TELEMETRY_GAP_BREAK_MS`, `REMOTE_HISTORY_ALLOWED_RETENTION_DAYS`, `MEMBER_SHARING_CONCURRENT_SUBNET_THRESHOLD` |
| `crates/nodedeck-domain/src/model.rs` | 与 v1.x `config.json` 100% 向后兼容的数据模型（内置 `#[serde(flatten)] extra` 无损保留任意未知字段，外观/轮询/终端偏好，minimizeToTray 兼容旧 closeToTray） | `AppConfig`, `NatNodeConfig`, `ProviderAccountConfig`, `ExportPresetConfig`, `AppRouteRuleConfig`, `TerminalSnippet`, `TrafficSnapshot`, `ManagedNode`, `CoreError` |
| `crates/nodedeck-domain/src/node_pool.rs` | 统一多机多厂家节点池归一化、筛选、按厂分组、月费账单去重、7 协议分享链接与 SSH 智能粘贴解析、导出方案引用扫描、动态出口旗帜推断 | `normalize_node_pool()`, `get_managed_node()`, `filter_node_pool()`, `group_nodes_by_provider()`, `calc_deduplicated_monthly_cost()`, `cost_for_pool()`, `parse_quick_import_text()`, `find_presets_referencing_node()`, `suggest_profile_slug()`, `infer_exit_flag()` |
| `crates/nodedeck-domain/src/format.rs` | 字节/速率/延迟/运行时间格式化、到期评估、11 协议标准分享链接生成、根域名提取、UFW 端口/域名/sing-box 规则语义标注、剪贴板流量文本解析 | `fmt_bytes()`, `fmt_rate()`, `fmt_mbps()`, `get_expiry_meta()`, `build_standard_node_link()`, `resolve_single_node_dialer()`, `extract_root_domain()`, `annotate_port()`, `annotate_host()`, `describe_singbox_rule()`, `parse_traffic_text()` |
| `crates/nodedeck-domain/src/client_export.rs` | 纯本地三形态离线配置生成器（全平台含订阅 `.yaml` / 纯自建无订阅 `.yaml` / Bettbox 覆写 `.js`）、单节点 YAML 唯一真源、4 场景模板、草稿校验与成品结构护栏 | `render_single_proxy_yaml()`, `build_all_platform_yaml()`, `build_standalone_yaml()`, `build_bettbox_universal_js()`, `validate_export_draft()`, `lint_generated_export()`, `EXPORT_SCENARIO_TEMPLATES` |
| `crates/nodedeck-domain/src/audit_engine.rs` | 零抖动连接审计与防共用引擎：增量速率计算、60 秒有界连接留存、高风险定位上报与国内绕流检测、IPv4 `/24` 与 IPv6 `/64` 网段归一化、并发共用/双栈/漫游分级评估与整机汇总 | `AuditTracker`, `AuditConnRow`, `AuditRates`, `MemberIpEntry`, `MemberSharingAssessment`, `NodeSharingSummary`, `normalize_source_ip()`, `classify_concurrent_ips()`, `assess_all_members_sharing()`, `summarize_node_sharing()` |
| `crates/nodedeck-domain/src/qr.rs` | 零外网离线二维码矩阵编码器（MIT `qrcode` crate） | `encode_qr()`, `QrMatrix` |
| `crates/nodedeck-domain/src/demo_data.rs` | 纯内存 RFC-5737 演示沙箱数据（总览/引擎/审计/Mihomo/NAT 多出口） | `demo_config()`, `demo_overview()`, `demo_singbox_config()`, `demo_audit()`, `demo_mihomo_status()`, `demo_nat_exits()` |

---

## 2. 异步内核层 `crates/nodedeck-core`（零 Tauri · 零 WebView · Tokio 异步）

| 模块路径 | 职责说明 | 核心导出 |
| :--- | :--- | :--- |
| `crates/nodedeck-core/src/service.rs` | 统一纯 Rust 异步业务门面，收口全部运维、配置、引擎、成员、审计、全节点并发概览巡检、远端/本机合并历史查询、Mihomo、隧道、终端与导出接口 | `NodeDeckCore`, `compute_net_deltas()`, `save_full_config()`, `scan_all_nodes_users()`, `scan_all_nodes_overview()`, `fetch_node_history()`, `NodeOverviewScanResult`, `NodeHistoryResult` |
| `crates/nodedeck-core/src/telemetry_store.rs` | 本机独立 `telemetry_cache.json` 持久化缓存（与 `config.json` 隔离、遵循 `NODEDECK_DATA_DIR`、4 MB/360 点有界原子写入与清理），实现重启/未检测即刻回显上次快照与曲线 | `load_telemetry_cache()`, `record_overview_snapshot()`, `record_overview_error()`, `record_audit_snapshot()`, `clear_telemetry_cache()`, `merge_samples()`, `TelemetryCacheSnapshot` |
| `crates/nodedeck-core/src/config_store.rs` | `RwLock` 内存缓存 + `mtime` 校验的高性能配置存储（49µs/读）、`NODEDECK_DATA_DIR` 隔离覆盖、Windows 重试原子替换与主副机互换事务 | `load_config()`, `load_config_async()`, `update_config_async()`, `try_update_config_async()`, `promote_primary_binding()`, `clear_primary_binding()`, `preserve_inherited_ssh_keys()` |
| `crates/nodedeck-core/src/ssh_client.rs` | **并发多路复用**持久 SSH JSON-RPC 客户端（后台读任务按 `id` 异步分发，彻底消除队头阻塞）、固定 `sh -s` stdin 脚本执行、SSH 只读快填与免密向导 | `PersistentSshClient`, `SshTarget`, `exec_ssh_script()`, `validate_ssh_target()`, `probe_ssh_target_quick_fill()`, `launch_ssh_key_wizard()` |
| `crates/nodedeck-core/src/terminal.rs` | 跨平台 `portable-pty` 交互终端管理：64 KB 有界帧合并背压、Windows ConPTY 子进程退出自动回收句柄防止 EOF 挂死 | `TerminalManager`, `PtyTarget`, `PtyEvent`, `PtySessionInfo` |
| `crates/nodedeck-core/src/accounts.rs` | 外置原生 Edge/Chrome 独立 `--user-data-dir --app` 浏览器沙箱、单次 `subscription-userinfo` 订阅头查询与原生异步 TCP 测速 | `open_isolated_browser()`, `clear_isolated_session()`, `fetch_subscription_snapshot()`, `tcp_ping()` |
| `crates/nodedeck-core/src/tunnel.rs` | 零公网暴露远端 sing-box 面板加密 SSH `-L` 回环隧道管理与实时 HTTP 轮询 | `TunnelManager`, `TunnelTarget`, `TunnelInfo` |
| `crates/nodedeck-core/src/provision.rs` | 空白机 POSIX 预检 + 官方 APT / GitHub SHA-256 `sing-box` 安装与初始化配置生成 | `preflight_machine()`, `install_singbox_official()`, `PreflightReport`, `InstallReport` |
| `crates/nodedeck-core/src/dns_check.rs` | 阿里/Cloudflare DoH Fake-IP 免疫域名解析、CF 橙云段预警与并发 TCP 端口验证 | `verify_domain_dns()`, `DnsVerifyReport` |
| `crates/nodedeck-core/src/mihomo.rs` | 本机 `127.0.0.1` Mihomo/Clash API 客户端与 5 目标并发外网/AI 连通性探针 | `MihomoClient` |
| `crates/nodedeck-core/src/alpine/{mod,ssh,config,exits,audit}.rs` | 无 Python VPS 与 Alpine NAT 零依赖 POSIX SSH 深度适配器（10 协议入站原子事务、UFW SSH 保护、动态出口发现切换、v2 持久化时序/成员 IP 轨迹账本与存储健康/清理控制） | `fetch_alpine_overview()`, `mutate_alpine_inbound()`, `fetch_nat_exit_status()`, `switch_nat_exit()`, `fetch_alpine_audit()`, `fetch_alpine_metrics_history()`, `manage_alpine_ledger()` |
| `crates/nodedeck-core/assets/remote_agent.py` & `remote_agent_alpine.sh` | 远端采集与配置探针（强制 LF）；Python 端 `ThreadPoolExecutor(4)` 并发调度，内嵌 v2 `nodedeck-ledger` 守护记录 1 分钟系统时序与 24h 成员来源 IP 并发轨迹，自带保留天数自动滚动清理、2 MB 容量上限与 `<512 MB / >=92%` 低磁盘保护 | 内嵌 `include_str!` |

---

## 3. 桌面壳 `crates/nodedeck-desktop`

| 模块 | 职责与调用入口 |
| --- | --- |
| `tauri.conf.json`、`capabilities/default.json`、`icons/` | 无边框主窗 1320×840，最小 390×560。Tauri 从 crate 所在目录解析 `../../frontend/dist`。主窗口权限限定为窗口控制、订阅事件与保存对话框。图标来自历史版本 `3d2469a`。 |
| `src/main.rs`、`src/tray.rs` | `NodeDeck` 二进制。常规启动启用单实例。`--demo` 或设置 `NODEDECK_DATA_DIR` 时跳过单实例并启用隐私 WebView。托盘负责重显、三种 Mihomo 模式和退出。关闭以 `minimizeToTray` 为准。 |
| `src/state.rs`、`src/demo_state.rs`、`src/demo_state/operations.rs` | 请求持有会话读锁，切换模式等待在途操作，回收旧 SSH、PTY 和隧道，重建独立审计状态。`--demo` 将进程锁定在内存模式，`dataDir` 为 `memory://`。隔离目录单独使用时仍允许真实操作。 |
| `src/commands.rs`、`src/wire.rs` | 60 个 Tauri 命令（新增本机缓存读写清理、全节点并发概览巡检、远端/合并历史查询及账本清理/保留策略动作）。`fetch_audit` 实时输出 `memberSharing`（网段并发防共用评估）、`sharingSummary` 与 `storageHealth`。 |
| `src/tests.rs`、`src/demo_state/tests.rs` | 模拟 Tauri 运行时逐一调用 IPC、校验 TS 注册表、事件与沙箱，在独立子进程验证配置切换。 |

### 后端兼容与失败路径

- `fetch_singbox_config` 统一返回 `version`、`configPath`、`installed`、`rules`。Python 探针识别 reject 和旧 block，首域或至少三个不同定位域命中时启用。开关返回更新后的状态。Alpine 及无 Python 适配器拒绝切换，返回 `UNSUPPORTED_OPERATION`。规则语义标注使用单独的双域门槛，自定义条件仅列键和计数。
- `scan_all_nodes_users` 在同一配置快照上按 `NODE_SCAN_CONCURRENCY` 限流，按配置顺序返回主机、角色、入站和逐节点的 `ok/error`。无主机、无配置、空入站及 SSH 失败都有原因。
- 桌面 `save_config` 接收 `load_config` 返回的完整快照，含节点、账号、预设和偏好。内核 `NodeDeckCore::save_config` 供局部设置调用，保留独立集合。两者共用原子写入与旧字段兼容逻辑。

## 4. 液体玻璃前端 `frontend/`（React 19 + TypeScript + Vite 6 + Lucide + xterm.js）

| 模块 | 职责与调用入口 |
| --- | --- |
| `frontend/src/config/uiConfig.ts`、`styles/{tokens,liquid-glass}.css` | 全站唯一 UI 参数与 Liquid Glass 样式真源：`timing`（含 Toast 驻留毫秒数与轮询选项）、`breakpoints`（640px 移动 Dock / 1040px 半屏图标轨 / 920px 导出分栏）、`glass`（毛玻璃模糊/饱和度/超椭圆圆角）、`motion`、`layout`、`thresholds`、`logs`、`terminal`、`demoTelemetry`；启动时自动同步 `:root` CSS 变量与视口属性。 |
| `frontend/src/types/{ipc,models}.ts`、`services/api.ts` | 与 Rust 56 条 Tauri 命令 1:1 对齐的强类型契约；`createApi(transport)` 预留跨端传输抽象（便于后续扩展手机端）；`windowControls` 驱动无边框窗口控制。 |
| `frontend/src/context/{AppContext,resources}.ts`、`utils/{format,share}.ts` | 全局会话、节点池、统一写队列、外观偏好、演示模式切换（保留主题/强调色）、按节点采样历史、自动/手动轮询、`Ctrl+R`/`Esc` 快捷键、Toast 与确认弹窗状态。 |
| `frontend/src/components/glass/{Controls,Charts,Overlays,index}.ts` | 公共液体玻璃组件库：`GlassCard`、`GlassButton`（`nowrap` + 忙态转圈）、`GlassSegmented`（真实滑块）、`GlassPill`（呼吸脉冲点）、`GlassModal`、`GlassConfirmModal`、`GlassToastStack`（实时倒计时条）、`GlassRingCard`、`GlassDualAreaChart`（断档切段 + 空档提示带 + 悬浮精准读数）、`GlassProgressBar`、`GlassEmptyState`、`GlassNoticeBanner`、`QrCodeCanvas`。 |
| `frontend/src/App.tsx`、`shell.css`、`components/{Appearance,ShareModal,AccountEditorModal,MachineEditorModal,InboundEditorModal,ProtocolFields,SetupWizardModal,RemotePanelModal}.tsx` | 无边框玻璃顶栏、桌面悬浮导航胶囊、半屏 76px 悬浮图标轨、`<640px` 底部悬浮胶囊 Dock（含「更多」菜单抽屉）、顶部动态岛式状态悬浮胶囊与全部居中液体玻璃编辑器/向导/隧道弹窗。 |
| `frontend/src/views/{Overview,Mihomo,Singbox,Audit,Users,Assets,Exporter,Terminal,Logs,Settings}View.tsx` | 全部 10 个业务视图（`OverviewView` 含单节点详情 + 全部节点一览快照表 + 1h/6h/24h/7天历史切换 + 成员防共用卡片；`AuditView` 含成员并发共用风险卡 + 24h IP 轨迹表 + VPS 硬盘历史容量/磁盘监测与自动/手动清理面板；`TerminalView` 按需懒加载 xterm.js；`ExporterView` 自动按需同步真实协议并护栏自检）。 |
| `frontend/package-lock.json`、`Cargo.lock` | 锁定依赖。Tauri 2.13.1、dialog 2.9.0、single-instance 2.5.5 官方维护，MIT 或 Apache-2.0。React 19、Vite 6、xterm 为 MIT，Lucide 为 ISC，TypeScript 5 为 Apache-2.0。锁文件与实测构建为准。 |

依赖来源见 [Tauri](https://github.com/tauri-apps/tauri)、[官方插件](https://github.com/tauri-apps/plugins-workspace)、[React](https://github.com/facebook/react)、[Vite](https://github.com/vitejs/vite)、[xterm.js](https://github.com/xtermjs/xterm.js)、[Lucide](https://github.com/lucide-icons/lucide) 和 [TypeScript](https://github.com/microsoft/TypeScript)。

## 5. 验证入口

1. `npm --prefix frontend ci`、`npm --prefix frontend run typecheck`、`npm --prefix frontend run build`。生成资源后再执行 Cargo 命令。
2. `cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo test --workspace`。`remote_agent_regressions.rs` 调用 Python 3 离线执行真实探针函数。`stress_and_privacy.rs` 覆盖并发配置、ConPTY 背压、千节点导出、审计、QR、LF、旧配置与 Rust/前端隐私检查。
3. `cargo build -p nodedeck-desktop` 和 `cargo build --release -p nodedeck-desktop` 默认内嵌静态资源。`.github/workflows/release.yml` 先构建前端再打包 Windows 和 macOS。开发时按 README 启动 Vite 并传 `--no-default-features`。
