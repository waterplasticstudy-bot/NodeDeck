/**
 * NodeDeck 前端集中常量、业务阈值、全协议能力注册表、多引擎目录与多厂家出口适配预设
 * 铁律 #2：严禁在业务页面散落硬编码协议列表、出口名单、阈值或状态文案
 */

/** 主 VPS 节点固定标识（兼容旧版 config.json 顶级主 VPS 映射） */
export const MAIN_VPS_NODE_ID = 'vps_main';

/** Apple Activity Ring 圆周长（半径 r=29） */
export const RING_CIRCUMFERENCE = 2 * Math.PI * 29;

/** 成员区分色板（映射 Design Tokens 变量名） */
export const MEMBER_COLORS = [
  'var(--blue)',
  'var(--green)',
  'var(--orange)',
  'var(--purple)',
  'var(--teal)',
  'var(--red)',
];

/** 侧边栏与主标题映射 */
export const TAB_TITLES = {
  overview: '节点总览',
  mihomo: '本机 Mihomo · 全链路与分流',
  terminal: '交互式 SSH 终端与管理脚本',
  singbox: '节点引擎与协议管理',
  audit: '成员流量与在线监控',
  users: '全节点用户与门禁',
  logs: '日志与运维',
  assets: '续费与多机资产中心',
  settings: '本机与节点配置',
};

/** 节点角色枚举与中文标签（支持任意数量 VPS + NAT 统一管理） */
export const NODE_ROLES = {
  vps: 'vps',
  nat: 'nat',
};

export const NODE_ROLE_LABELS = {
  vps: '独立 VPS',
  nat: '家宽 / 共享 NAT',
};

/** 轮询与图表采样参数 */
export const DEFAULT_POLL_MS = 10000;
// 每台机器独立的短连接观察窗口与内存上限。
export const AUDIT_RECENT_TTL_MS = 60_000;
export const AUDIT_RECENT_LIMIT = 200;
// 常见国内服务绕流提示，google.cn 的海外服务域例外。
export const DOMESTIC_LEAK_DOMAIN_RE = /^(?!(?:.*\.)?google\.cn\.?$)(?:.*\.)?(?:(?:qq|wechat|alipay|taobao|tmall|jd|baidu|bilibili|douyin|163|126|weibo|zhihu|aliyun|aliyuncs)\.com|[^.]+\.cn)\.?$/i;
export const MAX_HISTORY_POINTS = 28;
export const POST_MUTATION_REFRESH_MS = 1100;
export const TOAST_DURATION_MS = 3200;
/** 轻量 NAT / 远端主机自动轮询最小 SSH 采集间隔，避免频繁短连小内存容器 */
export const NAT_ALPINE_MIN_POLL_MS = 30000;
/** 机器系统与协议能力探测缓存时间 (ms) */
export const CAPABILITY_CACHE_TTL_MS = 60000;

/** 展示兜底默认值 */
export const DEFAULT_PORT_BANDWIDTH_MBPS = 300;
export const DEFAULT_MONTHLY_QUOTA_GB = 2000;
export const DEFAULT_MIHOMO_URL = 'http://127.0.0.1:9090';
export const DEFAULT_SNI = 'www.microsoft.com';
export const DEFAULT_NAT_PORTAL_URL = '';
export const DEFAULT_NAT_SINGBOX_CONFIG = '/usr/local/etc/sing-box/config.json';
/** 角色预设决定向导初始值，拓扑提示仅用于导出时排序和展示。 */
export const DEFAULT_VPS_SINGBOX_CONFIG = '/etc/sing-box/config.json';
/** 搭建向导拓扑与默认值，影响步骤校验、入站创建和客户端链式导出。 */
export const SETUP_WIZARD_MODES = {
  single: { label: '单机直连', roles: ['standalone'] },
  chain: { label: '双机客户端链式', roles: ['front', 'landing'] },
};
export const SETUP_WIZARD_DEFAULTS = {
  steps: ['机器体检', '协议与证书', 'DNS 与防火墙', '确认并执行', '连接与导出'],
  protocol: 'vless', certMode: 'acme_native', username: 'setup-user',
  servicePort: 443, minHighPort: 1024, challengePorts: [80, 443], wsPath: '/nodedeck',
  certDirectory: '/etc/sing-box/certs', minAnytlsVersion: '1.12.0',
};
/** 协议的域名、灰云/CDN 和传输要求，向导仅显示本批支持的协议。 */
export const PROTOCOL_TLS_REQUIREMENTS = {
  vless: { category: 'no_domain', label: 'VLESS Reality', transport: 'tcp' },
  shadowsocks: { category: 'no_domain', label: 'SS-2022', transport: 'tcp_udp' },
  hysteria2: { category: 'gray_cloud', label: 'Hysteria 2', transport: 'udp' },
  anytls: { category: 'gray_cloud', label: 'AnyTLS', transport: 'tcp' },
  trojan: { category: 'gray_cloud', label: 'Trojan', transport: 'tcp' },
  tuic: { category: 'gray_cloud', label: 'TUIC v5', transport: 'udp' },
  vmess: { category: 'cdn', label: 'VMess-WS', transport: 'tcp' },
};
/** 所有搭建指南与客户端下载均交给系统默认浏览器，地址集中便于维护。 */
export const EXTERNAL_GUIDE_LINKS = {
  dns: [
    { label: 'Cloudflare DNS', url: 'https://dash.cloudflare.com/' },
    { label: '阿里云 DNS', url: 'https://dns.console.aliyun.com/' },
    { label: '腾讯云 DNSPod', url: 'https://console.dnspod.cn/dns/list' },
    { label: 'Namecheap DNS', url: 'https://ap.www.namecheap.com/domains/list/' },
  ],
  firewall: [
    { label: '阿里云安全组', url: 'https://ecs.console.aliyun.com/' },
    { label: '腾讯云安全组', url: 'https://console.cloud.tencent.com/cvm/securitygroup' },
  ],
  clients: [
    { label: 'Clash Verge Rev', url: 'https://github.com/clash-verge-rev/clash-verge-rev/releases' },
    { label: 'FlClash', url: 'https://github.com/chen08209/FlClash/releases' },
    { label: 'sing-box', url: 'https://github.com/SagerNet/sing-box/releases' },
  ],
};
export const TOPOLOGY_ROLE_META = {
  front: { label: '前置中转', color: 'blue', recommendation: '🚀 推荐前置' },
  landing: { label: '落地出口', color: 'teal', recommendation: '🏠 推荐落地' },
  standalone: { label: '通用单跳', color: 'gray', recommendation: '' },
};
export const TOPOLOGY_ROLES = Object.keys(TOPOLOGY_ROLE_META);
/** 用户矩阵与筛选器的三态机器徽标。 */
export const MANAGED_NODE_ROLE_META = {
  primary: { label: '主 VPS', color: 'blue' },
  vps: { label: '独立 VPS', color: 'teal' },
  nat: { label: '家宽 NAT', color: 'purple' },
};
export const MACHINE_QUICK_PRESETS = {
  front_vps: { label: '前置中转 VPS', nodeRole: 'vps', topologyRole: 'front', exitAdapterType: 'none', sshPort: 22, configPath: DEFAULT_VPS_SINGBOX_CONFIG, monthlyQuotaGB: DEFAULT_MONTHLY_QUOTA_GB },
  landing_vps: { label: '落地独立 VPS', nodeRole: 'vps', topologyRole: 'landing', exitAdapterType: 'none', sshPort: 22, configPath: DEFAULT_VPS_SINGBOX_CONFIG, monthlyQuotaGB: DEFAULT_MONTHLY_QUOTA_GB },
  residential_nat: { label: '家宽 / LXC NAT', nodeRole: 'nat', topologyRole: 'landing', exitAdapterType: 'auto_host_api', sshPort: 0, configPath: DEFAULT_NAT_SINGBOX_CONFIG, monthlyQuotaGB: 100 },
};
export const DEFAULT_HOST_EXIT_API_URL = 'http://10.10.0.1:19090/v1';
export const THEME_STORAGE_KEY = 'nodedeck_theme';
export const DEMO_STORAGE_KEY = 'nodedeck_demo';
export const TRAY_REFRESH_EVENT = 'nodedeck://tray-refresh';

// 终端外观与右键粘贴偏好仅保存在当前客户端。
export const TERM_FONT_KEY = 'nodedeck_term_font_size';
export const TERM_DRAWER_KEY = 'nodedeck_term_drawer_collapsed';
export const TERM_PASTE_PREF_KEY = 'nodedeck_term_right_paste';

// 任一换行或超过 512 个字符都要确认；预览最多显示 160 个字符，发送时保留原文。
export const TERM_PASTE_GUARD = { multilinePattern: /\r\n|\r|\n/, longTextChars: 512, previewChars: 160 };

// 终端未配置自定义快捷命令时使用此列表。
export const DEFAULT_SNIPPETS = [
  { id: 'builtin_sb', title: 'sing-box 脚本面板 (sb)', command: 'sb', scope: 'all' },
  { id: 'builtin_mem', title: '内存与系统负载', command: 'free -m && uptime', scope: 'all' },
  { id: 'builtin_ports', title: '查看监听端口', command: 'ss -tulnp 2>/dev/null || netstat -tulnp', scope: 'all' },
  { id: 'builtin_status', title: 'sing-box 服务状态', command: 'systemctl status sing-box --no-pager 2>/dev/null || rc-service sing-box status', scope: 'all' },
  { id: 'builtin_ledger', title: '查看成员流量账本', command: 'cat /var/lib/nodedeck/traffic_ledger.json 2>/dev/null || cat /etc/sing-box/traffic_ledger.json', scope: 'all' },
  { id: 'builtin_tcp', title: '查看 TCP 重传与连接状态', command: "ss -tin '( sport = :443 or sport = :8443 )' 2>/dev/null | head -n 60", scope: 'all' },
];

// xterm.js 使用这套 ANSI 配色渲染终端内容。
export const TERM_THEME = {
  background: '#0d0f13',
  foreground: '#e6edf3',
  cursor: '#2dd4bf',
  cursorAccent: '#0d0f13',
  selectionBackground: 'rgba(45, 212, 191, 0.28)',
  black: '#1c2128',
  red: '#ff6b6b',
  green: '#3fb950',
  yellow: '#e3b341',
  blue: '#58a6ff',
  magenta: '#bc8cff',
  cyan: '#39d0d8',
  white: '#d0d7de',
  brightBlack: '#6e7681',
  brightRed: '#ffa198',
  brightGreen: '#56d364',
  brightYellow: '#f2cc60',
  brightBlue: '#79c0ff',
  brightMagenta: '#d2a8ff',
  brightCyan: '#56d4dd',
  brightWhite: '#f0f6fc',
};

// 本机 Mihomo 面板和客户端配置导出共用的默认测速地址。
export const DEFAULT_TEST_URL = 'https://www.gstatic.com/generate_204';

// Mihomo 面板的列表上限、支持的筛选项及偏好存储键。
export const MIHOMO_UI = {
  visibleNodes: 24,
  maxRules: 400,
  prefsKey: 'nodedeck_mihomo_diy_v1',
  sorts: new Set(['default', 'delay', 'name']),
  densities: new Set(['normal', 'compact', 'wide']),
  timeouts: new Set([3000, 5000, 8000]),
  connSorts: new Set(['traffic', 'host', 'process']),
  connCols: new Set(['process', 'host', 'rule', 'chains', 'traffic', 'action']),
  controlNames: new Set(['DIRECT', 'REJECT']),
  controlTypes: new Set(['Direct', 'Reject', 'Selector', 'URLTest', 'Fallback', 'LoadBalance']),
};

// Mihomo 面板首次打开或旧偏好不可用时采用的展示与测速参数。
export const DEFAULT_DIY_PREFS = {
  sort: 'default', density: 'normal', hideUnavailable: false, testUrl: DEFAULT_TEST_URL,
  timeoutMs: 5000, connSort: 'traffic', hiddenCols: [],
};

/** 安全体检按 sshd 的 PasswordAuthentication 值显示状态，兼容缺少此字段的旧探针。 */
export const SSH_PASSWORD_AUTH_META = {
  no: { label: '仅密钥登录', tone: 'green' },
  yes: { label: '⚠️ 允许密码登录', tone: 'red' },
  unknown: { label: '未检出', tone: 'gray' },
};

/** 各类指标健康状态评估阈值 */
export const HEALTH_THRESHOLDS = {
  latencyGoodMs: 280,
  latencyWarnMs: 480,
  cpuWarnPct: 55,
  cpuDangerPct: 80,
  memWarnPct: 70,
  memDangerPct: 85,
  diskDangerPct: 85,
  trafficWarnPct: 80,
  /** 双向累计流量低于该值时以两位小数显示 GB。 */
  trafficFinePrecisionGB: 10,
  /** 最近有效 TCP 重传率达到此百分比显示橙色，尚无窗口时参考累计值。 */
  tcpRetransWarnPct: 1,
  /** Mihomo 节点测速卡片的延迟分级（毫秒）。 */
  mihomoDelayGoodMs: 120,
  mihomoDelayWarnMs: 300,
  /** 同一成员并发不同 /24 网段达到该值即触发疑似外泄预警 */
  suspiciousSubnetCount: 3,
  /** AI 连通性延迟分级阈值 (ms) */
  probeGoodMs: 600,
  probeWarnMs: 1400,
  probeMaxScaleMs: 2500,
  /** NAT TCP 端口延迟分级阈值 (ms) */
  natPingGoodMs: 140,
  natPingWarnMs: 320,
  /** 到期续费预警天数阈值 */
  expiryDangerDays: 3,
  expiryWarnDays: 7,
  /** WireGuard 对端握手超时预警阈值 (秒) */
  wgHandshakeWarnSec: 180,
  /** NAT conntrack 表占用率预警与高危阈值 (%) */
  conntrackWarnPct: 70,
  conntrackDangerPct: 85,
  /** 单采样窗口物理网卡丢包增量与丢包率预警阈值（识别外部 UDP 泛洪/队列溢出） */
  nicDropWarnDelta: 5,
  nicDropDangerDelta: 50,
  nicDropWarnPct: 0.2,
  /** TCP SYN_RECV 半开连接预警阈值 */
  synRecvWarnCount: 30,
  /** 物理口疑似外部无效泛洪判定阈值：入站速率 >= 200 KB/s 且超过 WG 隧道总速率 3 倍并伴随丢包 */
  floodMinRxBps: 200_000,
  floodRatioWarn: 3,
};

/** 计费周期中文标签与折算月均除数 */
export const BILLING_CYCLE_LABELS = {
  monthly: '月付',
  quarterly: '季付',
  yearly: '年付',
  onetime: '按量/不限时',
};

/** 机器流量计费口径（控制总览流量卡片按双向合计还是单向较高方向折算配额） */
export const TRAFFIC_BILLING_MODES = {
  bidirectional: { label: '双向计费 (入+出)' },
  unidirectional: { label: '单向计费 (取较高方向)' },
};

export const BILLING_MONTHLY_DIVISOR = {
  monthly: 1,
  quarterly: 3,
  yearly: 12,
  onetime: 0,
};

/** 服务商分类标签 */
export const ACCOUNT_CATEGORY_LABELS = {
  airport: '代理订阅',
  vps: '独享 VPS',
  nat: '家宽 NAT',
};

/** 卡片主题强调色映射 */
export const ACCENT_COLOR_MAP = {
  blue: 'var(--blue)',
  purple: 'var(--purple)',
  teal: 'var(--teal)',
  orange: 'var(--orange)',
  green: 'var(--green)',
  red: 'var(--red)',
};

/** Mihomo / Clash 出站模式中文映射 */
export const MIHOMO_MODE_LABELS = {
  rule: '规则',
  global: '全局',
  direct: '直连',
};

/** 已知 UFW 防火墙端口语义标注 */
export const PORT_ANNOTATIONS = [
  { prefix: '22/', desc: 'SSH 管理 · 防爆限速', tone: 'blue' },
  { prefix: '8443/', desc: 'VLESS 主力节点', tone: 'green' },
  { prefix: '443/', desc: 'HTTPS / TLS 端口', tone: 'gray' },
];

/** 连接目标域名服务识别规则 */
export const HOST_TAG_RULES = [
  { regex: /googleapis\.com|gemini\.google|deepmind|aistudio|generativelanguage|cloudcode/i, label: 'Google / Gemini', cls: 'blue' },
  { regex: /openai\.com|chatgpt\.com|oaistatic/i, label: 'OpenAI / GPT', cls: 'green' },
  { regex: /anthropic\.com|claude\.ai|claude\.com/i, label: 'Claude', cls: 'orange' },
  { regex: /x\.ai|grok\.com|x\.com/i, label: 'Grok / X', cls: 'purple' },
  { regex: /notion\.com/i, label: 'Notion', cls: 'gray' },
  { regex: /github\.com|githubusercontent\.com/i, label: 'GitHub', cls: 'gray' },
];

/** 本机连接筛选中的 AI 域名匹配正则 */
export const AI_DOMAIN_REGEX = /(google|gemini|openai|chatgpt|anthropic|claude|x\.ai|grok|deepmind)/i;

/**
 * 全协议统一元数据注册表（驱动动态协议能力矩阵、自适应入站表单与多协议链接/YAML 导出）
 * 根据每台机器实测安装的引擎/面板 (sing-box / sb / s-ui / 3x-ui / xray) 动态过滤展示
 */
export const PROTOCOL_REGISTRY = {
  vless: {
    id: 'vless',
    label: 'VLESS + Reality',
    shortLabel: 'VLESS',
    desc: 'TLS/Reality 伪装传输 · 支持 XTLS-Vision 与多成员 UUID',
    tone: 'blue',
    defaultTag: 'vless-reality-in',
    defaultPort: 9443,
    defaultSni: DEFAULT_SNI,
    defaultUser: 'user',
    credType: 'uuid',
    needsSni: true,
    needsUser: true,
    engines: ['sing-box', 'sb-script', 's-ui', '3x-ui', 'xray-raw'],
  },
  vmess: {
    id: 'vmess',
    label: 'VMess (TCP / WS)',
    shortLabel: 'VMESS',
    desc: '经典 V2Ray 协议 · 支持 WebSocket/TCP 与多 UUID 用户',
    tone: 'blue',
    defaultTag: 'vmess-in',
    defaultPort: 10086,
    defaultSni: '',
    defaultUser: 'user',
    credType: 'uuid',
    needsSni: false,
    needsUser: true,
    engines: ['sing-box', 'sb-script', 's-ui', '3x-ui', 'xray-raw'],
  },
  trojan: {
    id: 'trojan',
    label: 'Trojan (TLS)',
    shortLabel: 'TROJAN',
    desc: '伪装标准 HTTPS 流量 · 支持多密码用户与 SNI 域名',
    tone: 'teal',
    defaultTag: 'trojan-in',
    defaultPort: 8444,
    defaultSni: DEFAULT_SNI,
    defaultUser: 'user',
    credType: 'password',
    needsSni: true,
    needsUser: true,
    engines: ['sing-box', 'sb-script', 's-ui', '3x-ui', 'xray-raw'],
  },
  shadowsocks: {
    id: 'shadowsocks',
    label: 'Shadowsocks-2022',
    shortLabel: 'SS-2022',
    desc: 'AEAD-2022 高性能无 SNI · 支持 EIH 单端口多用户',
    tone: 'orange',
    defaultTag: 'ss2022-in',
    defaultPort: 9444,
    defaultSni: '',
    defaultUser: '',
    credType: 'ss2022',
    needsSni: false,
    needsUser: false,
    engines: ['sing-box', 'sb-script', 's-ui', '3x-ui', 'xray-raw'],
  },
  hysteria2: {
    id: 'hysteria2',
    label: 'Hysteria 2 (QUIC)',
    shortLabel: 'HY2',
    desc: 'QUIC Brutal 拥塞控制 · 弱网高丢包线路提速主力',
    tone: 'green',
    defaultTag: 'hy2-in',
    defaultPort: 24443,
    defaultSni: DEFAULT_SNI,
    defaultUser: 'user',
    credType: 'password',
    needsSni: true,
    needsUser: true,
    engines: ['sing-box', 'sb-script', 's-ui', '3x-ui'],
  },
  tuic: {
    id: 'tuic',
    label: 'TUIC v5 (QUIC)',
    shortLabel: 'TUIC',
    desc: '0-RTT QUIC 多路复用 · 支持 UUID + 密码双因子认证',
    tone: 'green',
    defaultTag: 'tuic-in',
    defaultPort: 24444,
    defaultSni: DEFAULT_SNI,
    defaultUser: 'user',
    credType: 'uuid',
    needsSni: true,
    needsUser: true,
    engines: ['sing-box', 'sb-script', 's-ui', '3x-ui'],
  },
  anytls: {
    id: 'anytls',
    label: 'AnyTLS',
    shortLabel: 'ANYTLS',
    desc: '新一代轻量 TLS 填充协议 · 抵御 TLS-in-TLS 特征识别 (sing-box 1.12+)',
    tone: 'purple',
    defaultTag: 'anytls-in',
    defaultPort: 24445,
    defaultSni: DEFAULT_SNI,
    defaultUser: 'user',
    credType: 'password',
    needsSni: true,
    needsUser: true,
    engines: ['sing-box', 's-ui'],
  },
  socks: {
    id: 'socks',
    label: 'SOCKS5',
    shortLabel: 'SOCKS5',
    desc: '家宽 NAT 链式落地主力 · 低内存零加密开销，支持多用户鉴权',
    tone: 'purple',
    defaultTag: 'socks-in-25000',
    defaultPort: 25000,
    defaultSni: '',
    defaultUser: 'user',
    credType: 'password',
    needsSni: false,
    needsUser: true,
    engines: ['sing-box', 'sb-script', 's-ui', '3x-ui', 'xray-raw'],
  },
  http: {
    id: 'http',
    label: 'HTTP 代理',
    shortLabel: 'HTTP',
    desc: '标准 HTTP/CONNECT 代理 · 支持账号密码鉴权',
    tone: 'purple',
    defaultTag: 'http-in',
    defaultPort: 25001,
    defaultSni: '',
    defaultUser: 'user',
    credType: 'password',
    needsSni: false,
    needsUser: true,
    engines: ['sing-box', 'sb-script', 's-ui', '3x-ui', 'xray-raw'],
  },
  mixed: {
    id: 'mixed',
    label: 'Mixed 混合代理',
    shortLabel: 'MIXED',
    desc: '单端口同时兼容 SOCKS5 + HTTP 入站',
    tone: 'purple',
    defaultTag: 'mixed-in',
    defaultPort: 25002,
    defaultSni: '',
    defaultUser: 'user',
    credType: 'password',
    needsSni: false,
    needsUser: true,
    engines: ['sing-box', 'sb-script', 's-ui'],
  },
  wireguard: {
    id: 'wireguard',
    label: 'WireGuard',
    shortLabel: 'WG',
    desc: '三层隧道入站/端点 · 适合内网互联或全流量加密',
    tone: 'gray',
    defaultTag: 'wg-in',
    defaultPort: 51820,
    defaultSni: '',
    defaultUser: 'peer1',
    credType: 'ss2022',
    needsSni: false,
    needsUser: true,
    engines: ['s-ui', '3x-ui', 'xray-raw'],
  },
};

/** 按引擎/管理脚本分类的目录与默认能力元数据 */
export const ENGINE_CATALOG = {
  'sing-box': {
    id: 'sing-box',
    name: 'sing-box 原生',
    badge: 'sing-box',
    tone: 'blue',
    cliCmd: 'sing-box',
    defaultProtocols: ['vless', 'vmess', 'trojan', 'shadowsocks', 'hysteria2', 'tuic', 'anytls', 'socks', 'http', 'mixed'],
    writeMode: 'read-write',
    desc: '通过原子 JSON 变更 + sing-box check 语法校验 + 自动回滚管理入站',
  },
  'sb-script': {
    id: 'sb-script',
    name: 'sing-box (sb 脚本)',
    badge: 'sb 脚本',
    tone: 'blue',
    cliCmd: 'sb',
    defaultProtocols: ['vless', 'vmess', 'trojan', 'shadowsocks', 'hysteria2', 'tuic', 'socks', 'http', 'mixed'],
    writeMode: 'read-write',
    desc: '兼容 233boy/sing-box (sb) 单文件及 conf.d 目录，并支持终端一键呼出 sb',
  },
  's-ui': {
    id: 's-ui',
    name: 's-ui 面板 (sing-box)',
    badge: 's-ui',
    tone: 'teal',
    cliCmd: 's-ui',
    defaultProtocols: ['vless', 'vmess', 'trojan', 'shadowsocks', 'hysteria2', 'tuic', 'anytls', 'socks', 'http', 'mixed', 'wireguard'],
    writeMode: 'panel-sync',
    desc: '识别远端 s-ui 面板及 sing-box 内核，支持通过本机回环 /apiv2 或配置同步入站',
  },
  '3x-ui': {
    id: '3x-ui',
    name: '3x-ui 面板 (Xray-core)',
    badge: '3x-ui',
    tone: 'purple',
    cliCmd: 'x-ui',
    defaultProtocols: ['vless', 'vmess', 'trojan', 'shadowsocks', 'hysteria2', 'tuic', 'socks', 'http', 'wireguard'],
    writeMode: 'panel-sync',
    desc: '识别远端 3x-ui / Xray-core 面板，同步全协议入站与 XTLS/Reality/XHTTP 节点',
  },
  'xray-raw': {
    id: 'xray-raw',
    name: 'Xray-core 原生',
    badge: 'Xray',
    tone: 'orange',
    cliCmd: 'xray',
    defaultProtocols: ['vless', 'vmess', 'trojan', 'shadowsocks', 'socks', 'http', 'wireguard'],
    writeMode: 'read-write',
    desc: '直接解析与维护 Xray-core config.json 配置',
  },
  monitor_only: {
    id: 'monitor_only',
    name: '纯系统 / WireGuard 隧道监控',
    badge: '纯监控',
    tone: 'teal',
    cliCmd: 'wg show',
    defaultProtocols: [],
    writeMode: 'read-only',
    desc: '不安装代理内核（如 WireGuard 全隧道家宽落地机），仅保留系统指标、隧道状态与 SSH 终端管理',
  },
  unknown: {
    id: 'unknown',
    name: '待探测 / 通用 Linux',
    badge: '通用',
    tone: 'gray',
    cliCmd: 'sb',
    defaultProtocols: ['vless', 'shadowsocks', 'socks', 'http', 'mixed'],
    writeMode: 'read-only',
    desc: '尚未检测到已安装的代理内核或面板，可在内置 SSH 终端中部署后重新探测',
  },
};

/** 向后兼容的入站默认模板参数（由 PROTOCOL_REGISTRY 自动派生，单一真源） */
export const INBOUND_PRESETS = Object.fromEntries(
  Object.entries(PROTOCOL_REGISTRY).map(([k, v]) => [
    k,
    { tag: v.defaultTag, port: v.defaultPort, sni: v.defaultSni, username: v.defaultUser },
  ]),
);

/** 多厂家 NAT 出口适配器类型预设 */
export const EXIT_ADAPTER_PRESETS = {
  auto_host_api: {
    id: 'auto_host_api',
    label: '宿主机自动发现 HTTP API（推荐）',
    desc: '自动查询宿主机 /exits、/usage、/latency 并合并全部新老出口，免硬编码零维护',
    defaultApiBase: DEFAULT_HOST_EXIT_API_URL,
  },
  custom_http_json: {
    id: 'custom_http_json',
    label: '自定义厂家 HTTP JSON 接口',
    desc: '适配其他提供内网 HTTP 切出口 API 的 NAT 厂家，支持自定义基地址与 {code} 路径',
    defaultApiBase: 'http://10.10.0.1:19090/v1',
  },
  custom_ssh_cmd: {
    id: 'custom_ssh_cmd',
    label: '自定义容器内 CLI 切换命令',
    desc: '适配在容器内提供命令行切换脚本的厂家（使用 {code} 占位符，内置防注入校验）',
    defaultApiBase: '',
  },
  none: {
    id: 'none',
    label: '单出口 / 无宿主机切换能力',
    desc: '普通单出口 NAT 或独立 VPS，自动隐藏出口单选卡片',
    defaultApiBase: '',
  },
};

/** Mihomo / Clash 链式代理默认前置策略组名 */
export const DEFAULT_DIALER_PROXY = 'Proxy';

/** 离线客户端配置导出格式注册表（集中维护格式枚举、标签与默认后缀） */
export const EXPORT_FORMAT_CATALOG = {
  all_platform_yaml: {
    id: 'all_platform_yaml',
    label: '全平台单文件配置 · 含前置订阅 (.yaml)',
    ext: '.yaml',
    needsAirportSub: true,
  },
  standalone_yaml: {
    id: 'standalone_yaml',
    label: '纯自建无订阅独立配置 · Bettbox / Clash 本地导入 (.yaml)',
    ext: '.yaml',
    needsAirportSub: false,
  },
  bettbox_js: {
    id: 'bettbox_js',
    label: 'Bettbox / Clash Verge 万能覆写脚本 v4.6 (.js)',
    ext: '.js',
    needsAirportSub: false,
  },
};

/** 出口地区关键字到国旗的通用推断规则（支持宿主机任意新增地区自动识别旗帜） */
export const REGION_KEYWORD_FLAGS = [
  { regex: /(?:^|\b)(?:us|usa)\b|america|at&t|united\s*states|美国|洛杉矶|纽约|西雅图|硅谷/i, flag: '🇺🇸', region: 'US' },
  { regex: /(?:^|\b)jp\b|japan|softbank|ntt|kddi|tokyo|osaka|日本|东京|大阪/i, flag: '🇯🇵', region: 'JP' },
  { regex: /(?:^|\b)(?:hk|hkt|hgc|hkbn)\b|hong\s*kong|香港/i, flag: '🇭🇰', region: 'HK' },
  { regex: /(?:^|\b)(?:sg|sgv)\b|singapore|viewqwest|新加坡|狮城/i, flag: '🇸🇬', region: 'SG' },
  { regex: /(?:^|\b)(?:tw|hinet)\b|taiwan|taipei|台湾|台北/i, flag: '🇹🇼', region: 'TW' },
  { regex: /(?:^|\b)kr\b|korea|seoul|skt|kt\b|韩国|首尔/i, flag: '🇰🇷', region: 'KR' },
  { regex: /(?:^|\b)au\b|australia|sydney|melbourne|澳洲|澳大利亚/i, flag: '🇦🇺', region: 'AU' },
  { regex: /(?:^|\b)(?:mo|mos)\b|macau|macao|ctm|澳门/i, flag: '🇲🇴', region: 'MO' },
  { regex: /(?:^|\b)my\b|malaysia|kuala|马来/i, flag: '🇲🇾', region: 'MY' },
  { regex: /(?:^|\b)(?:uk|gb)\b|britain|london|united\s*kingdom|英国|伦敦/i, flag: '🇬🇧', region: 'GB' },
  { regex: /(?:^|\b)de\b|germany|frankfurt|德国|法兰克福/i, flag: '🇩🇪', region: 'DE' },
  { regex: /(?:^|\b)fr\b|france|paris|法国|巴黎/i, flag: '🇫🇷', region: 'FR' },
  { regex: /(?:^|\b)nl\b|netherlands|amsterdam|荷兰|阿姆斯特丹/i, flag: '🇳🇱', region: 'NL' },
  { regex: /(?:^|\b)ca\b|canada|toronto|vancouver|加拿大/i, flag: '🇨🇦', region: 'CA' },
  { regex: /(?:^|\b)ph\b|philippines|manila|菲律宾/i, flag: '🇵🇭', region: 'PH' },
  { regex: /(?:^|\b)th\b|thailand|bangkok|泰国/i, flag: '🇹🇭', region: 'TH' },
  { regex: /(?:^|\b)vn\b|vietnam|越南/i, flag: '🇻🇳', region: 'VN' },
  { regex: /(?:^|\b)in\b|india|mumbai|印度/i, flag: '🇮🇳', region: 'IN' },
  { regex: /(?:^|\b)tr\b|turkey|istanbul|土耳其/i, flag: '🇹🇷', region: 'TR' },
  { regex: /(?:^|\b)direct\b|直连|默认/i, flag: '🌐', region: '' },
];

/** 出口 IP 交叉体检外部网站清单 */
export const EXTERNAL_IP_CHECKERS = [
  { label: '打开 IPPure', buildUrl: () => 'https://ippure.com/' },
  { label: '打开 ipure.dev', buildUrl: (ip) => `https://ipure.dev/ip/${encodeURIComponent(ip)}` },
  { label: 'Scamalytics', buildUrl: (ip) => `https://scamalytics.com/ip/${encodeURIComponent(ip)}` },
];

/** 常用国家/地区代码到旗帜 Emoji 映射 */
export const COUNTRY_FLAGS = {
  US: '🇺🇸',
  JP: '🇯🇵',
  HK: '🇭🇰',
  SG: '🇸🇬',
  TW: '🇹🇼',
  KR: '🇰🇷',
  GB: '🇬🇧',
  UK: '🇬🇧',
  DE: '🇩🇪',
  FR: '🇫🇷',
  NL: '🇳🇱',
  CA: '🇨🇦',
  AU: '🇦🇺',
  MO: '🇲🇴',
  MY: '🇲🇾',
  CN: '🇨🇳',
};

// 离线导出规则集镜像目录，仅切换下载地址，规则路径和内容格式一致。
export const MRS_MIRROR_CATALOG = {
  testingcf: { label: 'TestingCF CDN（默认）', url: 'https://testingcf.jsdelivr.net/gh/MetaCubeX/meta-rules-dat@meta/geo' },
  fastly: { label: 'Fastly CDN', url: 'https://fastly.jsdelivr.net/gh/MetaCubeX/meta-rules-dat@meta/geo' },
  jsdelivr: { label: 'jsDelivr CDN', url: 'https://cdn.jsdelivr.net/gh/MetaCubeX/meta-rules-dat@meta/geo' },
};

// 纯自建布局与机场普通服务流量策略，用于导出选项和方案持久化。
export const STANDALONE_LAYOUT_OPTIONS = {
  minimal: { label: '⚡ 纯自建极简组（单跳1组 / 链式2组）' },
  standard: { label: '🧩 纯自建标准分流组' },
  dual_landing: { label: '🏠 纯自建双落地分流' },
};
/** 订阅混合模式下自建落地节点的接入方式（支持 WG/CN2 直连家宽与机场链式应急并存） */
export const LANDING_ACCESS_MODES = {
  chained: { label: '机场前置链式（传统 NAT / 非优化落地）' },
  direct: { label: '自建落地直连（CN2 / WG 隧道家宽，不经机场）' },
  direct_with_chain_backup: { label: '直连主用 + 附带机场链式应急副本（推荐）' },
};
export const MEDIA_GOOGLE_MODES = {
  default: { label: 'AI / Google 锁家宽 · 其他走默认出站' },
  media_only_airport: { label: 'AI / Google 锁家宽 · 仅视频流媒体走同区机场' },
  match_landing_airport: { label: '同区机场视频 / 非 AI Google 省流' },
};
export const EXPORT_SCENARIO_TEMPLATES = {
  standalone_minimal: { label: '纯自建极简包', format: 'standalone_yaml', standaloneLayout: 'minimal', landingAccessMode: 'direct', allowGroupAirportSelect: false, mediaGoogleRegionMode: 'default', mrsMirrorId: 'testingcf', includeCnFallbackDirect: true, defaultOutboundMode: 'landing' },
  standalone_dual_landing: { label: '纯自建双落地分流包', format: 'standalone_yaml', standaloneLayout: 'dual_landing', landingAccessMode: 'direct', allowGroupAirportSelect: false, mediaGoogleRegionMode: 'default', mrsMirrorId: 'testingcf', includeCnFallbackDirect: true, defaultOutboundMode: 'landing' },
  hybrid_dual_direct_residential: { label: '双直连家宽 + 机场分流主力版', format: 'all_platform_yaml', standaloneLayout: 'standard', landingAccessMode: 'direct_with_chain_backup', allowGroupAirportSelect: true, exitFallbackMode: 'none', mediaGoogleRegionMode: 'default', mrsMirrorId: 'testingcf', includeCnFallbackDirect: true, defaultOutboundMode: 'airport' },
  hybrid_8020: { label: '80/20 机场 + 自建主力版', format: 'bettbox_js', standaloneLayout: 'standard', landingAccessMode: 'chained', allowGroupAirportSelect: false, mediaGoogleRegionMode: 'default', mrsMirrorId: 'testingcf', includeCnFallbackDirect: true, defaultOutboundMode: 'airport' },
  hybrid_us_media_google: { label: '80/20 同区机场视频谷歌省流版', format: 'bettbox_js', standaloneLayout: 'standard', landingAccessMode: 'chained', allowGroupAirportSelect: false, mediaGoogleRegionMode: 'match_landing_airport', mrsMirrorId: 'testingcf', includeCnFallbackDirect: true, defaultOutboundMode: 'airport' },
};

// 三种导出共用防送中/防定位上报域名清单（5 个 Google 位置历史域 + 8 个 Android/Apple/Mozilla A-GPS 定位域，与远端探针严格对齐）。
export const EXPORT_ANTI_LOCATION_DOMAINS = [
  'locationhistory-pa.googleapis.com',
  'footprints-pa.googleapis.com',
  'timeline.google.com',
  'locationreporting-pa.googleapis.com',
  'geomobileservices-pa.googleapis.com',
  'gls.android.com',
  'supl.google.com',
  'gllto.glpals.com',
  'gllto1.glpals.com',
  'gllto2.glpals.com',
  'location.services.mozilla.com',
  'gs-loc.apple.com',
  'gs-loc-cn.apple.com',
];

// 三种导出统一挂载的 AI 规则集清单（保证 all_platform_yaml / standalone_yaml / bettbox_js 覆盖范围一致）。
export const EXPORT_AI_RULE_PROVIDERS = [
  ['openai_domain', 'geosite/openai.mrs'],
  ['anthropic_domain', 'geosite/anthropic.mrs'],
  ['gemini_domain', 'geosite/google-gemini.mrs'],
  ['ai_domain', 'geosite/category-ai-!cn.mrs'],
];

// 亚太低延迟前置优选正则（Go RE2 + JS 双引擎兼容；两字母地区码带词边界，防误匹配 Moscow/Ukraine/Network）。
export const EXPORT_APAC_FILTER_RE2 = '(?i)(?:香港|台湾|日本|东京|大阪|新加坡|韩国|澳门|Hong\\s*Kong|Taiwan|Japan|Tokyo|Osaka|Singapore|Korea|Macau|(?:^|[^a-zA-Z])(?:HK|TW|JP|SG|KR|MO)(?:$|[^a-zA-Z]))';

// 导出向导自动优选排除快捷按钮正则（1\s*💎 兼容空格，完整匹配悦通云 "1 💎" 与无空格 "1💎" 混淆节点）。
export const EXPORT_CUSTOM_EXCLUDE_PRESETS = {
  gecko: '1\\s*💎|[^0-9]1$',
  special: '移动优化\\s*v6|下载推荐',
};

// WireGuard 单节点导出默认本端隧道地址占位（当入站元数据未携带客户端地址时保证链接与 Mihomo YAML 合法）。
export const DEFAULT_WG_CLIENT_ADDRESS = '10.0.0.2/32';
export const DEFAULT_WG_CLIENT_IP = '10.0.0.2';

// 离线配置 fallback 故障转移组探测周期（秒）与超时（毫秒），加快线路拥塞/泛洪切换同时靠 lazy: true 保持空闲零消耗。
export const EXPORT_FALLBACK_INTERVAL_SEC = 120;
export const EXPORT_FALLBACK_TIMEOUT_MS = 3000;

// 国内易受 Fake-IP 影响的教育/应用补充直连域名（同时写入直连兜底、国内 DoH 策略与 fake-ip-filter 黑名单）。
export const EXPORT_CN_EXTRA_DIRECT_DOMAINS = [
  'fenbi.com', 'fbcontent.cn', 'fbstatic.cn', 'yuanfudao.com',
];

// 三形态共享的国内/内网 Fake-IP 黑名单前置条目（确保国内 App 拿到真实国内 IP 而非 198.18.x.x）。
export const EXPORT_FAKE_IP_CN_FILTERS = [
  'rule-set:private_domain',
  'rule-set:cn_domain',
  '*.cn',
  '+.cn',
  ...EXPORT_CN_EXTRA_DIRECT_DOMAINS.map((domain) => '+.' + domain),
];

// 国内常用服务在规则集首次下载失败时仍可直连，保持服务与带宽策略一致。
export const CORE_CN_FALLBACK_DOMAINS = [
  ...EXPORT_CN_EXTRA_DIRECT_DOMAINS,
  'qq.com', 'wechat.com', 'weixin.qq.com', 'alipay.com', 'taobao.com', 'tmall.com',
  'jd.com', 'baidu.com', 'bilibili.com', 'douyin.com', '163.com', '126.com',
  'weibo.com', 'zhihu.com', 'aliyun.com', 'aliyuncs.com',
];

// 三种导出统一阻断未命中直连例外的 UDP/443，保留内网、国内及系统服务的 QUIC 流量。
export const EXPORT_QUIC_BLOCK_RULE = 'AND,((NETWORK,UDP),(DST-PORT,443),(NOT,((OR,((RULE-SET,private_domain),(RULE-SET,private_ip,no-resolve),(RULE-SET,cn_domain),(RULE-SET,cn_ip,no-resolve),(RULE-SET,apple_domain),(RULE-SET,microsoft_domain)))))),REJECT';

// 三种导出的嗅探器共用 Telegram 官方网段例外，避免改写这些连接的目的地址。
export const EXPORT_SNIFFER_SKIP_CIDRS = [
  '91.105.192.0/23', '91.108.4.0/22', '91.108.8.0/21', '91.108.16.0/21',
  '91.108.56.0/22', '95.161.64.0/20', '149.154.160.0/20', '185.76.151.0/24',
  '2001:67c:4e0::/44', '2001:b28:f230::/44', '2a0a:f280::/29',
];

// 导出器沿用的纯 IP 公共 DoH 端点集中维护（严禁使用易遭 DNS 污染的域名型 DoH）。
export const EXPORT_DNS_ENDPOINTS = {
  bootstrap: ['223.5.5.5', '119.29.29.29'],
  domestic: ['https://223.5.5.5/dns-query', 'https://1.12.12.12/dns-query'],
  overseas: ['https://1.1.1.1/dns-query', 'https://8.8.8.8/dns-query'],
};

/** 续费与多机资产中心交互常量（内联建号哨兵、视图模式偏好键与隔离沙箱 ID 校验正则） */
export const ASSETS_INLINE_NEW_ACCOUNT = '__new__';
export const ASSETS_MACHINE_VIEW_MODES = {
  grouped: 'grouped',
  grid: 'grid',
};
export const ASSETS_MACHINE_VIEW_STORAGE_KEY = 'nodedeck_assets_machine_view';
export const PROFILE_ID_REGEX = /^[a-zA-Z0-9_-]{1,36}$/;

/** 顶部全局状态条与侧栏徽标在切机/空态/断连时的统一复位文案 */
export const TOP_STATUS_DEFAULTS = {
  syncingConn: '等待当前节点状态',
  syncingSb: '状态同步中...',
  emptyConn: '暂无托管节点',
  emptySb: '未绑定节点',
  errorConn: '未连接',
  errorSb: 'SSH 连接异常',
  noHostSb: '未绑定主 VPS',
  latPlaceholder: '往返 --',
  upPlaceholder: '已运行 --',
  syncWaiting: '等待同步',
  syncEmpty: '等待绑定',
  syncFailed: '同步失败',
  badgePlaceholder: '--',
};
