/**
 * 统一多机多厂家节点池、动态 NAT 出口合并器与机器协议能力解析器（铁律 #3 唯一真源）
 * 兼容旧版单主 VPS + natNodes[] 配置，平滑升级至任意数量 VPS + NAT + 多服务商架构
 */

import {
  DEFAULT_HOST_EXIT_API_URL,
  DEFAULT_NAT_SINGBOX_CONFIG,
  ENGINE_CATALOG,
  MAIN_VPS_NODE_ID,
  NODE_ROLES,
  PROTOCOL_REGISTRY,
  REGION_KEYWORD_FLAGS,
} from '../constants/ui-constants.js';
import { countryFlag } from './format.js';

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

/** 将 config 中的主 VPS 与全部附加节点 (VPS/NAT) 归一化为统一 ManagedNode 数组 */
export function normalizeNodePool(config) {
  if (!config) return [];
  const primary = {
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
    servicePort: 8443,
    sshUser: config.user || 'root',
    engineHint: config.engineProfile?.engineHint || 'auto',
    engineProfile: config.engineProfile || { engineHint: 'auto', configPath: '/etc/sing-box/config.json', panelUrl: '', panelToken: '' },
    exitAdapter: { adapterType: 'none', apiBaseUrl: '', statusCmd: '', switchCmd: '', latencyCmd: '' },
    raw: config,
  };

  const extraNodes = (config.natNodes || []).map((n) => {
    const role = n.nodeRole === NODE_ROLES.vps ? NODE_ROLES.vps : NODE_ROLES.nat;
    const defaultAdapterType = role === NODE_ROLES.nat ? 'auto_host_api' : 'none';
    const adapter = n.exitAdapter || {};
    return {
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

  return [primary, ...extraNodes];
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
  if (!set.size) {
    ['vless', 'shadowsocks', 'socks'].forEach((id) => set.add(id));
  }

  return [...set].map((id) => ({
    ...PROTOCOL_REGISTRY[id],
    deployedCount: (existingInbounds || []).filter((i) => String(i.type || '').toLowerCase() === id).length,
    writeMode: capabilities?.writeMode || engineMeta.writeMode,
  }));
}
