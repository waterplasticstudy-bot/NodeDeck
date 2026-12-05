# NodeDeck 模块与公共能力索引（Module & Shared Capability Index）

> **维护准则（铁律 #3 & #5）**：每次开发新功能前必须先查本索引，严禁重复实现已有能力；新增、重命名或删除公共模块/函数/IPC 命令后，必须在当次迭代中原地修订本文件。

---

## 1. 基础设施与运行入口

| 模块路径 | 职责说明 | 核心导出 / 唯一入口 |
| :--- | :--- | :--- |
| `/server.js` | AI Studio / 浏览器预览模式 Express 静态服务（`0.0.0.0:3000`） | `npm run dev` / `npm run start` |
| `/src/app.js` | 切机时清空旧摘要并异步同步当前节点，审计定时器静默刷新；纯 VPS 节点池隐藏 NAT 筛选 | `bootstrap()`, `renderNodeSwitcher()`, `switchToNode()`, `loadActiveOverview()` |
| `/src/utils/bridge.js` | Tauri v2 IPC 与演示模式透明分流桥（**全前端唯一后端调用入口**） | `invokeCmd()`, `isDemoMode()`, `setDemoMode()`, `copyToClipboard()`, `withButtonLoading()`, `openExternal()`, `onPtyData()`, `onPtyExit()` |
| `/src/utils/demo-mock.js` | 内存演示配置、独立节点审计与日志、SSH 快填、解绑和主副互换。主机与扩展 VPS 总览提供 TCP 重传及 SSH 鉴权示例。双 VPS 样本包含同一成员两端的来源、目的 IP 与模拟握手 | `demoInvoke()`, `resetDemoState()`, `getDemoSeedHistories()` |

---

## 2. 集中常量与领域注册表（铁律 #2 唯一真源）

| 模块路径 | 职责说明 | 核心导出 |
| :--- | :--- | :--- |
| `/src/constants/ui-constants.js` | 角色快选、拓扑推荐、节点徽标，以及引擎、协议、出口和地区注册表 | `MACHINE_QUICK_PRESETS`, `TOPOLOGY_ROLES`, `TOPOLOGY_ROLE_META`, `MANAGED_NODE_ROLE_META`, `PROTOCOL_REGISTRY`, `EXPORT_FORMAT_CATALOG`, `ENGINE_CATALOG`, `EXIT_ADAPTER_PRESETS`, `REGION_KEYWORD_FLAGS` |
| `/src/constants/ui-constants.js` | 审计留存上限和国内域名提示；三种导出格式共用的布局、区域策略、模板、镜像、DNS、QUIC 阻断及嗅探豁免网段 | `AUDIT_RECENT_LIMIT`, `AUDIT_RECENT_TTL_MS`, `DOMESTIC_LEAK_DOMAIN_RE`, `STANDALONE_LAYOUT_OPTIONS`, `MEDIA_GOOGLE_MODES`, `EXPORT_SCENARIO_TEMPLATES`, `MRS_MIRROR_CATALOG`, `CORE_CN_FALLBACK_DOMAINS`, `EXPORT_DNS_ENDPOINTS`, `EXPORT_QUIC_BLOCK_RULE`, `EXPORT_SNIFFER_SKIP_CIDRS` |
| `/src/constants/ui-constants.js` | 终端默认命令、ANSI 主题与粘贴确认阈值，Mihomo 面板显示上限、测速和偏好校验，以及总览健康状态 | `DEFAULT_SNIPPETS`, `TERM_THEME`, `TERM_PASTE_GUARD`, `TERM_PASTE_PREF_KEY`, `MIHOMO_UI`, `DEFAULT_DIY_PREFS`, `DEFAULT_TEST_URL`, `HEALTH_THRESHOLDS`, `SSH_PASSWORD_AUTH_META` |
| `/src-tauri/src/constants.rs` | Rust 端集中常量、超时阈值、端口允许规则（含 `:443`）、独立 VPS 跳过宿主机 API 哨兵与安全校验正则 | `EXIT_CODE_PATTERN`, `SUPPORTED_INBOUND_PROTOS`, `STANDARD_TLS_PORT`, `MIN_HIGH_LISTEN_PORT`, `SKIP_HOST_EXIT_API_SENTINEL`, `INBOUND_TAG_PATTERN`, `MEMBER_NAME_PATTERN` |

---

## 3. 共享领域能力与公共工具（复用优先，禁止重写）

| 模块路径 | 职责说明 | 核心导出 |
| :--- | :--- | :--- |
| `/src/utils/node-pool.js` | 节点归一化、独立 VPS 长连接能力、离线粘贴解析、账单去重和导出引用扫描，以及动态出口和协议能力 | `isPrimaryBound()`, `normalizeNodePool()`, `getManagedNode()`, `isUnifiedVpsNode()`, `parseQuickImportText()`, `findPresetsReferencingNode()`, `calcDeduplicatedMonthlyCost()`, `listProviders()`, `filterNodePool()`, `normalizeDynamicExits()`, `resolveSupportedProtocols()` |
| `/src/utils/format.js` | 纯函数格式化、账单折算、到期评估、加密随机凭据、多协议标准分享链接（支持 VLESS/VMess/Trojan/SS/Hysteria2/TUIC/AnyTLS/SOCKS/HTTP/Mixed/WireGuard） | `fmtBytes()`, `fmtPingMs()`, `fmtUptime()`, `esc()`, `countryFlag()`, `getExpiryMeta()`, `randomUuidV4()`, `randomSs2022Key()`, `randomHex()`, `buildStandardNodeLink()`, `buildMihomoYaml()` |
| `/src/utils/client-export.js` | 三种离线格式共用尾段规则、DNS 与嗅探配置。开启国内直连兜底时，所有兜底域名先于 proxy_domain。校验双层 IPv6 开关及兜底顺序；链式前置缺少 Vision 或全链使用同一 SNI 时给出提示。纯自建支持极简、标准、双落地与多前置故障转移，订阅格式支持同区低倍率媒体组。生成内容随草稿检查 RE2 及 YAML 目标和规则集引用 | `renderSingleProxyYaml()`, `lintGeneratedExport(content, format, opts)`, `validateExportDraft()`, `buildAllPlatformYaml()`, `buildStandaloneYaml()`, `buildBettboxUniversalJs()`, `APP_ROUTE_CATALOG` |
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
| `/src/components/config-exporter.js` | 离线多节点向导支持四场景快填，从成员入口打开时按机器和入站识别节点，应用预设也只勾选该成员。默认按拓扑分配前置和落地，入口节点无角色时保留在落地栏。通用入口无角色时沿用原有勾选。支持拓扑重选、镜像与直连选项。预览、复制、保存共用同一生成与校验流程；协议凭证复用 `format.getExportCredentials()` | `openConfigExporter()`, `openConfigExporterWithDomain()`, `initConfigExporter()` |

---

## 5. 页面视图模块

| 模块路径 | 页面职责 | 核心导出 |
| :--- | :--- | :--- |
| `/src/pages/overview.js` | 统一独立 VPS 实时总览（主 VPS + 任意已配 SSH 的扩展独立 VPS，按 `nodeId` 隔离趋势曲线）、引擎能力画像、SSH 密码鉴权、TCP 累计及采样窗口重传率、安全与防入侵体检、出口 IP 体检 | `loadOverview()`, `initOverviewEvents()`, `openIpCheckSheet()`, `hideBanner()` |
| `/src/pages/nat-overview.js` | 通用多机/多厂家轻量节点总览（全部 NAT + 无 Python 扩展 VPS 降级视图）：SWR 缓存、系统与面板能力画像、动态 NAT 出口自动发现/同步/切换与厂家适配器配置 | `loadNatOverview()`, `initNatOverviewEvents()`, `getActiveNatNode()`, `renderNatPingChart()` |
| `/src/pages/singbox.js` | 节点引擎与协议管理中心：根据机器实测 OS 与面板（`sing-box` / `sb` / `s-ui` / `3x-ui` / `xray`）动态渲染可用协议矩阵、自适应入站表单与配置回滚 | `loadSingboxConfig()`, `initSingboxEvents()` |
| `/src/pages/users.js` | 跨节点归属矩阵、角色筛选和单机凭证管理。在搜索与筛选前计算前置及落地成员差异，目标端存在读失败时保留未知状态。生成配置入口传入节点、入站标识和成员上报的 flow | `getCredentialGaps()`, `loadUsers()`, `initUsersEvents()` |
| `/src/pages/audit.js` | 当前机审计、来源历史及持久账本。同机静默刷新失败保留上一帧，连接明细可暂停，按节点留存最近 60 秒最多 200 条记录。双机弹窗并发采样，按成员与 IP 归属展示两端观测 | `loadAudit(appState, {silent})`, `mergeRecentConnections()`, `describeAuditConnection()`, `openHopInspector()`, `initAuditEvents()` |
| `/src/pages/mihomo.js` | 本机 Mihomo / Clash API 全链路策略组、延迟测试、规则与连接表 | `loadMihomo()`, `initMihomoEvents()` |
| `/src/pages/terminal.js` | 多标签 SSH 终端与快捷命令。所有剪贴板入口经 `pasteTextToTab()` 处理，换行和长文本经确认后复核会话。右键选区复制，无选区粘贴由本机偏好控制。复用标签时核对连接身份 | `loadTerminal()`, `openTerminalWithCmd()`, `fitActiveTerminal()`, `initTerminalEvents()` |
| `/src/pages/logs.js` | 独立 VPS 的 journalctl、服务操作和出口 IP 体检，缺少 Python 时回退到同一扩展节点的 POSIX 日志 | `loadLogs()`, `initLogsEvents()` |
| `/src/pages/assets.js` | 统一机器向导与角色预设、SSH 快填和免密、关联账号与周期价、主机入池、血缘筛选、主副互换及解绑预设警示 | `loadAssets()`, `renderAssetsPage()`, `openNatEditor()`, `unbindManagedNode()`, `updateAssetsNavBadge()`, `initAssetsEvents()` |
| `/src/pages/settings.js` | 主 VPS 拓扑、厂家和账单、表单目标 SSH 测试与免密、解绑、主题与桌面托盘行为 | `loadConfigUI()`, `initSettingsEvents()`, `applyAppearancePrefs()`, `loadAppearancePrefs()` |

---

## 6. Rust / Tauri 原生后端与远端探针

| 模块路径 | 职责说明 |
| :--- | :--- |
| `/src-tauri/src/lib.rs` | Tauri 应用装配与全部 IPC 命令注册表（`#![deny(dead_code, unused_imports)]`） |
| `/src-tauri/src/config.rs` · `ExportPresetConfig` | `standaloneLayout`、`mediaGoogleRegionMode`、`mrsMirrorId`、`includeCnFallbackDirect` 支持旧 JSON。缺省分别使用标准布局、默认策略、TestingCF 与启用国内直连；显式 false 可往返保存。 |
| `/src-tauri/src/config.rs` | 本机配置读写和主机互换事务。`AppConfig` 与 `NatNodeConfig` 支持拓扑、账号、周期价等兼容字段。`clear_primary_binding` 保留应用偏好与资产清单，`promote_primary_binding` 迁移导出引用及配额。`billingCycle` 保留价格周期，`primaryNodeMetadata` 保留原机器的分享链接及流量快照。 |
| `/src-tauri/src/ssh_client.rs` | 独立 VPS 持久 SSH JSON-RPC 会话、按节点隔离和按端点身份复用。`validate_ssh_target` 校验 SSH 参数，`launch_ssh_key_wizard` 安装公钥，`probe_ssh_target_quick_fill` 在 8 秒期限内执行只读探测。 |
| `/src-tauri/src/commands.rs` | `unbind_primary_vps`、`promote_node_to_primary`、`probe_ssh_quick_fill`；`launch_ssh_wizard` 支持可选节点或显式表单目标。`get_audit`、`close_vps_conn`、`get_logs`、`run_service_action` 按 `nodeId` 路由。`manage_node_ledger` 支持轻量探针降级；`get_all_nodes_users` 返回 `nodeKind`、`nodeRole`、`topologyRole`。另提供总览、体检和 `probe_node_capabilities`。 |
| `/src-tauri/src/alpine/exits.rs` | 动态 NAT 出口发现、延迟解析、无硬编码白名单安全切换与多厂家适配器执行 |
| `/src-tauri/src/alpine/ssh.rs` | 轻量 POSIX SSH 脚本执行器、系统概览与跨发行版能力探测（`probe_node_capabilities_ssh`） |
| `/src-tauri/src/alpine/config.rs` | 远端配置原子变更、备份与回滚（支持扩展协议族） |
| `/src-tauri/assets/remote_agent_alpine.sh` | 零 Python 依赖 POSIX 远端探针（支持 `probe_capabilities` 跳过独立 VPS 宿主机 API 探测、动态出口发现/切换、原子配置及 `systemd`/`OpenRC` 双模式持久化流量账本） |
| `/src-tauri/assets/remote_agent.py` | 独立 VPS 常驻 JSON-RPC 探针。总览从 `/proc/net/snmp` 取累计与窗口 TCP 重传率，安全体检优先读 `sshd -T`，失败时解析 SSH 配置。`audit` 保留 host 并输出 destIP。`probe_tcp_hop` 以 stdlib 进行 1–5 次 TCP 握手，返回各次耗时、成功样本平均和失败率。 |
| `/src-tauri/src/commands.rs` · `probe_hop_latency` | 校验来源、受管目标及已配置服务端口，经来源 VPS 的持久 SSH 会话调用 `probe_tcp_hop`。`constants.rs` 集中维护三次采样与调用超时。 |

---

## 7. 质量门禁脚本

| 脚本路径 | 验证内容 |
| :--- | :--- |
| `/scripts/verify-all.mjs` | Import / DOM / IPC、原生弹窗、远端脚本 LF、隐私、离线导出与二维码；覆盖解绑空态、粘贴确认与断连、终端默认命令、总览新增控件与 Demo 指标、SSH 能力与快填、分享链接与 SSH 文本解析、月费去重、方案引用、主副互换和扩展机审计/日志隔离。 |
| `/scripts/privacy-check.mjs` | 个人配置文件、私钥、订阅 Token 与非 RFC 5737 公网 IP 零泄漏扫描 |
| `/scripts/verify-all.mjs` · M1–M4 | 覆盖静默刷新失败保帧、60 秒留存、双机目的与来源归属、三次握手响应、成员凭证差异、三种自建布局、五种机场输入、镜像及规则引用闭合。对三种成品验证 DNS、嗅探、双层 IPv6 与国内直连优先顺序，检查损坏成品阻断以及 Vision、SNI 告警边界。 |
