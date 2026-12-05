/**
 * 统一多机多厂家节点池、动态 NAT 出口合并器与机器协议能力解析器（铁律 #3 唯一真源）
 * 兼容旧版单主 VPS + natNodes[] 配置，平滑升级至任意数量 VPS + NAT + 多服务商架构
 */

import {
  DEFAULT_HOST_EXIT_API_URL,
  DEFAULT_NAT_SINGBOX_CONFIG,
  DEFAULT_VPS_SINGBOX_CONFIG,
  ENGINE_CATALOG,
  MAIN_VPS_NODE_ID,
  NODE_ROLES,
  PROFILE_ID_REGEX,
  PROTOCOL_REGISTRY,
  REGION_KEYWORD_FLAGS,
} from '../constants/ui-constants.js';
import { calcMonthlyCost, countryFlag } from './format.js';

const SAFE_EXIT_CODE_RE = /^[a-zA-Z0-9_-]{1,32}$/;

/** 推断出口国旗与地区代码（支持宿主机任意新增未知出口自动配图） */
export function inferExitFlag(code = '', label = '') {
  const probe = `${code} ${label}`.trim();
  for (const rule of REGION_KEYWORD_FLAGS) {
    if (rule.regex.test(probe)) return rule.flag;
  }
  const upper = String(code || '').toUpperCase().slice(0, 2);
  return countryFlag(upper);
}

/** 将标签归一化为安全出口代号（供未显式提供 code 的接口兜底） */
export function slugifyExitCode(rawCode, rawLabel = '') {
  const c = String(rawCode || '').trim().toLowerCase();
  if (SAFE_EXIT_CODE_RE.test(c)) return c;
  const probe = String(rawLabel || '').trim();
  if (/特价/.test(probe)) return 'mos';
  if (/hgc/i.test(probe)) return 'hgc';
  if (/hkt/i.test(probe)) return 'hkt';
  if (/viewqwest/i.test(probe)) return 'sgv';
  if (/直连|direct/i.test(probe)) return 'direct';
  for (const rule of REGION_KEYWORD_FLAGS) {
    if (rule.regex.test(probe) && rule.region) return rule.region.toLowerCase();
  }
  const ascii = probe.toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^_+|_+$/g, '').slice(0, 24);
  return SAFE_EXIT_CODE_RE.test(ascii) ? ascii : '';
}

/** 校验出口代号安全性（替代写死的 10 出口白名单，防命令注入） */
export function isValidExitCode(code) {
  return SAFE_EXIT_CODE_RE.test(String(code || '').trim());
}

export function isPrimaryBound(config) {
  return Boolean(String(config?.host || '').trim());
}

/** 所有页面共用长连接能力判定；无 Python 的扩展 VPS 使用轻量探针。 */
export function isUnifiedVpsNode(config, nodeId, noPythonIds = null) {
  if (nodeId === MAIN_VPS_NODE_ID) return isPrimaryBound(config);
  const node = config?.natNodes?.find((n) => n.id === nodeId);
  return Boolean(node?.nodeRole === NODE_ROLES.vps && node.publicIp?.trim() &&
    Number(node.sshPort) > 0 && !noPythonIds?.has(nodeId));
}

/** 判断节点是否显式标记为纯系统/WireGuard 隧道监控（未安装代理内核） */
export function isMonitorOnlyNode(node) {
  return (node?.engineProfile?.engineHint || node?.engineHint) === 'monitor_only';
}

function assetFields(raw) {
  return {
    topologyRole: raw.topologyRole || '',
    billingIncludedInAccount: raw.billingIncludedInAccount === true,
    providerProfileId: raw.providerProfileId || '',
    priceCny: Number(raw.priceCny) || 0,
    billingCycle: raw.billingCycle || 'monthly',
    monthlyQuotaGB: Number(raw.monthlyQuotaGB) || 0,
    trafficBillingMode: raw.trafficBillingMode || '',
    portBandwidthMbps: Number(raw.portBandwidthMbps) || 0,
    expiresAt: raw.expiresAt || '',
    autoRenew: raw.autoRenew === true,
    plan: raw.plan || '',
    portalUrl: raw.portalUrl || '',
    notes: raw.notes || '',
  };
}

/** 将 config 中的主 VPS 与全部附加节点 (VPS/NAT) 归一化为统一 ManagedNode 数组 */
export function normalizeNodePool(config) {
  if (!config) return [];
  const primary = {
    ...assetFields(config),
    id: MAIN_VPS_NODE_ID,
    isPrimary: true,
    nodeRole: NODE_ROLES.vps,
    name: config.name || 'My Primary VPS',
    region: config.region || 'US',
    providerName: config.providerName || '默认主 VPS',
    groupName: config.groupName || '主力节点',
    host: config.host || '',
    publicIp: config.host || '',
    sshPort: Number(config.sshPort) || 22,
    servicePort: Number(config.servicePort) || 8443,
    sshUser: config.user || 'root',
    engineHint: config.engineProfile?.engineHint || 'auto',
    engineProfile: config.engineProfile || { engineHint: 'auto', configPath: DEFAULT_VPS_SINGBOX_CONFIG, panelUrl: '', panelToken: '' },
    exitAdapter: { adapterType: 'none', apiBaseUrl: '', statusCmd: '', switchCmd: '', latencyCmd: '' },
    raw: config,
  };

  const extraNodes = (config.natNodes || []).map((n) => {
    const role = n.nodeRole === NODE_ROLES.vps ? NODE_ROLES.vps : NODE_ROLES.nat;
    const defaultAdapterType = role === NODE_ROLES.nat ? 'auto_host_api' : 'none';
    const adapter = n.exitAdapter || {};
    return {
      ...assetFields(n),
      id: n.id,
      isPrimary: false,
      nodeRole: role,
      name: n.name || n.id,
      region: n.region || 'JP',
      providerName: (n.providerName || n.providerProfileId || '未分类厂家').trim(),
      groupName: (n.groupName || (role === NODE_ROLES.vps ? '多机 VPS' : '家宽 NAT')).trim(),
      host: n.publicIp || '',
      publicIp: n.publicIp || '',
      sshPort: Number(n.sshPort) || 0,
      servicePort: Number(n.servicePort) || 0,
      sshUser: n.sshUser || 'root',
      engineHint: n.engineProfile?.engineHint || 'auto',
      engineProfile: {
        engineHint: n.engineProfile?.engineHint || 'auto',
        configPath: n.engineProfile?.configPath || n.singboxConfigPath || DEFAULT_NAT_SINGBOX_CONFIG,
        panelUrl: n.engineProfile?.panelUrl || '',
        panelToken: n.engineProfile?.panelToken || '',
      },
      exitAdapter: {
        adapterType: adapter.adapterType || defaultAdapterType,
        apiBaseUrl: adapter.apiBaseUrl || (defaultAdapterType === 'auto_host_api' ? DEFAULT_HOST_EXIT_API_URL : ''),
        statusCmd: adapter.statusCmd || '',
        switchCmd: adapter.switchCmd || '',
        latencyCmd: adapter.latencyCmd || '',
      },
      raw: n,
    };
  });

  return isPrimaryBound(config) ? [primary, ...extraNodes] : extraNodes;
}

/** 粘贴解析只读取端点及公开元数据；SSH 文本只接受目标、用户与端口。 */
export function parseQuickImportText(rawText) {
  const raw = String(rawText || '').trim();
  const missed = { matched: false, kind: '', fields: {}, summary: '未识别有效的分享链接或 SSH 地址' };
  if (!raw || /[\r\n\0]/.test(raw)) return missed;

  const scheme = raw.match(/^(vless|trojan|ss|socks5?|hy2|hysteria2):\/\//i)?.[1].toLowerCase();
  if (scheme) {
    try {
      let input = raw;
      // 兼容旧版 Shadowsocks 将 method:password@host:port 整段 Base64 编码的格式。
      if (scheme === 'ss' && !raw.split(/[?#]/, 1)[0].includes('@')) {
        const [, encoded, suffix] = raw.match(/^ss:\/\/([^?#]+)(.*)$/i) || [];
        const decoded = atob(decodeURIComponent(encoded).replace(/-/g, '+').replace(/_/g, '/'));
        const at = decoded.lastIndexOf('@');
        if (at < 1) return missed;
        input = 'ss://' + decoded.slice(at + 1) + suffix;
      }
      const url = new URL(input);
      const publicIp = url.hostname.replace(/^\[|\]$/g, '');
      const servicePort = Number(url.port);
      if (!publicIp || !servicePort || !validImportHost(publicIp)) return missed;
      const fields = { publicIp, servicePort, shareLink: raw };
      const name = decodeURIComponent(url.hash.slice(1));
      if (name) fields.name = name;
      const publicKey = url.searchParams.get('pbk');
      if (publicKey) fields.realityPublicKey = publicKey;
      return { matched: true, kind: scheme, fields, summary: '已识别 ' + scheme.toUpperCase() + ' 分享链接' };
    } catch {
      return missed;
    }
  }

  const tokens = raw.split(/\s+/);
  const command = tokens[0] === 'ssh';
  if (command) tokens.shift();
  if (!command && tokens.length !== 1) return missed;
  let destination = '';
  let port;
  for (let i = 0; i < tokens.length; i++) {
    const token = tokens[i];
    if (command && /^-p(?:\d+)?$/.test(token) && port === undefined) {
      port = token.slice(2) || tokens[++i] || '';
    } else if (!destination && !token.startsWith('-')) {
      destination = token;
    } else {
      return missed;
    }
  }
  const match = destination.match(/^(?:([a-zA-Z0-9._-]{1,32})@)?(\[[a-fA-F0-9:.]+\]|[a-zA-Z0-9.-]+)(?::(\d+))?$/);
  if (!match || (!command && !match[1]) || (port !== undefined && match[3])) return missed;
  const publicIp = match[2].replace(/^\[|\]$/g, '');
  const portText = port ?? match[3] ?? '22';
  const sshPort = Number(portText);
  if (!validImportHost(publicIp) || !/^\d{1,5}$/.test(portText) || sshPort < 1 || sshPort > 65535) return missed;
  return { matched: true, kind: 'ssh', fields: { sshUser: match[1] || 'root', publicIp, sshPort }, summary: '已识别 SSH 地址、用户名和端口' };
}

function validImportHost(host) {
  if (!host || host.length > 253) return false;
  if (host.includes(':')) {
    try { return Boolean(new URL('http://[' + host + ']').hostname); } catch { return false; }
  }
  if (/^[\d.]+$/.test(host)) {
    const octets = host.split('.');
    return octets.length === 4 && octets.every((s) => /^(0|[1-9]\d{0,2})$/.test(s) && Number(s) <= 255);
  }
  return host.replace(/\.$/, '').split('.').every((s) => /^[a-z\d](?:[a-z\d-]{0,61}[a-z\d])?$/i.test(s));
}

export function findPresetsReferencingNode(config, nodeId) {
  if (!nodeId) return [];
  const prefix = nodeId + '::';
  return (config?.exportPresets || []).filter((p) => {
    const groups = [p.nodeKeys, p.frontNodeKeys, ...(p.appRoutes || []).map((r) => r?.landingKeys)];
    return groups.some((keys) => keys?.some((k) => typeof k === 'string' && k.startsWith(prefix)));
  }).map((p) => p.name || p.id || '未命名方案');
}

export function calcDeduplicatedMonthlyCost(config) {
  const totals = { airportCost: 0, vpsCost: 0, natCost: 0, dedupedCount: 0 };
  for (const account of config?.providerAccounts || []) {
    const key = account.category === 'vps' ? 'vpsCost' : account.category === 'nat' ? 'natCost' : 'airportCost';
    totals[key] += calcMonthlyCost(account.priceCny, account.billingCycle);
  }
  for (const node of normalizeNodePool(config)) {
    if (node.billingIncludedInAccount) {
      if (!node.isPrimary || node.priceCny) totals.dedupedCount++;
    } else {
      totals[node.nodeRole === NODE_ROLES.vps ? 'vpsCost' : 'natCost'] += calcMonthlyCost(node.priceCny, node.billingCycle);
    }
  }
  const monthlyTotal = totals.airportCost + totals.vpsCost + totals.natCost;
  return { ...totals, monthlyTotal, yearlyTotal: monthlyTotal * 12 };
}

export function getManagedNode(config, nodeId) {
  return normalizeNodePool(config).find((n) => n.id === nodeId) || null;
}

export function isPrimaryVps(nodeId) {
  return !nodeId || nodeId === MAIN_VPS_NODE_ID;
}

export function isVpsNode(config, nodeId) {
  const node = getManagedNode(config, nodeId);
  return node ? node.nodeRole === NODE_ROLES.vps : isPrimaryVps(nodeId);
}

/** 提取当前节点池中的全部不重复服务商厂家名称 */
export function listProviders(config) {
  const set = new Set();
  for (const n of normalizeNodePool(config)) {
    if (n.providerName) set.add(n.providerName);
  }
  return [...set];
}

/** 按角色、厂家、关键字过滤统一节点池 */
export function filterNodePool(nodes, { role = 'all', provider = 'all', query = '' } = {}) {
  const kw = String(query || '').trim().toLowerCase();
  return (nodes || []).filter((n) => {
    if (role !== 'all' && n.nodeRole !== role) return false;
    if (provider !== 'all' && n.providerName !== provider) return false;
    if (kw) {
      const hay = `${n.name} ${n.providerName} ${n.groupName} ${n.region} ${n.host} ${n.nodeRole}`.toLowerCase();
      if (!hay.includes(kw)) return false;
    }
    return true;
  });
}

function extractPortalOrigin(rawUrl = '') {
  const trimmed = String(rawUrl || '').trim();
  if (!trimmed) return '';
  try {
    const parsed = new URL(trimmed);
    if (parsed.protocol === 'http:' || parsed.protocol === 'https:') {
      return `${parsed.origin}/`;
    }
  } catch { /* ignore */ }
  return '';
}

/** 为服务商名称生成符合后端白名单的隔离沙箱标识 (1-36 位 ASCII 字母数字下划线短横线) */
export function suggestProfileSlug(rawName = '', existingIds = []) {
  const used = new Set((existingIds || []).map((id) => String(id || '').trim().toLowerCase()).filter(Boolean));
  const raw = String(rawName || '').trim();
  if (PROFILE_ID_REGEX.test(raw) && !used.has(raw.toLowerCase())) return raw;
  const ascii = raw
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, '_')
    .replace(/^[_-]+|[_-]+$/g, '')
    .slice(0, 24);
  const base = ascii || 'provider';
  if (!used.has(base) && PROFILE_ID_REGEX.test(base)) return base;
  for (let i = 1; i < 1000; i += 1) {
    const candidate = `${base.slice(0, 30)}_${i}`;
    if (!used.has(candidate.toLowerCase()) && PROFILE_ID_REGEX.test(candidate)) return candidate;
  }
  return `acc_${Date.now().toString(36).slice(-6)}`;
}

/** 识别节点池中尚未在 providerAccounts 建立台账的服务商（如已有干杯机器但未建干杯账号卡） */
export function findUnlinkedProviders(config) {
  const accounts = config?.providerAccounts || [];
  const accountProfileIds = new Set(accounts.map((a) => String(a.profileId || '').trim()).filter(Boolean));
  const usedSlugs = new Set([...accountProfileIds]);
  const map = new Map();

  for (const node of normalizeNodePool(config)) {
    const pid = String(node.providerProfileId || '').trim();
    if (pid && accountProfileIds.has(pid)) continue;
    const rawProv = String(node.providerName || '').trim();
    const meaningfulProv = rawProv && rawProv !== '未分类厂家' && rawProv !== '默认主 VPS' ? rawProv : '';
    if (!pid && !meaningfulProv) continue;
    const key = pid ? `pid:${pid}` : `name:${meaningfulProv}`;
    if (!map.has(key)) {
      const suggestedPid = pid && PROFILE_ID_REGEX.test(pid)
        ? pid
        : suggestProfileSlug(meaningfulProv || pid, [...usedSlugs]);
      usedSlugs.add(suggestedPid);
      map.set(key, {
        key,
        providerName: meaningfulProv || pid,
        profileId: suggestedPid,
        category: node.nodeRole === NODE_ROLES.nat ? 'nat' : 'vps',
        portalUrl: extractPortalOrigin(node.portalUrl) || node.portalUrl || '',
        nodes: [],
        monthlySubtotal: 0,
      });
    }
    const entry = map.get(key);
    entry.nodes.push(node);
    if (!entry.portalUrl && node.portalUrl) {
      entry.portalUrl = extractPortalOrigin(node.portalUrl) || node.portalUrl;
    }
    if (node.nodeRole === NODE_ROLES.vps) entry.category = 'vps';
    if (!node.billingIncludedInAccount) {
      entry.monthlySubtotal += calcMonthlyCost(node.priceCny, node.billingCycle);
    }
  }
  return [...map.values()];
}

/** 按服务商账号 / 厂家聚合机器清单，汇总去重月费并与账号台账联动 */
export function groupNodesByProvider(nodes = [], accounts = []) {
  const accountByProfile = new Map(
    (accounts || [])
      .filter((a) => a && String(a.profileId || '').trim())
      .map((a) => [String(a.profileId).trim(), a]),
  );
  const groups = new Map();

  for (const node of nodes || []) {
    const pid = String(node.providerProfileId || '').trim();
    const linkedAccount = pid ? (accountByProfile.get(pid) || null) : null;
    const rawProv = String(node.providerName || '').trim();
    const cleanProv = rawProv && rawProv !== '默认主 VPS' ? rawProv : '';

    let key;
    let title;
    if (linkedAccount) {
      key = `acc:${linkedAccount.profileId}`;
      title = linkedAccount.name;
    } else if (pid) {
      key = `pid:${pid}`;
      title = cleanProv || pid;
    } else {
      title = cleanProv || '未分类厂家';
      key = `name:${title}`;
    }

    if (!groups.has(key)) {
      const accountMonthlyCost = linkedAccount ? calcMonthlyCost(linkedAccount.priceCny, linkedAccount.billingCycle) : 0;
      groups.set(key, {
        key,
        title,
        providerName: cleanProv || linkedAccount?.name || title,
        profileId: linkedAccount?.profileId || pid,
        account: linkedAccount,
        portalUrl: linkedAccount?.portalUrl || extractPortalOrigin(node.portalUrl) || node.portalUrl || '',
        nodes: [],
        nodesMonthlyCost: 0,
        accountMonthlyCost,
        monthlySubtotal: accountMonthlyCost,
        dedupedCount: 0,
        hasPrimary: false,
      });
    }
    const grp = groups.get(key);
    grp.nodes.push(node);
    if (node.isPrimary) grp.hasPrimary = true;
    if (!grp.portalUrl && node.portalUrl) {
      grp.portalUrl = extractPortalOrigin(node.portalUrl) || node.portalUrl;
    }
    if (node.billingIncludedInAccount) {
      grp.dedupedCount += 1;
    } else {
      const cost = calcMonthlyCost(node.priceCny, node.billingCycle);
      grp.nodesMonthlyCost += cost;
      grp.monthlySubtotal += cost;
    }
  }

  return [...groups.values()].sort((a, b) => (
    Number(b.hasPrimary) - Number(a.hasPrimary)
    || b.nodes.length - a.nodes.length
    || a.title.localeCompare(b.title, 'zh-CN')
  ));
}

/**
 * 动态合并宿主机返回的所有可用出口（彻底摆脱固定 10 出口硬编码）
 * 合并来源：exitStatus.exits[] + exitStatus.breakdown[] + latencyItems[] + currentExit
 * 同时对比 knownCodes 标记新发现出口 (isNew)
 */
export function normalizeDynamicExits(exitStatus, latencyItems = [], knownCodes = null) {
  const map = new Map();

  const upsert = (raw) => {
    const code = slugifyExitCode(raw.code, raw.label);
    if (!code) return;
    const prev = map.get(code) || {};
    const label = raw.label || prev.label || code.toUpperCase();
    const multRaw = raw.mult ?? raw.multiplier ?? prev.mult ?? '';
    const mult = multRaw
      ? (/[x×倍原生]/i.test(String(multRaw)) ? String(multRaw) : `${multRaw}x`)
      : (exitStatus?.kind === 'jp' ? '原生计费' : '1x');
    map.set(code, {
      code,
      label,
      flag: raw.flag || prev.flag || inferExitFlag(code, label),
      mult,
      usageText: raw.usageText || prev.usageText || '0.00 B',
      reachable: raw.reachable ?? prev.reachable ?? null,
      ms: raw.ms ?? prev.ms ?? null,
      isNew: Boolean(knownCodes && knownCodes.size > 0 && !knownCodes.has(code)),
    });
  };

  if (Array.isArray(exitStatus?.exits)) {
    exitStatus.exits.forEach((ex) => upsert(ex));
  }
  if (Array.isArray(exitStatus?.breakdown)) {
    exitStatus.breakdown.forEach((b) => upsert({
      code: b.code,
      label: b.label,
      mult: b.multiplier,
      usageText: b.usageText,
    }));
  }
  if (Array.isArray(latencyItems)) {
    latencyItems.forEach((it) => upsert({
      code: it.code,
      label: it.label,
      reachable: it.reachable,
      ms: it.ms,
    }));
  }
  if (exitStatus?.currentExitCode || exitStatus?.currentExit) {
    upsert({
      code: exitStatus.currentExitCode,
      label: exitStatus.currentExit,
      mult: exitStatus.multiplier,
    });
  }
  if (exitStatus?.kind === 'jp' && !map.has('direct')) {
    upsert({ code: 'direct', label: '默认直连', mult: '原生计费' });
  }

  return [...map.values()];
}

/**
 * 根据机器实测系统与脚本/面板画像 + 已有入站，动态计算可用协议列表
 */
export function resolveSupportedProtocols(capabilities, existingInbounds = []) {
  const engineId = capabilities?.primaryEngine || capabilities?.engineType || 'sing-box';
  const engineMeta = ENGINE_CATALOG[engineId] || ENGINE_CATALOG.unknown;
  const rawList = Array.isArray(capabilities?.supportedProtocols) && capabilities.supportedProtocols.length
    ? capabilities.supportedProtocols
    : engineMeta.defaultProtocols;

  const set = new Set();
  for (const p of rawList) {
    const id = String(p || '').toLowerCase();
    if (PROTOCOL_REGISTRY[id]) set.add(id);
  }
  for (const inb of existingInbounds || []) {
    const id = String(inb.type || '').toLowerCase();
    if (PROTOCOL_REGISTRY[id]) set.add(id);
  }
  if (!set.size && engineId !== 'monitor_only') {
    ['vless', 'shadowsocks', 'socks'].forEach((id) => set.add(id));
  }

  return [...set].map((id) => ({
    ...PROTOCOL_REGISTRY[id],
    deployedCount: (existingInbounds || []).filter((i) => String(i.type || '').toLowerCase() === id).length,
    writeMode: capabilities?.writeMode || engineMeta.writeMode,
  }));
}
