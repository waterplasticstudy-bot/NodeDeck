# NodeDeck v2.2.1 模块与公共能力索引

开发前按职责查阅本索引。Rust Workspace 包含三个 crate，NodeDeck 桌面应用由 Tauri v2 承载本地 React 资源。新增、迁移或删除公共能力时同步修订本页。

活跃文档为中英文 README（使用、网络与构建入口）、CONTRIBUTING.md（开发依赖与门禁）、docs/ENGINEERING_RULES.md（工程铁律）和本索引（架构、接口与验证）。安全相关源文件改动后同步 SHA256SUMS-source.txt。

## 1. 领域层 `crates/nodedeck-domain`（零 I/O · 零 GUI · 单一真源）

| 模块路径 | 职责说明 | 核心导出 |
| :--- | :--- | :--- |
| `crates/nodedeck-domain/src/constants.rs` | 全仓唯一集中常量与注册表：端口/超时/安全校验正则、11 协议元数据、DoH/CF 前缀、13 域防送中、AI 4 份规则集、共享与分组 MRS 注册表、STUN、海外精准域、国内子集、DNS 与嗅探清单、MRS 镜像、健康阈值、本机缓存 v2 / 720 槽 FIFO / 0.8–120 秒速率边界 / 24 小时孤立保护 / 6 小时复查 / 多节点并发与节拍、SSH 退避与空闲回收参数、窗口可见性事件、远端硬盘保留策略、成员共用判定阈值，以及 **v3 遥测 4 MiB 硬上限 / 30s 采样 / 5 固定 UTC 窗口 / 20 MB 月预算 / 三网评分与重传阈值 / 部署事件名** | `MAIN_VPS_NODE_ID`, `ENV_DATA_DIR`, `WINDOW_VISIBILITY_EVENT`, `REMOTE_TELEMETRY_SCHEMA_VERSION`, `REMOTE_V3_MAX_BYTES`, `PROBE_MONTHLY_BUDGET_BYTES`, `AGENT_DEPLOY_EVENT`, `PROBE_TRIAL_EVENT`, `TELEMETRY_READY_EVENT` |
| `crates/nodedeck-domain/src/model.rs` | 监测配置 v2 缺省开启后台监测，保留旧版显式关闭与未知字段。与 v1.x `config.json` 100% 向后兼容的数据模型（内置 `#[serde(flatten)] extra` 无损保留任意未知字段，涵盖 `memberQuotaUnlimited`、`memberPolicies`、`uiMemberView`、`uiFleetView`（缺省 `cards`）、`monitoring` 与 `probePolicy`（缺省单协议），`minimizeToTray` 兼容旧 `closeToTray`） | `AppConfig`, `MemberPolicy`, `TrustedCidrEntry`, `Carrier`, `Tri<T>`, `ProbePolicy`, `ProbeTarget`, `MonitoringConfig`, `NatNodeConfig`, `ManagedNode`, `CoreError` |
| `crates/nodedeck-domain/src/probe_policy.rs` | 零依赖 RFC 6234 `sha256_hex`、保守 IANA 公网路由地址校验（阻断私网/回环/链路本地/CGNAT/云元数据 SSRF 与命令注入）、六大区预设、双协议目标和预算校验、全节点有效目标比较、端点版本指纹与 31 天流量预算模型（省流档 < 20 MB） | `sha256_hex()`, `is_globally_routable_ip()`, `validate_probe_host()`, `validate_probe_policy()`, `resolve_effective_targets()`, `effective_probe_targets_equal()`, `compute_target_version()`, `estimate_monthly_probe_bytes()`, `estimate_policy_monthly_probe_bytes()`, `resolve_comparison_targets()` |
| `crates/nodedeck-domain/src/route_classify.rs` | 零 I/O 解析 Windows 数字跳点、保留无响应跳，依据 CN2/163/CMIN2/CMI/CMNet（`221.183.*`）/4837/CUII、HE、NTT、Cogent 网段给出线路特征。按唯一的 8 位公钥前缀关联 WG 对端，六项体检按异常、待核、通过的优先级汇总；`singboxPresent=false` 的纯 WG 网关仅保留握手/MTU/TCPMSS 三项。 | `parse_tracert()`, `classify_route()`, `correlate_mesh()`, `MeshNode`, `BidirectionalRouteTrace` |
| `crates/nodedeck-domain/src/telemetry_agg.rs` | 纯 Rust 零 I/O 时序缝合、降噪与三网质量聚合唯一真源：15m 窗口按 UTC 30 秒整槽选源（同网卡、同一进程、至少 2 个本地采集点、相邻间隔 ≤12 秒），按有效槽计算覆盖率。探针按实际周期计算期望轮次与断档，区分 ICMP 和 TCPing 的桶、事件、缺口及 20 槽热力数据。跨机对比和 Fleet 使用各运营商策略主协议。三网抖动按运营商与协议的独立序号、会话配对，旧守护回退到有界时间窗，丢包或目标变化中断配对。5 固定 UTC 网格（`15m/1h/6h/1d/7d`）、32/64 位计数器回绕与重启安全差值、保峰值且不合成假时间戳的桶聚合、分断感知 LTTB 视觉抽稀、三网 RTT/抖动/丢包/内核 TCP 重传与网卡丢弃比率、正交异常事件层（永不被 LTTB 抽稀）、5 段质量评分、3 秒即时对比裁决与舰队三联胶囊构建 | `bucket_spec()`, `counter_delta()`, `select_render_indices()`, `aggregate_telemetry()`, `aggregate_probes()`, `compute_probe_score()`, `evaluate_trial_comparison()`, `build_fleet_pill()`, `TelemetryFrame`, `ProbeFrame`, `FleetPill` |
| `crates/nodedeck-domain/src/node_pool.rs` | 统一多机多厂家节点池归一化、筛选、按厂分组、月费账单去重、7 协议分享链接与 SSH 智能粘贴解析、导出方案引用扫描、动态出口旗帜推断 | `normalize_node_pool()`, `get_managed_node()`, `filter_node_pool()`, `group_nodes_by_provider()`, `calc_deduplicated_monthly_cost()`, `cost_for_pool()`, `parse_quick_import_text()`, `find_presets_referencing_node()`, `suggest_profile_slug()`, `infer_exit_flag()` |
| `crates/nodedeck-domain/src/format.rs` | 字节/速率/延迟/运行时间格式化、到期评估、11 协议标准分享链接生成、根域名提取、UFW 端口/域名/sing-box 规则语义标注、剪贴板流量文本解析 | `fmt_bytes()`, `fmt_rate()`, `fmt_mbps()`, `get_expiry_meta()`, `build_standard_node_link()`, `resolve_single_node_dialer()`, `extract_root_domain()`, `annotate_port()`, `annotate_host()`, `describe_singbox_rule()`, `parse_traffic_text()` |
| `crates/nodedeck-domain/src/client_export.rs` | 纯本地三形态离线配置生成器（全平台含订阅 `.yaml` / 纯自建无订阅 `.yaml` / Bettbox 覆写 `.js`）、单节点 YAML 唯一真源、4 场景模板、七层分流、共用 DNS 与 Sniffer、草稿校验与成品结构护栏 | `render_single_proxy_yaml()`, `build_all_platform_yaml()`, `build_standalone_yaml()`, `build_bettbox_universal_js()`, `validate_export_draft()`, `lint_generated_export()`, `EXPORT_SCENARIO_TEMPLATES` |
| `crates/nodedeck-domain/src/audit_engine.rs` | 零抖动连接审计与五级防共用引擎：速率状态机（`warming/ok/idle/reset/gap` + 回退与新建尖峰防护）、60 秒有界连接留存、定位上报与国内绕流检测、IPv4 `/24`+`/16` 与 IPv6 `/64`+`/48` 地址池归一化、零依赖 CIDR 匹配、中转节点 IP 排除（连接 IP 优先，域名前置机回读资产 ipv4，跳过自身与无效值，由 service、wire 与演示审计共用，回归测试 relay_ips_prefer_connection_ip_and_only_fall_back_for_domain_fronts）、成员级白名单与跨池多帧持续确认（消除 CGNAT 误报与历史峰污染） | `AuditTracker`, `ConcurrentConfirmState`, `AuditConnRow`, `AuditRates`, `MemberIpEntry`, `MemberSharingAssessment`, `NodeSharingSummary`, `normalize_cidr()`, `ip_matches_cidr()`, `extract_relay_ips()`, `assess_all_members_sharing_with_context()`, `summarize_node_sharing()` |
| `crates/nodedeck-domain/src/qr.rs` | 零外网离线二维码矩阵编码器（MIT `qrcode` crate） | `encode_qr()`, `QrMatrix` |
| `crates/nodedeck-domain/src/demo_data.rs` | 纯内存 RFC-5737 演示沙箱数据（总览/引擎/审计/Mihomo/NAT 多出口，以及 v3 连续无断档 15m / 真实 13m 断档 6h–7d 遥测、晚高峰电信高丢包 + 3.5% TCP 重传三网原始流、`vps_us_home` 旧版 v3 提醒、`nat_jp_softbank` 待升 v3 状态） | `demo_config()`, `demo_overview()`, `demo_singbox_config()`, `demo_audit()`, `demo_mihomo_status()`, `demo_nat_exits()`, `demo_raw_metrics()`, `demo_raw_probes()`, `demo_probe_policy()`, `demo_agent_caps()` |

### 离线导出与成品门禁

- 桌面命令 `domain_build_export_preview` 在草稿通过后调用对应生成器和 `lint_generated_export`。前端 `frontend/src/views/ExporterView.tsx` 在三种格式的“测速与分流细节”中均提供落地、直连、拒绝域名输入。`frontend/src/views/exportDraft.ts` 在自检失败时显示错误并阻止使用该预览。
- `crates/nodedeck-domain/src/constants.rs` 的 `EXPORT_SHARED_RULE_PROVIDERS` 与 `EXPORT_AI_RULE_PROVIDERS` 提供全部布局必需的 12 项，非极简布局再合并 `EXPORT_SERVICE_RULE_PROVIDERS` 的 5 项。Apple、Microsoft 限定为 `@cn`，分别使用 `./ruleset/apple_cn_domain.mrs` 和 `./ruleset/microsoft_cn_domain.mrs`。Bettbox 合并宿主 `rule-providers` 前按键、URL 与路径清理这两家的旧全量库及缓存，兼容正反斜杠。导出定义覆盖同名规则集，保留其余自定义项。两种 YAML 的 TCP 保活间隔与空闲时间、订阅缓存路径、刷新与健康检查间隔、测速容差、UA 和策略组名均由常量维护。
- `client_export.rs` 的 `export_rules` 按入口与内网、用户域和应用覆写、定位与 STUN/QUIC 防护、海外精准域与 AI/GitHub、受限国内直连、通用海外再国内、MATCH 的顺序生成规则，域名及关键词匹配忽略 ASCII 大小写并保留首条。应用条目去首尾空白并丢弃空项、逗号或换行污染项。仅有效进程名启用严格匹配，YAML 将进程模式写成带引号的字符串。纯自建的机场目标依次回退到已有前置组或当前布局的通用代理组。
- `EXPORT_PROXY_EXIT_DOMAINS`、`EXPORT_AI_CORE_DOMAINS`、`EXPORT_FAKE_IP_FILTER_ENTRIES` 与 `EXPORT_SNIFFER_*` 供三形态共用。`dns_policies` 先为 `+.googleapis.cn` 指定海外 DoH，再处理国内规则集和后缀。Fake-IP 黑名单按规则集和具体域豁免。`sniffer_settings` 合并去重后的入口、运维主机单地址网段与静态例外，仅 HTTP 覆写目的地址。
- Bettbox 的 `main(config)` 复制输入配置。仅当注入节点前缀逐项等价、模板组前缀逐项同名且除首组外结构等价、规则数组完全等价时，`isReentry` 才剥离两个前缀。首组“前置代理”可扩展原节点与 provider。首次覆写保留与注入节点完全等价的原节点。前置组用 `use` 接入全部 `proxy-providers`，仅在既无静态前置也无 provider 时回退到 `DIRECT`。
- 从原节点的 `dialer-proxy` 及每个 provider 的 `proxy`、`override.dialer-proxy` 出发，广度优先收集原策略组的传递依赖。名称冲突时分别使用“原订阅-”“原订阅组-”前缀及递增后缀，重名节点全部保留，同名引用取首个定义。组引用优先于节点引用，分配完名称后统一改写副本中的拨号目标和组成员，依赖组追加到末尾。
- 节点与策略组共用名称空间，provider 单独按键解析。Bettbox 对组成员、组的 `use`、节点拨号和两种 provider 引用执行整图三色 DFS，遇到悬空引用或循环依赖即抛错。原订阅中独立的组环也会被拒绝。`EXPORT_BUILTIN_TARGETS` 为脚本与静态自检共用的内置目标清单，包含 `DIRECT`、`REJECT`、`REJECT-DROP`、`PASS` 和 `COMPATIBLE`。
- Bettbox 用跨执行上下文的对象类型判断读取宿主 DNS，支持普通对象及空原型对象。仅保留 `EXPORT_BETTBOX_PRESERVED_DNS_KEYS` 列出的监听、Hosts 和缓存设置，再用与 YAML 共用的 DNS 和策略重建 `config.dns`。
- 成品自检解析 YAML 段及 Bettbox `MEMBER_CONFIG`，校验拨号对象、组成员、`use` 对 `proxy-providers` 的引用和规则目标闭合，以三色 DFS 拦截节点与组的单跳和多跳环。旧厂商库与旧缓存只在 `rule-providers` 的键、URL、路径和顶层或嵌套 `RULE-SET` 引用中检查，并核验宿主过滤代码。节点名和机场订阅地址可含同样的文本。顺序检查只比较顶层匹配，锁定 Apple 定位域、Google 特例、GitHub、可选国内兜底和海外大集的优先级，并检查双层 IPv6、DNS 遵循规则、海外 DoH 和黑名单模式。

---

## 2. 异步内核层 `crates/nodedeck-core`（零 Tauri · 零 WebView · Tokio 异步）

| 模块路径 | 职责说明 | 核心导出 |
| :--- | :--- | :--- |
| `crates/nodedeck-core/src/service.rs` | 统一纯 Rust 异步业务门面，收口全部运维、配置、成员配额与信任策略保存、单成员全量精准断连、引擎、审计、全节点轻量巡检、远端/本机合并历史查询、监测配置保存、活跃 SSH 会话三次 ping 中位数与经物理网卡源地址验证的业务端口三次 TCP 握手中位数、远端历史维护、**v3 遥测缝合/三网探针/3 秒测速/嵌入式原子部署门面**、Mihomo、隧道、终端与导出接口 | `NodeDeckCore`, `compute_net_deltas()`, `save_full_config()`, `save_member_quota_setting()`, `save_member_policy()`, `kill_member_connections()`, `scan_all_nodes_overview()`, `fetch_stitched_history()`, `fetch_probe_history()`, `deploy_agents_v3()` |
| `crates/nodedeck-core/src/service/diagnostics.rs` | Windows 物理默认路由与网卡硬件属性核验，排除虚拟出口并通过零依赖 Win32 `IP_UNICAST_IF`（TCP 直连）与 `iphlpapi::IcmpSendEcho2Ex`（物理 IPv4 逐跳追踪）绕过活跃 TUN 测量真实直连与去程，非 Windows 或 IPv6 回退同族源地址与 `tracert`。去程与 SSH 回程按需并发。只读 WG 拓扑与指定节点 DF 自检，健康事件读取和清空。 | `direct_latency()`, `run_bidirectional_route_trace()`, `inspect_wireguard_mesh()`, `get_health_events()`, `clear_health_events()` |
| `crates/nodedeck-core/src/service/overview.rs` | 每节点请求合并，完整采集可满足轻采，force 与 generation 阻止过期落盘。全节点轻采并发上限 4，独立网卡基线，清空本机时联动磁盘、历史页、帧与速率基线。 | `OverviewPipeline`, `get_overview_with_options()`, `scan_all_nodes_overview()`, `clear_telemetry_cache()` |
| `crates/nodedeck-core/src/probe_service.rs` | v3 遥测无缝缝合、三网探针、3 秒即时对比测速与嵌入式 SSH stdin 原子部署异步编排：读≤8/写≤4 信号量、按节点和绑定隔离的指标、探针和内核页缓存，按远端时钟 lookbackSec 取页，CacheOnly 免网络读取与零 SSH `reproject` 帧缓存、`include_str!` 源码 SHA-256 校验、Alpine/Linux 双路径兼容、部署并发 4 与取消/单机重试。保存策略在 CAS 内按有效端点决定是否改变 revision。能力握手与部署预检共用 `AgentCaps.updateAvailable`，对比远端与内嵌脚本的 SHA-256 前 16 位 | `ProbeService`, `embedded_v3_py_b64_and_sha256()`, `embedded_v3_sh_b64_and_sha256()`, `fetch_stitched_history()`, `fetch_probe_history()`, `fetch_fleet_probe_summary()`, `save_probe_targets()`, `run_probe_now()`, `plan_agent_deploy()`, `deploy_agents_v3()` |
| `crates/nodedeck-core/src/telemetry_store.rs` | 本机独立 `telemetry_cache.json` 持久化缓存（与 `config.json` 隔离、遵循 `NODEDECK_DATA_DIR`、每节点按序入队的 720 槽 FIFO，同源 30 秒槽保留最新序号，slotPoints 保存原始子采集点，4 秒重试去重，v1 消毒迁移、损坏备份、generation 拒绝清空前的在途写入、严格 4 MiB 磁盘硬上限自动裁剪、含三网摘要与守护能力缓存、每节点 60 条已验证直连记录和全局 180 条脱敏状态跳变事件、自动脱敏剥离成员公网 IP 与可疑主机名，`memberSampledAtMs` 单独记录成员快照采样时间） | `load_telemetry_cache()`, `record_overview_snapshot()`, `record_probe_summary_snapshot()`, `record_overview_error()`, `record_direct_latency()`, `get_health_events()`, `clear_health_events()`, `record_audit_snapshot()`, `clear_telemetry_cache()`, `sanitize_overview_for_cache()` |
| `crates/nodedeck-core/src/config_store.rs` | `RwLock` 内存缓存 + `mtime` 校验的高性能配置存储（49µs/读）、`NODEDECK_DATA_DIR` 隔离覆盖、Windows 重试原子替换与主副机互换事务 | `load_config()`, `load_config_async()`, `update_config_async()`, `try_update_config_async()`, `promote_primary_binding()`, `clear_primary_binding()`, `preserve_inherited_ssh_keys()` |
| `crates/nodedeck-core/src/ssh_client.rs` | **并发多路复用**持久 SSH JSON-RPC 客户端（按 `id` 异步分发、仅幂等只读操作自动重试严禁重放写命令、单 RPC 超时不误杀健康长连接、节点级指数退避与空闲会话自动回收，保护主机、活跃机与监测集合，ping_active 只复用活跃连接）、固定 `sh -s` stdin 脚本执行与免密向导 | `PersistentSshClient`, `SshTarget`, `reap_idle_sessions()`, `exec_ssh_script()`, `validate_ssh_target()`, `probe_ssh_target_quick_fill()`, `launch_ssh_key_wizard()` |
| `crates/nodedeck-core/src/terminal.rs` | 跨平台 `portable-pty` 交互终端管理：64 KB 有界帧合并背压、Windows ConPTY 子进程退出自动回收句柄防止 EOF 挂死 | `TerminalManager`, `PtyTarget`, `PtyEvent`, `PtySessionInfo` |
| `crates/nodedeck-core/src/accounts.rs` | 外置原生 Edge/Chrome 独立 `--user-data-dir --app` 浏览器沙箱、单次 `subscription-userinfo` 订阅头查询与原生异步 TCP 测速 | `open_isolated_browser()`, `clear_isolated_session()`, `fetch_subscription_snapshot()`, `tcp_ping()` |
| `crates/nodedeck-core/src/tunnel.rs` | 零公网暴露远端 sing-box 面板加密 SSH `-L` 回环隧道管理与实时 HTTP 轮询 | `TunnelManager`, `TunnelTarget`, `TunnelInfo` |
| `crates/nodedeck-core/src/provision.rs` | 空白机 POSIX 预检 + 官方 APT / GitHub SHA-256 `sing-box` 安装与初始化配置生成 | `preflight_machine()`, `install_singbox_official()`, `PreflightReport`, `InstallReport` |
| `crates/nodedeck-core/src/dns_check.rs` | 阿里/Cloudflare DoH Fake-IP 免疫域名解析、CF 橙云段预警与并发 TCP 端口验证 | `verify_domain_dns()`, `DnsVerifyReport` |
| `crates/nodedeck-core/src/mihomo.rs` | 本机 `127.0.0.1` Mihomo/Clash API 客户端与 5 目标并发外网/AI 连通性探针 | `MihomoClient` |
| `crates/nodedeck-core/src/alpine/{mod,ssh,config,exits,audit}.rs` | 无 Python VPS 与 Alpine NAT 零依赖 POSIX SSH 深度适配器（10 协议入站原子事务、UFW SSH 保护、动态出口发现切换、平铺审计契约对齐、全量单成员断连 `close_alpine_member_conns`、`restart` 与单成员 `reset_member_month`） | `fetch_alpine_overview()`, `mutate_alpine_inbound()`, `fetch_nat_exit_status()`, `switch_nat_exit()`, `fetch_alpine_audit()`, `close_alpine_member_conns()`, `fetch_alpine_metrics_history()`, `manage_alpine_ledger()` |
| `crates/nodedeck-core/assets/{remote_agent.py,remote_agent_alpine.sh,nodedeck_telemetry_v3.py,nodedeck_telemetry_alpine.sh}` | 远端采集与守护共享默认物理网卡口径。CPU 采用总 jiffies 差值与 iowait 空闲时间，冷启优先读近 90 秒有效记录。轻采、远端时钟分页、v3/v2 四态健康、UTC 30 秒槽、carrierSeq 与 sessionEpoch、control.json + SIGUSR1 确认轮转。超时仅在取得写锁时原位截断历史流，受保护账本的 IP 轨迹按 ip_cutoff.json 过滤。独立 v3 遥测/三网探针守护脚本（强制 LF、零公网下载）：`nodedeck_telemetry_v3.py`（纯 stdlib 30s 采集、显式 preferred_iface 与路径类型保护、单拍异常记录后续采、systemd MemoryMax=64M、按列名映射 `/proc/net/snmp` TCP 重传、IANA SSRF/DNS-rebinding 拦截、非阻塞 TCPing/`LC_ALL=C` ICMP、31 天 20 MB 预算、4 MiB 硬上限与迟滞保护且绝不覆盖 `traffic_ledger.json`）与零 Python Alpine BusyBox 版 `nodedeck_telemetry_alpine.sh`；`remote_agent.*` 新增分页 `telemetry_page`（绕开旧 360 点预抽稀）、`telemetry_caps`、`targets_apply`、`probe_once` 与 SHA-256 校验 `deploy_v3` | 内嵌 `include_str!` |

---

## 3. 桌面壳 `crates/nodedeck-desktop`

| 模块 | 职责与调用入口 |
| --- | --- |
| `tauri.conf.json`、`capabilities/default.json`、`icons/` | 无边框主窗 1320×840，最小 390×560。Tauri 从 crate 所在目录解析 `../../frontend/dist`。主窗口权限限定为窗口控制、订阅事件与保存对话框。图标来自历史版本 `3d2469a`。 |
| `src/main.rs`、`src/tray.rs` | `NodeDeck` 二进制。常规启动启用单实例。`--demo` 或设置 `NODEDECK_DATA_DIR` 时跳过单实例并启用隐私 WebView。托盘负责重显、三种 Mihomo 模式和退出；隐藏托盘/最小化/恢复聚焦同步发射 `nodedeck-window-visibility` 事件控制后台轮询。 |
| `src/state.rs`、`src/demo_state.rs`、`src/demo_state/{operations,diagnostics}.rs` | 请求持有会话读锁，切换模式等待在途操作，回收旧 SSH、PTY 和隧道，重建独立审计状态。`--demo` 将进程锁定在内存模式，`dataDir` 为 `memory://`，含 5 成员多级风险演示数据（`same_pool`/`high`/`dual_stack`/`roaming`/`offline`）。 |
| `src/commands.rs`、`src/wire.rs` | **83 个** Tauri 命令。新增 `run_bidirectional_route_trace`、`inspect_wireguard_mesh`、`get_health_events`、`clear_health_events`，同步 Demo、TS 类型、API 门面和逐命令往返测试。`get_local_link_latency` 独立返回 `directBypassVerified` 和 `directNote`。仅在 SSH 绑定实际变更时重置审计基线；`fetch_audit` 输出完整上下文防共用评估与截断标记。 |
| `src/tests.rs`、`src/demo_state/tests.rs` | 模拟 Tauri 运行时逐一调用 IPC、校验 TS 注册表、事件与沙箱，在独立子进程验证配置切换。 |

### 后端兼容与失败路径

- `fetch_singbox_config` 统一返回 `version`、`configPath`、`installed`、`rules`。Python 探针识别 reject 和旧 block，首域或至少三个不同定位域命中时启用。开关返回更新后的状态。Alpine 及无 Python 适配器拒绝切换，返回 `UNSUPPORTED_OPERATION`。规则语义标注使用单独的双域门槛，自定义条件仅列键和计数。
- `scan_all_nodes_users` 在同一配置快照上按 `NODE_SCAN_CONCURRENCY` 限流，按配置顺序返回主机、角色、入站和逐节点的 `ok/error`。无主机、无配置、空入站及 SSH 失败都有原因。
- 桌面 `save_config` 接收 `load_config` 返回的完整快照，含节点、账号、预设和偏好。内核 `NodeDeckCore::save_config` 供局部设置调用，保留独立集合。两者共用原子写入与旧字段兼容逻辑。

## 4. 液体玻璃前端 `frontend/`（React 19 + TypeScript + Vite 6 + Lucide + xterm.js）

总览详情与全部节点一览共用 `frontend/src/utils/overviewTraffic.ts` 的 `totalTraffic`。Python 完整采集、后台轻采及全部检测均调用 `get_vnstat_monthly`。同一 SSH 会话、网卡和自然月共享 120 秒缓存，跨月和切换网卡后重新查询。缺少有效月统计时只展示网卡累计量，隐藏月配额占比。服务商账期可能与自然月不同。回归入口为 `crates/nodedeck-core/tests/remote_agent_regressions.py`。

资产管理由 `views/AssetsView.tsx`、`components/MachineEditorModal.tsx` 和 `utils/assetDetails.ts` 共用可选的 `assetDetails`。资产卡展示配置、月配额、计费方向、到期倒计时与连接状态，隐藏本地保留的服务商历史快照。连接使用 host / publicIp，UDP 服务的 TCP 测试走 SSH。手动测试按主机与端口匹配，显示测试时间。领域层 `normalize_node_pool` 从配置扩展字段读取资料，`config_store` 在主机切换时一并转移。总览通过 `utils/traffic.ts` 对本地采样应用双向求和、仅出站或 `max_direction` 入出取大。配额单位 `quotaUnit: "GB"` 表示十进制，缺省沿用旧版二进制。回归入口为 `node --test frontend/tests/traffic.test.mjs` 和 `cargo test -p nodedeck-core --test asset_metadata`。

| 模块 | 职责与调用入口 |
| --- | --- |
| `frontend/src/config/uiConfig.ts`、`styles/{tokens,liquid-glass}.css` | 全站唯一 UI 参数与 Liquid Glass 样式真源：`timing`（含 Toast 驻留、360px 镜面流阈值、Sparkline 60 点环形缓冲、失焦 30s 降频）、`breakpoints`（640px 移动 Dock / 1040px 窄轨 / 1180px 抽屉停靠）、WCAG AA 浅/深色三网身份色 `--chart-ct/--chart-cu/--chart-cm` 、明暗主题 `--matrix-*` 热力色阶与图表结构 Tokens、高对比语义字色与成员行/卡/抽屉尺寸 Tokens。 |
| `frontend/src/types/{ipc,models}.ts`、`services/{api,memberActions}.ts` | 与 Rust **83 条** Tauri 命令 1:1 对齐的强类型契约；`createApi(transport)` 含窗口可见性与 `nodedeck-agent-deploy` 部署进度事件订阅；`memberActions.ts` 收口成员入站能力判断与生命周期变更。 |
| `frontend/src/context/AppContext.tsx`、`frontend/src/context/resources.ts`、`hooks/{useRateHistory,useMemberAudit}.ts`、`utils/{format,share,sharing,members}.ts` | 全局会话、偏好与成员配置及探针目标共用串行写队列并按保存回执更新、活跃节点完整采集、后台轻采（默认 8 台、30 秒、并发 4、失败退避 30/60/120 秒）、Fleet 可见时全行刷新、`telemetryTick` 增量重算触发器、类型化深链意图（`AuditIntent` / `usersSearchPrefill`）、托盘隐藏彻底停询 + 失焦降频 + 唤醒补刷；10 级防共用唯一真源 `sharing.ts`；总览、审计共用 `useMemberAudit`，按活动连接及来源 IP 判在线，未标注连接不计人数。`members.ts` 区分活跃、空闲、在线待采样、离线和状态未知，取最近结束连接与 IP 轨迹中较晚的时间。`useFreshMemberNodes` 供用户与门禁、全部节点共用，采集失败或超过 3 个轮询周期显示未知，手动模式按默认后台周期计算；60 点实时速率 Sparkline 缓冲 `useRateHistory.ts`。 |
| `frontend/src/context/nodeFrameStore.ts` | `useSyncExternalStore` 按节点订阅，16 节点重帧 LRU、请求代次与缓存 generation、清空后等待首帧、按窗口同步与重投影。维护回执同步更新节点与 overview 的存储健康。 |
| `frontend/src/components/ProbePanel.tsx`、`probe-panel.css` | 三段链路、单机详情、三线对比与手动双向路由。`GlassProbeComparisonChart` 叠画同一运营商的多机曲线，比较卡显示主协议、均值、P95、抖动、丢包、重传及直连。 |
| `frontend/src/components/FleetOverview.tsx`、`FleetOverview.css`、`frontend/src/utils/fleetPresentation.ts` | 卡片墙和双视角列表共用节点信息、纯 WG 网关判定、轻采与速率回退。偏好随串行配置保存，健康事件抽屉按时间倒序展示和清空。 |
| `frontend/src/components/glass/Matrices.tsx`、`Matrices.css` | `GlassSegmentedBar`、`GlassProbeHeatStrip` 共用 `uiConfig.fleet` 槽数、色阶和明暗主题令牌，空槽与 0% 丢包分别绘制。 |
| `frontend/src/components/WireGuardPanel.tsx`、`wireguard.css` | 展示对端关联、MTU、收发、默认出口、握手、绑定证据、六项防泄漏检查及手动 1292 B DF 测试结果。 |
| `frontend/src/components/{MonitorStatus,LocalCachePanel}.tsx` | 四态守护徽标、采集耗时与本机链路延迟、132px 实时区与 104 × 22 趋势图。Fleet 抽屉与维护中心共用本机缓存明细与清理确认。 |
| `frontend/src/components/glass/{Controls,Charts,Overlays}.tsx`、`frontend/src/components/glass/index.ts` | 公共液体玻璃组件库：`GlassCard`、`GlassButton`、`GlassSegmented`、`GlassPill`、`GlassDrawer`、`GlassSparkline`、`GlassRingCard`、`GlassGapMarker`（零灰块底部缺口刻度条）、**`GlassTelemetryChart`（Fritsch–Carlson 单调样条、单渐变/镜面双向吞吐、4 KiB/s 起的网络档位、突发标记、独立内存色、峰值伴随线、键盘准星与空心收笔虚线桥）**、**`GlassProbeChart`（三层共轴三网 RTT 多线 + 3×丢包轨道 + TCP 重传微图）**、**`GlassProbeScore`（末段按分数比例填充的 5 段评分胶囊）**、**`GlassTriCarrierPill`（可点击三网三联胶囊）**、`GlassProgressBar`、`GlassModal`、`GlassConfirmModal`、`GlassToastStack`、`QrCodeCanvas`。 |
| `frontend/src/utils/probePresentation.ts` | `probeStepMs` 与 `splitProbePoints` 按运营商实际步长和缺口分段。`snapshotToDraft`、`comparisonDraft`、`matchPresetFromDraft` 和 `presetDraft` 处理三网目标与协议回显，Demo 仅使用 RFC 5737 地址。`probeLossSpans` 将桶与原始事件按运营商和 UTC 槽合并，左对齐整槽，保留较高严重度并随聚焦淡出。 |
| `frontend/src/components/ProbeOverlays.tsx` | 按有效目标回显预设或自定义目标，持久化 `preset:<regionId>:<proto>`，切机时隔离旧响应。三网目标配置与 3 秒即时测速抽屉（`GlassProbeTargetDrawer`，含省流 `<20MB` / 60s 高频档与 24h 基线 Δ 对比）及全节点嵌入式 SSH SHA-256 原子部署弹窗与可最小化悬浮胶囊（`AgentDeployModal`、`FloatingDeployPill`）。 |
| `frontend/src/components/members/{MemberRow,MemberInspector}.tsx`、`frontend/src/components/members/index.ts`、`members.css` | `MemberSummary` 同时展示在线人数及风险入口，`MemberList` 展开全部在线成员，离线折叠、搜索直达。`MemberRow`（标准与紧凑行均含速率和趋势）、`MemberCard` + `MemberCardGrid`（ResizeObserver 均衡列数杜绝孤卡、最小高度 156px）、`MemberInspector`（4 分页检查抽屉：内联配额、近期速率 Sparkline、服务端全量单成员断连、24h 地址池泳道与 1 键 CIDR/多出口信任、入站门禁与分享）。 |
| `frontend/src/App.tsx`、`shell.css`、`components/{Appearance,ShareModal,AccountEditorModal,MachineEditorModal,InboundEditorModal,ProtocolFields,SetupWizardModal,RemotePanelModal}.tsx` | 无边框玻璃顶栏、桌面悬浮导航胶囊、半屏 76px 悬浮图标轨、`<640px` 底部悬浮胶囊 Dock、顶部状态胶囊、`.row-hit` 全行拉伸命中工具类与居中液体玻璃编辑器/向导/隧道弹窗。 |
| `frontend/src/views/{Overview,Mihomo,Singbox,Audit,Users,Assets,Exporter,Terminal,Logs,Settings}View.tsx`、`views/{overview,audit,engine,users}.css` | 全部 10 个业务视图：`OverviewView` 升级为 **4 分页（单节点详情 / 三网探针 / 全部节点一览 / 隧道与内网）** + 5 固定时间窗无缝缝合降噪图 + 零 SSH 尺寸重投影 + 自适应双列卡片墙、列表和健康事件与旧版 v3 升级提示；`AuditView` 提供 96px 4 格状态带、3 分页、可停靠成员检查抽屉和存储维护中心。探针页通过只读存储条直达，远端维护反馈区分守护确认和待确认；`UsersView` 拆出独立 `users.css` 并与审计抽屉双向深链。 |
| `frontend/package-lock.json`、`Cargo.lock` | 锁定依赖。Tauri 2.13.1、dialog 2.9.0、single-instance 2.5.5 官方维护，MIT 或 Apache-2.0。React 19、Vite 6、xterm 为 MIT，Lucide 为 ISC，TypeScript 5 为 Apache-2.0。锁文件与实测构建为准。 |

依赖来源见 [Tauri](https://github.com/tauri-apps/tauri)、[官方插件](https://github.com/tauri-apps/plugins-workspace)、[React](https://github.com/facebook/react)、[Vite](https://github.com/vitejs/vite)、[xterm.js](https://github.com/xtermjs/xterm.js)、[Lucide](https://github.com/lucide-icons/lucide) 和 [TypeScript](https://github.com/microsoft/TypeScript)。

### 三网回程出口与预设

- `ProbePolicy.probeNodeIds` 是三网探测参与节点 ID 清单，缺省兼容旧版全节点策略，空数组表示全部排除。`ProbePolicy::includes_node` 约束有效目标、策略下发和即时测速，`isProbeNode` 约束总览、摘要和抽屉。主机指标单独采集。退出探测前须对已有远端守护下发停测配置，单纯从清单移除不会停止已在运行的定时任务。
- `snapshotToDraft` 按所选范围分别读取模板目录和节点有效值。`probeSavePolicy` 在全局保存时清除参与节点的独立目标，在单机保存时保留全局预设及档位。“跟随全局”只解除当前节点覆盖。抽屉为两个范围分别保留未保存草稿，首开与重开都按已持久化的范围回显。回归覆盖六大区双协议、单机覆盖和还原全局。
- `frontend/src/config/uiConfig.ts` 的 `probePresetRegions` 维护江苏南京、江西南昌、华南、华东、华北、西南六组目标。华东 TCP 使用三家运营商网站的 443 端口。域名可能随 DNS 调度落在不同省市，结果表示线路机到当次解析端点的握手往返时间。抽屉按有效目标回显协议、端口及当前节点配置的出口。
- `ProbePolicy.egressInterfaces` 按节点 ID 指定 Linux 网卡，缺省走系统路由。`probe_policy.rs` 校验节点与网卡名，出口变化触发历史版本切换。`probe_service.rs` 将当前节点的 `egressInterface` 传给即时试测和定时配置。指定网卡时，`remote_agent.py` 先校验已安装守护的 SHA-256，旧版需先升级。Alpine 仅支持系统路由。
- `remote_agent.py`、`nodedeck_telemetry_v3.py` 在系统解析及公网地址检查后用 `SO_BINDTODEVICE` 或 `ping -I` 绑定探测连接。网卡缺失、权限不足时返回本地错误或拒绝，禁止重试默认出口。DNS 解析沿用主机解析器。回归入口为 `probe_interface_is_node_scoped_and_changes_history_revision`、`remote_agent_regressions.py` 和 `frontend/tests/probePresentation.test.mjs`。

### 双协议调度与只读诊断

- Python v3 守护按 UTC 槽调度，`dualProtocol` 和 `comparisonTargets` 启用双协议。每个运营商、每种协议独立计序，在同一 `v3/probe_history.jsonl` 保存协议、实际地址族和周期。省流档按 60 秒 ICMP、240 秒 IPv4 TCPing、300 秒 IPv6 TCPing 调度。域名先按较高成本预留，再按解析结果结算。31 天共享 18,900,000 字节主动探测额度，余量不足返回 `budgetPaused`。高频档独立计量。指定接口或启用双协议时下发前核对守护 SHA，Alpine POSIX 守护使用单协议和系统路由。
- `remote_agent.py` 的 `route_trace` 在验证全部 DNS 地址后绑定 `egressInterface` 或 `eth0`，依次查找 `mtr`、`traceroute`。`wg_inspect` 分字段读取 WG 公共信息，读取 peer 路由生效 MTU 与 NAT 出口双向 `TCPMSS`；`sing-box` 绑定优先 `jq`、无 `jq` 时自动回退纯 Python 标准库只读投影（仅输出业务路由、DNS 及 Reality 接口名与转发标记，零凭据泄露，无 `sing-box` 时显式标记 `singboxPresent=false`）。自动低频单包和手动 DF 测试仅绑定 WG 接口访问单主机私网对端，全隧道客户端（`AllowedIPs=0.0.0.0/0`）自动推断同段 `.1` 网关。
- `crates/nodedeck-domain/tests/probe_revision5.rs` 验证周期、覆盖率、缺口、热力及协议隔离。`crates/nodedeck-core/tests/probe_revision5.{rs,py}` 离线验证预算、双协议调度、IPv6 和内网探测。`remote_agent_regressions.py` 覆盖不可信目标、路由工具降级、绑定和脱敏。`crates/nodedeck-desktop/src/tests.rs` 覆盖新增命令的内存沙箱往返。

## 5. 验证入口

1. `npm --prefix frontend ci`、`npm --prefix frontend run typecheck`、`npm --prefix frontend run build`。生成资源后再执行 Cargo 命令。
2. `cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo test --workspace`。`remote_agent_regressions.rs` 使用 `NODEDECK_TEST_PYTHON` 指定的 Python 3 离线执行真实采集函数。守护连续三拍、异常恢复、目标版本保持及旧 SHA 识别均有回归。`node --test frontend/tests/*.mjs`（Node 24）检查十二组预设、单节点覆盖、双协议、60s/240s 连续曲线和同槽丢包去重。`fleetPresentation.test.mjs` 检查网关、后台速率与 20 槽色阶。T1–T10 覆盖单飞和冷启、近采与断档、FIFO 和旧版迁移、双层配对、四态健康、轮转确认与超时、清空代次。`stress_and_privacy.rs` 覆盖并发配置、ConPTY 背压、千节点导出、审计、QR、LF、旧配置与 Rust/前端隐私检查。
   导出回归位于 `crates/nodedeck-domain/src/lib.rs` 和 `crates/nodedeck-core/tests/stress_and_privacy.rs`。覆盖全平台、纯自建三布局与 Bettbox 的正反例。Node.js 在标准输入上执行 `node --check -` 并连续应用两次覆写，核验跨上下文 DNS、provider 独占依赖、两种链式模式的等价节点消歧、旧厂商清理、输入对象保留及严格幂等性。用拓扑排序独立检查输出图，并断言循环输入抛错。交付时另用 YAML 解析器检查四份离线产物，并与 JS 执行结果核对 DNS 和 Sniffer。
3. `cargo build -p nodedeck-desktop` 和 `cargo build --release -p nodedeck-desktop` 默认内嵌静态资源。`.github/workflows/release.yml` 先构建前端再打包 Windows 和 macOS。开发时按 README 启动 Vite 并传 `--no-default-features`。
4. 逐项复算 `SHA256SUMS-source.txt`。检查 `assets/*` 为无 BOM 的 UTF-8 与 LF，前端十六进制颜色集中于 `styles/tokens.css`，采集耗时和链路延迟分别使用对应的测量值。
