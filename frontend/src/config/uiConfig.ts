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
    baseName: "NodeDeck", // 自动生成文件名时的前缀，扩展名随形态变化
    syncConcurrency: 4, // 同时读取协议的节点上限，限制 SSH 请求并发
  },
  assets: {
    profileIdMaxLength: 36, // 与本机隔离浏览器档案标识上限一致，防止保存后无法启动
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
    blurPx: 22, // 玻璃卡片的背景模糊半径
    capsuleBlurPx: 28, // 导航、状态胶囊和浮层的背景模糊半径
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
    pulseMs: 2200, // 在线状态呼吸周期（毫秒）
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
  },
  // 三网探针 4 大区 × 双协议预设（ICMP 采用 Backtrace/BestTrace 国际可达三网回程骨干 IP，TCPing 采用常用三网 80 端口；点击仅填充草稿，由用户实测后保存）
  probePresetRegions: [
    {
      id: "gd",
      label: "华南 · 广州 / 广东",
      icmp: {
        ct: { host: "58.60.188.222", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
        cu: { host: "210.21.196.6", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
        cm: { host: "120.196.165.24", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
      },
      tcping: {
        ct: { host: "183.36.23.111", proto: "tcping" as const, port: "80", timeoutMs: 1000 },
        cu: { host: "112.90.211.100", proto: "tcping" as const, port: "80", timeoutMs: 1000 },
        cm: { host: "183.240.65.191", proto: "tcping" as const, port: "80", timeoutMs: 1000 },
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
        ct: { host: "115.220.14.91", proto: "tcping" as const, port: "80", timeoutMs: 1000 },
        cu: { host: "101.69.194.224", proto: "tcping" as const, port: "80", timeoutMs: 1000 },
        cm: { host: "117.147.213.41", proto: "tcping" as const, port: "80", timeoutMs: 1000 },
      },
    },
    {
      id: "bj",
      label: "华北 · 北京 / 河北",
      icmp: {
        ct: { host: "219.141.136.12", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
        cu: { host: "202.106.50.1", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
        cm: { host: "221.179.155.161", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
      },
      tcping: {
        ct: { host: "27.185.242.215", proto: "tcping" as const, port: "80", timeoutMs: 1000 },
        cu: { host: "61.182.138.156", proto: "tcping" as const, port: "80", timeoutMs: 1000 },
        cm: { host: "111.62.229.100", proto: "tcping" as const, port: "80", timeoutMs: 1000 },
      },
    },
    {
      id: "sc",
      label: "西南 · 成都 / 四川",
      icmp: {
        ct: { host: "61.139.2.69", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
        cu: { host: "119.6.6.6", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
        cm: { host: "211.137.96.205", proto: "icmp" as const, port: "443", timeoutMs: 1000 },
      },
      tcping: {
        ct: { host: "118.123.218.220", proto: "tcping" as const, port: "80", timeoutMs: 1000 },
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
    "glass-saturate": glass.saturatePct + "%",
    radius: glass.cardRadiusPx + "px",
    "sidebar-radius": glass.sidebarRadiusPx + "px",
    "pill-radius": glass.capsuleRadiusPx + "px",
    "control-radius": glass.controlRadiusPx + "px",
    fast: motion.springFastMs + "ms",
    normal: motion.springNormalMs + "ms",
    spring: motion.springEase,
    spin: motion.spinMs + "ms",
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
