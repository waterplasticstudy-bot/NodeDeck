/**
 * 纯本地离线客户端配置生成器（零个人硬编码、零在线托管、支持多节点前置直连 + 链式落地组合打包）
 * 支持三种离线生成形态：
 *   1. all_platform_yaml -> 全平台单文件离线配置 (.yaml)（含前置机场订阅 + 可选直连自建前置 + 链式落地）
 *   2. standalone_yaml   -> 纯自建无订阅独立配置 (.yaml)（零机场依赖，自建前置 + 链式落地直接导入 Bettbox/Mihomo）
 *   3. bettbox_js        -> Bettbox / Clash Verge Rev 万能通用覆写脚本 v4.6 (.js)（前置与机场平级、杜绝 3 跳套娃）
 */

import {
  CORE_CN_FALLBACK_DOMAINS, DEFAULT_DIALER_PROXY, DEFAULT_SNI, DEFAULT_TEST_URL, DEFAULT_WG_CLIENT_IP,
  EXPORT_AI_RULE_PROVIDERS, EXPORT_ANTI_LOCATION_DOMAINS, EXPORT_APAC_FILTER_RE2,
  EXPORT_CN_EXTRA_DIRECT_DOMAINS, EXPORT_DNS_ENDPOINTS, EXPORT_FAKE_IP_CN_FILTERS,
  EXPORT_FALLBACK_INTERVAL_SEC, EXPORT_FALLBACK_TIMEOUT_MS,
  EXPORT_QUIC_BLOCK_RULE, EXPORT_SNIFFER_SKIP_CIDRS, MRS_MIRROR_CATALOG,
} from '../constants/ui-constants.js';

const INFO_FILTER_STR = '剩余|到期|重置|官网|套餐|流量|订阅|续费|更新|公告|网址|群组|客服|故障|说明|过期|邀请|返利|工单|Expire|Traffic|Reset|Website';
const resolveMrsMirror = (opts) => (MRS_MIRROR_CATALOG[opts.mrsMirrorId] || MRS_MIRROR_CATALOG.testingcf).url;
export { DEFAULT_TEST_URL };

// 精准匹配 >1.0x 高倍率节点（兼容 Go RE2 与 JS 正则）：
// - 精准命中：1.05x / 1.2x / 1.5x / 1.8x / 2x / 2.5x / 3x / 8x / 10x / 2倍 / 3倍率 / ×2 / x3 / 倍率:2.5
// - 严格放行：0.01x / 0.1倍率 / 0.5x / 0.9x 神秘优化 / 1x / 1.0x / 1倍 / 带任意 emoji 图标 / x86 / x64 / v6 / 香港1
const aboveOne = '(?:1\\.0*[1-9]\\d*|(?:[2-9]|[1-9]\\d+)(?:\\.\\d+)?)';
// x64 与 x86 是架构名称。显式倍率（64x、×86 等）仍按实际价格处理。
const xPrefixRate = '(?:1\\.0*[1-9]\\d*|(?:[2-9]|[1-579]\\d|6[0-35-9]|8[0-57-9]|[1-9]\\d{2,})(?:\\.\\d+)?)';
export const HIGH_MULT_RE2 = '(?:^|[^0-9.])' + aboveOne + '\\s*(?:[xX×]|倍)|(?:倍率\\s*[:：=]?\\s*|×\\s*)' + aboveOne + '(?:$|[^a-zA-Z0-9.])|(?:^|[^a-zA-Z0-9.])[xX]' + xPrefixRate + '(?:$|[^a-zA-Z0-9.])';
const APAC_FILTER_RE2 = EXPORT_APAC_FILTER_RE2;

/** 标准化地区词典（全量严格 Go RE2 + JS 双引擎兼容，零前瞻/后顾断言） */
export const EXPORT_REGIONS = [
  { code: 'US', flag: '🇺🇸', label: '美国', re2: '美国|美西|美东|洛杉矶|硅谷|圣何塞|西雅图|纽约|芝加哥|达拉斯|凤凰城|华盛顿|旧金山|United\\s*States|Los\\s*Angeles|San\\s*Jose|Seattle|Silicon|New\\s*York|Dallas|Chicago|Phoenix|San\\s*Francisco|(?:^|[^a-zA-Z])(?:US|USA)(?:$|[^a-zA-Z])|🇺🇸' },
  { code: 'JP', flag: '🇯🇵', label: '日本', re2: '日本|东京|大阪|埼玉|福冈|Japan|Tokyo|Osaka|(?:^|[^a-zA-Z])JP(?:$|[^a-zA-Z])|🇯🇵' },
  { code: 'KR', flag: '🇰🇷', label: '韩国', re2: '韩国|首尔|釜山|春川|Korea|Seoul|(?:^|[^a-zA-Z])KR(?:$|[^a-zA-Z])|🇰🇷' },
  { code: 'SG', flag: '🇸🇬', label: '新加坡', re2: '新加坡|狮城|Singapore|(?:^|[^a-zA-Z])SG(?:$|[^a-zA-Z])|🇸🇬' },
  { code: 'HK', flag: '🇭🇰', label: '香港', re2: '香港|Hong\\s*Kong|(?:^|[^a-zA-Z])HK(?:$|[^a-zA-Z])|🇭🇰' },
  { code: 'TW', flag: '🇹🇼', label: '台湾', re2: '台湾|台北|新北|彰化|Taiwan|Taipei|(?:^|[^a-zA-Z])TW(?:$|[^a-zA-Z])|🇹🇼' },
  { code: 'GB', flag: '🇬🇧', label: '英国', re2: '英国|伦敦|United\\s*Kingdom|Britain|London|(?:^|[^a-zA-Z])(?:UK|GB)(?:$|[^a-zA-Z])|🇬🇧' },
  { code: 'DE', flag: '🇩🇪', label: '德国', re2: '德国|法兰克福|Germany|Frankfurt|(?:^|[^a-zA-Z])DE(?:$|[^a-zA-Z])|🇩🇪' },
  { code: 'AU', flag: '🇦🇺', label: '澳洲', re2: '澳大利亚|澳洲|悉尼|墨尔本|Australia|Sydney|Melbourne|(?:^|[^a-zA-Z])AU(?:$|[^a-zA-Z])|🇦🇺' },
  { code: 'CA', flag: '🇨🇦', label: '加拿大', re2: '加拿大|多伦多|温哥华|蒙特利尔|Canada|Toronto|Vancouver|(?:^|[^a-zA-Z])CA(?:$|[^a-zA-Z])|🇨🇦' },
];


// 三种导出共用既有服务规则与防送中/STUN 兼容规则，按目标组替换，不重复维护域名清单。
const COMPATIBILITY_RULES = [
  ...EXPORT_ANTI_LOCATION_DOMAINS.map((domain) => `DOMAIN-SUFFIX,${domain},REJECT`),
  "DOMAIN-SUFFIX,stun.miwifi.com,REJECT",
  "DOMAIN-SUFFIX,stun.qq.com,REJECT",
  "DOMAIN-SUFFIX,stun.chat.bilibili.com,REJECT",
  "DOMAIN-SUFFIX,stun.hitv.com,REJECT",
  "DOMAIN-SUFFIX,stun.cdnbye.com,REJECT",
  "DOMAIN-SUFFIX,stun.l.google.com,落地出口",
  "DOMAIN-SUFFIX,stun.cloudflare.com,落地出口",
  "DOMAIN-SUFFIX,global.stun.twilio.com,落地出口",
  "DOMAIN-SUFFIX,stun.stunprotocol.org,落地出口",
  "DOMAIN-SUFFIX,stun.nextcloud.com,落地出口",
  "DOMAIN-SUFFIX,stun.sipgate.net,落地出口"
];
const SERVICE_RULES = [
  "DOMAIN-SUFFIX,ipinfo.io,落地出口",
  "DOMAIN-SUFFIX,ippure.com,落地出口",
  "DOMAIN-SUFFIX,ipure.dev,落地出口",
  "DOMAIN-SUFFIX,scamalytics.com,落地出口",
  "DOMAIN-SUFFIX,ipqualityscore.com,落地出口",
  "DOMAIN-SUFFIX,browserleaks.com,落地出口",
  "DOMAIN-SUFFIX,ipleak.net,落地出口",
  "DOMAIN-SUFFIX,whoer.net,落地出口",
  "DOMAIN-SUFFIX,ip.net.coffee,落地出口",
  "DOMAIN-SUFFIX,ip.sb,落地出口",
  "DOMAIN-SUFFIX,ip.skk.moe,落地出口",
  "DOMAIN-SUFFIX,ping0.cc,落地出口",
  "DOMAIN-SUFFIX,accounts.google.com,落地出口",
  "DOMAIN-SUFFIX,apis.google.com,落地出口",
  "DOMAIN-SUFFIX,aicode.googleapis.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,generativelanguage.googleapis.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,aistudio.google.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,makersuite.google.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,alkalimakersuite-pa.clients6.google.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,proactivebackend-pa.googleapis.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,robinfrontend-pa.googleapis.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,ai.google.dev,🤖 AI 服务",
  "DOMAIN-SUFFIX,deepmind.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,deepmind.google,🤖 AI 服务",
  "DOMAIN-SUFFIX,notebooklm.google.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,labs.google,🤖 AI 服务",
  "DOMAIN-SUFFIX,jules.google.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,antigravity.google,🤖 AI 服务",
  "DOMAIN-SUFFIX,openai.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,chatgpt.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,oaistatic.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,oaiusercontent.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,sora.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,livekit.cloud,🤖 AI 服务",
  "DOMAIN-SUFFIX,ai.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,anthropic.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,claude.ai,🤖 AI 服务",
  "DOMAIN-SUFFIX,claude.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,claudeusercontent.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,clau.de,🤖 AI 服务",
  "DOMAIN-SUFFIX,x.ai,🤖 AI 服务",
  "DOMAIN-SUFFIX,grok.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,perplexity.ai,🤖 AI 服务",
  "DOMAIN-SUFFIX,cursor.sh,🤖 AI 服务",
  "DOMAIN-SUFFIX,cursor.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,oauth2.googleapis.com,落地出口",
  "DOMAIN-SUFFIX,challenges.cloudflare.com,落地出口",
  "DOMAIN-SUFFIX,gemini.google.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,cloudcode-pa.googleapis.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,daily-cloudcode-pa.googleapis.com,🤖 AI 服务",
  "DOMAIN-SUFFIX,aiplatform.googleapis.com,🤖 AI 服务"
];
function sharedServiceRules(exitGroup = '落地出口', aiGroup = '🤖 AI 服务') {
  return SERVICE_RULES.map((rule) => rule.replace(/,落地出口$/, ',' + exitGroup).replace(/,🤖 AI 服务$/, ',' + aiGroup));
}

function buildTailRules(opts, proxyTarget = '🐟 漏网之鱼', matchTarget = proxyTarget) {
  const directDomains = opts.includeCnFallbackDirect === false ? [] : CORE_CN_FALLBACK_DOMAINS;
  return [
    'DOMAIN-SUFFIX,zoom.com.cn,DIRECT', 'DOMAIN-SUFFIX,amazon.cn,DIRECT', 'DOMAIN-SUFFIX,amazonaws.com.cn,DIRECT',
    'RULE-SET,apple_domain,DIRECT', 'RULE-SET,microsoft_domain,DIRECT',
    ...directDomains.map((domain) => 'DOMAIN-SUFFIX,' + domain + ',DIRECT'),
    'RULE-SET,proxy_domain,' + proxyTarget,
    'RULE-SET,cn_domain,DIRECT', 'RULE-SET,cn_ip,DIRECT', 'MATCH,' + matchTarget,
  ];
}

function ruleMatchKey(rule) {
  const text = String(rule || '').trim();
  if (!text) return '';
  if (/^MATCH,/i.test(text)) return 'MATCH';
  const parts = text.split(',');
  const kind = parts[0].toUpperCase();
  if (kind === 'AND' || kind === 'OR' || kind === 'NOT') {
    const lastComma = text.lastIndexOf(',');
    return lastComma > 0 ? text.slice(0, lastComma) : text;
  }
  return parts.length >= 2 ? `${kind},${parts[1]}` : text;
}

/** 按匹配条件首次优先去重，消除 APP 规则与内置规则重复/遮蔽。 */
function dedupeRulesByMatcher(rules) {
  const seen = new Set();
  const out = [];
  for (const rule of rules) {
    const key = ruleMatchKey(rule);
    if (!key || seen.has(key)) continue;
    seen.add(key);
    out.push(rule);
  }
  return out;
}

function ruleTargetName(rule) {
  const fields = String(rule || '').split(',');
  const last = fields.at(-1);
  return last === 'no-resolve' ? fields.at(-2) : last;
}

function yamlRules(rules) { return rules.map((rule) => '  - ' + JSON.stringify(rule)).join('\n') + '\n'; }

const REGION_MAP = new Map(EXPORT_REGIONS.map((r) => [r.code, r]));
const DOMAIN_CLEAN_RE = /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?)+$/;
const KEYWORD_CLEAN_RE = /^[a-z0-9._-]{2,64}$/i;
const PROCESS_CLEAN_RE = /^[a-z0-9._ -]{2,96}$/i;
const GO_RE2_UNSUPPORTED_RE = /(?:\(\?=|\(\?!|\(\?<=|\(\?<!)/;

/** 内置主流 APP / 服务分流预设目录（纯域名/关键字全平台通用，兼容鸿蒙卓易通/出境易/iOS/Win/Mac，零个人隐私） */
export const APP_ROUTE_CATALOG = [
  {
    id: 'bybit',
    category: 'finance',
    name: 'Bybit',
    icon: '🟡',
    domains: [
      'bybit.com', 'bytick.com', 'bybit-global.com', 'bybitglobal.com', 'bycsi.com',
      'byabcde.com', 'byapps.net', 'bybdc6.com', 'byd3c3.com', 'bycbe.com',
      'bymj.io', 'byapis.com', 'bybit.biz', 'bybit.cloud', 'bybit.ada.support',
      'bybit-exchange.github.io',
    ],
    keywords: ['bybit'],
    processes: [],
    ruleSet: { key: 'app_bybit', path: 'geosite/bybit.mrs' },
    defaultTargetMode: 'custom_group',
    defaultFallbackRegions: ['JP', 'KR', 'TW'],
    blockedRegions: ['US', 'HK', 'SG', 'CA', 'GB'],
    note: '严禁美国/香港/新加坡/加拿大/英国 IP；已内置 byd3c3/bybdc6 等轮换域名 + 官方每日更新 geosite/bybit.mrs 防漏',
  },
  {
    id: 'binance',
    category: 'finance',
    name: '币安 Binance',
    icon: '🟡',
    domains: [
      'binance.com', 'binance.me', 'binance.info', 'binance.org', 'binance.cloud',
      'binance.cc', 'binance.co', 'binance.net', 'binance.vision', 'binanceapi.com',
      'binancecnt.com', 'binancezh.com', 'binancezh.cc', 'binancezh.pro', 'binancezh.top',
      'binancezh.biz', 'bnbstatic.com', 'bnbchain.org', 'bnappzh.co', 'bnappweb.black',
      'bmwweb.solutions', 'bsappapi.cc', 'bsappapi.com', 'bscdnweb.com', 'bntrace.com',
      'nftstatic.com', 'saasexch.com', 'saasexch.co', 'saasexch.cc', 'saasexch.info', 'saasexch.io',
    ],
    keywords: ['binance'],
    processes: [],
    ruleSet: { key: 'app_binance', path: 'geosite/binance.mrs' },
    defaultTargetMode: 'custom_group',
    defaultFallbackRegions: ['TW', 'JP', 'KR'],
    blockedRegions: ['US', 'HK', 'SG', 'CA', 'GB'],
    note: '严禁美国/香港/新加坡/加拿大/英国 IP；已内置全套镜像域名 + 官方每日更新 geosite/binance.mrs 防漏',
  },
  {
    id: 'okx',
    category: 'finance',
    name: 'OKX 欧易',
    icon: '🪙',
    domains: ['okx.com', 'okex.com', 'oklink.com', 'okx-dns.com', 'okx-dns1.com', 'okx-dns2.com'],
    keywords: [],
    processes: [],
    ruleSet: { key: 'app_okx', path: 'geosite/okx.mrs' },
    defaultTargetMode: 'custom_group',
    defaultFallbackRegions: ['TW', 'JP', 'KR'],
    blockedRegions: ['US', 'HK', 'SG'],
    note: '避开美国/香港/新加坡禁区，含官方 geosite/okx.mrs 规则集',
  },
  {
    id: 'google_pay',
    category: 'finance',
    name: 'Google 钱包',
    icon: '💳',
    domains: ['pay.google.com', 'wallet.google.com', 'payments.google.com', 'payments-pa.googleapis.com', 'pay.googleapis.com'],
    keywords: [],
    processes: [],
    defaultTargetMode: 'custom_group',
    defaultFallbackRegions: ['US', 'JP'],
    blockedRegions: ['HK'],
    note: '推荐锁定与 Google 账号/发卡地一致的纯净节点',
  },
  {
    id: 'chatgpt',
    category: 'ai',
    name: 'ChatGPT',
    icon: '🤖',
    domains: ['openai.com', 'chatgpt.com', 'oaistatic.com', 'oaiusercontent.com', 'sora.com', 'livekit.cloud'],
    keywords: [],
    processes: [],
    defaultTargetMode: 'custom_group',
    defaultFallbackRegions: ['US', 'JP', 'KR'],
    blockedRegions: ['HK'],
    note: '严禁香港 IP，推荐美国/日本/韩国纯净家宽',
  },
  {
    id: 'claude',
    category: 'ai',
    name: 'Claude',
    icon: '🧠',
    domains: ['anthropic.com', 'claude.ai', 'claude.com', 'claudeusercontent.com', 'clau.de'],
    keywords: [],
    processes: [],
    defaultTargetMode: 'custom_group',
    defaultFallbackRegions: ['US', 'JP'],
    blockedRegions: ['HK'],
    note: '对 IP 纯净度敏感，严禁香港，推荐美/日家宽落地',
  },
  {
    id: 'gemini',
    category: 'ai',
    name: 'Gemini',
    icon: '✨',
    domains: ['gemini.google.com', 'aistudio.google.com', 'generativelanguage.googleapis.com', 'aicode.googleapis.com', 'makersuite.google.com', 'alkalimakersuite-pa.clients6.google.com', 'proactivebackend-pa.googleapis.com', 'robinfrontend-pa.googleapis.com', 'ai.google.dev', 'deepmind.google', 'notebooklm.google.com', 'labs.google', 'antigravity.google'],
    keywords: [],
    processes: [],
    defaultTargetMode: 'custom_group',
    defaultFallbackRegions: ['US', 'JP', 'KR'],
    blockedRegions: ['HK'],
    note: '严禁香港 IP，推荐美/日/韩纯净节点',
  },
  {
    id: 'grok',
    category: 'ai',
    name: 'Grok',
    icon: '⚡',
    domains: ['grok.com', 'x.ai', 'grok.x.ai'],
    keywords: [],
    processes: [],
    defaultTargetMode: 'custom_group',
    defaultFallbackRegions: ['US', 'JP'],
    blockedRegions: ['HK'],
    note: '可单独指定节点，严禁香港',
  },
  {
    id: 'youtube',
    category: 'social',
    name: 'YouTube',
    icon: '🎬',
    domains: ['youtube.com', 'youtu.be', 'googlevideo.com', 'ytimg.com', 'ggpht.com'],
    keywords: [],
    processes: [],
    defaultTargetMode: 'airport',
    defaultFallbackRegions: ['HK', 'TW', 'JP', 'SG'],
    blockedRegions: [],
    note: '大流量视频默认走机场直出省 NAT 配额，也可锁特定地区',
  },
  {
    id: 'telegram',
    category: 'social',
    name: 'Telegram',
    icon: '✈️',
    domains: ['t.me', 'telegram.org', 'telegram.me', 'tdesktop.com', 'telesco.pe'],
    keywords: [],
    processes: [],
    ruleSet: { key: 'telegram_domain', path: 'geosite/telegram.mrs' },
    ipRuleSet: { key: 'telegram_ip', path: 'geoip/telegram.mrs' },
    defaultTargetMode: 'exit',
    defaultFallbackRegions: ['SG', 'HK', 'JP'],
    blockedRegions: [],
    note: '已同时包含域名与 Telegram DC IP 段规则集，设为「跟随落地出口」即可全程走纯净家宽',
  },
  {
    id: 'whatsapp',
    category: 'social',
    name: 'WhatsApp',
    icon: '🟢',
    domains: ['whatsapp.com', 'whatsapp.net', 'wa.me', 'whatsapp.biz', 'whatsapp-plus.info'],
    keywords: [],
    processes: [],
    ruleSet: { key: 'app_whatsapp', path: 'geosite/whatsapp.mrs' },
    defaultTargetMode: 'exit',
    defaultFallbackRegions: ['US', 'SG', 'JP'],
    blockedRegions: [],
    note: '语音/视频与账号验证推荐走稳定家宽落地（含 geosite/whatsapp.mrs）',
  },
  {
    id: 'discord',
    category: 'social',
    name: 'Discord',
    icon: '💬',
    domains: ['discord.com', 'discord.gg', 'discordapp.com', 'discordapp.net', 'discord.media'],
    keywords: [],
    processes: [],
    ruleSet: { key: 'app_discord', path: 'geosite/discord.mrs' },
    defaultTargetMode: 'airport',
    defaultFallbackRegions: ['JP', 'SG', 'US'],
    blockedRegions: [],
    note: '日常语音频道可走低延迟机场，防风控验证可切换家宽（含 geosite/discord.mrs）',
  },
  {
    id: 'x_twitter',
    category: 'social',
    name: 'X / Twitter',
    icon: '🐦',
    domains: ['x.com', 'twitter.com', 'twimg.com', 't.co'],
    keywords: [],
    processes: [],
    ruleSet: { key: 'app_twitter', path: 'geosite/twitter.mrs' },
    defaultTargetMode: 'airport',
    defaultFallbackRegions: ['JP', 'TW', 'US'],
    blockedRegions: [],
    note: '日常浏览走机场省流，养号可绑纯净落地（含 geosite/twitter.mrs）',
  },
  {
    id: 'instagram',
    category: 'social',
    name: 'Instagram',
    icon: '📸',
    domains: ['instagram.com', 'cdninstagram.com', 'ig.me'],
    keywords: [],
    processes: [],
    ruleSet: { key: 'app_instagram', path: 'geosite/instagram.mrs' },
    defaultTargetMode: 'airport',
    defaultFallbackRegions: ['JP', 'TW', 'US'],
    blockedRegions: [],
    note: '建议固定地区，减少异地登录风控验证（含 geosite/instagram.mrs）',
  },
  {
    id: 'gmail',
    category: 'social',
    name: 'Gmail',
    icon: '📧',
    domains: ['mail.google.com', 'gmail.com', 'accounts.google.com'],
    keywords: [],
    processes: [],
    defaultTargetMode: 'custom_group',
    defaultFallbackRegions: ['US', 'JP'],
    blockedRegions: [],
    note: '账号登录收码推荐锁定稳定纯净节点',
  },
  {
    id: 'tiktok',
    category: 'social',
    name: 'TikTok',
    icon: '🎵',
    domains: ['tiktok.com', 'tiktokv.com', 'tiktokcdn.com', 'tiktokcdn-us.com', 'musical.ly', 'byteoversea.com', 'ibytedtos.com'],
    keywords: [],
    processes: [],
    ruleSet: { key: 'app_tiktok', path: 'geosite/tiktok.mrs' },
    defaultTargetMode: 'custom_group',
    defaultFallbackRegions: ['JP', 'TW', 'US'],
    blockedRegions: ['HK'],
    note: '严禁香港 IP，推荐锁日本/台湾/美国（含 geosite/tiktok.mrs）',
  },
  {
    id: 'pixiv',
    category: 'acg',
    name: 'Pixiv',
    icon: '🎨',
    domains: ['pixiv.net', 'pximg.net', 'pixiv.org', 'fanbox.cc', 'booth.pm'],
    keywords: [],
    processes: [],
    ruleSet: { key: 'app_pixiv', path: 'geosite/pixiv.mrs' },
    defaultTargetMode: 'custom_group',
    defaultFallbackRegions: ['JP', 'TW'],
    blockedRegions: [],
    note: '推荐日本/台湾节点，载图更快（含 geosite/pixiv.mrs）',
  },
  {
    id: 'ehviewer',
    category: 'acg',
    name: 'EhViewer',
    icon: '📚',
    domains: ['e-hentai.org', 'exhentai.org', 'ehgt.org', 'hath.network'],
    keywords: [],
    processes: [],
    ruleSet: { key: 'app_ehentai', path: 'geosite/ehentai.mrs' },
    defaultTargetMode: 'custom_group',
    defaultFallbackRegions: ['JP', 'DE', 'US'],
    blockedRegions: ['HK'],
    note: '部分香港共享 IP 易被限制，推荐日本/德国/纯净节点（含 geosite/ehentai.mrs）',
  },
  {
    id: 'jmcomic',
    category: 'acg',
    name: 'JMComic',
    icon: '📖',
    domains: ['18comic.vip', '18comic.org', 'jmcomic.me', 'jmcomic1.me', 'jmcomic.one', 'jm365.work', 'jm-comic.cc', 'jm-comic1.cc', 'jm-comic2.cc', 'jm-comic3.cc'],
    keywords: ['18comic', 'jmcomic'],
    processes: [],
    defaultTargetMode: 'airport',
    defaultFallbackRegions: ['TW', 'HK', 'JP'],
    blockedRegions: [],
    note: '自带域名关键字防镜像漏网，推荐走机场高速节点',
  },
  {
    id: 'steam',
    category: 'acg',
    name: 'Steam 商店',
    icon: '🎮',
    domains: ['steampowered.com', 'steamcommunity.com', 'steamstatic.com', 'steamgames.com', 'steam-chat.com', 'steamusercontent.com'],
    keywords: [],
    processes: [],
    ruleSet: { key: 'app_steam', path: 'geosite/steam.mrs' },
    defaultTargetMode: 'custom_group',
    defaultFallbackRegions: ['HK', 'TW', 'JP'],
    blockedRegions: [],
    note: '仅分流商店/社区防跨区异常（含 geosite/steam.mrs）',
  },
];

const APP_CATALOG_MAP = new Map(APP_ROUTE_CATALOG.map((a) => [a.id, a]));
const BUILTIN_GROUP_NAMES = new Set([
  '前置代理', '⚡ 前置测速', '🛡️ 前置稳定', '🛡️ 家宽自动切换', '落地出口', '🔧 运维通道',
  '🛡️ 自建前置自动切换', '🌐 日常代理',
  '🚀 机场直出', '🤖 AI 服务', '🔍 Google 服务', '🎬 YouTube & 流媒体',
  '💬 Telegram & 社交', '💻 GitHub & 开发', '🐟 漏网之鱼',
  'DIRECT', 'REJECT', 'REJECT-DROP', 'PASS', 'COMPATIBLE', 'GLOBAL',
  ...EXPORT_REGIONS.flatMap((region) => [
    region.flag + ' 机场' + region.label, '⚡ ' + region.label + '区测速', '🛡️ ' + region.label + '区稳定',
  ]),
]);

function normalizeLandingAccessMode(raw) {
  if (raw === 'direct' || raw === 'direct_with_chain_backup') return raw;
  return 'chained';
}

function expandHybridLandingContexts(ctxs, landingAccessMode) {
  const base = normalizeCtxList(ctxs);
  const mode = normalizeLandingAccessMode(landingAccessMode);
  if (mode === 'chained') {
    return base.map((c) => ({ ...c, dialerProxy: '前置代理' }));
  }
  const nodeNameCount = new Map();
  for (const c of base) {
    const k = String(c.nodeName || '自建节点').trim();
    nodeNameCount.set(k, (nodeNameCount.get(k) || 0) + 1);
  }
  const directItems = base.map((c) => {
    const nodeBase = String(c.nodeName || '自建节点').trim();
    const userPart = String(c.username || '').trim();
    const multiSameNode = (nodeNameCount.get(nodeBase) || 0) > 1;
    const directName = c.landingName
      || (multiSameNode && userPart ? `落地-${nodeBase}-${userPart}(直连)` : `落地-${nodeBase}(直连)`);
    return { ...c, dialerProxy: '', landingName: directName, _directLanding: true };
  });
  if (mode === 'direct') return directItems;
  const backupItems = base.map((c) => {
    const nodeBase = String(c.nodeName || '自建节点').trim();
    const userPart = String(c.username || '').trim();
    const multiSameNode = (nodeNameCount.get(nodeBase) || 0) > 1;
    const backupName = multiSameNode && userPart
      ? `落地-${nodeBase}-${userPart}(经机场应急)`
      : `落地-${nodeBase}(经机场应急)`;
    return { ...c, key: '', dialerProxy: '前置代理', landingName: backupName, _chainBackup: true };
  });
  return [...directItems, ...backupItems];
}

export function parseCustomTokenList(raw, regex) {
  const tokens = Array.isArray(raw) ? raw : String(raw || '').split(/[\r\n,;，；]+/);
  const valid = [];
  const invalid = [];
  const seen = new Set();
  for (const tok of tokens) {
    const cleaned = String(tok || '').trim();
    if (!cleaned || cleaned.startsWith('#')) continue;
    const key = cleaned.toLowerCase();
    if (regex.test(cleaned)) {
      if (!seen.has(key)) {
        seen.add(key);
        valid.push(cleaned);
      }
    } else {
      invalid.push(cleaned);
    }
  }
  return { valid, invalid };
}

/** 根据已勾选节点自动为预设 APP 创建防风控初始分流条目（自动跳过禁区国家落地） */
export function createAppRouteFromPreset(presetId, selectedCtxs = []) {
  const preset = APP_CATALOG_MAP.get(presetId);
  if (!preset) return null;
  const blocked = new Set(preset.blockedRegions || []);
  const safeLandingKeys = [];
  for (const c of normalizeCtxList(selectedCtxs)) {
    const regs = inferRegionsFromCtxs([c]);
    if (regs.length > 0 && regs.every((r) => !blocked.has(r))) {
      if (c.key) safeLandingKeys.push(c.key);
    }
  }
  return {
    id: `app_${preset.id}_${Date.now().toString(36)}`,
    presetId: preset.id,
    name: preset.name,
    icon: preset.icon,
    domains: [...preset.domains],
    keywords: [...preset.keywords],
    processes: [...preset.processes],
    targetMode: preset.defaultTargetMode || 'custom_group',
    landingKeys: preset.defaultTargetMode === 'custom_group' ? safeLandingKeys : [],
    fallbackRegions: [...(preset.defaultFallbackRegions || [])],
    blockedRegions: [...(preset.blockedRegions || [])],
  };
}

export function inferRegionsFromCtxs(ctxs) {
  const list = Array.isArray(ctxs) ? ctxs.filter(Boolean) : ctxs ? [ctxs] : [];
  const found = new Set();
  for (const c of list) {
    const text = `${c.landingName || ''} ${c.nodeName || ''}`;
    let matchedByName = false;
    for (const r of EXPORT_REGIONS) {
      if (new RegExp(r.re2, 'i').test(text)) {
        found.add(r.code);
        matchedByName = true;
      }
    }
    const rawCode = String(c.region || '').trim().toUpperCase();
    const normCode = rawCode === 'UK' ? 'GB' : rawCode;
    if (!matchedByName && REGION_MAP.has(normCode)) {
      found.add(normCode);
    }
  }
  return EXPORT_REGIONS.map((r) => r.code).filter((code) => found.has(code));
}

export function buildRegionRe2(codes, withCaseFlag = true) {
  const valid = (Array.isArray(codes) ? codes : [])
    .map((c) => String(c || '').trim().toUpperCase())
    .map((c) => (c === 'UK' ? 'GB' : c))
    .filter((c) => REGION_MAP.has(c));
  const uniqueCodes = Array.from(new Set(valid));
  if (!uniqueCodes.length) return '';
  const body = uniqueCodes.map((c) => REGION_MAP.get(c).re2).join('|');
  return withCaseFlag ? `(?i)(?:${body})` : `(?:${body})`;
}

export function parseCustomDomainLines(raw) {
  const tokens = Array.isArray(raw)
    ? raw
    : String(raw || '').split(/[\r\n,;，；\s]+/);
  const valid = [];
  const invalid = [];
  const seen = new Set();
  for (const tok of tokens) {
    const trimmed = String(tok || '').trim();
    if (!trimmed || trimmed.startsWith('#')) continue;
    const cleaned = trimmed
      .replace(/^https?:\/\//i, '')
      .replace(/^(\*\.|\+\.|\.)+/, '')
      .replace(/[/?#].*$/, '')
      .replace(/:\d+$/, '')
      .toLowerCase();
    if (!cleaned) continue;
    if (DOMAIN_CLEAN_RE.test(cleaned)) {
      if (!seen.has(cleaned)) {
        seen.add(cleaned);
        valid.push(cleaned);
      }
    } else {
      invalid.push(trimmed);
    }
  }
  return { valid, invalid };
}

export function normalizeTestUrl(raw) {
  const trimmed = String(raw || '').trim();
  if (!trimmed) return { ok: true, url: DEFAULT_TEST_URL };
  try {
    const parsed = new URL(trimmed);
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
      return { ok: false, url: DEFAULT_TEST_URL, error: '测速地址仅支持 http:// 或 https://' };
    }
    return { ok: true, url: trimmed };
  } catch {
    return { ok: false, url: DEFAULT_TEST_URL, error: '自定义测速地址格式无效' };
  }
}

function resolveExitFallback(ctxs, opts = {}) {
  const mode = opts.exitFallbackMode || 'auto';
  if (mode === 'none') return { mode: 'none', regions: [], re2: '', rawPattern: '' };
  const regions = mode === 'custom'
    ? EXPORT_REGIONS.map((r) => r.code).filter((c) => (opts.exitFallbackRegions || []).includes(c))
    : inferRegionsFromCtxs(ctxs);
  const finalRegions = mode === 'auto' && !regions.length ? ['US'] : regions;
  return {
    mode,
    regions: finalRegions,
    re2: buildRegionRe2(finalRegions, true),
    rawPattern: buildRegionRe2(finalRegions, false),
  };
}

function resolveFrontRegion(opts = {}) {
  const mode = opts.frontRegionMode || (opts.preferApac === false ? 'all' : 'apac');
  if (mode === 'all') {
    return { mode: 'all', regions: [], re2: '', rawPattern: '', label: '全部地区' };
  }
  if (mode === 'custom') {
    const regions = EXPORT_REGIONS.map((r) => r.code).filter((c) => (opts.frontRegions || []).includes(c));
    return {
      mode: 'custom',
      regions,
      re2: buildRegionRe2(regions, true),
      rawPattern: buildRegionRe2(regions, false),
      label: regions.length ? regions.join('+') : '全部地区',
    };
  }
  return {
    mode: 'apac',
    regions: ['HK', 'TW', 'JP', 'SG', 'KR'],
    re2: APAC_FILTER_RE2,
    rawPattern: APAC_FILTER_RE2.replace(/^\(\?i\)/, ''),
    label: '亚太低延迟',
  };
}

const FAKE_IP_BASE = [
  '*.lan',
  '*.local',
  '*.localdomain',
  '*.localhost',
  '+.lan',
  '+.local',
  '+.localdomain',
  '+.home.arpa',
  'localhost.ptlogin2.qq.com',
  'localhost.sec.qq.com',
  'time.*.com',
  'time.*.gov',
  'time.*.edu.cn',
  'time.*.apple.com',
  'ntp.*.com',
  '+.pool.ntp.org',
  '+.ntp.org.cn',
  'connectivitycheck.gstatic.com',
  'captive.apple.com',
  'mesu.apple.com',
  'swscan.apple.com',
  '+.push.apple.com',
  '+.weixin.qq.com',
  '+.alipay.com',
  '+.alipayobjects.com',
  '+.95516.com',
  '+.cmbchina.com',
  '+.icbc.com.cn',
  '+.ccb.com',
  '+.boc.cn',
  '+.abchina.com',
];

const FAKE_IP_WIN = [
  '+.msftconnecttest.com',
  '+.msftncsi.com',
  'dns.msftncsi.com',
  'time.windows.com',
  'WORKGROUP',
];

const FAKE_IP_HARMONY = [
  'connectivitycheck.platform.hicloud.com',
  '+.hicloud.com',
  '+.hispace.hicloud.com',
  '+.dbankcloud.cn',
  '+.harmonyos.com',
  '+.vmall.com',
];

const FAKE_IP_VIVO = [
  'wifi.vivo.com.cn',
  '+.vivo.com.cn',
  '+.vivoglobal.com',
  '+.vivo.com',
];

const FAKE_IP_XIAOMI = [
  'connect.rom.miui.com',
  '+.market.xiaomi.com',
];

function getFakeIpList(preset = 'universal') {
  const arr = [...EXPORT_FAKE_IP_CN_FILTERS, ...FAKE_IP_BASE];
  if (preset === 'harmony') {
    arr.push(...FAKE_IP_HARMONY, ...FAKE_IP_WIN);
  } else if (preset === 'vivo_win') {
    arr.push(...FAKE_IP_VIVO, ...FAKE_IP_WIN);
  } else {
    arr.push(...FAKE_IP_WIN, ...FAKE_IP_HARMONY, ...FAKE_IP_VIVO, ...FAKE_IP_XIAOMI);
  }
  return Array.from(new Set(arr));
}

// 两种 YAML 和 Bettbox 覆写脚本均从这里取得完整网络配置。
function buildExportNetworkConfig(opts, directIps, managedIps) {
  const ipv6 = false;
  const { bootstrap, domestic, overseas } = EXPORT_DNS_ENDPOINTS;
  const hosts = [...new Set([...directIps, ...managedIps])];
  const cnNameserverPolicy = {
    'rule-set:private_domain,apple_domain,microsoft_domain,cn_domain': domestic,
    '+.cn': domestic,
    ...Object.fromEntries(EXPORT_CN_EXTRA_DIRECT_DOMAINS.map((domain) => ['+.' + domain, domestic])),
  };
  return {
    ipv6,
    sniffer: {
      enable: true,
      'force-dns-mapping': true,
      'parse-pure-ip': true,
      'override-destination': false,
      sniff: {
        HTTP: { ports: [80, '8080-8880'], 'override-destination': true },
        TLS: { ports: [443, 8443] },
        QUIC: { ports: [443, 8443] },
      },
      'force-domain': ['+.v2ex.com'],
      'skip-domain': ['Mijia Cloud', '+.push.apple.com'],
      'skip-dst-address': [...hosts.map((ip) => ip + '/32'), ...EXPORT_SNIFFER_SKIP_CIDRS],
    },
    dns: {
      enable: true,
      ipv6,
      'enhanced-mode': 'fake-ip',
      'fake-ip-range': '198.18.0.1/16',
      'fake-ip-filter-mode': 'blacklist',
      'respect-rules': true,
      'default-nameserver': bootstrap,
      'proxy-server-nameserver': domestic,
      'direct-nameserver': domestic,
      nameserver: overseas,
      'nameserver-policy': cnNameserverPolicy,
      'fake-ip-filter': getFakeIpList(opts.devicePreset),
    },
  };
}

// 网络配置使用块映射；数组和标量使用 YAML 兼容的 JSON 转义。
function renderNetworkYaml(mapping, indent = '') {
  return Object.entries(mapping).map(([key, value]) => {
    const label = indent + (/^[\w-]+$/.test(key) ? key : JSON.stringify(key)) + ':';
    if (value && typeof value === 'object' && !Array.isArray(value)) {
      return label + '\n' + renderNetworkYaml(value, indent + '  ');
    }
    return label + ' ' + JSON.stringify(value);
  }).join('\n');
}

function normalizeCtxList(ctxs) {
  const arr = Array.isArray(ctxs) ? ctxs.filter(Boolean) : ctxs ? [ctxs] : [];
  return arr;
}

function buildSingleProxyObject(ctx, displayName, { dialer = '', isFront = false } = {}) {
  const proto = String(ctx.proto || 'vless').toLowerCase();
  const host = String(ctx.host || '').trim();
  const base = {
    name: displayName,
    server: host || '198.51.100.10',
    port: Number(ctx.port || 8443),
  };

  let obj;
  if (proto === 'vless') {
    const hasFlowProp = Object.hasOwn(ctx, 'flow');
    const effectiveFlow = hasFlowProp ? String(ctx.flow || '').trim() : 'xtls-rprx-vision';
    obj = {
      ...base,
      type: 'vless',
      uuid: ctx.credential || '00000000-0000-4000-8000-000000000000',
      network: 'tcp',
      tls: true,
      udp: true,
      ...(effectiveFlow ? { flow: effectiveFlow } : {}),
      servername: ctx.sni || DEFAULT_SNI,
      'client-fingerprint': 'chrome',
      ...(isFront ? { 'ip-version': 'ipv4-prefer' } : {}),
      'reality-opts': {
        'public-key': ctx.publicKey || 'REPLACE_WITH_PUBLIC_KEY',
        'short-id': ctx.shortId || '',
      },
    };
  } else if (proto === 'vmess') {
    obj = {
      ...base,
      type: 'vmess',
      ...(ctx.transport === 'ws' ? {
        server: ctx.sni || base.server,
        network: 'ws',
        'ws-opts': { path: ctx.wsPath || '/', headers: { Host: ctx.wsHost || ctx.sni || host } },
      } : {}),
      uuid: ctx.credential || '00000000-0000-4000-8000-000000000000',
      alterId: 0,
      cipher: 'auto',
      tls: true,
      udp: true,
      servername: ctx.sni || DEFAULT_SNI,
      ...(isFront ? { 'ip-version': 'ipv4-prefer' } : {}),
    };
  } else if (proto === 'trojan') {
    obj = {
      ...base,
      type: 'trojan',
      password: ctx.password || ctx.credential || 'REPLACE_PASSWORD',
      sni: ctx.sni || DEFAULT_SNI,
      udp: true,
      ...(isFront ? { 'ip-version': 'ipv4-prefer' } : {}),
    };
  } else if (proto === 'hysteria2') {
    obj = {
      ...base,
      type: 'hysteria2',
      password: ctx.password || ctx.credential || 'REPLACE_PASSWORD',
      sni: ctx.sni || DEFAULT_SNI,
      'skip-cert-verify': false,
    };
  } else if (proto === 'tuic') {
    obj = {
      ...base,
      type: 'tuic',
      uuid: ctx.credential || '00000000-0000-4000-8000-000000000000',
      password: ctx.password || 'REPLACE_PASSWORD',
      sni: ctx.sni || DEFAULT_SNI,
      'congestion-controller': 'bbr',
      'udp-relay-mode': 'native',
    };
  } else if (proto === 'anytls') {
    obj = {
      ...base,
      type: 'anytls',
      password: ctx.password || ctx.credential || 'REPLACE_PASSWORD',
      sni: ctx.sni || DEFAULT_SNI,
      'client-fingerprint': 'chrome',
      udp: true,
    };
  } else if (proto === 'wireguard') {
    obj = {
      ...base,
      type: 'wireguard',
      ip: ctx.clientIp || DEFAULT_WG_CLIENT_IP,
      'private-key': ctx.password || ctx.credential || 'REPLACE_PRIVATE_KEY',
      'public-key': ctx.publicKey || 'REPLACE_PUBLIC_KEY',
      udp: true,
    };
  } else if (proto === 'shadowsocks') {
    obj = {
      ...base,
      type: 'ss',
      cipher: ctx.method || '2022-blake3-aes-128-gcm',
      password: ctx.credential || 'REPLACE_PASSWORD',
      udp: true,
    };
  } else if (proto === 'socks' || proto === 'socks5' || proto === 'mixed') {
    obj = {
      ...base,
      type: 'socks5',
      username: ctx.username || '',
      password: ctx.credential || '',
      udp: true,
    };
  } else {
    obj = {
      ...base,
      type: 'http',
      username: ctx.username || '',
      password: ctx.credential || '',
    };
  }

  if (!isFront && dialer) {
    obj['dialer-proxy'] = dialer;
  }
  return obj;
}

function buildFrontProxyList(frontCtxs = []) {
  const list = normalizeCtxList(frontCtxs);
  const nodeNameCount = new Map();
  for (const c of list) {
    const k = String(c.nodeName || '中转节点').trim();
    nodeNameCount.set(k, (nodeNameCount.get(k) || 0) + 1);
  }
  const usedNames = new Set();
  const proxies = [];
  const directIps = [];
  const targetKeys = new Set();

  for (const ctx of list) {
    const nodeBase = String(ctx.nodeName || '中转节点').trim();
    const userPart = String(ctx.username || '').trim();
    const multiSameNode = (nodeNameCount.get(nodeBase) || 0) > 1;
    const rawDisplay = ctx.frontName
      || (multiSameNode && userPart ? `前置-${nodeBase}-${userPart}(直连)` : `前置-${nodeBase}(直连)`);
    let displayName = rawDisplay;
    let seq = 2;
    while (usedNames.has(displayName)) {
      displayName = `${rawDisplay}-${seq++}`;
    }
    usedNames.add(displayName);
    const host = String(ctx.host || '').trim();
    if (host && /^\d{1,3}(?:\.\d{1,3}){3}$/.test(host) && !directIps.includes(host)) {
      directIps.push(host);
    }
    targetKeys.add(`${host.toLowerCase()}:${Number(ctx.port || 0)}`);
    proxies.push(buildSingleProxyObject(ctx, displayName, { dialer: '', isFront: true }));
  }
  return { proxies, directIps, targetKeys };
}

function buildLandingProxyList(ctxs, extraManagedIps = [], excludeDirectIps = []) {
  const list = normalizeCtxList(ctxs);
  const directIpSet = new Set((Array.isArray(excludeDirectIps) ? excludeDirectIps : []).filter(Boolean));
  const nodeNameCount = new Map();
  for (const c of list) {
    const k = String(c.nodeName || '自建节点').trim();
    nodeNameCount.set(k, (nodeNameCount.get(k) || 0) + 1);
  }

  const usedNames = new Set();
  const proxies = [];
  const directLandingIps = [];
  const managedIps = [];
  const keyToProxyName = new Map();
  const proxyNameToCtx = new Map();
  const targetKeys = new Set();
  const pushIp = (raw) => {
    const ip = String(raw || '').trim();
    if (ip && /^\d{1,3}(?:\.\d{1,3}){3}$/.test(ip) && !directIpSet.has(ip) && !managedIps.includes(ip)) {
      managedIps.push(ip);
    }
  };

  for (const ctx of list) {
    const nodeBase = String(ctx.nodeName || '自建节点').trim();
    const userPart = String(ctx.username || '').trim();
    const multiSameNode = (nodeNameCount.get(nodeBase) || 0) > 1;
    const dialer = ctx.dialerProxy === '' ? '' : (ctx.dialerProxy || DEFAULT_DIALER_PROXY);
    const modeSuffix = dialer ? '(链式)' : '(直连)';
    const rawDisplay = ctx.landingName
      || (multiSameNode && userPart ? `落地-${nodeBase}-${userPart}${modeSuffix}` : `落地-${nodeBase}${modeSuffix}`);

    let displayName = rawDisplay;
    let seq = 2;
    while (usedNames.has(displayName)) {
      displayName = `${rawDisplay}-${seq++}`;
    }
    usedNames.add(displayName);
    if (ctx.key && !keyToProxyName.has(ctx.key)) keyToProxyName.set(ctx.key, displayName);
    proxyNameToCtx.set(displayName, ctx);

    const host = String(ctx.host || '').trim();
    if (!dialer && host && /^\d{1,3}(?:\.\d{1,3}){3}$/.test(host)) {
      if (!directLandingIps.includes(host)) directLandingIps.push(host);
      directIpSet.add(host);
    } else {
      pushIp(host);
    }
    targetKeys.add(`${host.toLowerCase()}:${Number(ctx.port || 0)}`);

    proxies.push(buildSingleProxyObject(ctx, displayName, { dialer, isFront: !dialer && Boolean(ctx._directLanding) }));
  }

  for (const ip of (Array.isArray(extraManagedIps) ? extraManagedIps : [])) {
    pushIp(ip);
  }
  return { proxies, directLandingIps, managedIps, keyToProxyName, proxyNameToCtx, targetKeys };
}

/** 解析并校验自定义 APP 专属分流列表（支持独立策略组、节点精确绑定、防风控禁区预警与防重名） */
export function resolveAppRoutes(rawRoutes, ctxs, landingBundle, opts = {}) {
  const routesIn = Array.isArray(rawRoutes) ? rawRoutes : [];
  const { proxies = [], keyToProxyName = new Map(), proxyNameToCtx = new Map() } = landingBundle || {};
  const validProxyNames = new Set(proxies.map((p) => p.name));
  const exitFb = resolveExitFallback(ctxs, opts);
  const frontReg = resolveFrontRegion(opts);
  const usedGroupNames = new Set(BUILTIN_GROUP_NAMES);

  const resolved = [];
  const errors = [];
  const warnings = [];
  let totalRuleEntries = 0;

  for (let i = 0; i < routesIn.length; i += 1) {
    const raw = routesIn[i];
    if (!raw || typeof raw !== 'object') continue;
    const baseName = String(raw.name || '').replace(/[\r\n,]+/g, ' ').trim();
    if (!baseName) {
      errors.push(`第 ${i + 1} 条 APP 分流缺少名称`);
      continue;
    }
    const icon = String(raw.icon || '').replace(/[\r\n,]+/g, '').trim();
    const domainsRes = parseCustomDomainLines(raw.domains);
    const keywordsRes = parseCustomTokenList(raw.keywords, KEYWORD_CLEAN_RE);
    const processesRes = parseCustomTokenList(raw.processes, PROCESS_CLEAN_RE);

    if (domainsRes.invalid.length) {
      errors.push(`APP「${baseName}」含非法域名：${domainsRes.invalid.slice(0, 3).join(', ')}`);
    }
    if (keywordsRes.invalid.length) {
      errors.push(`APP「${baseName}」含非法关键字：${keywordsRes.invalid.slice(0, 2).join(', ')}`);
    }
    if (processesRes.invalid.length) {
      errors.push(`APP「${baseName}」含非法进程名：${processesRes.invalid.slice(0, 2).join(', ')}`);
    }
    const ruleCount = domainsRes.valid.length + keywordsRes.valid.length + processesRes.valid.length;
    if (ruleCount === 0) {
      errors.push(`APP「${baseName}」至少需要填写 1 个域名、关键字或进程名`);
      continue;
    }

    const rawMode = String(raw.targetMode || 'custom_group').trim();
    const targetMode = ['custom_group', 'exit', 'airport', 'direct', 'reject'].includes(rawMode)
      ? rawMode
      : 'custom_group';

    let groupName = '';
    let groupTarget = '落地出口';
    if (targetMode === 'exit') {
      groupTarget = '落地出口';
    } else if (targetMode === 'airport') {
      groupTarget = '🚀 机场直出';
    } else if (targetMode === 'direct') {
      groupTarget = 'DIRECT';
    } else if (targetMode === 'reject') {
      groupTarget = 'REJECT';
    } else {
      const rawGroup = icon && !baseName.startsWith(icon) ? `${icon} ${baseName}` : baseName;
      let candidate = rawGroup;
      let seq = 2;
      while (usedGroupNames.has(candidate)) {
        candidate = `${rawGroup} (${seq++})`;
      }
      usedGroupNames.add(candidate);
      groupName = candidate;
      groupTarget = candidate;
    }

    const landingNames = [];
    for (const lk of (Array.isArray(raw.landingKeys) ? raw.landingKeys : [])) {
      const mapped = keyToProxyName.get(lk) || (validProxyNames.has(lk) ? lk : '');
      if (mapped && !landingNames.includes(mapped)) {
        landingNames.push(mapped);
      }
    }

    const fallbackRegions = EXPORT_REGIONS.map((r) => r.code).filter((c) => (raw.fallbackRegions || []).includes(c));
    const fallbackRe2 = buildRegionRe2(fallbackRegions, true);
    const fallbackRawPattern = buildRegionRe2(fallbackRegions, false);

    if (targetMode === 'custom_group' && !landingNames.length && !fallbackRegions.length) {
      warnings.push(`APP「${baseName}」未绑定任何自建落地或备选国家，将临时回退至「落地出口」`);
    }

    const blockedRegions = EXPORT_REGIONS.map((r) => r.code).filter((c) => (raw.blockedRegions || []).includes(c));
    if (blockedRegions.length) {
      const effectiveRegions = new Set();
      if (targetMode === 'custom_group') {
        for (const pname of landingNames) {
          const ctx = proxyNameToCtx.get(pname);
          if (ctx) inferRegionsFromCtxs([ctx]).forEach((r) => effectiveRegions.add(r));
        }
        fallbackRegions.forEach((r) => effectiveRegions.add(r));
        if (!landingNames.length && !fallbackRegions.length) {
          inferRegionsFromCtxs(ctxs).forEach((r) => effectiveRegions.add(r));
          exitFb.regions.forEach((r) => effectiveRegions.add(r));
        }
      } else if (targetMode === 'exit') {
        inferRegionsFromCtxs(ctxs).forEach((r) => effectiveRegions.add(r));
        exitFb.regions.forEach((r) => effectiveRegions.add(r));
      } else if (targetMode === 'airport') {
        if (frontReg.regions.length) frontReg.regions.forEach((r) => effectiveRegions.add(r));
        else blockedRegions.forEach((r) => effectiveRegions.add(r));
      }
      const hits = blockedRegions.filter((r) => effectiveRegions.has(r));
      if (hits.length) {
        warnings.push(`🚨 风控预警：「${baseName}」出口包含禁区 (${hits.join('/')})，易触发风控，建议改绑安全地区或专用节点`);
      }
    }

    const presetInfo = raw.presetId ? APP_CATALOG_MAP.get(raw.presetId) : null;
    const ruleSet = presetInfo?.ruleSet || null;
    const ipRuleSet = presetInfo?.ipRuleSet || null;

    totalRuleEntries += ruleCount + (ruleSet ? 1 : 0) + (ipRuleSet ? 1 : 0);
    resolved.push({
      id: raw.id || `app_${i + 1}`,
      presetId: raw.presetId || '',
      name: baseName,
      icon,
      groupName,
      groupTarget,
      targetMode,
      landingNames,
      fallbackRegions,
      fallbackRe2,
      fallbackRawPattern,
      fallbackIncludesUS: fallbackRegions.includes('US'),
      blockedRegions,
      ruleSet,
      ipRuleSet,
      domains: domainsRes.valid,
      keywords: keywordsRes.valid,
      processes: processesRes.valid,
    });
  }

  const ruleProviderMap = new Map();
  for (const r of resolved) {
    if (r.ruleSet && !ruleProviderMap.has(r.ruleSet.key)) {
      ruleProviderMap.set(r.ruleSet.key, { ...r.ruleSet, behavior: r.ruleSet.behavior || 'domain' });
    }
    if (r.ipRuleSet && !ruleProviderMap.has(r.ipRuleSet.key)) {
      ruleProviderMap.set(r.ipRuleSet.key, { ...r.ipRuleSet, behavior: 'ipcidr' });
    }
  }
  return { routes: resolved, ruleProviders: [...ruleProviderMap.values()], errors, warnings, totalRuleEntries };
}

function renderProxyYamlBlock(obj, indent = '  ') {
  const q = (v) => JSON.stringify(String(v ?? ''));
  const lines = [
    `${indent}- name: ${q(obj.name)}`,
    `${indent}  type: ${obj.type}`,
    `${indent}  server: ${q(obj.server)}`,
    `${indent}  port: ${obj.port}`,
  ];
  if (obj.type === 'vless') {
    lines.push(
      `${indent}  uuid: ${q(obj.uuid)}`,
      `${indent}  network: tcp`,
      `${indent}  tls: true`,
      `${indent}  udp: true`,
    );
    if (obj.flow) {
      lines.push(`${indent}  flow: ${q(obj.flow)}`);
    }
    lines.push(
      `${indent}  servername: ${q(obj.servername)}`,
      `${indent}  client-fingerprint: chrome`,
    );
    if (obj['ip-version']) {
      lines.push(`${indent}  ip-version: ${obj['ip-version']}`);
    }
    lines.push(
      `${indent}  reality-opts:`,
      `${indent}    public-key: ${q(obj['reality-opts']['public-key'])}`,
      `${indent}    short-id: ${q(obj['reality-opts']['short-id'])}`,
    );
  } else if (obj.type === 'vmess') {
    lines.push(
      `${indent}  uuid: ${q(obj.uuid)}`,
      `${indent}  alterId: ${obj.alterId ?? 0}`,
      `${indent}  cipher: ${q(obj.cipher || 'auto')}`,
      `${indent}  tls: true`,
      `${indent}  udp: true`,
      `${indent}  servername: ${q(obj.servername)}`,
    );
    if (obj.network === 'ws') {
      lines.push(`${indent}  network: ws`, renderNetworkYaml({ 'ws-opts': obj['ws-opts'] }, indent + '  '));
    }
  } else if (obj.type === 'trojan') {
    lines.push(
      `${indent}  password: ${q(obj.password)}`,
      `${indent}  sni: ${q(obj.sni)}`,
      `${indent}  udp: true`,
    );
  } else if (obj.type === 'hysteria2') {
    lines.push(
      `${indent}  password: ${q(obj.password)}`,
      `${indent}  sni: ${q(obj.sni)}`,
      `${indent}  skip-cert-verify: false`,
    );
  } else if (obj.type === 'tuic') {
    lines.push(
      `${indent}  uuid: ${q(obj.uuid)}`,
      `${indent}  password: ${q(obj.password)}`,
      `${indent}  sni: ${q(obj.sni)}`,
      `${indent}  congestion-controller: ${q(obj['congestion-controller'] || 'bbr')}`,
      `${indent}  udp-relay-mode: ${q(obj['udp-relay-mode'] || 'native')}`,
    );
  } else if (obj.type === 'anytls') {
    lines.push(
      `${indent}  password: ${q(obj.password)}`,
      `${indent}  sni: ${q(obj.sni)}`,
      `${indent}  client-fingerprint: chrome`,
      `${indent}  udp: true`,
    );
  } else if (obj.type === 'wireguard') {
    lines.push(
      `${indent}  ip: ${q(obj.ip || DEFAULT_WG_CLIENT_IP)}`,
      `${indent}  private-key: ${q(obj['private-key'])}`,
      `${indent}  public-key: ${q(obj['public-key'])}`,
      `${indent}  udp: true`,
    );
  } else if (obj.type === 'ss') {
    lines.push(
      `${indent}  cipher: ${q(obj.cipher)}`,
      `${indent}  password: ${q(obj.password)}`,
      `${indent}  udp: true`,
    );
  } else {
    if (obj.username) lines.push(`${indent}  username: ${q(obj.username)}`);
    if (obj.password) lines.push(`${indent}  password: ${q(obj.password)}`);
    if (obj.udp) lines.push(`${indent}  udp: true`);
  }
  if (obj['dialer-proxy']) {
    lines.push(`${indent}  dialer-proxy: ${q(obj['dialer-proxy'])}`);
  }
  return lines.join('\n');
}

/** 供单节点复制复用的 Mihomo / Clash 链式落地 YAML 渲染器（消除与 format.js 的重复代码） */
export function renderSingleProxyYaml(ctx) {
  const { proxies } = buildLandingProxyList([ctx]);
  return proxies.length ? renderProxyYamlBlock(proxies[0], '') : '';
}

function checkFallbackOrder(rules, opts, errors) {
  if (opts.includeCnFallbackDirect === false) return;
  const proxyIndex = rules.findIndex((rule) => rule.startsWith('RULE-SET,proxy_domain,'));
  if (proxyIndex < 0) {
    errors.push('缺少 RULE-SET,proxy_domain，无法确认国内直连兜底规则顺序');
    return;
  }
  const misplaced = CORE_CN_FALLBACK_DOMAINS.filter((domain) => {
    const index = rules.lastIndexOf('DOMAIN-SUFFIX,' + domain + ',DIRECT');
    return index < 0 || index >= proxyIndex;
  });
  if (misplaced.length) errors.push('国内直连兜底规则缺失或晚于 proxy_domain：' + misplaced.join('、'));
}

/** 对本模块生成的 YAML / JavaScript 做离线结构检查，不执行订阅代码或网络请求。 */
export function lintGeneratedExport(content, format = 'all_platform_yaml', opts = {}) {
  const errors = [];
  const warnings = [];
  const source = String(content || '').replace(/\r\n/g, '\n');
  if (!source.trim()) errors.push('配置内容为空');
  if (/^\t|^ +\t/m.test(source)) errors.push('禁止使用 Tab 缩进');
  if (format === 'bettbox_js') {
    if (!/function main\(config\)/.test(source) || !/return config;/.test(source)) {
      errors.push('缺少完整的覆写脚本入口');
    }
    const raw = source.match(/customExcludePattern:\s*("(?:\\.|[^"\\])*")/);
    if (raw) {
      try {
        if (GO_RE2_UNSUPPORTED_RE.test(JSON.parse(raw[1]))) errors.push('订阅过滤正则包含 Go RE2 不支持的零宽断言');
      } catch { errors.push('订阅过滤正则无法解析'); }
    }
    // 只检查生成器实际赋给 config 的值，不把注释、订阅字段或代理节点上的同名属性算作配置。
    const body = source.split(/^function main\(config\) \{/m)[1] || '';
    const ipv6Assignments = [...body.matchAll(/^  config\.ipv6\s*=\s*(.*?);[ \t]*$/gm)];
    if (ipv6Assignments.length !== 1 || ipv6Assignments[0][1] !== 'false') errors.push('顶层 ipv6 必须显式为 false');
    const dnsAssignments = [...body.matchAll(/^  config\.dns\s*=\s*(.*?);[ \t]*$/gm)];
    let dns;
    if (dnsAssignments.length === 1) {
      try { dns = JSON.parse(dnsAssignments[0][1]); } catch { errors.push('覆写脚本的 DNS 配置无法解析'); }
    }
    if (dns?.ipv6 !== false) errors.push('dns.ipv6 必须显式为 false');
    if (dns?.['fake-ip-filter-mode'] !== 'blacklist' || !Array.isArray(dns?.['fake-ip-filter']) || !dns['fake-ip-filter'].includes('rule-set:cn_domain')) {
      errors.push('dns.fake-ip-filter 必须启用 blacklist 模式并包含 rule-set:cn_domain 以防国内 App 异常');
    }
    const ruleArray = body.match(/^  (?:const rawRules = \[|config\.rules = \[)\n([\s\S]*?)^  \];/m);
    const rules = [];
    const seenStaticRuleKeys = new Set();
    for (const literal of (ruleArray?.[1] || '').matchAll(/^    ("(?:\\.|[^"\\])*"),[ \t]*$/gm)) {
      try {
        const rule = JSON.parse(literal[1]);
        rules.push(rule);
        const key = ruleMatchKey(rule);
        if (key && seenStaticRuleKeys.has(key)) errors.push('覆写脚本存在重复或被遮蔽的静态路由规则：' + key);
        else if (key) seenStaticRuleKeys.add(key);
      } catch { errors.push('覆写脚本的路由规则字符串无效'); }
    }
    checkFallbackOrder(rules, opts, errors);
    return { ok: errors.length === 0, errors: [...new Set(errors)], warnings };
  }
  const sections = new Map();
  let current = '';
  for (const line of source.split(/\r?\n/)) {
    const top = line.match(/^([a-z][a-z0-9-]*):/);
    if (top) {
      current = top[1];
      if (sections.has(current)) errors.push('YAML 顶层字段重复：' + current);
      sections.set(current, []);
    } else if (current) sections.get(current).push(line);
  }
  if (!/^ipv6:[ \t]+false(?:[ \t]+#.*)?[ \t]*$/m.test(source)) errors.push('顶层 ipv6 必须显式为 false');
  const dnsFlags = (sections.get('dns') || []).filter((line) => /^  ipv6:/.test(line));
  if (dnsFlags.length !== 1 || !/^  ipv6:[ \t]+false(?:[ \t]+#.*)?[ \t]*$/.test(dnsFlags[0])) {
    errors.push('dns.ipv6 必须显式为 false');
  }
  const dnsLines = sections.get('dns') || [];
  const fakeIpModeLine = dnsLines.find((line) => /^  fake-ip-filter-mode:/.test(line));
  const fakeIpFilterLine = dnsLines.find((line) => /^  fake-ip-filter:/.test(line));
  if (!fakeIpModeLine || !/"?blacklist"?/.test(fakeIpModeLine) || !fakeIpFilterLine || !fakeIpFilterLine.includes('rule-set:cn_domain')) {
    errors.push('dns.fake-ip-filter 必须启用 blacklist 模式并包含 rule-set:cn_domain 以防国内 App 异常');
  }
  const scalar = (value) => {
    const text = value.trim();
    if (text.startsWith('"')) {
      try { return JSON.parse(text); } catch { errors.push('YAML 引号或转义无效'); }
    }
    return text.replace(/\s+#.*$/, '').trim().replace(/^'|'$/g, '');
  };
  const proxies = new Set();
  const referencedTargets = new Set();
  for (const line of sections.get('proxies') || []) {
    const match = line.match(/^  - name:\s*(.+)$/);
    if (match) {
      const name = scalar(match[1]);
      if (proxies.has(name)) errors.push('重复代理名称：' + name);
      proxies.add(name);
    }
    const dialerMatch = line.match(/^    dialer-proxy:\s*(.+)$/);
    if (dialerMatch) referencedTargets.add(scalar(dialerMatch[1]));
  }
  const groupLines = sections.get('proxy-groups') || [];
  const groups = new Set();
  for (const line of groupLines) {
    const match = line.match(/^  - name:\s*(.+)$/);
    if (match) {
      const name = scalar(match[1]);
      if (groups.has(name) || proxies.has(name)) errors.push('重复策略组名称：' + name);
      groups.add(name);
    }
    const filter = line.match(/^\s+(?:filter|exclude-filter):\s*(.+)$/);
    if (filter && GO_RE2_UNSUPPORTED_RE.test(scalar(filter[1]))) errors.push('过滤正则包含 Go RE2 不支持的零宽断言');
  }
  const builtins = new Set(['DIRECT', 'REJECT', 'REJECT-DROP', 'PASS', 'COMPATIBLE', 'GLOBAL']);
  const targets = new Set([...proxies, ...groups, ...builtins]);
  const providerKeys = (section) => new Set((sections.get(section) || []).flatMap((line) => {
    const match = line.match(/^  ([a-zA-Z0-9_-]+):/);
    return match ? [match[1]] : [];
  }));
  const rulesets = providerKeys('rule-providers');
  const proxyProviders = providerKeys('proxy-providers');
  let listKey = '';
  for (const line of groupLines) {
    const prop = line.match(/^    (proxies|use):/);
    if (prop) listKey = prop[1];
    else if (/^    \S/.test(line) || /^  - name:/.test(line)) listKey = '';
    const item = line.match(/^      - (.+)$/);
    if (item && listKey) {
      const name = scalar(item[1]);
      if (!(listKey === 'use' ? proxyProviders : targets).has(name)) errors.push('策略组引用未定义：' + name);
      else if (listKey === 'proxies') referencedTargets.add(name);
    }
  }
  const rules = [];
  const seenRuleKeys = new Set();
  for (const line of sections.get('rules') || []) {
    const match = line.match(/^  - (.+)$/);
    if (!match) continue;
    const rule = scalar(match[1]);
    rules.push(rule);
    const key = ruleMatchKey(rule);
    if (key && seenRuleKeys.has(key)) errors.push('存在重复或被前序规则遮蔽的路由规则：' + key);
    else if (key) seenRuleKeys.add(key);
    const target = ruleTargetName(rule);
    if (!targets.has(target)) errors.push('规则引用未定义目标：' + target);
    else referencedTargets.add(target);
    for (const reference of rule.matchAll(/RULE-SET,([^,)]+)/g)) {
      if (!rulesets.has(reference[1])) errors.push('规则集引用未定义：' + reference[1]);
    }
  }
  for (const groupName of groups) {
    if (!referencedTargets.has(groupName)) errors.push('存在无任何规则或策略组引用的死策略组：' + groupName);
  }
  checkFallbackOrder(rules, opts, errors);
  for (const key of ['proxy-groups', 'rules']) {
    if (!sections.has(key)) errors.push('缺少必要配置区：' + key);
  }
  return { ok: errors.length === 0, errors: [...new Set(errors)], warnings };
}

export function validateExportDraft(ctxs, opts = {}) {
  const list = normalizeCtxList(ctxs);
  const frontList = normalizeCtxList(opts.frontCtxs);
  const format = opts.format || 'all_platform_yaml';
  const isYaml = format === 'all_platform_yaml';
  const isStandalone = format === 'standalone_yaml';
  const frontBundle = buildFrontProxyList(frontList);
  const extraIps = opts.includeOpsChannel && opts.includeAllManagedIps ? (opts.extraManagedIps || []) : [];
  const effectiveLandings = isStandalone
    ? list.map((ctx) => ({ ...ctx, dialerProxy: frontList.length ? '前置代理' : '' }))
    : expandHybridLandingContexts(list, opts.landingAccessMode);
  const landingBundle = buildLandingProxyList(effectiveLandings, extraIps, frontBundle.directIps);
  const { proxies, directLandingIps = [], managedIps } = landingBundle;
  const errors = [];
  const warnings = [];

  if (isStandalone) {
    if (!list.length && !frontList.length) {
      errors.push('纯自建模式下请至少勾选 1 个前置中转节点或 1 个落地节点');
    } else if (list.length > 0 && !frontList.length && list.some((ctx) => ctx.topologyRole !== 'standalone')) {
      warnings.push('未勾选自建前置中转，落地节点将改为直连单跳模式（无中转保护）');
    }
  } else if (!list.length) {
    errors.push('请先勾选至少 1 个落地节点');
  }

  for (const fk of frontBundle.targetKeys) {
    if (fk !== ':0' && landingBundle.targetKeys.has(fk)) {
      errors.push(`检测到前置与落地选中了同一目标 (${fk})，已阻止生成以防路由死循环`);
    }
  }

  const customExclude = String(opts.customExclude || '').trim();
  if (customExclude) {
    try {
      // eslint-disable-next-line no-new
      new RegExp(customExclude, 'i');
    } catch {
      errors.push('自定义排除正则语法无效，请检查括号或转义符号');
    }
    if (isYaml && GO_RE2_UNSUPPORTED_RE.test(customExclude)) {
      errors.push('自定义排除正则包含 (?= / (?! / (?<= 等 JS 语法，Go RE2 (Mihomo/iOS) 不支持');
    }
  }
  const testUrlCheck = normalizeTestUrl(opts.testUrl);
  if (!testUrlCheck.ok) {
    errors.push(testUrlCheck.error);
  }

  const exitDomains = parseCustomDomainLines(opts.customExitDomains);
  const directDomains = parseCustomDomainLines(opts.customDirectDomains);
  const rejectDomains = parseCustomDomainLines(opts.customRejectDomains);
  const badDomains = [...exitDomains.invalid, ...directDomains.invalid, ...rejectDomains.invalid];
  if (badDomains.length) {
    errors.push(`自定义规则含非法域名：${badDomains.slice(0, 3).join(', ')}`);
  }

  if (isYaml && !String(opts.frontSubUrl || '').trim()) {
    warnings.push('前置机场订阅为空，将输出占位符（发给朋友作模板时可直接导出）');
  }
  const allSelected = [...frontList, ...list];
  if (frontList.length && list.length) {
    // 风险提示读取入站上报的 flow，客户端模板的默认值无法证明服务端已启用 Vision。
    if (frontList.some((ctx) => String(ctx.proto || 'vless').toLowerCase() === 'vless' && ctx.flow !== 'xtls-rprx-vision')) {
      warnings.push('链式前置的 VLESS 入站未声明 Vision 流控，外层连接可能暴露 TLS-in-TLS 特征。');
    }
    const serverNames = [...frontBundle.proxies, ...proxies].map((proxy) =>
      String(proxy.servername || proxy.sni || '').trim().toLowerCase().replace(/\.$/, ''));
    if (serverNames[0] && serverNames.every((name) => name === serverNames[0])) {
      warnings.push('自建前置与落地全部使用相同的 SNI。');
    }
  }
  if (allSelected.some((c) => !c.host || c.host === '198.51.100.10')) {
    warnings.push('存在未配置公网 IP 的节点');
  }
  if (allSelected.some((c) => String(c.proto || '').toLowerCase() === 'vless' && !String(c.publicKey || '').trim())) {
    warnings.push('存在未填写 Reality PublicKey 的 VLESS 节点，将输出占位符');
  }
  const exitFb = resolveExitFallback(list, isStandalone ? { ...opts, exitFallbackMode: 'none' } : opts);
  const frontReg = resolveFrontRegion(opts);
  if (!isStandalone && opts.exitFallbackMode === 'custom' && !exitFb.regions.length) {
    warnings.push('「落地出口备选」为自定义模式但未选国家，将仅保留自建落地');
  }
  if (!isStandalone && opts.frontRegionMode === 'custom' && !frontReg.regions.length) {
    warnings.push('「前置地区」为自定义模式但未选国家，将回退为全部地区');
  }
  const appResolved = resolveAppRoutes(
    opts.appRoutes,
    list,
    landingBundle,
    isStandalone ? { ...opts, exitFallbackMode: 'none' } : opts,
  );
  errors.push(...appResolved.errors);
  warnings.push(...appResolved.warnings);

  if (isStandalone && appResolved.routes.some((r) => r.targetMode === 'custom_group' && !r.landingNames.length)) {
    warnings.push('纯自建模式下不含机场备选国家，未绑定安全自建落地的 APP 组将回退至「落地出口」');
  }

  const hasNonOwnerUser = allSelected.some((c) => c.username && !/^(me|ss2022-|admin|owner)/i.test(String(c.username)));
  if (opts.includeOpsChannel && hasNonOwnerUser) {
    warnings.push('已勾选「运维通道」，若发给他人使用建议取消勾选以防泄露运维 IP');
  }

  if (opts.generatedContent !== undefined) {
    const lint = lintGeneratedExport(opts.generatedContent, format, opts);
    errors.push(...lint.errors); warnings.push(...lint.warnings);
  }
  if (isStandalone && opts.standaloneLayout === 'dual_landing' &&
      new Set(list.map((ctx) => String(ctx.host || '').toLowerCase())).size < 2) {
    warnings.push('不足两台实际落地主机，已降级为标准分流');
  }
  const allProtectedIps = Array.from(new Set([...frontBundle.directIps, ...directLandingIps, ...managedIps]));
  return {
    ok: errors.length === 0,
    errors,
    warnings,
    frontCount: frontBundle.proxies.length,
    nodeCount: proxies.length,
    ipCount: allProtectedIps.length,
    ips: allProtectedIps,
    resolvedExitRegions: exitFb.regions,
    resolvedExitMode: exitFb.mode,
    resolvedFrontLabel: isStandalone
      ? (frontBundle.proxies.length ? `纯自建前置 (${frontBundle.proxies.length})` : '直连单跳')
      : (frontBundle.proxies.length ? `自建前置(${frontBundle.proxies.length})+${frontReg.label}` : frontReg.label),
    appRouteCount: appResolved.routes.length,
    customRuleCount: exitDomains.valid.length + directDomains.valid.length + rejectDomains.valid.length + appResolved.totalRuleEntries,
  };
}

/** 推荐导出文件名（安全无特殊符号） */
export function suggestExportFilename(ctxs, format = 'all_platform_yaml', devicePreset = 'universal', frontCtxs = []) {
  const list = normalizeCtxList(ctxs);
  const fList = normalizeCtxList(frontCtxs);
  const baseList = list.length ? list : fList;
  const sanitize = (s) => String(s || '')
    .trim()
    .replace(/[^\w\u4e00-\u9fa5-]+/g, '_')
    .replace(/^_+|_+$/g, '');
  let tag = 'config';
  if (baseList.length === 1) {
    tag = sanitize(`${baseList[0].nodeName || 'node'}-${baseList[0].username || 'user'}`) || 'member';
  } else if (baseList.length > 1) {
    const names = baseList.slice(0, 2).map((c) => sanitize(c.nodeName || c.username)).filter(Boolean);
    tag = names.length ? `${names.join('_')}_${baseList.length}nodes` : `combo_${baseList.length}nodes`;
  }
  const frontPrefix = fList.length && list.length ? `${sanitize(fList[0].nodeName || 'relay')}_` : '';
  if (format === 'bettbox_js') {
    return `nodedeck-v4.6-${frontPrefix}${tag}-${devicePreset}.js`;
  }
  if (format === 'standalone_yaml') {
    return `nodedeck-standalone-${frontPrefix}${tag}.yaml`;
  }
  return `nodedeck-all-platform-${frontPrefix}${tag}.yaml`;
}

/** 1. 生成全平台单文件离线配置 (.yaml)（含前置机场订阅 + 可选直连自建前置 + 直连/链式落地） */
export function buildAllPlatformYaml(ctxs, opts = {}) {
  // 全平台单文件内建策略组固定为「前置代理」，强制对齐 dialer-proxy 杜绝 "dialer-proxy not found" 报错
  const frontBundle = buildFrontProxyList(opts.frontCtxs);
  const { proxies: frontList } = frontBundle;
  const landingMode = normalizeLandingAccessMode(opts.landingAccessMode);
  const list = expandHybridLandingContexts(ctxs, landingMode);
  const extraIps = opts.includeOpsChannel && opts.includeAllManagedIps ? (opts.extraManagedIps || []) : [];
  const landingBundle = buildLandingProxyList(list, extraIps, frontBundle.directIps);
  const { proxies: landingList, directLandingIps = [], managedIps } = landingBundle;
  const frontUrl = String(opts.frontSubUrl || '').trim() || 'REPLACE_WITH_FRONT_AIRPORT_SUB_URL';
  const includeOps = Boolean(opts.includeOpsChannel);
  // 含运维模式：显式前置中转 IP 维持 DIRECT 防自环，直连落地 IP 与其余托管 IP 均纳入 🔧 运维通道（默认仍 DIRECT，遇阻可一键切代理）
  const directOnlyIps = includeOps
    ? [...frontBundle.directIps]
    : Array.from(new Set([...frontBundle.directIps, ...directLandingIps]));
  const opsManagedIps = includeOps
    ? Array.from(new Set([...directLandingIps, ...managedIps]))
    : [...managedIps];
  const emitOpsGroup = includeOps && opsManagedIps.length > 0;
  const excludeHighMult = opts.excludeHighMult !== false;
  const customExclude = String(opts.customExclude || '').trim();
  const defaultOutboundMode = opts.defaultOutboundMode === 'airport' ? 'airport' : 'landing';
  const allowGroupAirport = Boolean(opts.allowGroupAirportSelect);
  const testUrl = normalizeTestUrl(opts.testUrl).url;
  const network = buildExportNetworkConfig(opts, directOnlyIps, opsManagedIps);

  const frontReg = resolveFrontRegion(opts);
  const exitFb = resolveExitFallback(normalizeCtxList(ctxs), opts);
  const exitDomains = parseCustomDomainLines(opts.customExitDomains).valid;
  const directDomains = parseCustomDomainLines(opts.customDirectDomains).valid;
  const rejectDomains = parseCustomDomainLines(opts.customRejectDomains).valid;
  const appResolved = resolveAppRoutes(opts.appRoutes, normalizeCtxList(ctxs), landingBundle, opts);
  const hasProcessRules = appResolved.routes.some((r) => r.processes.length > 0);

  const mediaRegion = REGION_MAP.get(inferRegionsFromCtxs(normalizeCtxList(ctxs))[0] || 'US');
  const mediaOnlyMode = opts.mediaGoogleRegionMode === 'media_only_airport';
  const mediaBothMode = opts.mediaGoogleRegionMode === 'match_landing_airport';
  const mediaEnabled = mediaOnlyMode || mediaBothMode;
  const mediaName = mediaRegion.flag + ' 机场' + mediaRegion.label;
  const mediaSpeed = '⚡ ' + mediaRegion.label + '区测速';
  const mediaStable = '🛡️ ' + mediaRegion.label + '区稳定';
  const regionalFilter = '(?i)(?:' + mediaRegion.re2 + ')';
  const regionalExclude = '(?i)(?:' + INFO_FILTER_STR + '|' + HIGH_MULT_RE2 + ')';
  const regionalGroupsYaml = mediaEnabled ? [
    '  - name: ' + JSON.stringify(mediaName), '    type: select', '    proxies:',
    '      - ' + JSON.stringify(mediaStable), '      - ' + JSON.stringify(mediaSpeed), '      - "🚀 机场直出"',
    '    use:', '      - front_airport', '    filter: ' + JSON.stringify(regionalFilter),
    '', '  - name: ' + JSON.stringify(mediaSpeed), '    type: url-test',
    '    use:', '      - front_airport', '    filter: ' + JSON.stringify(regionalFilter),
    '    exclude-filter: ' + JSON.stringify(regionalExclude),
    '    url: ' + JSON.stringify(testUrl), '    interval: 300', '    tolerance: 80', '    lazy: true',
    '', '  - name: ' + JSON.stringify(mediaStable), '    type: fallback', '    proxies:',
    '      - ' + JSON.stringify(mediaSpeed), '      - "🚀 机场直出"',
    '    url: ' + JSON.stringify(testUrl), '    interval: ' + EXPORT_FALLBACK_INTERVAL_SEC,
    '    timeout: ' + EXPORT_FALLBACK_TIMEOUT_MS, '    lazy: true',
  ].join('\n') + '\n' : '';
  const mediaPreferred = mediaEnabled ? '      - ' + JSON.stringify(mediaName) + '\n' : '';
  const googleMediaPreferred = mediaBothMode ? '      - ' + JSON.stringify(mediaName) + '\n' : '';
  const groupAirportUseYaml = allowGroupAirport ? '\n    use:\n      - front_airport' : '';
  const excludeParts = [];
  if (excludeHighMult) excludeParts.push(HIGH_MULT_RE2);
  if (customExclude) excludeParts.push(customExclude);
  const excludeFilter = excludeParts.length ? `(?i)(?:${excludeParts.join('|')})` : '';
  const frontFilterLine = frontReg.re2 ? `\n    filter: ${JSON.stringify(frontReg.re2)}` : '';
  const excludeFilterLine = excludeFilter ? `\n    exclude-filter: ${JSON.stringify(excludeFilter)}` : '';

  const allProxies = [...frontList, ...landingList];
  const proxiesYaml = allProxies.map((obj) => renderProxyYamlBlock(obj, '  ')).join('\n\n');
  const frontDirectNamesYaml = frontList.length
    ? `${frontList.map((obj) => `      - ${JSON.stringify(obj.name)}`).join('\n')}\n`
    : '';
  const directLandingNames = landingList.filter((obj) => !obj['dialer-proxy']).map((obj) => obj.name);
  const hasDirectFallback = directLandingNames.length >= 2;
  const directFallbackGroupYaml = hasDirectFallback
    ? [
      '',
      '  - name: "🛡️ 家宽自动切换"',
      '    type: fallback',
      '    proxies:',
      ...directLandingNames.map((n) => `      - ${JSON.stringify(n)}`),
      `    url: ${JSON.stringify(testUrl)}`,
      `    interval: ${EXPORT_FALLBACK_INTERVAL_SEC}`,
      `    timeout: ${EXPORT_FALLBACK_TIMEOUT_MS}`,
      '    lazy: true',
      '',
    ].join('\n')
    : '';
  const exitNamesList = hasDirectFallback
    ? ['🛡️ 家宽自动切换', ...landingList.map((obj) => obj.name)]
    : landingList.map((obj) => obj.name);
  const exitNamesYaml = exitNamesList.map((name) => `      - ${JSON.stringify(name)}`).join('\n');
  const exitUseYaml = exitFb.re2
    ? `\n    use:\n      - front_airport\n    filter: ${JSON.stringify(exitFb.re2)}`
    : '';
  const generalProxiesYaml = defaultOutboundMode === 'airport'
    ? '      - "🚀 机场直出"\n      - "落地出口"\n      - "前置代理"\n      - DIRECT'
    : '      - "落地出口"\n      - "🚀 机场直出"\n      - "前置代理"\n      - DIRECT';

  const appGroupsYaml = appResolved.routes
    .filter((r) => r.targetMode === 'custom_group')
    .map((r) => {
      const pList = r.landingNames.length
        ? r.landingNames
        : (!r.fallbackRe2 ? ['落地出口'] : []);
      const lines = [
        `  - name: ${JSON.stringify(r.groupName)}`,
        '    type: select',
      ];
      if (pList.length) {
        lines.push('    proxies:');
        pList.forEach((n) => lines.push(`      - ${JSON.stringify(n)}`));
      }
      if (r.fallbackRe2) {
        lines.push(
          '    use:',
          '      - front_airport',
          `    filter: ${JSON.stringify(r.fallbackRe2)}`,
        );
      }
      return `\n${lines.join('\n')}`;
    })
    .join('\n');

  const appRuleItems = [];
  for (const r of appResolved.routes) {
    r.processes.forEach((p) => appRuleItems.push(`PROCESS-NAME,${p},${r.groupTarget}`));
    r.keywords.forEach((k) => appRuleItems.push(`DOMAIN-KEYWORD,${k},${r.groupTarget}`));
    r.domains.forEach((d) => appRuleItems.push(`DOMAIN-SUFFIX,${d},${r.groupTarget}`));
    if (r.ruleSet) appRuleItems.push(`RULE-SET,${r.ruleSet.key},${r.groupTarget}`);
    if (r.ipRuleSet) appRuleItems.push(`RULE-SET,${r.ipRuleSet.key},${r.groupTarget},no-resolve`);
  }

  const customRuleItems = [
    ...rejectDomains.map((d) => `DOMAIN-SUFFIX,${d},REJECT`),
    ...directDomains.map((d) => `DOMAIN-SUFFIX,${d},DIRECT`),
    ...exitDomains.map((d) => `DOMAIN-SUFFIX,${d},落地出口`),
  ];

  const opsGroupYaml = emitOpsGroup
    ? `
  - name: "🔧 运维通道"
    type: select
    proxies:
      - DIRECT
      - "前置代理"
`
    : '';

  const opsTarget = emitOpsGroup ? '🔧 运维通道' : '前置代理';
  const finalRules = dedupeRulesByMatcher([
    ...directOnlyIps.map((ip) => `IP-CIDR,${ip}/32,DIRECT,no-resolve`),
    ...opsManagedIps.map((ip) => `IP-CIDR,${ip}/32,${opsTarget},no-resolve`),
    'RULE-SET,private_domain,DIRECT',
    'RULE-SET,private_ip,DIRECT,no-resolve',
    ...customRuleItems,
    ...COMPATIBILITY_RULES,
    EXPORT_QUIC_BLOCK_RULE,
    ...appRuleItems,
    ...sharedServiceRules(),
    ...EXPORT_AI_RULE_PROVIDERS.map(([key]) => `RULE-SET,${key},🤖 AI 服务`),
    'DOMAIN-SUFFIX,googlevideo.com,🎬 YouTube & 流媒体',
    'DOMAIN-SUFFIX,youtube.com,🎬 YouTube & 流媒体',
    'DOMAIN-SUFFIX,youtu.be,🎬 YouTube & 流媒体',
    'DOMAIN-SUFFIX,ytimg.com,🎬 YouTube & 流媒体',
    'DOMAIN-SUFFIX,ggpht.com,🎬 YouTube & 流媒体',
    'RULE-SET,youtube_domain,🎬 YouTube & 流媒体',
    'RULE-SET,netflix_domain,🎬 YouTube & 流媒体',
    'RULE-SET,google_domain,🔍 Google 服务',
    'RULE-SET,github_domain,💻 GitHub & 开发',
    'RULE-SET,telegram_domain,💬 Telegram & 社交',
    'RULE-SET,telegram_ip,💬 Telegram & 社交,no-resolve',
    ...buildTailRules(opts),
  ]);
  const emitSocialGroup = finalRules.some((r) => ruleTargetName(r) === '💬 Telegram & 社交');
  const socialGroupYaml = emitSocialGroup
    ? `
  - name: "💬 Telegram & 社交"
    type: select
    proxies:
${generalProxiesYaml}${groupAirportUseYaml}
`
    : '';

  const rp = (key, subPath, behavior = 'domain') => [
    `  ${key}:`,
    '    type: http',
    `    behavior: ${behavior}`,
    '    format: mrs',
    `    url: "${resolveMrsMirror(opts)}/${subPath}"`,
    `    path: ./ruleset/${key}.mrs`,
    '    interval: 86400',
  ].join('\n');

  const summaryNames = landingList.map((p) => p.name).join(' / ') || '未选择落地';
  const frontSummaryLine = frontList.length ? `\n# 直连前置：${frontList.map((p) => p.name).join(' / ')}` : '';

  return `# ============================================================================
# NodeDeck 全平台离线单文件配置（Win10/11 · iOS 蓝猫 Clash / Stash · 鸿蒙 4/7 通用）${frontSummaryLine}
# 包含落地：${summaryNames}
# 生成方式：纯本机离线生成（零云端托管 · 内置 50MB iOS 防崩护栏 · 7 大体检站锁落地）
# ============================================================================

mode: rule
allow-lan: false
log-level: error
unified-delay: true
tcp-concurrent: true
find-process-mode: ${hasProcessRules ? 'strict' : 'off'}
keep-alive-interval: 30
keep-alive-idle: 15
geodata-mode: false
geodata-loader: memconservative

profile:
  store-selected: true
  store-fake-ip: true

proxies:
${proxiesYaml}

proxy-providers:
  front_airport:
    type: http
    url: ${JSON.stringify(frontUrl)}
    path: ./proxies/front_airport.yaml
    interval: 86400
    proxy: DIRECT
    header:
      User-Agent:
        - "clash.meta/v1.19.34"
    exclude-filter: ${JSON.stringify("(?i)(?:" + INFO_FILTER_STR + ")")}
    override:
      ip-version: ipv4-prefer
    health-check:
      enable: true
      url: ${JSON.stringify(testUrl)}
      interval: 600
      lazy: true

proxy-groups:
${regionalGroupsYaml}  - name: "前置代理"
    type: select
    proxies:
${frontDirectNamesYaml}      - "🛡️ 前置稳定"
      - "⚡ 前置测速"
    use:
      - front_airport

  - name: "🛡️ 前置稳定"
    type: fallback
    url: ${JSON.stringify(testUrl)}
    interval: ${EXPORT_FALLBACK_INTERVAL_SEC}
    timeout: ${EXPORT_FALLBACK_TIMEOUT_MS}
    lazy: true
    use:
      - front_airport${frontFilterLine}${excludeFilterLine}

  - name: "⚡ 前置测速"
    type: url-test
    url: ${JSON.stringify(testUrl)}
    interval: 300
    tolerance: 80
    lazy: true
    use:
      - front_airport${frontFilterLine}${excludeFilterLine}

${directFallbackGroupYaml}  - name: "落地出口"
    type: select
    proxies:
${exitNamesYaml}${exitUseYaml}
${opsGroupYaml}${appGroupsYaml ? `${appGroupsYaml}\n` : ''}
  - name: "🤖 AI 服务"
    type: select
    proxies:
      - "落地出口"
      - "🚀 机场直出"
      - "前置代理"${groupAirportUseYaml}

  - name: "🔍 Google 服务"
    type: select
    proxies:
${googleMediaPreferred}      - "落地出口"
      - "🚀 机场直出"
      - "前置代理"${groupAirportUseYaml}

  - name: "🎬 YouTube & 流媒体"
    type: select
    proxies:
${mediaPreferred}${generalProxiesYaml}${groupAirportUseYaml}
${socialGroupYaml}
  - name: "💻 GitHub & 开发"
    type: select
    proxies:
${generalProxiesYaml}${groupAirportUseYaml}

  - name: "🚀 机场直出"
    type: select
    proxies:
      - "🛡️ 前置稳定"
      - "⚡ 前置测速"
      - "落地出口"
      - DIRECT
    use:
      - front_airport

  - name: "🐟 漏网之鱼"
    type: select
    proxies:
${generalProxiesYaml}${groupAirportUseYaml}

rule-providers:
${(() => {
    const builtinProviderKeys = new Set([
      'private_domain', 'private_ip', ...EXPORT_AI_RULE_PROVIDERS.map(([k]) => k),
      'google_domain', 'youtube_domain', 'netflix_domain', 'github_domain',
      'telegram_domain', 'telegram_ip', 'apple_domain', 'microsoft_domain',
      'proxy_domain', 'cn_domain', 'cn_ip',
    ]);
    return [
      rp('private_domain', 'geosite/private.mrs', 'domain'),
      rp('private_ip', 'geoip/private.mrs', 'ipcidr'),
      ...EXPORT_AI_RULE_PROVIDERS.map(([key, subPath]) => rp(key, subPath, 'domain')),
      rp('google_domain', 'geosite/google.mrs', 'domain'),
      rp('youtube_domain', 'geosite/youtube.mrs', 'domain'),
      rp('netflix_domain', 'geosite/netflix.mrs', 'domain'),
      rp('github_domain', 'geosite/github.mrs', 'domain'),
      rp('telegram_domain', 'geosite/telegram.mrs', 'domain'),
      rp('telegram_ip', 'geoip/telegram.mrs', 'ipcidr'),
      rp('apple_domain', 'geosite/apple.mrs', 'domain'),
      rp('microsoft_domain', 'geosite/microsoft.mrs', 'domain'),
      rp('proxy_domain', 'geosite/geolocation-!cn.mrs', 'domain'),
      rp('cn_domain', 'geosite/cn.mrs', 'domain'),
      rp('cn_ip', 'geoip/cn.mrs', 'ipcidr'),
      ...appResolved.ruleProviders
        .filter((p) => !builtinProviderKeys.has(p.key))
        .map((p) => rp(p.key, p.path, p.behavior || 'domain')),
    ].join('\n');
  })()}

rules:
${yamlRules(finalRules)}
${renderNetworkYaml(network)}
`;
}

/** 1.5 生成纯自建无订阅独立配置 (.yaml)（零机场依赖，直连前置 + 链式落地直接导入 Bettbox / Mihomo） */
export function buildStandaloneYaml(ctxs, opts = {}) {
  const { proxies: frontList, directIps: frontDirectIps } = buildFrontProxyList(opts.frontCtxs);
  const list = normalizeCtxList(ctxs).map((ctx) => ({ ...ctx, dialerProxy: frontList.length ? '前置代理' : '', _directLanding: !frontList.length }));
  const extraIps = opts.includeOpsChannel && opts.includeAllManagedIps ? opts.extraManagedIps || [] : [];
  const bundle = buildLandingProxyList(list, extraIps, frontDirectIps);
  const { proxies: landingList, directLandingIps = [], managedIps } = bundle;
  const requestedLayout = opts.standaloneLayout || 'standard';
  const seenLandingHosts = new Set();
  const distinctLandings = landingList.filter((node) => {
    const host = String(node.server).toLowerCase();
    if (seenLandingHosts.has(host)) return false;
    seenLandingHosts.add(host);
    return true;
  });
  const dual = requestedLayout === 'dual_landing' && distinctLandings.length >= 2;
  const minimal = requestedLayout === 'minimal';
  const wantOps = Boolean(opts.includeOpsChannel);
  const directOnlyIps = wantOps
    ? [...frontDirectIps]
    : Array.from(new Set([...frontDirectIps, ...directLandingIps]));
  const opsManagedIps = wantOps
    ? Array.from(new Set([...directLandingIps, ...managedIps]))
    : [...managedIps];
  const emitOpsGroup = wantOps && opsManagedIps.length > 0;
  const allNames = landingList.map((node) => node.name);
  const testUrl = normalizeTestUrl(opts.testUrl).url;
  const groups = [];
  const select = (name, proxies) => groups.push({ name, type: 'select', proxies });
  const frontNames = frontList.map((node) => node.name);
  const hasFront = frontNames.length > 0;
  if (hasFront) {
    if (frontNames.length >= 2) {
      groups.push({ name: '🛡️ 自建前置自动切换', type: 'fallback', proxies: frontNames, url: testUrl, interval: EXPORT_FALLBACK_INTERVAL_SEC, timeout: EXPORT_FALLBACK_TIMEOUT_MS, lazy: true });
    }
    select('前置代理', [...(frontNames.length >= 2 ? ['🛡️ 自建前置自动切换'] : []), ...frontNames]);
  }
  const hasDirectFallback = !hasFront && !dual && distinctLandings.length >= 2;
  if (hasDirectFallback) {
    groups.push({ name: '🛡️ 家宽自动切换', type: 'fallback', proxies: allNames, url: testUrl, interval: EXPORT_FALLBACK_INTERVAL_SEC, timeout: EXPORT_FALLBACK_TIMEOUT_MS, lazy: true });
  }
  select(
    '落地出口',
    dual
      ? [distinctLandings[0].name, ...allNames.filter((name) => name !== distinctLandings[0].name)]
      : hasDirectFallback
        ? ['🛡️ 家宽自动切换', ...allNames]
        : allNames.length ? allNames : [hasFront ? '前置代理' : 'DIRECT'],
  );
  if (!minimal) {
    if (hasFront) {
      select('🤖 AI 服务', ['落地出口', '前置代理']);
      select('🔍 Google 服务', ['落地出口', '前置代理']);
      select('🌐 日常代理', dual ? [distinctLandings[1].name, '落地出口', '前置代理'] : ['落地出口', '前置代理', 'DIRECT']);
      select('🐟 漏网之鱼', ['🌐 日常代理', '落地出口', '前置代理']);
    } else {
      select('🤖 AI 服务', ['落地出口', 'DIRECT']);
      select('🔍 Google 服务', ['落地出口', 'DIRECT']);
      select('🌐 日常代理', dual ? [distinctLandings[1].name, '落地出口', 'DIRECT'] : ['落地出口', 'DIRECT']);
      select('🐟 漏网之鱼', ['🌐 日常代理', '落地出口', 'DIRECT']);
    }
  }
  if (emitOpsGroup) {
    select('🔧 运维通道', hasFront ? ['DIRECT', '前置代理'] : ['DIRECT', '落地出口']);
  }
  const app = resolveAppRoutes(opts.appRoutes, list, bundle, { ...opts, exitFallbackMode: 'none' });
  if (!minimal) {
    for (const route of app.routes.filter((route) => route.targetMode === 'custom_group')) {
      select(route.groupName, route.landingNames.length ? route.landingNames : ['落地出口']);
    }
  }
  const providers = [
    ['private_domain', 'geosite/private.mrs'], ['private_ip', 'geoip/private.mrs', 'ipcidr'],
    ...EXPORT_AI_RULE_PROVIDERS,
    ['apple_domain', 'geosite/apple.mrs'], ['microsoft_domain', 'geosite/microsoft.mrs'],
    ['proxy_domain', 'geosite/geolocation-!cn.mrs'], ['cn_domain', 'geosite/cn.mrs'], ['cn_ip', 'geoip/cn.mrs', 'ipcidr'],
  ];
  if (!minimal) {
    providers.push(
      ['google_domain', 'geosite/google.mrs'], ['youtube_domain', 'geosite/youtube.mrs'],
      ['github_domain', 'geosite/github.mrs'], ['telegram_domain', 'geosite/telegram.mrs'],
      ['telegram_ip', 'geoip/telegram.mrs', 'ipcidr'],
    );
  }
  const seenProviderKeys = new Set(providers.map(([k]) => k));
  providers.push(
    ...app.ruleProviders
      .filter((provider) => !seenProviderKeys.has(provider.key))
      .map((provider) => [provider.key, provider.path, provider.behavior || 'domain']),
  );
  const aiTarget = minimal ? '落地出口' : '🤖 AI 服务';
  const generalTarget = minimal ? '落地出口' : '🌐 日常代理';
  const managedIpTarget = emitOpsGroup
    ? '🔧 运维通道'
    : (hasFront ? '前置代理' : 'DIRECT');
  const appRuleItems = [];
  for (const route of app.routes) {
    const target = minimal && route.targetMode === 'custom_group' ? '落地出口' :
      route.groupTarget === '🚀 机场直出' ? generalTarget : route.groupTarget;
    appRuleItems.push(...route.processes.map((name) => 'PROCESS-NAME,' + name + ',' + target));
    appRuleItems.push(...route.keywords.map((keyword) => 'DOMAIN-KEYWORD,' + keyword + ',' + target));
    appRuleItems.push(...route.domains.map((domain) => 'DOMAIN-SUFFIX,' + domain + ',' + target));
    if (route.ruleSet) appRuleItems.push('RULE-SET,' + route.ruleSet.key + ',' + target);
    if (route.ipRuleSet) appRuleItems.push('RULE-SET,' + route.ipRuleSet.key + ',' + target + ',no-resolve');
  }
  const rules = [
    ...directOnlyIps.map((ip) => 'IP-CIDR,' + ip + '/32,DIRECT,no-resolve'),
    ...opsManagedIps.map((ip) => 'IP-CIDR,' + ip + '/32,' + managedIpTarget + ',no-resolve'),
    'RULE-SET,private_domain,DIRECT', 'RULE-SET,private_ip,DIRECT,no-resolve',
    ...parseCustomDomainLines(opts.customRejectDomains).valid.map((domain) => 'DOMAIN-SUFFIX,' + domain + ',REJECT'),
    ...parseCustomDomainLines(opts.customDirectDomains).valid.map((domain) => 'DOMAIN-SUFFIX,' + domain + ',DIRECT'),
    ...parseCustomDomainLines(opts.customExitDomains).valid.map((domain) => 'DOMAIN-SUFFIX,' + domain + ',落地出口'),
    ...COMPATIBILITY_RULES,
    EXPORT_QUIC_BLOCK_RULE,
    ...appRuleItems,
    ...sharedServiceRules('落地出口', aiTarget),
    ...EXPORT_AI_RULE_PROVIDERS.map(([key]) => 'RULE-SET,' + key + ',' + aiTarget),
  ];
  if (!minimal) {
    rules.push(
      'RULE-SET,google_domain,🔍 Google 服务',
      'RULE-SET,youtube_domain,' + generalTarget, 'RULE-SET,github_domain,' + generalTarget,
      'RULE-SET,telegram_domain,' + generalTarget, 'RULE-SET,telegram_ip,' + generalTarget + ',no-resolve',
    );
  }
  rules.push(...buildTailRules(opts, generalTarget, minimal ? '落地出口' : '🐟 漏网之鱼'));
  const finalRules = dedupeRulesByMatcher(rules);
  const groupYaml = groups.map((group) => {
    const lines = ['  - name: ' + JSON.stringify(group.name), '    type: ' + group.type,
      '    proxies:', ...group.proxies.map((name) => '      - ' + JSON.stringify(name))];
    if (group.url) {
      lines.push('    url: ' + JSON.stringify(group.url), '    interval: ' + (group.interval || EXPORT_FALLBACK_INTERVAL_SEC));
      if (group.timeout) lines.push('    timeout: ' + group.timeout);
      lines.push('    lazy: true');
    }
    return lines.join('\n');
  }).join('\n\n');
  const providerYaml = providers.map(([key, subPath, behavior = 'domain']) =>
    '  ' + key + ':\n    type: http\n    behavior: ' + behavior + '\n    format: mrs\n    url: ' +
    JSON.stringify(resolveMrsMirror(opts) + '/' + subPath) + '\n    path: ./ruleset/' + key + '.mrs\n    interval: 86400').join('\n');
  const network = buildExportNetworkConfig(opts, directOnlyIps, opsManagedIps);
  const warning = requestedLayout === 'dual_landing' && !dual ? '\n# 提示：不足两台落地，已降级为标准分流。' : '';
  return '# NodeDeck 纯自建配置 · ' + requestedLayout + warning + '\n' +
    'mode: rule\nallow-lan: false\nlog-level: warning\nunified-delay: true\ntcp-concurrent: true\n' +
    'find-process-mode: ' + (app.routes.some((route) => route.processes.length) ? 'strict' : 'off') + '\n' +
    'keep-alive-interval: 30\nkeep-alive-idle: 15\ngeodata-mode: false\ngeodata-loader: memconservative\n' +
    'profile:\n  store-selected: true\n  store-fake-ip: true\n\nproxies:\n' +
    [...frontList, ...landingList].map((node) => renderProxyYamlBlock(node, '  ')).join('\n\n') +
    '\n\nproxy-groups:\n' + groupYaml + '\n\nrule-providers:\n' + providerYaml +
    '\n\nrules:\n' + yamlRules(finalRules) +
    '\n' + renderNetworkYaml(network) + '\n';
}


/** 2. 生成 Bettbox / Clash Verge Rev 万能通用覆写脚本 v4.6 (.js)（支持自建直连前置 + 直连/链式多落地组合 + 防套娃） */
export function buildBettboxUniversalJs(ctxs, opts = {}) {
  const frontBundle = buildFrontProxyList(opts.frontCtxs);
  const { proxies: frontList } = frontBundle;
  const landingMode = normalizeLandingAccessMode(opts.landingAccessMode);
  const baseList = normalizeCtxList(ctxs);
  const list = expandHybridLandingContexts(baseList, landingMode);
  const extraIps = opts.includeOpsChannel && opts.includeAllManagedIps ? (opts.extraManagedIps || []) : [];
  const landingBundle = buildLandingProxyList(list, extraIps, frontBundle.directIps);
  const { proxies: landingList, directLandingIps = [], managedIps } = landingBundle;
  const devicePreset = opts.devicePreset || 'universal';
  const includeOps = Boolean(opts.includeOpsChannel);
  const directOnlyIps = includeOps
    ? [...frontBundle.directIps]
    : Array.from(new Set([...frontBundle.directIps, ...directLandingIps]));
  const opsManagedIps = includeOps
    ? Array.from(new Set([...directLandingIps, ...managedIps]))
    : [...managedIps];
  const emitOpsGroup = includeOps && opsManagedIps.length > 0;
  const excludeHighMult = opts.excludeHighMult !== false;
  const customExclude = String(opts.customExclude || '').trim();
  const defaultOutboundMode = opts.defaultOutboundMode === 'airport' ? 'airport' : 'landing';
  const allowGroupAirport = Boolean(opts.allowGroupAirportSelect);
  const testUrl = normalizeTestUrl(opts.testUrl).url;
  const network = buildExportNetworkConfig(opts, directOnlyIps, opsManagedIps);

  const frontReg = resolveFrontRegion(opts);
  const exitFb = resolveExitFallback(baseList, opts);
  const exitDomains = parseCustomDomainLines(opts.customExitDomains).valid;
  const directDomains = parseCustomDomainLines(opts.customDirectDomains).valid;
  const rejectDomains = parseCustomDomainLines(opts.customRejectDomains).valid;
  const appResolved = resolveAppRoutes(opts.appRoutes, baseList, landingBundle, opts);
  const appRoutesPayload = appResolved.routes.map((r) => ({
    groupName: r.groupName,
    targetMode: r.targetMode,
    groupTarget: r.groupTarget,
    landingNames: r.landingNames,
    fallbackPattern: r.fallbackRawPattern,
    fallbackIncludesUS: r.fallbackIncludesUS,
    ruleSetKey: r.ruleSet ? r.ruleSet.key : '',
    ruleSetPath: r.ruleSet ? r.ruleSet.path : '',
    ipRuleSetKey: r.ipRuleSet ? r.ipRuleSet.key : '',
    ipRuleSetPath: r.ipRuleSet ? r.ipRuleSet.path : '',
    domains: r.domains,
    keywords: r.keywords,
    processes: r.processes,
  }));

  const presetLabel = devicePreset === 'harmony'
    ? '鸿蒙 4/7 + Windows 专优'
    : devicePreset === 'vivo_win'
      ? 'vivo + Windows 双端'
      : '全平台通用 (Win10/11 · 鸿蒙 4/7 · 安卓)';

  const summaryNames = landingList.map((p) => p.name).join(' / ') || '未选择落地';
  const frontSummaryLine = frontList.length ? `\n// 直连前置：${frontList.map((p) => p.name).join(' / ')}` : '';
  const opsGroupSnippet = emitOpsGroup
    ? `    {\n      name: OPS_GROUP,\n      type: "select",\n      proxies: ["DIRECT", FRONT_GROUP],\n    },\n`
    : '';
  const opsRuleLine = emitOpsGroup
    ? `    ...(MEMBER_CONFIG.directFrontIps || []).filter(Boolean).map((ip) => "IP-CIDR," + ip + "/32,DIRECT,no-resolve"),\n    ...MEMBER_CONFIG.managedServerIps.filter(Boolean).map((ip) => "IP-CIDR," + ip + "/32," + OPS_GROUP + ",no-resolve"),`
    : `    ...(MEMBER_CONFIG.directFrontIps || []).filter(Boolean).map((ip) => "IP-CIDR," + ip + "/32,DIRECT,no-resolve"),\n    ...MEMBER_CONFIG.managedServerIps.filter(Boolean).map((ip) => "IP-CIDR," + ip + "/32," + FRONT_GROUP + ",no-resolve"),`;

  return `// ============================================================================
// NodeDeck 万能通用覆写脚本（Bettbox / Clash Verge Rev / FlClash）${frontSummaryLine}
// 包含落地：${summaryNames}
// 预设：${presetLabel} ｜ 落地备选：${exitFb.regions.length ? exitFb.regions.join('+') : '仅自建落地'} ｜ 前置优选：${frontReg.label}${appRoutesPayload.length ? ` ｜ 专属 APP 分流：${appRoutesPayload.length} 组` : ''}
// 版本：v4.6-DIY（自建前置与机场平级防套娃 · APP 防风控分流 · 精准倍率识别 · 防崩防污染）
// ============================================================================

const MEMBER_CONFIG = {
  compatibilityRules: ${JSON.stringify(COMPATIBILITY_RULES)},
  serviceRules: ${JSON.stringify(sharedServiceRules())},
  landingAccessMode: ${JSON.stringify(landingMode)},
  allowGroupAirportSelect: ${JSON.stringify(allowGroupAirport)},
  mediaGoogleRegionMode: ${JSON.stringify(opts.mediaGoogleRegionMode || "default")},
  mediaRegion: ${JSON.stringify(REGION_MAP.get(inferRegionsFromCtxs(baseList)[0] || "US"))},
  directFrontIps: ${JSON.stringify(directOnlyIps, null, 4)},
  managedServerIps: ${JSON.stringify(opsManagedIps, null, 4)},
  frontNodes: ${JSON.stringify(frontList, null, 4)},
  landingNodes: ${JSON.stringify(landingList, null, 4)},
  defaultOutboundMode: ${JSON.stringify(defaultOutboundMode)},
  excludeHighMult: ${JSON.stringify(excludeHighMult)},
  frontRegionPattern: ${JSON.stringify(frontReg.rawPattern)},
  exitFallbackMode: ${JSON.stringify(exitFb.mode)},
  exitFallbackPattern: ${JSON.stringify(exitFb.rawPattern)},
  exitFallbackIncludesUS: ${JSON.stringify(exitFb.regions.includes('US'))},
  customExcludePattern: ${JSON.stringify(customExclude)},
  testUrl: ${JSON.stringify(testUrl)},
  customRejectDomains: ${JSON.stringify(rejectDomains)},
  customDirectDomains: ${JSON.stringify(directDomains)},
  customExitDomains: ${JSON.stringify(exitDomains)},
  appRoutes: ${JSON.stringify(appRoutesPayload, null, 2)},
  mrsMirror: "${resolveMrsMirror(opts)}",
};

function main(config) {
  const FRONT_GROUP = "前置代理";
  const FRONT_SPEED = "⚡ 前置测速";
  const FRONT_STABLE = "🛡️ 前置稳定";
  const RESIDENTIAL_FALLBACK = "🛡️ 家宽自动切换";
  const EXIT_GROUP = "落地出口";
  const OPS_GROUP = "🔧 运维通道";
  const AIRPORT_GROUP = "🚀 机场直出";
  const AI_GROUP = "🤖 AI 服务";
  const GOOGLE_GROUP = "🔍 Google 服务";
  const MEDIA_GROUP = "🎬 YouTube & 流媒体";
  const SOCIAL_GROUP = "💬 Telegram & 社交";
  const DEV_GROUP = "💻 GitHub & 开发";
  const FALLBACK_GROUP = "🐟 漏网之鱼";

  const customAppRouteList = Array.isArray(MEMBER_CONFIG.appRoutes) ? MEMBER_CONFIG.appRoutes : [];
  const RESERVED_NAMES = new Set([
    FRONT_GROUP, FRONT_SPEED, FRONT_STABLE, RESIDENTIAL_FALLBACK, EXIT_GROUP, OPS_GROUP,
    AIRPORT_GROUP, AI_GROUP, GOOGLE_GROUP, MEDIA_GROUP,
    SOCIAL_GROUP, DEV_GROUP, FALLBACK_GROUP,
    MEMBER_CONFIG.mediaRegion.flag + " 机场" + MEMBER_CONFIG.mediaRegion.label,
    "⚡ " + MEMBER_CONFIG.mediaRegion.label + "区测速", "🛡️ " + MEMBER_CONFIG.mediaRegion.label + "区稳定",
    ...customAppRouteList.filter((r) => r && r.targetMode === "custom_group" && r.groupName).map((r) => r.groupName),
    "DIRECT", "REJECT", "REJECT-DROP", "PASS", "COMPATIBLE", "GLOBAL",
  ]);

  const INFO_FILTER_STR = ${JSON.stringify(INFO_FILTER_STR)};
  const INFO_RE = new RegExp(INFO_FILTER_STR, "i");
  const HIGH_MULT_FILTER_STR = ${JSON.stringify(HIGH_MULT_RE2)};
  let frontRegionRe = null;
  if (MEMBER_CONFIG.frontRegionPattern) {
    try { frontRegionRe = new RegExp(MEMBER_CONFIG.frontRegionPattern, "i"); } catch (_) { frontRegionRe = null; }
  }
  let exitFallbackRe = null;
  if (MEMBER_CONFIG.exitFallbackMode !== "none" && MEMBER_CONFIG.exitFallbackPattern) {
    try { exitFallbackRe = new RegExp(MEMBER_CONFIG.exitFallbackPattern, "i"); } catch (_) { exitFallbackRe = null; }
  }
  let customExcludeRe = null;
  if (MEMBER_CONFIG.customExcludePattern) {
    try { customExcludeRe = new RegExp(MEMBER_CONFIG.customExcludePattern, "i"); } catch (_) { customExcludeRe = null; }
  }

  function isExitFallbackNode(name) {
    if (MEMBER_CONFIG.exitFallbackMode === "none") return false;
    const text = String(name || "");
    if (exitFallbackRe && exitFallbackRe.test(text)) return true;
    if (MEMBER_CONFIG.exitFallbackIncludesUS) {
      return /America/i.test(text) && !/South\\s*America|Latin\\s*America/i.test(text);
    }
    return false;
  }

  const highRate = new RegExp(HIGH_MULT_FILTER_STR, "i");

  const isIpLiteral = (host) => /^\\d{1,3}(?:\\.\\d{1,3}){3}$/.test(String(host || "").trim()) || String(host || "").includes(":");
  // Mihomo v1.19.27+ 原生支持 salamander 与 gecko 两种 Hysteria2 混淆，仅拦截未知非法 obfs
  const isBrokenHy2 = (p) => String(p && p.type || "").toLowerCase() === "hysteria2" && Boolean(p && p.obfs) && !["salamander", "gecko"].includes(String(p.obfs).toLowerCase());
  const isCfWs = (p) => String(p && p.network || "").toLowerCase() === "ws" && (/(?:^|\\.)cf[a-z0-9-]*\\./i.test(String(p && p.server || "")) || /cloudflare|workers\\.dev|pages\\.dev/i.test(String(p && p.server || "")));
  const isDedicatedLine = (p) => /专线|家宽|IEPL|IPLC|BGP|专属/i.test(String(p && p.name || ""));
  const isUdpProto = (p) => /^(hysteria|hysteria2|tuic|wireguard|quic)/i.test(String(p && p.type || ""));
  const sortFrontPriority = (arr) =>
    [...arr].sort((a, b) => {
      const score = (x) => (isBrokenHy2(x) ? 100 : 0) + (isCfWs(x) ? 40 : 0) + (isDedicatedLine(x) ? 0 : 10) + (isUdpProto(x) ? 2 : 0);
      return score(a) - score(b);
    });
  const unique = (arr) => Array.from(new Set(arr.filter(Boolean)));

  delete config.hosts;
  delete config["sub-rules"];
  config["geodata-mode"] = false;
  config.ipv6 = ${network.ipv6};
  config.profile = {
    ...(config.profile && typeof config.profile === "object" ? config.profile : {}),
    "store-selected": true,
    "store-fake-ip": true,
  };

  const injectedFronts = (Array.isArray(MEMBER_CONFIG.frontNodes) ? MEMBER_CONFIG.frontNodes : []).map((n) => {
    const clean = { ...n };
    delete clean["dialer-proxy"];
    delete clean.dialerProxy;
    return clean;
  });
  const frontNodeNames = injectedFronts.map((n) => n.name);
  const managedLandingNames = new Set([...frontNodeNames, ...MEMBER_CONFIG.landingNodes.map((n) => n.name)]);
  const managedLandingTargets = new Set([
    ...injectedFronts.map((n) => \`\${String(n.server || "").toLowerCase()}:\${Number(n.port || 0)}\`),
    ...MEMBER_CONFIG.landingNodes.map((n) => \`\${String(n.server || "").toLowerCase()}:\${Number(n.port || 0)}\`),
  ]);
  const rawProxies = Array.isArray(config.proxies) ? config.proxies : [];
  const extraChainedNodes = [];
  const airportProxies = [];
  const seenNames = new Set(managedLandingNames);

  const safeUniqueName = (rawName) => {
    let base = String(rawName || "").trim();
    if (RESERVED_NAMES.has(base)) base = "[机场] " + base;
    let candidate = base;
    let idx = 2;
    while (seenNames.has(candidate) || RESERVED_NAMES.has(candidate)) candidate = \`\${base} (\${idx++})\`;
    seenNames.add(candidate);
    return candidate;
  };

  for (const p of rawProxies) {
    if (!p || !p.name) continue;
    const rawName = String(p.name).trim();
    const targetKey = \`\${String(p.server || "").toLowerCase()}:\${Number(p.port || 0)}\`;
    if (managedLandingNames.has(rawName) || managedLandingTargets.has(targetKey)) continue;
    if (INFO_RE.test(rawName)) continue;
    const cleanName = safeUniqueName(rawName);
    if (p["dialer-proxy"] || p.dialerProxy) {
      extraChainedNodes.push({ ...p, name: cleanName, "dialer-proxy": FRONT_GROUP });
      continue;
    }
    airportProxies.push(
      isIpLiteral(p.server)
        ? { ...p, name: cleanName }
        : { ...p, name: cleanName, "ip-version": p["ip-version"] || "ipv4-prefer" }
    );
  }

  const hasProxyProviders = Boolean(config["proxy-providers"] && Object.keys(config["proxy-providers"]).length > 0);
  const providerKeys = hasProxyProviders ? Object.keys(config["proxy-providers"]) : [];
  const baseEligible = MEMBER_CONFIG.excludeHighMult
    ? airportProxies.filter((p) => !highRate.test(p.name))
    : airportProxies;
  const normalNodes = sortFrontPriority(baseEligible);
  const highMultNodes = sortFrontPriority(
    MEMBER_CONFIG.excludeHighMult ? airportProxies.filter((p) => highRate.test(p.name)) : []
  );
  const notCustomExcluded = (p) => !(customExcludeRe && customExcludeRe.test(String(p && p.name || "")));
  const preferredPool = normalNodes.filter(notCustomExcluded);
  const apacPreferred = frontRegionRe ? preferredPool.filter((p) => frontRegionRe.test(p.name)) : preferredPool;
  const apacNormal = frontRegionRe ? normalNodes.filter((p) => frontRegionRe.test(p.name)) : normalNodes;
  const apacClean = apacPreferred.filter((p) => !isBrokenHy2(p) && !isCfWs(p));
  const apacNoGecko = apacPreferred.filter((p) => !isBrokenHy2(p));
  const cleanPreferred = preferredPool.filter((p) => !isBrokenHy2(p) && !isCfWs(p));
  const cleanNormal = normalNodes.filter((p) => !isBrokenHy2(p) && !isCfWs(p));
  const noGeckoNormal = normalNodes.filter((p) => !isBrokenHy2(p));

  const candidatePools = [
    apacClean.length >= 2 ? apacClean : [],
    apacClean, apacNoGecko, cleanPreferred, cleanNormal, noGeckoNormal, normalNodes,
  ];
  const speedPool = (candidatePools.find((arr) => arr.length > 0) || []).map((p) => p.name);

  const frontManualList = unique([
    ...apacClean.map((p) => p.name),
    ...apacNormal.map((p) => p.name),
    ...normalNodes.map((p) => p.name),
    ...highMultNodes.map((p) => p.name),
  ]);
  const exitFallbackNodes = unique([
    ...normalNodes.filter((p) => isExitFallbackNode(p.name)).map((p) => p.name),
    ...highMultNodes.filter((p) => isExitFallbackNode(p.name)).map((p) => p.name),
  ]);

  const injectedLandings = [
    ...MEMBER_CONFIG.landingNodes.map((n) => {
      const clean = { ...n };
      delete clean.dialerProxy;
      if (MEMBER_CONFIG.landingAccessMode === "chained" || clean["dialer-proxy"]) {
        clean["dialer-proxy"] = FRONT_GROUP;
      } else {
        delete clean["dialer-proxy"];
      }
      return clean;
    }),
    ...extraChainedNodes,
  ];
  config.proxies = [...injectedFronts, ...injectedLandings, ...airportProxies];

  const directLandingNames = injectedLandings.filter((n) => !n["dialer-proxy"]).map((n) => n.name);
  const hasDirectFallback = directLandingNames.length >= 2;
  const landingNames = injectedLandings.map((n) => n.name);
  const exitList = unique([
    ...(hasDirectFallback ? [RESIDENTIAL_FALLBACK] : []),
    ...landingNames,
    ...exitFallbackNodes,
  ]);
  const hasAirportNodes = speedPool.length > 0 || frontManualList.length > 0 || hasProxyProviders;
  const defaultGeneral = MEMBER_CONFIG.defaultOutboundMode === "landing" || !hasAirportNodes
    ? [EXIT_GROUP, AIRPORT_GROUP, FRONT_GROUP, "DIRECT"]
    : [AIRPORT_GROUP, EXIT_GROUP, FRONT_GROUP, "DIRECT"];

  const providerAutoExcludeParts = [INFO_FILTER_STR];
  if (MEMBER_CONFIG.excludeHighMult) providerAutoExcludeParts.push(HIGH_MULT_FILTER_STR);
  if (MEMBER_CONFIG.customExcludePattern) providerAutoExcludeParts.push(MEMBER_CONFIG.customExcludePattern);
  const autoPoolSource = speedPool.length > 0
    ? { proxies: speedPool }
    : hasProxyProviders
      ? {
          use: providerKeys,
          ...(MEMBER_CONFIG.frontRegionPattern ? { filter: "(?i)(?:" + MEMBER_CONFIG.frontRegionPattern + ")" } : {}),
          "exclude-filter": "(?i)(?:" + providerAutoExcludeParts.join("|") + ")",
        }
      : { proxies: ["DIRECT"] };

  const providerManualAttach = frontManualList.length === 0 && hasProxyProviders
    ? { use: providerKeys, "exclude-filter": "(?i)(?:" + INFO_FILTER_STR + ")" }
    : {};

  const probeUrl = MEMBER_CONFIG.testUrl || ${JSON.stringify(DEFAULT_TEST_URL)};
  const landingNameSet = new Set(landingNames);
  const customAppGroups = [];
  const customAppRules = [];
  let hasAppProcessRule = false;
  for (const r of customAppRouteList) {
    if (!r || !r.groupTarget) continue;
    if (r.targetMode === "custom_group" && r.groupName) {
      const boundLandings = (Array.isArray(r.landingNames) ? r.landingNames : []).filter((n) => landingNameSet.has(n));
      let regMatched = [];
      if (r.fallbackPattern) {
        let regRe = null;
        try { regRe = new RegExp(r.fallbackPattern, "i"); } catch (_) { regRe = null; }
        const matchReg = (name) => {
          const text = String(name || "");
          if (regRe && regRe.test(text)) return true;
          if (r.fallbackIncludesUS) return /America/i.test(text) && !/South\\s*America|Latin\\s*America/i.test(text);
          return false;
        };
        regMatched = unique([
          ...normalNodes.filter((p) => matchReg(p.name)).map((p) => p.name),
          ...highMultNodes.filter((p) => matchReg(p.name)).map((p) => p.name),
        ]);
      }
      const groupProxies = unique([...boundLandings, ...regMatched]);
      const grp = { name: r.groupName, type: "select" };
      if (groupProxies.length > 0) {
        grp.proxies = groupProxies;
      }
      if (hasProxyProviders && regMatched.length === 0 && r.fallbackPattern) {
        grp.use = providerKeys;
        grp.filter = "(?i)" + r.fallbackPattern;
      }
      if (!grp.proxies && !grp.use) {
        grp.proxies = [EXIT_GROUP];
      }
      customAppGroups.push(grp);
    }
    for (const proc of (Array.isArray(r.processes) ? r.processes : [])) {
      hasAppProcessRule = true;
      customAppRules.push("PROCESS-NAME," + proc + "," + r.groupTarget);
    }
    for (const kw of (Array.isArray(r.keywords) ? r.keywords : [])) {
      customAppRules.push("DOMAIN-KEYWORD," + kw + "," + r.groupTarget);
    }
    for (const dom of (Array.isArray(r.domains) ? r.domains : [])) {
      customAppRules.push("DOMAIN-SUFFIX," + dom + "," + r.groupTarget);
    }
    if (r.ruleSetKey && r.ruleSetPath) {
      customAppRules.push("RULE-SET," + r.ruleSetKey + "," + r.groupTarget);
    }
    if (r.ipRuleSetKey && r.ipRuleSetPath) {
      customAppRules.push("RULE-SET," + r.ipRuleSetKey + "," + r.groupTarget + ",no-resolve");
    }
  }
  if (hasAppProcessRule) {
    config["find-process-mode"] = "strict";
  }

  const mediaRegion = MEMBER_CONFIG.mediaRegion;
  const mediaGroupName = mediaRegion.flag + " 机场" + mediaRegion.label;
  const mediaSpeedName = "⚡ " + mediaRegion.label + "区测速";
  const mediaStableName = "🛡️ " + mediaRegion.label + "区稳定";
  const mediaOnlyMode = MEMBER_CONFIG.mediaGoogleRegionMode === "media_only_airport";
  const mediaBothMode = MEMBER_CONFIG.mediaGoogleRegionMode === "match_landing_airport";
  const regionalGroups = [];
  if (mediaOnlyMode || mediaBothMode) {
    const regionRegex = new RegExp(mediaRegion.re2, "i");
    const sameRegion = airportProxies.filter((node) => regionRegex.test(node.name));
    const regionNames = sameRegion.filter((node) => !highRate.test(node.name)).map((node) => node.name);
    const manualHighNames = sameRegion.filter((node) => highRate.test(node.name)).map((node) => node.name);
    const regionalSource = hasProxyProviders
      ? { use: providerKeys, filter: "(?i)(?:" + mediaRegion.re2 + ")", "exclude-filter": "(?i)(?:" + INFO_FILTER_STR + "|" + HIGH_MULT_FILTER_STR + ")",
          ...(regionNames.length ? {proxies: regionNames} : {}) }
      : { proxies: regionNames.length ? regionNames : [AIRPORT_GROUP] };
    const stableSource = { proxies: [mediaSpeedName, AIRPORT_GROUP] };
    regionalGroups.push(
      { name: mediaSpeedName, type: "url-test", url: probeUrl, interval: 300, tolerance: 80, lazy: true, ...regionalSource },
      { name: mediaStableName, type: "fallback", url: probeUrl, interval: ${EXPORT_FALLBACK_INTERVAL_SEC}, timeout: ${EXPORT_FALLBACK_TIMEOUT_MS}, lazy: true, ...stableSource },
      { name: mediaGroupName, type: "select", proxies: unique([mediaStableName, mediaSpeedName, AIRPORT_GROUP, ...regionNames, ...manualHighNames]),
        ...(hasProxyProviders ? {use: providerKeys, filter: "(?i)(?:" + mediaRegion.re2 + ")", "exclude-filter": "(?i)(?:" + INFO_FILTER_STR + ")"} : {}) }
    );
  }
  const groupAirportExtra = MEMBER_CONFIG.allowGroupAirportSelect ? frontManualList : [];
  const groupProviderAttach = MEMBER_CONFIG.allowGroupAirportSelect ? providerManualAttach : {};
  const directFallbackGroups = hasDirectFallback
    ? [{ name: RESIDENTIAL_FALLBACK, type: "fallback", url: probeUrl, interval: ${EXPORT_FALLBACK_INTERVAL_SEC}, timeout: ${EXPORT_FALLBACK_TIMEOUT_MS}, lazy: true, proxies: directLandingNames }]
    : [];

  const ruleMatchKey = (rule) => {
    const text = String(rule || "").trim();
    if (!text) return "";
    if (/^MATCH,/i.test(text)) return "MATCH";
    const parts = text.split(",");
    const kind = parts[0].toUpperCase();
    if (kind === "AND" || kind === "OR" || kind === "NOT") {
      const idx = text.lastIndexOf(",");
      return idx > 0 ? text.slice(0, idx) : text;
    }
    return parts.length >= 2 ? kind + "," + parts[1] : text;
  };
  const ruleTargetName = (rule) => {
    const parts = String(rule || "").split(",");
    const last = parts[parts.length - 1];
    return last === "no-resolve" ? parts[parts.length - 2] : last;
  };
  const rawRules = [
${opsRuleLine}
    "RULE-SET,private_domain,DIRECT",
    "RULE-SET,private_ip,DIRECT,no-resolve",
    ...(MEMBER_CONFIG.customRejectDomains || []).map((d) => "DOMAIN-SUFFIX," + d + ",REJECT"),
    ...(MEMBER_CONFIG.customDirectDomains || []).map((d) => "DOMAIN-SUFFIX," + d + ",DIRECT"),
    ...(MEMBER_CONFIG.customExitDomains || []).map((d) => "DOMAIN-SUFFIX," + d + "," + EXIT_GROUP),
    ...MEMBER_CONFIG.compatibilityRules,
    ${JSON.stringify(EXPORT_QUIC_BLOCK_RULE)},
    ...customAppRules,
    ...MEMBER_CONFIG.serviceRules,
    "RULE-SET,openai_domain," + AI_GROUP,
    "RULE-SET,anthropic_domain," + AI_GROUP,
    "RULE-SET,gemini_domain," + AI_GROUP,
    "RULE-SET,ai_domain," + AI_GROUP,
    "DOMAIN-SUFFIX,googlevideo.com," + MEDIA_GROUP,
    "DOMAIN-SUFFIX,youtube.com," + MEDIA_GROUP,
    "DOMAIN-SUFFIX,youtu.be," + MEDIA_GROUP,
    "DOMAIN-SUFFIX,ytimg.com," + MEDIA_GROUP,
    "DOMAIN-SUFFIX,ggpht.com," + MEDIA_GROUP,
    "RULE-SET,youtube_domain," + MEDIA_GROUP,
    "RULE-SET,netflix_domain," + MEDIA_GROUP,
    "RULE-SET,google_domain," + GOOGLE_GROUP,
    "RULE-SET,github_domain," + DEV_GROUP,
    "RULE-SET,telegram_domain," + SOCIAL_GROUP,
    "RULE-SET,telegram_ip," + SOCIAL_GROUP + ",no-resolve",
${buildTailRules(opts).map((rule) => "    " + JSON.stringify(rule) + ",").join("\n")}
  ];
  const seenRuleKeys = new Set();
  config.rules = [];
  for (const r of rawRules) {
    const k = ruleMatchKey(r);
    if (!k || seenRuleKeys.has(k)) continue;
    seenRuleKeys.add(k);
    config.rules.push(r);
  }
  const hasSocialRule = config.rules.some((r) => ruleTargetName(r) === SOCIAL_GROUP);

  config["proxy-groups"] = [
    ...regionalGroups,
    { name: FRONT_GROUP, type: "select", proxies: unique([...frontNodeNames, FRONT_STABLE, FRONT_SPEED, ...frontManualList]), ...providerManualAttach },
    { name: FRONT_STABLE, type: "fallback", url: probeUrl, interval: ${EXPORT_FALLBACK_INTERVAL_SEC}, timeout: ${EXPORT_FALLBACK_TIMEOUT_MS}, lazy: true, ...autoPoolSource },
    { name: FRONT_SPEED, type: "url-test", url: probeUrl, interval: 300, tolerance: 80, lazy: true, ...autoPoolSource },
    ...directFallbackGroups,
    { name: EXIT_GROUP, type: "select", proxies: exitList.length > 0 ? exitList : [FRONT_GROUP] },
${opsGroupSnippet}    ...customAppGroups,
    { name: AI_GROUP, type: "select", proxies: unique([EXIT_GROUP, AIRPORT_GROUP, FRONT_GROUP, ...groupAirportExtra]), ...groupProviderAttach },
    { name: GOOGLE_GROUP, type: "select", proxies: unique([...(mediaBothMode ? [mediaGroupName] : []), EXIT_GROUP, AIRPORT_GROUP, FRONT_GROUP, ...groupAirportExtra]), ...groupProviderAttach },
    { name: MEDIA_GROUP, type: "select", proxies: unique([...(regionalGroups.length ? [mediaGroupName] : []), ...defaultGeneral, ...groupAirportExtra]), ...groupProviderAttach },
    ...(hasSocialRule ? [{ name: SOCIAL_GROUP, type: "select", proxies: unique([...defaultGeneral, ...groupAirportExtra]), ...groupProviderAttach }] : []),
    { name: DEV_GROUP, type: "select", proxies: unique([...defaultGeneral, ...groupAirportExtra]), ...groupProviderAttach },
    { name: AIRPORT_GROUP, type: "select", proxies: unique([FRONT_STABLE, FRONT_SPEED, ...frontManualList, EXIT_GROUP, "DIRECT"]), ...providerManualAttach },
    { name: FALLBACK_GROUP, type: "select", proxies: unique([...defaultGeneral, ...groupAirportExtra]), ...groupProviderAttach },
  ];

  const mrs = (key, subPath, behavior = "domain") => ({
    type: "http", behavior, format: "mrs", url: MEMBER_CONFIG.mrsMirror + "/" + subPath, path: "./ruleset/" + key + ".mrs", interval: 86400,
  });

  config["rule-providers"] = {
    private_domain: mrs("private_domain", "geosite/private.mrs", "domain"),
    private_ip: mrs("private_ip", "geoip/private.mrs", "ipcidr"),
    ai_domain: mrs("ai_domain", "geosite/category-ai-!cn.mrs", "domain"),
    openai_domain: mrs("openai_domain", "geosite/openai.mrs", "domain"),
    anthropic_domain: mrs("anthropic_domain", "geosite/anthropic.mrs", "domain"),
    gemini_domain: mrs("gemini_domain", "geosite/google-gemini.mrs", "domain"),
    google_domain: mrs("google_domain", "geosite/google.mrs", "domain"),
    youtube_domain: mrs("youtube_domain", "geosite/youtube.mrs", "domain"),
    github_domain: mrs("github_domain", "geosite/github.mrs", "domain"),
    telegram_domain: mrs("telegram_domain", "geosite/telegram.mrs", "domain"),
    telegram_ip: mrs("telegram_ip", "geoip/telegram.mrs", "ipcidr"),
    netflix_domain: mrs("netflix_domain", "geosite/netflix.mrs", "domain"),
    apple_domain: mrs("apple_domain", "geosite/apple.mrs", "domain"),
    microsoft_domain: mrs("microsoft_domain", "geosite/microsoft.mrs", "domain"),
    cn_domain: mrs("cn_domain", "geosite/cn.mrs", "domain"),
    cn_ip: mrs("cn_ip", "geoip/cn.mrs", "ipcidr"),
    proxy_domain: mrs("proxy_domain", "geosite/geolocation-!cn.mrs", "domain"),
  };
  for (const r of customAppRouteList) {
    if (r && r.ruleSetKey && r.ruleSetPath && !config["rule-providers"][r.ruleSetKey]) {
      config["rule-providers"][r.ruleSetKey] = mrs(r.ruleSetKey, r.ruleSetPath, "domain");
    }
    if (r && r.ipRuleSetKey && r.ipRuleSetPath && !config["rule-providers"][r.ipRuleSetKey]) {
      config["rule-providers"][r.ipRuleSetKey] = mrs(r.ipRuleSetKey, r.ipRuleSetPath, "ipcidr");
    }
  }

  config.sniffer = ${JSON.stringify(network.sniffer)};
  config.dns = ${JSON.stringify(network.dns)};

  return config;
}
`;
}
