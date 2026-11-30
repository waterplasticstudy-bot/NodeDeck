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
export const DEFAULT_HOST_EXIT_API_URL = 'http://10.10.0.1:19090/v1';
export const THEME_STORAGE_KEY = 'nodedeck_theme';
export const DEMO_STORAGE_KEY = 'nodedeck_demo';
export const TRAY_REFRESH_EVENT = 'nodedeck://tray-refresh';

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
};

/** 计费周期中文标签与折算月均除数 */
export const BILLING_CYCLE_LABELS = {
  monthly: '月付',
  quarterly: '季付',
  yearly: '年付',
  onetime: '按量/不限时',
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
