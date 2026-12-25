/** 所有长度为 CSS 像素。修改此处后，启动时同步样式与布局判断。 */
export const uiConfig = {
  timing: {
    toastDurationMs: 3500, // 常规通知驻留毫秒数，同时决定进度条时长
    toastErrorDurationMs: 5500, // 失败通知额外阅读时间（总毫秒数）
    toastMaxStack: 3, // 右下角最多同时显示的通知数，超出时移除最早一条
    pollIntervalOptionsSec: [5, 10, 30, 0], // 顶栏按此顺序提供轮询秒数，0 表示手动
    remotePanelPollMs: 2000, // 远端面板的独立轮询间隔（毫秒）
    exportPreviewDelayMs: 220, // 编辑导出表单后等待输入稳定再请求 Rust 生成成品（毫秒）
    clockMs: 1000, // 本机时钟刷新间隔（毫秒）
    maxRateDeltaSec: 120, // 网卡计数差值推算瞬时网速的最大间隔（秒），超长断档不推算失真均值
    chartHoverSnapPx: 26, // 鼠标悬停时吸附最近采样点的最大像素距离，落入空档时提示未采集
    chartMirrorMinPx: 360, // 网络吞吐启用上下镜面双向流的最小绘图区宽度，低于此宽度自动回落单轴模式
    sparklinePoints: 60, // 实时速率 Sparkline 环形缓冲区点数（约 10 分钟 @ 10s 轮询）
    unfocusedThrottleGraceMs: 30_000, // 窗口失焦超过此时长后将轮询周期降频至 30 秒，降低后台 SSH 开销
    unfocusedPollSec: 30, // 窗口失焦超时后的后台节流轮询间隔（秒）
  },
  monitoring: {
    frameCapacity: 16, // 重型图表按节点 LRU 驻留，保留当前节点
    sampleCapacity: 720,
    sampleBucketMs: 4_000,
    utcSlotSec: 30,
    switchDebounceMs: 120,
    maxConcurrency: 4,
    defaultNodeLimit: 8,
    defaultIdleSec: 30,
    minIdleSec: 15,
    maxIdleSec: 60,
    retrySec: [30, 60, 120],
    remoteSyncMs: 30_000,
    probeSyncMs: 60_000,
    refillMs: 9_000,
    stalePeriods: 3,
    interruptedPeriods: 10,
    linkWarningMs: 300,
    burstRatio: 12,
    sparklineMaxPoints: 48,
    sparklineHoverMs: 120,
    rateScaleKiB: [4, 10, 25, 50, 100, 250, 500, 1024, 2560, 5120, 10240, 25600, 51200, 102400],
  },
  terminal: {
    defaultFontSize: 13.5, // 配置缺失时的终端字号（像素），对齐领域层默认值
    minFontSize: 10, // 字号下限，防止文字过小
    maxFontSize: 28, // 字号上限，限制窄屏单行占用
    fontStep: 1, // 每次点击增大或缩小的字号差值（像素）
    initialCols: 100, // 首次测量前的 PTY 初始列数
    initialRows: 28, // 首次测量前的 PTY 初始行数
    sbCommand: "sb", // 管理脚本按钮向当前目标终端发送的命令
  },
  logs: {
    lineOptions: [60, 120, 300], // 单次可请求的日志行数，按分段按钮顺序排列
    defaultIndex: 1, // 进入日志页时选中上面列表中的第几项（从零开始）
  },
  exporter: {
    devicePresets: [
      { id: "universal", label: "通用终端" },
      { id: "desktop_ops", label: "运维电脑" },
      { id: "desktop_daily", label: "日常电脑" },
      { id: "mobile_cn", label: "国内手机" },
    ],
    text: {
      savedPlans: "已存方案", newPlan: "新方案", planName: "方案名称", savePlan: "保存方案", updatePlan: "更新方案", deletePlan: "删除方案",
      noEngine: "节点尚未安装 sing-box", noInbound: "节点尚未配置入站",
      device: "终端预设", alignMember: "全局成员一键对齐", chooseMember: "选择成员", gateways: "无客户端入站（纯网关）",
      access: " 的接入方式", inheritAccess: "跟随方案接入", direct: "直连", chained: "链式", up: "上移", down: "下移", missingMember: "缺少成员 ",
      batch: "批量多成员导出", filenameTemplate: "文件名模板", generateSave: "生成并保存", saved: "已保存", planSaved: "方案已保存", planDeleted: "方案已删除",
      invalidFilename: "文件名支持中文、括号与空格，请避开路径、控制字符及 Windows 保留名称，以 ",
      invalidTemplate: "文件名模板生成了无效名称", duplicateNames: "批量文件名重复", templateHelp: "使用 {member} 和 {device}，扩展名自动补全",
        dualStackGuide: "按主、备顺序选择两个直连 IPv4 入站。主入口已核实的公网 IPv6 或 DDNS 域名自动排第三。预览已隐藏凭据，复制和保存会生成完整配置。",
        dualStackDirect: "实验模式需要两个直连入口，请移除前置和链式接入。",
        dualStackMediaBackup: "影音与大流量走备入口",
    },
    chainFrontMarker: "__front__", // 与领域层 EXPORT_CHAIN_FRONT_MARKER 同步
    batchFilename: "{member}-{device}",
    baseName: "NodeDeck", // 自动生成文件名时的前缀，扩展名随形态变化
  },
  assets: {
    publicIpv6Label: "已核实公网 IPv6 或 DDNS 域名（双栈实验选填）",
    profileIdMaxLength: 36, // 与本机隔离浏览器档案标识上限一致，防止保存后无法启动
    cycle: {
      defaultTzOffsetMin: 480, // 默认东八区（UTC+8），与常见国内/美西商家北京时间账单日一致
      minDay: 1,
      maxDay: 31,
      title: "远端 v3 账期流量校准",
      resetDayLabel: "每月账单重置日 (1–31)",
      resetDayAuto: (day: number) => `留空自动（当前按每月 ${day} 日）`,
      syncButton: "同步账单日 / 下发校准",
      syncOnlyHint: "不填流量则仅下发账单日，不改动当前已用累计；填入商家后台当前已用值可立即对齐基线。",
      totalInputLabel: "当前已用流量（按计费方向单值）",
      txInputLabel: "已用上行 TX",
      rxInputLabel: "已用下行 RX",
      splitMode: "分别校准上行 / 下行",
      totalMode: "按总已用快捷校准",
      unitDecimal: "十进制 GB",
      unitBinary: "二进制 GiB",
      unsavedHint: "请先保存新建机器，再同步远端账期校准",
      unsupportedHint: "仅独立 Python VPS 支持远端 v3 账期流量校准",
      invalidValue: "请输入大于等于 0 的有效流量数值",
    },
  },
  provision: {
    alternatePort: 8443, // 默认监听端口已占用时，从此端口开始推荐空闲端口
    tagMinLength: 2, // 标签至少包含的字符数，配合领域层的标签校验
    defaultUsername: "member", // 新入站初始成员昵称，用户可在创建前修改
    defaultMethod: "2022-blake3-aes-128-gcm", // Shadowsocks 初始密码套件
    defaultCertMode: "acme_native", // 默认使用 sing-box 内置 ACME 签发
    defaultProvider: "letsencrypt", // 自动证书签发机构初始选项
    defaultWsPath: "/nodedeck", // VMess WebSocket 路径初始值
    acmeHttpPort: 80, // 域名预检时检查的 HTTP 端口
    standardTlsPort: 443, // 允许的低位 HTTPS 监听端口及域名预检端口
    minPort: 1024, // 普通入站端口下限，需与内核校验保持一致
    maxPort: 65535, // 网络端口上限，供入站和 SSH 表单校验
    tagMaxLength: 32, // 入站标签长度上限，超过时阻止输入
  },
  breakpoints: {
    mobileMaxPx: 640, // 小于该宽度切换底部 Dock
    compactSidebarMaxPx: 1040, // 小于该宽度使用窄侧栏，移动布局优先
    exporterSplitMinPx: 920, // 从该宽度开始允许导出器分栏
    wideMinPx: 1540, // 从该宽度开始使用增高图表
    kpiRowMinPx: 860, // 内容区达到此宽度时，四个指标并排
    chartRowMinPx: 790, // 内容区达到此宽度时，两幅曲线并排
    inspectorDockMinPx: 1180, // 主内容区达到此宽度时，成员检查抽屉采用右侧停靠模式，否则模态覆盖
  },
  glass: {
    blurPx: 22, // 夜间玻璃卡片与切换遮罩的背景模糊半径，日间内容卡不模糊
    capsuleBlurPx: 28, // 浮层以及夜间导航和状态胶囊的背景模糊半径
    backdropBlurPx: 8, // 模态弹窗和抽屉背后的遮罩模糊半径
    saturatePct: 120, // 克制的背景饱和度，保持清透水晶质感而不过曝发脏
    cardRadiusPx: 18, // 一级卡片和弹窗圆角
    sidebarRadiusPx: 24, // 悬浮导航外沿圆角
    capsuleRadiusPx: 999, // 全圆端胶囊半径
    controlRadiusPx: 12, // 输入框、内层单元与图标按钮圆角
  },
  motion: {
    springFastMs: 180, // 悬停与按压过渡（毫秒）
    springNormalMs: 280, // 滑块、弹窗与布局过渡（毫秒）
    springEase: "cubic-bezier(0.22, 1, 0.36, 1)", // 所有弹簧动画的缓动曲线
    spinMs: 900, // 加载图标旋转一周的毫秒数
    shimmerMs: 2200, // 首次加载时骨架高光扫过一次的毫秒数
    pulseMs: 2200, // 夜间在线状态呼吸周期（毫秒），日间使用静态圆点
  },
  layout: {
    sidebarNormalPx: 252, // 桌面导航宽度
    sidebarCompactPx: 76, // 半屏图标轨宽度
    pageGapPx: 16, // 常规卡片与网格间距
    chartHeightNormalPx: 200, // 普通趋势图绘图区高度
    chartHeightWidePx: 220, // 宽屏趋势图与镜面吞吐绘图区高度
    probeChartHeightPx: 220, // 三网探针主延迟多线图绘图区高度
    modalMaxWidthRatio: 0.92, // 弹窗宽度占视口的上限（0 到 1）
    modalMaxHeightRatio: 0.86, // 弹窗高度占视口的上限（0 到 1）
    insetPx: 12, // 主壳距窗口边缘留白
    dockBottomPx: 14, // 移动 Dock 距底边安全区间距
    memberRowHeightPx: 64, // 审计页成员主列表单行标准高度（像素）
    memberRowCompactPx: 48, // 总览页成员紧凑预览单行高度（像素）
    memberCardMinPx: 248, // 成员画廊卡片单列最小宽度（像素）
    memberCardHeightPx: 156, // 成员画廊卡片统一固定高度（像素）
    drawerWidthMinPx: 380, // 成员检查抽屉最小宽度（像素）
    drawerWidthMaxPx: 480, // 成员检查抽屉最大宽度（像素）
  },
  thresholds: {
    rttGoodMs: 180, // 低于此往返延迟时显示绿色
    rttWarnMs: 350, // 从此往返延迟起使用危险色
    trafficWarnPct: 80, // 流量达到此配额百分比时提示预警
    resourceWarnPct: 80, // CPU、内存或磁盘达到此占用百分比时提示偏高
    resourceDangerPct: 100, // 资源耗尽或达到流量配额
  },
  // 全站卡片拖拽与按钮排序的统一提示与无障碍文案
  reorder: {
    dragHint: "拖动调整卡片顺序", // 排序手柄悬停与读屏提示
    moveUp: "上移", // 纵向卡片列表上移按钮文案
    moveDown: "下移", // 纵向卡片列表下移按钮文案
    movePrev: "前移", // 多列卡片网格前移按钮文案
    moveNext: "后移", // 多列卡片网格后移按钮文案
  },
  // 流量与审计页快捷引导文案（未开启本地审计或未装账本守护时在成员页直接提示）
  serverTuning: {
    title: "服务端性能与双栈基线",
    subtitle: "只读体检内核 TCP、网卡队列、服务限额与 sing-box 双栈 / DNS / SSRF 基线，应用前自动备份并生成一键回滚脚本。",
    inspect: "检测基线",
    recheck: "重新检测",
    apply: "应用基线调优",
    confirmTitle: "应用服务端性能与双栈基线",
    confirmLabel: "备份并应用",
    confirmBody: (roleLabel: string, extra: string) =>
      `将按「${roleLabel}」角色写入受管 sysctl、网卡队列服务、sing-box 性能 Drop-in、journald 限额并校验重载 sing-box 配置${extra}。所有原始文件将先备份并生成一键回滚脚本 RESTORE.sh。`,
    optIpv6Token: "启用非 MAC IPv6 隐私令牌（systemd-networkd ≥ 252）",
    optDisableLinkLocal: "关闭纯 IPv4 网卡链路本地 IPv6（消除 fe80:: 刷屏）",
    unsupportedHint: "仅独立 systemd Python VPS 支持服务端基线调优；纯网关、只监测及 Alpine 节点保持零侵入。",
    idleHint: "点击「检测基线」只读核查当前节点 6 项基线状态，不修改任何远端文件。",
    appliedToast: "服务端基线调优已生效",
    backupPrefix: "最近回滚备份：",
    roles: { front: "入口中转", landing: "家宽落地", standalone: "独立双栈" } as Record<string, string>,
    status: { ok: "已达标", drifted: "存在漂移", missing: "未配置", na: "不适用" } as Record<string, string>,
  },
  audit: {
    auditDisabledHint: "当前节点尚未开启本地连接审计（仅监听 127.0.0.1，公网零暴露），开启后可实时查看吞吐、在线成员与连接明细。",
    enableAuditAction: "开启连接审计",
    ledgerDisabledHint: "当前节点尚未启用持久化流量账本守护，启用后可累计今日/本月分成员流量与 24h 来源轨迹。",
    enableLedgerAction: "安装并开启守护",
  },
  relayHealth: {
    // 只在总览可见且启用自动轮询时发起，单位毫秒。与客户端选线频率无关。
    intervalMs: 300_000,
    title: "共用家宽", check: "检查出口", retry: "复测", loading: "检测中", idle: "未检测",
    scope: "从入口验证 SS-2022 出口和域名访问。家宽端只检查服务与监听。",
    shared: "多条入口都未通过。请检查共用家宽和检测目标，切换入口可能无法恢复。",
    stop: "出口或路由与预期不符。请暂停需要固定出口的业务，核对中转配置。",
    down: "家宽服务或监听异常。共用这个出口的线路可能同时受影响。",
    status: {
      ok: "出口与域名通过", listening: "TCP / UDP 在监听", serviceDown: "服务未运行",
      listenerMissing: "监听不完整", routeMismatch: "业务路由待核", dnsMismatch: "DNS 路径待核",
      exitMismatch: "实测出口不符", probeFailed: "出口请求失败", domainFailed: "IP 通过，域名请求失败",
      unverified: "未能核实", unreachable: "远端检查失败", timeout: "检查超时",
    },
  },
  mesh: {
    title: "隧道与内网", inspect: "只读体检", refresh: "重新体检", loading: "正在读取隧道状态…",
    empty: "暂无可体检的节点", noInterface: "未发现 WireGuard 接口", peer: "对端", noPeers: "暂无对端",
    defaultInterface: "默认出口", mtuProbing: "TCP MTU 探测", unbound: "未绑定", unavailable: "待核",
    received: "接收", sent: "发送", latest: "握手", secondsAgo: "秒前", never: "尚未握手",
    allowed: "允许网段", endpoint: "端点", detour: "经转发", noEndpoint: "尚未获知",
    df: "1292 B DF 黑洞自检", passed: "内网 DF 回显成功", failed: "内网 DF 无回显，检查 MTU 或 ICMP 策略",
    dfUnavailable: "缺少可用内网对端或 DF 测试工具",
    checks: { handshake: "握手小于 180 秒", mtu: "接口 MTU 1320", mss: "双向 TCPMSS", outbound: "业务出站绑定 WG", dns: "DNS 绑定 WG", reality: "Reality 握手绑定公网网卡" },
    status: { good: "通过", warn: "待核", bad: "异常" },
  },
  // 资源与热力条共用 20 槽，色阶阈值单位为毫秒和百分比。
  fleet: {
    slots: 20,
    maxRateGapMs: 60_000,
    rttThresholdsMs: [180, 250, 350],
    lossThresholdsPct: [1, 3, 5],
    handshakeFreshSec: 180,
    cardScales: [
      { value: "compact", label: "紧凑" },
      { value: "comfortable", label: "标准" },
      { value: "wide", label: "宽大" },
    ] as const,
    carriersShort: { ct: "电信", cu: "联通", cm: "移动" },
    distroNames: { debian: "Debian", ubuntu: "Ubuntu", alpine: "Alpine", linux: "Linux" },
    topologyRole: (role: string) =>
      role === "front" ? "前置"
        : role === "landing" ? "落地"
          : role === "standalone" ? "独立节点"
            : role === "gateway" ? "纯网关" : role,
    labels: {
      cards: "卡片墙",
      list: "双视角列表",
      view: "全部节点视图",
      events: "事件日志",
      eventTitle: "健康事件",
      clearEvents: "清空事件",
      noEvents: "暂无健康事件",
      loadingEvents: "正在读取健康事件",
      gateway: "WireGuard 网关",
      gatewayOffline: "WireGuard 未就绪",
      gatewayMembers: "纯网关 · 无成员",
      gatewayStatus: "网关状态",
      tunnelPeers: "隧道对端",
      gatewayExit: "出口",
      history: "历史存储",
      lightMembers: "轻采中（点击看成员）",
      unknownMembers: "状态未知",
      cpu: "CPU",
      memory: "内存",
      disk: "磁盘",
      load: "负载",
      vcpuUnit: "vCPU",
      traffic: "流量",
      upload: "实时上行",
      download: "实时下行",
      monthlyTx: "本月上行",
      monthlyRx: "本月下行",
      totalTx: "累计上行",
      totalRx: "累计下行",
      bandwidth: "标称带宽",
      region: "区域",
      noBandwidth: "—",
      monthlyPrice: (cost?: number) => "¥" + (cost == null ? "—" : Number(cost.toFixed(2))) + " / 月",
      triCarrier: "三网",
      staleProbe: "已过期",
      openProbe: "查看三网探针",
      missing: "—",
      direct: "本机 TCP",
      cached: "上次",
      directUnverified: "直连绕行未验证",
      directLandingIsolated: "白名单隔离",
      tunnel: "WG 隧道",
      pending: "待检测",
      noProbe: "未启用三网探测",
      peerSummary: "WireGuard 隧道对端活跃摘要",
      noPeers: "暂无对端摘要",
      uptime: "在线",
      expiry: "到期",
      monthlyCost: "月费",
      noExpiry: "未设到期",
      remaining: "剩余流量",
      latency: "延迟",
      loss: "丢包",
      noData: "暂无数据",
      online: "sing-box 运行中",
      inactive: "sing-box 未运行",
      serviceError: "服务异常",
      reconnecting: "重连中",
      failed: "连接失败",
      unchecked: "尚未检测",
      peers: "活跃对端",
      handshake: "上次握手",
      secondsAgo: "秒前",
      check: "检测",
      primary: "主 VPS",
      expiringSoon: (count: number) => `近期到期 ${count} 台`,
      expiringFilterActive: "已筛选临期",
      fleetRate: "全集群实时吞吐",
      unlimitedQuota: "∞",
      cycleSourceV3: "v3 账期累计",
      cycleSourceVnstat: "vnstat 自然月",
      cycleSince: (date: string) => `账期 ${date} 起`,
      layoutToggle: "布局",
      layoutDone: "完成布局",
      layoutScale: "卡片尺寸",
      layoutReset: "重置布局",
      layoutResetToast: "已恢复默认节点排序与卡片尺寸",
      dragHint: "拖动卡片调整位置顺序，或用每张卡的按钮微调",
      movePrev: "前移",
      moveNext: "后移",
      spanNormal: "1× 标准",
      spanWide: "2× 加宽",
    },
    eventKinds: {
      loss: "三网高丢包",
      retrans: "TCP 重传升高",
      offline: "节点离线",
      recovered: "节点恢复",
      handshake: "WireGuard 握手超时",
      memberRisk: "成员风险升级"
    }
  },
  probeUi: {
    followupMs: [2500, 6500], // 保存或部署后等待首轮探测结果
    sampleCount: (count: number) => '（' + count + ' 次有效样本中位数）',
    timeoutOptionsMs: [500, 800, 1000, 2000],
    protocol: "对比协议", primaryProtocol: "策略主协议", recommended: "推荐", scoreUnit: " 分",
    routeCacheMs: 300_000, routeReused: "复用五分钟内去程", trailingHops: "无响应",
    handshakeDelta: "TCP − ICMP", overlayLegend: "实线 ICMP · 虚线 TCPing",
    fleetTrial: "全探测节点测速 (3s)", deltaRtt: "Δ延迟", deltaJitter: "Δ抖动", deltaLoss: "Δ丢包",
    egressInterface: "探测出口网卡", systemRoute: "系统路由", replaceOverrides: "覆盖所选节点独立目标",
    subviews: [
      { value: "single", label: "单机详情" },
      { value: "compare", label: "三线对比" },
      { value: "route", label: "双向路由" },
      { value: "packetLoss", label: "大小包对比" },
    ] as const,
    packetLoss: {
      start: "开始全机双向压测", running: "正在进行全机双向压测…", countLabel: "每档发包数",
      carrierLabel: "大小包对比运营商", node: "节点", outbound: "本机去程", inbound: "VPS 回程", wireguard: "WG 内网",
      countOptions: [{ value: 10, label: "10 包 · 快速" }, { value: 20, label: "20 包 · 精准" }] as const,
      defaultCount: 10 as const, defaultCarrier: "ct" as const,
      publicSizes: [56, 512, 1400], wireguardSizes: [56, 512, 1292],
      thresholds: { warn: 1, danger: 20 },
      pending: "选择运营商和每档包数，开始对比各线路机",
      hint: "每条链路按小、中、大包依次发送，最多同时测试 4 台。表格显示均值和丢包率，悬停查看 P95、抖动及收发包数。",
      unavailable: "未测得结果", noSamples: "无有效样本", mtuBlocked: "MTU 阻断",
      bypassVerified: "物理网卡绕过已验证", bypassPending: "物理网卡绕过未验证",
      copy: "复制 IP:端口", testedAt: "测试时间",
      size: (bytes: number) => `${bytes} B`,
      metric: (average: number | null, loss: number) => `${average == null ? "—" : average.toFixed(1) + " ms"} · ${loss.toFixed(1)}%`,
      tooltip: (p95: number | null, jitter: number | null, sent: number, received: number) =>
        `P95 ${p95 == null ? "—" : p95.toFixed(1) + " ms"} · 抖动 ${jitter == null ? "—" : jitter.toFixed(1) + " ms"} · 发送 ${sent} / 接收 ${received}`,
    },
    protocolViews: [{value:"icmp",label:"ICMP"},{value:"tcping",label:"TCPing"},{value:"both",label:"双协议对照"}] as const,
    carriers: [{value:"ct",label:"中国电信"},{value:"cu",label:"中国联通"},{value:"cm",label:"中国移动"}] as const,
    colors: ["--chart-ct", "--chart-cu", "--chart-cm", "--accent", "--aqua", "--series-2"],
    windows: [{value:"15m",label:"实时"},{value:"1h",label:"1小时"},{value:"6h",label:"6小时"},{value:"1d",label:"1天"},{value:"7d",label:"7天"}] as const,
    compareTitle: "三线回程 RTT 对比", compareAria: "所选运营商的多节点回程延迟对比", loading: "正在读取探针历史…",
    empty: "当前没有参与探测的节点", refresh: "刷新对比", average: "均值", p95: "P95", jitter: "抖动", loss: "丢包", retrans: "主机全局 TCP 重传",
    local: "本机直连去程 (TCP)", current: "当前线路机", tunnel: "WireGuard 落地隧道", localPending: "直连尚未验证", tunnelPending: "等待隧道采样",
    routeStart: "开始双向路由体检", routeCopy: "复制线路机 IP:端口", copied: "线路机地址已复制", routePending: "手动发起后显示本机去程与线路机回程路径", routeForward: "去程 · 本机到线路机", routeReverse: "回程 · 线路机到运营商", unknownHop: "无响应", routeAria: "双向路由运营商",
    dualToggle: "启用 ICMP + TCPing 双协议同测", dualHint: "双协议策略与频率由全局统一管理", presetLabel: "三网回程预设（6 大区 × 双协议）",
    dualProtocolConflict: "对照目标需要使用另一种协议，请重新选择大区或协议",
    dualPortInvalid: "对照 TCPing 端口必须为 1–65535 整数",
    comparePlotWidth: 720,
    savedSchedule: "当前节点已保存方案",
    proposedSchedule: "草稿计划",
    budget: {
      periodDays: 31,
      activeCapBytes: 18_900_000,
      icmp: { bytes: 128, intervalMs: 60_000 },
      tcp4: { bytes: 512, intervalMs: 240_000 },
      tcp6: { bytes: 640, intervalMs: 300_000 },
      fastIntervalMs: 60_000,
    },
    dualBudgetCapped: "两种协议共享 18.9 MB 主动探测预算，余量不足时暂停对应探测，31 天周期重置后恢复。",
    tun: "检测到虚拟 TUN 出口", physical: "系统路由指向物理网卡", routeUnknown: "本机出口待核",
    plot: { height: 240, padLeft: 48, padRight: 16, padTop: 16, padBottom: 32, strokeWidth: 2, pointRadius: 2.5 },
  },
  // 六大区双协议预设。TCP 端口按端点配置，ICMP 端口只作切换 TCP 的输入缺省值。
  probePresetRegions: [
    {
      id: "js",
      label: "江苏 · 南京",
      icmp: {
        ct: { host: "218.2.2.2", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
        cu: { host: "122.96.59.1", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
        cm: { host: "221.131.143.69", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
      },
      tcping: {
        ct: { host: "js.189.cn", proto: "tcping" as const, port: "443", timeoutMs: 1000 },
        cu: { host: "112.80.248.75", proto: "tcping" as const, port: "443", timeoutMs: 1000 },
        cm: { host: "www.js.10086.cn", proto: "tcping" as const, port: "443", timeoutMs: 1000 },
      },
    },
    {
      id: "jx",
      label: "江西 · 南昌",
      icmp: {
        ct: { host: "jx.189.cn", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
        cu: { host: "58.17.127.1", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
        cm: { host: "211.141.90.68", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
      },
      tcping: {
        ct: { host: "jx.189.cn", proto: "tcping" as const, port: "443", timeoutMs: 1000 },
        cu: { host: "www.chinaunicom.com.cn", proto: "tcping" as const, port: "443", timeoutMs: 1000 },
        cm: { host: "jx.10086.cn", proto: "tcping" as const, port: "443", timeoutMs: 1000 },
      },
    },
    {
      id: "gd",
      label: "华南 · 广州 / 广东",
      icmp: {
        ct: { host: "202.96.128.86", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
        cu: { host: "210.21.196.6", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
        cm: { host: "120.196.165.24", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
      },
      tcping: {
        ct: { host: "gd.189.cn", proto: "tcping" as const, port: "443", timeoutMs: 1000 },
        cu: { host: "112.90.211.100", proto: "tcping" as const, port: "80", timeoutMs: 1000 },
        cm: { host: "gd.10086.cn", proto: "tcping" as const, port: "443", timeoutMs: 1000 },
      },
    },
    {
      id: "sh",
      label: "华东 · 上海 / 浙江",
      icmp: {
        ct: { host: "202.96.209.133", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
        cu: { host: "210.22.97.1", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
        cm: { host: "211.136.112.200", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
      },
      tcping: {
        ct: { host: "sh.189.cn", proto: "tcping" as const, port: "443", timeoutMs: 1000 },
        cu: { host: "www.chinaunicom.com.cn", proto: "tcping" as const, port: "443", timeoutMs: 1000 },
        cm: { host: "www.chinamobile.com", proto: "tcping" as const, port: "443", timeoutMs: 1000 },
      },
    },
    {
      id: "bj",
      label: "华北 · 北京 / 河北",
      icmp: {
        ct: { host: "219.141.147.210", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
        cu: { host: "202.106.50.1", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
        cm: { host: "221.179.155.161", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
      },
      tcping: {
        ct: { host: "bj.189.cn", proto: "tcping" as const, port: "443", timeoutMs: 1000 },
        cu: { host: "123.125.81.6", proto: "tcping" as const, port: "443", timeoutMs: 1000 },
        cm: { host: "bj.10086.cn", proto: "tcping" as const, port: "443", timeoutMs: 1000 },
      },
    },
    {
      id: "sc",
      label: "西南 · 成都 / 四川",
      icmp: {
        ct: { host: "sc.189.cn", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
        cu: { host: "119.6.6.6", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
        cm: { host: "211.137.96.205", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
      },
      tcping: {
        ct: { host: "sc.189.cn", proto: "tcping" as const, port: "443", timeoutMs: 1000 },
        cu: { host: "101.206.163.49", proto: "tcping" as const, port: "80", timeoutMs: 1000 },
        cm: { host: "183.220.151.41", proto: "tcping" as const, port: "80", timeoutMs: 1000 },
      },
    },
  ],
}

export const accents = {
  blue: "蓝色",
  teal: "青色",
  purple: "紫色",
  green: "绿色",
  orange: "橙色",
  slate: "石板灰",
}
export type Accent = keyof typeof accents
export function layoutFor(width: number) {
  const { mobileMaxPx, compactSidebarMaxPx } = uiConfig.breakpoints
  return width < mobileMaxPx ? "mobile" : width < compactSidebarMaxPx ? "compact" : "desktop"
}

export function applyUiConfigCssVars() {
  const root = document.documentElement
  const { glass, motion, layout, breakpoints, timing } = uiConfig
  const vars = {
    "glass-blur": glass.blurPx + "px",
    "capsule-blur": glass.capsuleBlurPx + "px",
    "backdrop-blur": glass.backdropBlurPx + "px",
    "glass-saturate": glass.saturatePct + "%",
    radius: glass.cardRadiusPx + "px",
    "sidebar-radius": glass.sidebarRadiusPx + "px",
    "pill-radius": glass.capsuleRadiusPx + "px",
    "control-radius": glass.controlRadiusPx + "px",
    fast: motion.springFastMs + "ms",
    normal: motion.springNormalMs + "ms",
    spring: motion.springEase,
    spin: motion.spinMs + "ms",
    shimmer: motion.shimmerMs + "ms",
    pulse: motion.pulseMs + "ms",
    "sidebar-normal": layout.sidebarNormalPx + "px",
    "sidebar-compact": layout.sidebarCompactPx + "px",
    "page-gap": layout.pageGapPx + "px",
    "chart-normal": layout.chartHeightNormalPx + "px",
    "chart-wide": layout.chartHeightWidePx + "px",
    "modal-max-width": layout.modalMaxWidthRatio * 100 + "vw",
    "modal-max-height": layout.modalMaxHeightRatio * 100 + "dvh",
    inset: layout.insetPx + "px",
    "dock-bottom": layout.dockBottomPx + "px",
    "member-row-height": layout.memberRowHeightPx + "px",
    "member-row-compact": layout.memberRowCompactPx + "px",
    "member-card-height": layout.memberCardHeightPx + "px",
    "drawer-width": `clamp(${layout.drawerWidthMinPx}px, 34vw, ${layout.drawerWidthMaxPx}px)`,
    "toast-duration": timing.toastDurationMs + "ms",
    "toast-error-duration": timing.toastErrorDurationMs + "ms",
  }
  for (const [name, value] of Object.entries(vars)) root.style.setProperty("--" + name, value)
  for (const [key, px] of Object.entries(breakpoints)) {
    const name = key.replace(/Px$/, "").replace(/[A-Z]/g, (letter) => "-" + letter.toLowerCase())
    root.style.setProperty("--" + name, px + "px")
  }
  root.style.setProperty("--remote-panel-poll", timing.remotePanelPollMs + "ms")
  root.style.setProperty("--toast-max-stack", String(timing.toastMaxStack))
  // CSS 媒体查询不能引用 var()，由同一组数值驱动根属性，避免断点有两个来源。
  function syncViewport() {
    root.dataset.layout = layoutFor(window.innerWidth)
    root.toggleAttribute("data-wide", window.innerWidth >= breakpoints.wideMinPx)
    root.toggleAttribute("data-split", window.innerWidth >= breakpoints.exporterSplitMinPx)
  }
  syncViewport()
  window.addEventListener("resize", syncViewport)
  if (import.meta.hot) import.meta.hot.dispose(() => window.removeEventListener("resize", syncViewport))
}
