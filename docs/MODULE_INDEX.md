# NodeDeck 模块与公共能力索引（Module & Shared Capability Index）

> **维护准则（铁律 #3 & #5）**：每次开发新功能前必须先查本索引，严禁重复实现已有能力；新增、重命名或删除公共模块/函数/IPC 命令后，必须在当次迭代中原地修订本文件。

---

## 1. 基础设施与运行入口

| 模块路径 | 职责说明 | 核心导出 / 唯一入口 |
| :--- | :--- | :--- |
| `/server.js` | AI Studio / 浏览器预览模式 Express 静态服务（`0.0.0.0:3000`） | `npm run dev` / `npm run start` |
| `/src/app.js` | 统一顶栏状态复位 (`resetTopStatusStrip`)、切机与节点变更（含资产/设置页主副互换与解绑）实时同步当前节点摘要、全局节点编辑直达统一弹窗；纯 VPS 节点池隐藏 NAT 筛选 | `bootstrap()`, `renderNodeSwitcher()`, `switchToNode()`, `loadActiveOverview()` |
| `/src/utils/bridge.js` | Tauri v2 IPC 与演示模式透明分流桥（**全前端唯一后端调用入口**） | `invokeCmd()`, `isDemoMode()`, `setDemoMode()`, `copyToClipboard()`, `withButtonLoading()`, `openExternal()`, `onPtyData()`, `onPtyExit()` |
| `/src/utils/demo-mock.js` | 内存演示配置、独立节点审计与日志、SSH 快填、解绑和主副互换。主机与扩展 VPS 总览提供 TCP 重传及 SSH 鉴权示例。双 VPS 样本包含同一成员两端的来源、目的 IP 与模拟握手 | `demoInvoke()`, `resetDemoState()`, `getDemoSeedHistories()` |

---

## 2. 集中常量与领域注册表（铁律 #2 唯一真源）

| 模块路径 | 职责说明 | 核心导出 |
| :--- | :--- | :--- |
| `/src/constants/ui-constants.js` | 从零搭建的两种拓扑、五步名称、默认端口、七种可选协议的灰云/CDN/传输要求、四家 DNS 控制台、云安全组及官方客户端外链 | `SETUP_WIZARD_MODES`, `SETUP_WIZARD_DEFAULTS`, `PROTOCOL_TLS_REQUIREMENTS`, `EXTERNAL_GUIDE_LINKS` |
| `/src-tauri/src/constants.rs` | DNS 名、邮箱、证书路径白名单，TLS 协议、ACME/Origin 目录，官方安装端点、版本、命令超时及 CF 前缀 | `DOMAIN_NAME_PATTERN`, `EMAIL_PATTERN`, `CERT_PATH_PATTERN`, `TLS_INBOUND_PROTOS`, `SINGBOX_MIN_VER_ANYTLS`, `SINGBOX_BLOCK_REMOVED_VER`, `DOH_ENDPOINTS`, `CF_IPV4_PREFIXES`, `CF_IPV6_PREFIXES`, `CF_PROXY_WARNING` |
| `/src/constants/ui-constants.js` | 角色快选、拓扑推荐、节点徽标，以及引擎（含 `monitor_only` 纯监控）、流量计费口径、协议、出口和地区注册表 | `MACHINE_QUICK_PRESETS`, `TOPOLOGY_ROLES`, `TOPOLOGY_ROLE_META`, `MANAGED_NODE_ROLE_META`, `TRAFFIC_BILLING_MODES`, `PROTOCOL_REGISTRY`, `EXPORT_FORMAT_CATALOG`, `ENGINE_CATALOG`, `EXIT_ADAPTER_PRESETS`, `REGION_KEYWORD_FLAGS` |
| `/src/constants/ui-constants.js` | 审计留存上限和国内域名提示；三种导出格式共用的布局、落地接入模式 (`LANDING_ACCESS_MODES`)、区域策略（含 `media_only_airport`）、模板、镜像、DNS、QUIC 阻断、嗅探豁免网段、13 域防送中清单、AI 4 份规则集清单、带词边界亚太正则、快捷排除正则、故障转移 120s/3000ms 参数、国内/粉笔 Fake-IP 黑名单及 WireGuard 默认本端地址 | `AUDIT_RECENT_LIMIT`, `AUDIT_RECENT_TTL_MS`, `DOMESTIC_LEAK_DOMAIN_RE`, `STANDALONE_LAYOUT_OPTIONS`, `LANDING_ACCESS_MODES`, `MEDIA_GOOGLE_MODES`, `EXPORT_SCENARIO_TEMPLATES`, `MRS_MIRROR_CATALOG`, `CORE_CN_FALLBACK_DOMAINS`, `EXPORT_CN_EXTRA_DIRECT_DOMAINS`, `EXPORT_FAKE_IP_CN_FILTERS`, `EXPORT_FALLBACK_INTERVAL_SEC`, `EXPORT_FALLBACK_TIMEOUT_MS`, `EXPORT_DNS_ENDPOINTS`, `EXPORT_QUIC_BLOCK_RULE`, `EXPORT_SNIFFER_SKIP_CIDRS`, `EXPORT_ANTI_LOCATION_DOMAINS`, `EXPORT_AI_RULE_PROVIDERS`, `EXPORT_APAC_FILTER_RE2`, `EXPORT_CUSTOM_EXCLUDE_PRESETS`, `DEFAULT_WG_CLIENT_ADDRESS`, `DEFAULT_WG_CLIENT_IP` |
| `/src/constants/ui-constants.js` | 终端默认命令、ANSI 主题与粘贴确认阈值，Mihomo 面板显示上限、测速和偏好校验，总览健康状态，以及资产中心内联建账哨兵与顶栏复位文案 | `DEFAULT_SNIPPETS`, `TERM_THEME`, `TERM_PASTE_GUARD`, `TERM_PASTE_PREF_KEY`, `MIHOMO_UI`, `DEFAULT_DIY_PREFS`, `DEFAULT_TEST_URL`, `HEALTH_THRESHOLDS`, `SSH_PASSWORD_AUTH_META`, `ASSETS_INLINE_NEW_ACCOUNT`, `ASSETS_MACHINE_VIEW_MODES`, `ASSETS_MACHINE_VIEW_STORAGE_KEY`, `PROFILE_ID_REGEX`, `TOP_STATUS_DEFAULTS` |
| `/src-tauri/src/constants.rs` | Rust 端集中常量、超时阈值、端口允许规则（含 `:443`）、流量计费口径枚举、独立 VPS 跳过宿主机 API 哨兵与安全校验正则 | `EXIT_CODE_PATTERN`, `SUPPORTED_INBOUND_PROTOS`, `TRAFFIC_BILLING_MODES`, `STANDARD_TLS_PORT`, `MIN_HIGH_LISTEN_PORT`, `SKIP_HOST_EXIT_API_SENTINEL`, `INBOUND_TAG_PATTERN`, `MEMBER_NAME_PATTERN` |

---

## 3. 共享领域能力与公共工具（复用优先，禁止重写）

| 模块路径 | 职责说明 | 核心导出 |
| :--- | :--- | :--- |
| `/src/utils/node-pool.js` | 节点归一化（含 `trafficBillingMode` / `portBandwidthMbps`）、纯监控节点判定、独立 VPS 长连接能力、离线粘贴解析、账单去重、未建账服务商发现与按厂家分组聚合、导出引用扫描，以及动态出口和协议能力 | `isPrimaryBound()`, `isMonitorOnlyNode()`, `normalizeNodePool()`, `getManagedNode()`, `isUnifiedVpsNode()`, `parseQuickImportText()`, `findPresetsReferencingNode()`, `calcDeduplicatedMonthlyCost()`, `suggestProfileSlug()`, `findUnlinkedProviders()`, `groupNodesByProvider()`, `listProviders()`, `filterNodePool()`, `normalizeDynamicExits()`, `resolveSupportedProtocols()` |
| `/src/utils/format.js` | 纯函数格式化（含实时字节速率 `fmtRate`）、账单折算、到期评估、加密随机凭据、多协议标准分享链接（支持 VLESS 空 flow/非 Reality、HTTP 标准凭据编码、WireGuard 本端地址等 11 协议）及按节点拓扑角色决定单节点 YAML 直连/链式模式 | `fmtBytes()`, `fmtRate()`, `fmtPingMs()`, `fmtUptime()`, `esc()`, `countryFlag()`, `getExpiryMeta()`, `randomUuidV4()`, `randomSs2022Key()`, `randomHex()`, `buildStandardNodeLink()`, `resolveSingleNodeDialer()`, `buildMihomoYaml()` |
| `/src/utils/client-export.js` | 三种离线格式共用 13 域防送中、4 份 AI 规则集、尾段规则、DNS（`fake-ip-filter-mode: blacklist` + 国内/粉笔白名单与国内 DoH 策略）与嗅探配置。支持直连自建落地与机场链式应急并存 (`landingAccessMode`)、多直连落地自动生成 `🛡️ 家宽自动切换`（120s/3000ms fallback）、`media_only_airport`、分流组内直选机场节点 (`allowGroupAirportSelect`)、`standalone_minimal` 保留 4 份 AI 规则集并按需开启 `🔧 运维通道`、按匹配键去重与自动裁剪死策略组、Mihomo `gecko` 混淆兼容与 JS `proxy-providers` 完整过滤。校验双层 IPv6、Fake-IP 黑名单、RE2、规则目标、规则重复遮蔽、死组及国内直连优先顺序 | `renderSingleProxyYaml()`, `lintGeneratedExport(content, format, opts)`, `validateExportDraft()`, `buildAllPlatformYaml()`, `buildStandaloneYaml()`, `buildBettboxUniversalJs()`, `APP_ROUTE_CATALOG` |
| `/src/utils/qrcode.js` | 零依赖离线 ISO/IEC 18004 二维码 SVG 编码器（V1–V16，UTF-8 安全） | `renderQrSvg()` |

---

## 4. 统一 UI 基础组件与样式系统（铁律 #1）

| 模块路径 | 职责说明 | 核心导出 |
| :--- | :--- | :--- |
| `/src/components/setup-wizard.js` · `/src/index.html` · `/src/styles/components.css` | 总览（含空绑定）、资产、引擎页共用弹窗。选单机或客户端双机链式，复用机器编辑器及免密，逐端体检、协议与证书、DNS/防火墙、确认安装/创建、连通/二维码/导出。新机器保存通过 `nodedeck:machine-saved` 返回。所有向导网页走 `openExternal` → `open_external_url`，PEM 仅保留在本次会话。 | `openSetupWizard(appState, openMachineEditor)`, `setupWizardModal` |
| `/src/components/config-exporter.js` · `/src/utils/format.js` · `/src/utils/client-export.js` | 向导通过 `seedCtx.setupTargets` 只选本次机器和入站，临时指定角色，默认纯自建极简 YAML。单机直连，双机落地使用前置。VMess-WS 域名、Host、路径贯通二维码、YAML、JS。 | `openConfigExporter`, `getExportCredentials`, `buildStandardNodeLink`, `renderSingleProxyYaml` |
| `/src/styles/tokens.css` | 全站唯一 Design Tokens（Light/Dark 双主题 + 6 强调色 + 紧凑密度） | CSS Custom Properties (`--bg`, `--blue`, `--space-*`, `--radius-*`) |
| `/src/styles/layout.css` | 响应式侧边栏、主画布、网格与顶部快捷栏布局 | 布局类 (`.sidebar`, `.main`, `.grid-2`, `.grid-3`, `.grid-4`) |
| `/src/styles/components.css` | 统一卡片、胶囊、分段开关、弹窗、终端、能力矩阵与资产中心自适应账号栅格/按厂分组/内联建账样式 | 组件类 (`.card`, `.pill`, `.btn`, `.sub-panel`, `.exit-tile`, `.cap-strip`, `.proto-chip`, `.assets-account-grid`, `.assets-group-box`, `.assets-card-actions`) |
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
| `/src/pages/overview.js` | 统一独立 VPS 实时总览（主 VPS + 任意扩展独立 VPS，支持单向/双向流量口径、`vnstat` 跨重启月统计、自定义端口带宽上限与 UFW 规则去重）、WireGuard 多 Peer 卡片与实时速率、物理网卡丢包/错包窗口率与疑似外部泛洪预警、TCP 连接态分布、NAT Conntrack 水位、引擎能力画像、SSH 密码鉴权、TCP 重传率、安全与防入侵体检、出口 IP 体检 | `loadOverview()`, `initOverviewEvents()`, `openIpCheckSheet()`, `hideBanner()` |
| `/src/pages/nat-overview.js` | 通用多机/多厂家轻量节点总览（全部 NAT + 无 Python 扩展 VPS 降级视图）：SWR 缓存、系统与面板能力画像、动态 NAT 出口自动发现/同步/切换与厂家适配器配置 | `loadNatOverview()`, `initNatOverviewEvents()`, `getActiveNatNode()`, `renderNatPingChart()` |
| `/src/pages/singbox.js` | 节点引擎与协议管理中心（统一主 VPS 与全部扩展 VPS 路由）：动态渲染可用协议矩阵、VLESS Reality 回落隔离 (`bind_interface` / `max_time_difference`) 状态展示、自适应入站表单（支持跳过 UFW 自动放行）、纯监控/WG 隧道友好空态与配置回滚 | `loadSingboxConfig()`, `initSingboxEvents()` |
| `/src/pages/users.js` | 跨节点归属矩阵、角色筛选和单机凭证管理（自动跳过纯监控/WG 隧道机不触发假缺失预警）。在搜索与筛选前计算前置及落地成员差异，目标端存在读失败时保留未知状态。生成配置入口传入节点、入站标识和成员上报的 flow | `getCredentialGaps()`, `loadUsers()`, `initUsersEvents()` |
| `/src/pages/audit.js` | 当前机审计、按连接 ID 增量的全机与成员实时上下行速率 (`computeAuditRates`)、来源历史及持久账本。切机与出错彻底清空旧机控制栏与卡片，同机静默刷新失败保留上一帧，纯监控/WG 隧道机展示友好隧道态。双机透视自动识别 WireGuard 内核全隧道直通不误报前置直出公网且适配纯 WG 落地机探测 | `loadAudit(appState, {silent})`, `computeAuditRates()`, `mergeRecentConnections()`, `describeAuditConnection()`, `openHopInspector()`, `initAuditEvents()` |
| `/src/pages/mihomo.js` | 本机 Mihomo / Clash API 全链路策略组、延迟测试、规则与连接表 | `loadMihomo()`, `initMihomoEvents()` |
| `/src/pages/terminal.js` | 多标签 SSH 终端与快捷命令。所有剪贴板入口经 `pasteTextToTab()` 处理，换行和长文本经确认后复核会话。右键选区复制，无选区粘贴由本机偏好控制。复用标签时核对连接身份 | `loadTerminal()`, `openTerminalWithCmd()`, `fitActiveTerminal()`, `initTerminalEvents()` |
| `/src/pages/logs.js` | 独立 VPS 的 journalctl、服务操作和出口 IP 体检，缺少 Python 时回退到同一扩展节点的 POSIX 日志 | `loadLogs()`, `initLogsEvents()` |
| `/src/pages/assets.js` | 续费与多机资产中心：账号卡片宽屏防挤压与一键删除（自动解绑关联机器防漏算）、未建账服务商一键建账、按服务商分组/平铺视图切换与搜索、主 VPS 与扩展机统一弹窗编辑（含内联新建账号与新建即设为主 VPS）、SSH 快填/免密及解绑预设警示 | `loadAssets()`, `renderAssetsPage()`, `openNatEditor()`, `unbindManagedNode()`, `updateAssetsNavBadge()`, `initAssetsEvents()` |
| `/src/pages/settings.js` | 主 VPS 拓扑、厂家和账单、表单目标 SSH 测试与免密、解绑、主题与桌面托盘行为 | `loadConfigUI()`, `initSettingsEvents()`, `applyAppearancePrefs()`, `loadAppearancePrefs()` |

---

## 6. Rust / Tauri 原生后端与远端探针

| 模块路径 | 职责说明 |
| :--- | :--- |
| `/src-tauri/src/provision.rs` | 无 Tauri 引用。通过 `ssh_client::exec_ssh_script` 的固定 `sh -s` 与 stdin 执行单次体检 `preflight_machine`。安装 `install_singbox_official` 在 Debian/Ubuntu 用临时 Signed-By 官方 APT 源下载并解包，在其他 Linux 用 [官方 Release](https://github.com/SagerNet/sing-box/releases/latest) 清单或该资产的 SHA-256 digest 生成校验输入，必须通过 `sha256sum -c checksums.txt`。已达版本且有配置可跳过。缺配置时生成回环控制器和直出，1.13 以前附 block，1.13 起用 reject 规则保护控制端口，依据 [上游迁移说明](https://sing-box.sagernet.org/deprecated/)。保留已有服务参数，支持 systemd/OpenRC。 |
| `/src-tauri/src/dns_check.rs` | 无 Tauri 引用。`validate_domain` 同时供证书校验复用。`verify_domain_dns` 并发查询 A/AAAA，阿里 DoH 失败回退 Cloudflare，拒绝 Fake-IP 响应。返回真实地址匹配、CF 橙云段提示和限定数量的目标 IP TCP 结果。UDP 协议仍需客户端握手验证。 |
| `/src-tauri/src/commands.rs` · `/src-tauri/src/lib.rs` | 新增注册 `preflight_setup_node(nodeId)`、`install_singbox_node(nodeId,req)`、`verify_domain_dns(domain,expectedIp,requireGrayCloud,checkPorts)`。扩展 `mutate_node_inbound` 的扁平 TLS/WS 请求，向导添加后按原机器身份登记服务端口、Reality 公钥。回写失败可用 `sync_setup` 校对已有入站并补写。本机与扩展 VPS 缺 Python 时可通过 POSIX 路径读取、修改、恢复及导出。 |
| `/src-tauri/src/alpine/{config,ssh,audit}.rs` · `/src-tauri/assets/remote_agent.py` · `/src-tauri/assets/remote_agent_alpine.sh` | VLESS Reality、SS-2022、SOCKS、HTTP、Mixed 和 Hysteria 2、TUIC、AnyTLS、Trojan、VMess-WS 十种入站。Reality 缺密钥时在远端生成，回传公钥。TLS 支持 `acme_native`、`existing_files`、`origin_pem`。证书和配置经 SSH stdin 传递，Origin 文件 0600。远端锁、POSIX `config_snapshot` 摘要比对、备份、临时校验、原子替换、重载与失败回滚。UFW 先识别并放行 SSH，再按传输协议放行服务及 ACME 端口，识别失败停止。 |
| `/src-tauri/src/lib.rs` | Tauri 应用装配与全部 IPC 命令注册表（`#![deny(dead_code, unused_imports)]`） |
| `/src-tauri/src/config.rs` · `ExportPresetConfig` | `standaloneLayout`、`landingAccessMode`、`allowGroupAirportSelect`、`mediaGoogleRegionMode`、`mrsMirrorId`、`includeCnFallbackDirect` 支持旧 JSON 向后兼容与往返持久化。 |
| `/src-tauri/src/config.rs` | 本机配置读写和主机互换事务。`AppConfig` 与 `NatNodeConfig` 支持拓扑、账号、周期价等兼容字段。`clear_primary_binding` 保留应用偏好与资产清单，`promote_primary_binding` 迁移导出引用及配额并通过 `preserve_inherited_ssh_keys` 固化空密钥扩展机的旧主密钥，`apply_primary_engine_profile` 同步刷新 `primaryNodeMetadata` 防降级回退旧路径，`build_vless_link` 采用 RFC 3986 片段编码（空格为 `%20`）。 |
| `/src-tauri/src/ssh_client.rs` | 独立 VPS 持久 SSH JSON-RPC 会话、按节点隔离和按端点身份复用。`validate_ssh_target` 校验 SSH 参数，`launch_ssh_key_wizard` 安装公钥，`probe_ssh_target_quick_fill` 在 8 秒期限内执行只读探测。 |
| `/src-tauri/src/commands.rs` | `unbind_primary_vps`、`promote_node_to_primary`、`probe_ssh_quick_fill`；`save_config_cmd` 变更已绑定主 VPS 密钥时同步保护空密钥扩展机；`launch_ssh_wizard` 支持可选节点或显式表单目标。`get_singbox_config`、`restore_singbox_backup`、`mutate_node_inbound`、`get_audit`、`close_vps_conn`、`get_logs`、`run_service_action` 均按 `nodeId` 统一路由至主/扩展 VPS。`get_all_nodes_users` 对主/扩展 VPS 统一返回 `nodeKind`、`nodeRole`、`topologyRole`、`installed`。`get_overview` 经 `compute_net_deltas` 计算物理网卡窗口丢包增量/丢包率与 WireGuard 实时吞吐速率（防重启计数回退）。另提供体检和 `probe_node_capabilities`。 |
| `/src-tauri/src/alpine/exits.rs` | 动态 NAT 出口发现、延迟解析、无硬编码白名单安全切换与多厂家适配器执行 |
| `/src-tauri/src/alpine/ssh.rs` | 轻量 POSIX SSH 脚本执行器、系统概览与跨发行版能力探测（`probe_node_capabilities_ssh`） |
| `/src-tauri/src/alpine/config.rs` | 远端配置原子变更、备份与回滚（支持扩展协议族） |
| `/src-tauri/assets/remote_agent_alpine.sh` | 零 Python 依赖 POSIX 远端探针（支持 `probe_capabilities` 跳过独立 VPS 宿主机 API 探测、动态出口发现/切换、原子配置及 `systemd`/`OpenRC` 双模式持久化流量账本） |
| `/src-tauri/assets/remote_agent.py` | 独立 VPS 常驻 JSON-RPC 探针。动态解析 `sing-box` 二进制路径（兼容 APT `/usr/bin/sing-box`）；按协议族同步 UFW TCP/UDP 规则并支持 `skipUfw`；`ANTI_CHINA_DOMAINS` 与 `toggle_antichina` 对齐 13 域防送中规则；`_build_vps_inbound` 深拷贝无损保留 Reality `bind_interface` / `inet4_bind_address` / `max_time_difference` / 多 `short_id`；`get_iface` 优先表 `main` 默认物理网卡防误读 WG 接口；采集 `/proc/net/dev` 丢包错包、`/proc/net/snmp` TCP 重传与 UDP 统计、`/proc/net/tcp(6)` 连接态分布、WireGuard 多 Peer 状态（脱敏私钥/PSK）、NAT Conntrack 占用率及可选 `vnstat` 跨重启月流量；未安装 `sing-box` 时返回结构化 `installed: false` 并回退日志至 `wg-quick@` / `ssh`。安全体检优先读 `sshd -T`。 |
| `/src-tauri/src/commands.rs` · `probe_hop_latency` | 校验来源、受管目标及已配置服务端口，经来源 VPS 的持久 SSH 会话调用 `probe_tcp_hop`。`constants.rs` 集中维护三次采样与调用超时。 |

---

## 7. 质量门禁脚本

| 脚本路径 | 验证内容 |
| :--- | :--- |
| `/scripts/verify-all.mjs` · 搭建向导 | `npm run lint` 验证三处入口、三条命令、核心零 Tauri、外链、七协议、三种证书、重复安装及端口/标签冲突、WS 分享和双机诊断。内存 Demo 用 `example.com` 验证正常解析、`cdn.example.com` 模拟橙云、`pending.example.com` 模拟未生效。 |
| Rust 模块内单测 | `cargo test --manifest-path src-tauri/Cargo.toml` 覆盖白名单、版本及官方资产、DoH、CF、十协议、PEM、配置事务、UFW 缺 SSH 阻断和机器身份回写。Windows 的 POSIX 用例使用 Git 自带 sh。`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` 检查全部目标。 |
| `/scripts/verify-all.mjs` | Import / DOM / IPC、原生弹窗、远端脚本 LF、隐私、离线导出与二维码；覆盖解绑空态、粘贴确认与断连、终端默认命令、总览新增控件与 Demo 指标、SSH 能力与快填、分享链接与 SSH 文本解析、月费去重、方案引用、主副互换、扩展机审计/日志隔离、多机按厂分组/未建账发现、统一编辑与切机顶栏同步防错回归，以及 APAC 词边界、`gecko`/`1\s*💎` 排除、JS `proxy-providers` 过滤、规则遮蔽/死组防线、13 域防送中、AI 4 份规则集、`standalone_minimal` 运维/AI/Fake-IP 黑名单与 120s/3000ms fallback、网卡丢包/泛洪/TCP 状态/WG 速率渲染、成员增量实时速率与 11 协议单节点链接/YAML 回归。 |
| `/scripts/privacy-check.mjs` | 个人配置文件、私钥、订阅 Token 与非 RFC 5737 公网 IP 零泄漏扫描 |
| `/scripts/verify-all.mjs` · M1–M4 | 覆盖静默刷新失败保帧、60 秒留存、双机目的与来源归属、三次握手响应、成员凭证差异、三种自建布局、五种机场输入、镜像及规则引用闭合。对三种成品验证 DNS、嗅探、双层 IPv6 与国内直连优先顺序，检查损坏成品阻断以及 Vision、SNI 告警边界。 |
