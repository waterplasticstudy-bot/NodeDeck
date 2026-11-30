# NodeDeck 模块与公共能力索引（Module & Shared Capability Index）

> **维护准则（铁律 #3 & #5）**：每次开发新功能前必须先查本索引，严禁重复实现已有能力；新增、重命名或删除公共模块/函数/IPC 命令后，必须在当次迭代中原地修订本文件。

---

## 1. 基础设施与运行入口

| 模块路径 | 职责说明 | 核心导出 / 唯一入口 |
| :--- | :--- | :--- |
| `/server.js` | AI Studio / 浏览器预览模式 Express 静态服务（`0.0.0.0:3000`） | `npm run dev` / `npm run start` |
| `/src/app.js` | 前端主入口：路由调度、多机/多厂家节点池切换器、竞态防护 (`navSeq`)、命令面板 (`Ctrl+K`)、主题与定时轮询 | `bootstrap()`, `renderNodeSwitcher()`, `switchToNode()` |
| `/src/utils/bridge.js` | Tauri v2 IPC 与演示模式透明分流桥（**全前端唯一后端调用入口**） | `invokeCmd()`, `isDemoMode()`, `setDemoMode()`, `copyToClipboard()`, `withButtonLoading()`, `openExternal()`, `onPtyData()`, `onPtyExit()` |
| `/src/utils/demo-mock.js` | 零隐私全量内存模拟器（RFC 5737 虚构多机/多面板/多厂家集群） | `demoInvoke()`, `resetDemoState()`, `getDemoSeedHistories()` |

---

## 2. 集中常量与领域注册表（铁律 #2 唯一真源）

| 模块路径 | 职责说明 | 核心导出 |
| :--- | :--- | :--- |
| `/src/constants/ui-constants.js` | 前端全量业务常量、健康阈值、全协议 Schema 注册表、引擎/面板能力目录、多厂家 NAT 出口适配器预设、通用地区旗帜推断词典 | `MAIN_VPS_NODE_ID`, `HEALTH_THRESHOLDS`, `PROTOCOL_REGISTRY`, `ENGINE_CATALOG`, `EXIT_ADAPTER_PRESETS`, `REGION_KEYWORD_FLAGS`, `INBOUND_PRESETS`, `COUNTRY_FLAGS` |
| `/src-tauri/src/constants.rs` | Rust 端集中常量、超时阈值、安全校验正则（含动态出口代号正则 `EXIT_CODE_PATTERN` 与全协议白名单 `SUPPORTED_INBOUND_PROTOS`） | `EXIT_CODE_PATTERN`, `SUPPORTED_INBOUND_PROTOS`, `INBOUND_TAG_PATTERN`, `MEMBER_NAME_PATTERN` |

---

## 3. 共享领域能力与公共工具（复用优先，禁止重写）

| 模块路径 | 职责说明 | 核心导出 |
| :--- | :--- | :--- |
| `/src/utils/node-pool.js` | **统一多机多厂家节点池与能力归一化引擎**：旧配置自动迁移、多 VPS/多 NAT 统一查询、按角色/厂家筛选、动态 NAT 出口合并与新出口识别、按机器 OS/脚本计算可用协议矩阵 | `normalizeNodePool()`, `getManagedNode()`, `isPrimaryVps()`, `isVpsNode()`, `listProviders()`, `filterNodePool()`, `inferExitFlag()`, `normalizeDynamicExits()`, `resolveSupportedProtocols()` |
| `/src/utils/format.js` | 纯函数格式化、账单折算、到期评估、加密随机凭据、多协议标准分享链接（支持 VLESS/VMess/Trojan/SS/Hysteria2/TUIC/AnyTLS/SOCKS/HTTP/Mixed/WireGuard） | `fmtBytes()`, `fmtPingMs()`, `fmtUptime()`, `esc()`, `countryFlag()`, `getExpiryMeta()`, `randomUuidV4()`, `randomSs2022Key()`, `randomHex()`, `buildStandardNodeLink()`, `buildMihomoYaml()` |
| `/src/utils/client-export.js` | 纯本地离线客户端配置生成器（全平台 `.yaml` 与 Bettbox/Verge `.js`）、多协议代理块渲染、Go RE2 校验、APP 专属防风控分流 | `renderSingleProxyYaml()`, `validateExportDraft()`, `buildAllPlatformYaml()`, `buildBettboxUniversalJs()`, `APP_ROUTE_CATALOG` |
| `/src/utils/qrcode.js` | 零依赖离线 ISO/IEC 18004 二维码 SVG 编码器（V1–V16，UTF-8 安全） | `renderQrSvg()` |

---

## 4. 统一 UI 基础组件与样式系统（铁律 #1）

| 模块路径 | 职责说明 | 核心导出 |
| :--- | :--- | :--- |
| `/src/styles/tokens.css` | 全站唯一 Design Tokens（Light/Dark 双主题 + 6 强调色 + 紧凑密度） | CSS Custom Properties (`--bg`, `--blue`, `--space-*`, `--radius-*`) |
| `/src/styles/layout.css` | 响应式侧边栏、主画布、网格与顶部快捷栏布局 | 布局类 (`.sidebar`, `.main`, `.grid-2`, `.grid-3`, `.grid-4`) |
| `/src/styles/components.css` | 统一卡片、胶囊、分段开关、弹窗、终端与能力矩阵样式 | 组件类 (`.card`, `.pill`, `.btn`, `.sub-panel`, `.exit-tile`, `.cap-strip`, `.proto-chip`) |
| `/src/components/modal.js` | 统一弹窗与 Apple 风格异步确认框（禁止使用原生 `confirm`） | `openModal()`, `closeModal()`, `confirmDialog()`, `initModals()` |
| `/src/components/toast.js` | 全局底部轻提示 | `showToast()` |
| `/src/components/ring-card.js` | Apple Activity Ring 圆环进度与健康胶囊更新 | `setRing()`, `setHealthPill()` |
| `/src/components/area-chart.js` | 自适应 SVG 面积折线图（含悬浮提示） | `drawAreaChart()`, `renderOverviewCharts()` |
| `/src/components/qr-modal.js` | 离线二维码展示弹窗 | `openQrModal()`, `initQrModalEvents()` |
| `/src/components/config-exporter.js` | 离线多节点配置文件导出交互向导 | `openConfigExporter()`, `openConfigExporterWithDomain()`, `initConfigExporter()` |

---

## 5. 页面视图模块

| 模块路径 | 页面职责 | 核心导出 |
| :--- | :--- | :--- |
| `/src/pages/overview.js` | 主 VPS 实时总览、系统/引擎能力画像探测条、安全体检、出口 IP 体检 | `loadOverview()`, `initOverviewEvents()`, `hideBanner()` |
| `/src/pages/nat-overview.js` | 通用多机/多厂家节点总览（额外 VPS + 全部 NAT）：SWR 缓存、系统与面板能力画像、动态 NAT 出口自动发现/同步/切换与厂家适配器配置 | `loadNatOverview()`, `initNatOverviewEvents()`, `getActiveNatNode()`, `renderNatPingChart()` |
| `/src/pages/singbox.js` | 节点引擎与协议管理中心：根据机器实测 OS 与面板（`sing-box` / `sb` / `s-ui` / `3x-ui` / `xray`）动态渲染可用协议矩阵、自适应入站表单与配置回滚 | `loadSingboxConfig()`, `initSingboxEvents()` |
| `/src/pages/users.js` | 跨节点用户归属矩阵与凭证分发 | `loadUsers()`, `initUsersEvents()` |
| `/src/pages/audit.js` | 按成员实时流量监控、防外泄预警与持久化流量账本 | `loadAudit()`, `initAuditEvents()` |
| `/src/pages/mihomo.js` | 本机 Mihomo / Clash API 全链路策略组、延迟测试、规则与连接表 | `loadMihomo()`, `initMihomoEvents()` |
| `/src/pages/terminal.js` | 内置 xterm.js 多标签交互 SSH 终端与快捷命令抽屉 | `loadTerminal()`, `openTerminalWithCmd()`, `fitActiveTerminal()`, `initTerminalEvents()` |
| `/src/pages/logs.js` | 运行日志高亮查看与服务运维控制 | `loadLogs()`, `initLogsEvents()` |
| `/src/pages/assets.js` | 续费台账、多账号隔离沙箱与**统一机器（多 VPS / 多 NAT / 多厂家）增删改编辑器** | `loadAssets()`, `openNatEditor()`, `updateAssetsNavBadge()`, `initAssetsEvents()` |
| `/src/pages/settings.js` | 主机配置、外观 DIY 与桌面托盘行为设置 | `loadConfigUI()`, `applyAppearancePrefs()`, `loadAppearancePrefs()`, `initSettingsEvents()` |

---

## 6. Rust / Tauri 原生后端与远端探针

| 模块路径 | 职责说明 |
| :--- | :--- |
| `/src-tauri/src/lib.rs` | Tauri 应用装配与全部 IPC 命令注册表（`#![deny(dead_code, unused_imports)]`） |
| `/src-tauri/src/config.rs` | 本机 `config.json` 读写，包含 `AppConfig`、`NatNodeConfig`（扩展支持 `node_role` / `provider_name` / `group_name` / `engine_profile` / `exit_adapter`）、`ProviderAccountConfig` |
| `/src-tauri/src/commands.rs` | 全量 IPC 命令处理层，含通用能力探测 `probe_node_capabilities` 与多协议/多节点调度 |
| `/src-tauri/src/alpine/exits.rs` | 动态 NAT 出口发现、延迟解析、无硬编码白名单安全切换与多厂家适配器执行 |
| `/src-tauri/src/alpine/ssh.rs` | 轻量 POSIX SSH 脚本执行器、系统概览与跨发行版能力探测（`probe_node_capabilities_ssh`） |
| `/src-tauri/src/alpine/config.rs` | 远端配置原子变更、备份与回滚（支持扩展协议族） |
| `/src-tauri/assets/remote_agent_alpine.sh` | 零 Python 依赖 POSIX 远端探针（支持 `probe_capabilities`、动态出口发现/自定义 API 地址切换、原子配置与账本） |
| `/src-tauri/assets/remote_agent.py` | 主 VPS Python 远端运维探针 |

---

## 7. 质量门禁脚本

| 脚本路径 | 验证内容 |
| :--- | :--- |
| `/scripts/verify-all.mjs` | ES Import / DOM ID / Rust-Demo 命令双向覆盖 / 多机节点池 / 动态 NAT 出口 / 多协议链接与 YAML / QR 编解码 / 隐私防泄漏全链路回归 |
| `/scripts/privacy-check.mjs` | 个人配置文件、私钥、订阅 Token 与非 RFC 5737 公网 IP 零泄漏扫描 |
