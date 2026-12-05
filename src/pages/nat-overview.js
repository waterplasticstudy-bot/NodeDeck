/**
 * 通用多机/多厂家节点总览模块（额外独立 VPS + 全部 NAT：SWR 无闪烁缓存 + 系统/面板能力探测 + 动态 NAT 出口发现与单选控制）
 */

import { drawAreaChart } from '../components/area-chart.js';
import { closeModal, confirmDialog, openModal } from '../components/modal.js';
import { showToast } from '../components/toast.js';
import {
  CAPABILITY_CACHE_TTL_MS,
  DEFAULT_NAT_PORTAL_URL,
  ENGINE_CATALOG,
  EXIT_ADAPTER_PRESETS,
  HEALTH_THRESHOLDS,
  MAX_HISTORY_POINTS,
  NAT_ALPINE_MIN_POLL_MS,
  NODE_ROLE_LABELS,
  NODE_ROLES,
} from '../constants/ui-constants.js';
import { copyToClipboard, invokeCmd, withButtonLoading } from '../utils/bridge.js';
import {
  buildStandardNodeLink,
  countryFlag,
  esc,
  fmtBytes,
  fmtPingMs,
  fmtSyncedTime,
  fmtUptime,
  getExpiryMeta,
  nowTimeStr,
} from '../utils/format.js';
import { normalizeDynamicExits, resolveSupportedProtocols } from '../utils/node-pool.js';

const $ = (id) => document.getElementById(id);

const inFlightPing = new Set();
const inFlightAlpine = new Set();
const inFlightExit = new Set();
const inFlightCap = new Set();
const inFlightAutoTraffic = new Set();
const lastAutoTrafficAt = {};
let lastDiagText = '';

export function getActiveNatNode(appState) {
  const list = appState.localConfig?.natNodes || [];
  return list.find((n) => n.id === appState.activeNodeId) || null;
}

function getPingStore(appState, nodeId) {
  if (!appState.natPingHist[nodeId]) {
    appState.natPingHist[nodeId] = { times: [], values: [], last: null };
  }
  return appState.natPingHist[nodeId];
}

function getAlpineCache(appState, nodeId) {
  if (!appState.natAlpineCache[nodeId]) {
    appState.natAlpineCache[nodeId] = { data: null, error: null, fetchedAt: 0, timeStr: '' };
  }
  return appState.natAlpineCache[nodeId];
}

function getExitCache(appState, nodeId) {
  if (!appState.natExitCache[nodeId]) {
    appState.natExitCache[nodeId] = { data: null, error: null, fetchedAt: 0 };
  }
  return appState.natExitCache[nodeId];
}

function getCapCache(appState, nodeId) {
  if (!appState.nodeCapCache) appState.nodeCapCache = {};
  if (!appState.nodeCapCache[nodeId]) {
    appState.nodeCapCache[nodeId] = { data: null, error: null, fetchedAt: 0 };
  }
  return appState.nodeCapCache[nodeId];
}

function getKnownExitCodes(appState, nodeId) {
  if (!appState.nodeKnownExits) appState.nodeKnownExits = {};
  if (!appState.nodeKnownExits[nodeId]) {
    appState.nodeKnownExits[nodeId] = new Set();
  }
  return appState.nodeKnownExits[nodeId];
}

export function renderNatPingChart(appState, nodeId) {
  const store = getPingStore(appState, nodeId);
  if (!store.times.length) {
    $('natPingChart').innerHTML = '';
    return;
  }
  drawAreaChart('natPingChart', 'natPingChartWrap', 'natPingTip', {
    times: store.times,
    seriesA: store.values,
    seriesB: [],
    colorA: 'var(--blue)',
    colorB: 'var(--green)',
    labelA: 'TCP 握手',
    labelB: '',
    maxFixed: null,
    fmtY: (v) => `${v >= 10 ? Math.round(v) : v.toFixed(1)}ms`,
    fmtTip: (v) => fmtPingMs(v),
  });
}

function resolveNatTrafficView(node, exitInfo, alpine) {
  if ((exitInfo?.kind === 'global' || exitInfo?.kind === 'custom') && exitInfo.totalBytes > 0) {
    return {
      hasOfficial: true,
      usedText: exitInfo.billedText || fmtBytes(exitInfo.usedBytes),
      totalText: exitInfo.totalText || fmtBytes(exitInfo.totalBytes),
      remainText: exitInfo.remainText || '',
      percent: Math.min(100, Number(exitInfo.percent || 0)),
      sourceLabel: '宿主机原生计费',
      subNote: exitInfo.cycle ? `周期 ${exitInfo.cycle}` : `剩余 ${exitInfo.remainText || '--'}`,
    };
  }
  const snap = node.trafficSnapshot;
  if (snap && snap.totalBytes > 0) {
    const t = fmtSyncedTime(snap.syncedAt);
    return {
      hasOfficial: true,
      usedText: snap.usedText || fmtBytes(snap.usedBytes),
      totalText: snap.totalText || fmtBytes(snap.totalBytes),
      remainText: '',
      percent: Math.min(100, Number(snap.percent || 0)),
      sourceLabel: snap.source === 'host-billing' ? '宿主机计费' : '仪表盘识别',
      subNote: `${snap.cycleText || `${node.monthlyQuotaGB || '--'} GB 配额`}${t ? ` · ${t}` : ''}`,
    };
  }
  const net = alpine?.data?.network;
  if (net && (net.rxBytes > 0 || net.txBytes > 0)) {
    const totalBi = (net.rxBytes || 0) + (net.txBytes || 0);
    const quotaBytes = (node.monthlyQuotaGB || 100) * (1024 ** 3);
    const pct = Math.min(100, (totalBi / quotaBytes) * 100);
    return {
      hasOfficial: false,
      usedText: fmtBytes(totalBi),
      totalText: `${node.monthlyQuotaGB || 100} GB`,
      remainText: '',
      percent: Number(pct.toFixed(1)),
      sourceLabel: '主机网卡累计',
      subNote: '可点「🪞 一键同步官方流量」同步商家账单',
    };
  }
  return {
    hasOfficial: false,
    usedText: '--',
    totalText: `${node.monthlyQuotaGB || '--'} GB`,
    remainText: '',
    percent: 0,
    sourceLabel: '待同步',
    subNote: '可在续费中心或此处同步官方本月流量',
  };
}

function renderNatHeaderAndCards(appState, node) {
  const isVps = node.nodeRole === NODE_ROLES.vps;
  const roleTag = isVps ? 'VPS' : 'NAT';
  const roleLabel = NODE_ROLE_LABELS[isVps ? 'vps' : 'nat'];
  const providerTag = node.providerName ? ` · ${node.providerName}` : '';
  const flag = countryFlag(node.region);
  const exp = getExpiryMeta(node.expiresAt, node.autoRenew);
  const store = getPingStore(appState, node.id);
  const alpine = getAlpineCache(appState, node.id);
  const exitInfo = getExitCache(appState, node.id).data;
  const cap = getCapCache(appState, node.id).data;
  const last = store.last;
  const sshRtt = alpine.data?.sshLatencyMs || cap?.sshLatencyMs;
  const engineId = cap?.engineType || node.engineProfile?.engineHint || 'sing-box';
  const engineMeta = ENGINE_CATALOG[engineId] || ENGINE_CATALOG['sing-box'];

  $('connDot').className = `dot ${last ? (last.reachable ? 'green' : 'red') : 'orange'}`;
  $('connText').textContent = `${flag} ${node.name} (${roleTag})`;
  $('sbDot').className = `dot ${alpine.data ? (alpine.data.singbox?.active ? 'green' : 'red') : (node.sshPort > 0 ? 'green' : 'blue')}`;
  $('sbText').textContent = alpine.data?.singbox?.active
    ? `${engineMeta.badge} 运行中 · SSH :${node.sshPort}`
    : node.sshPort > 0
      ? `${engineMeta.badge} · SSH :${node.sshPort}`
      : `${engineMeta.badge} · Web 终端托管`;
  $('latChip').textContent = sshRtt
    ? `实测 SSH 往返 ${sshRtt} ms`
    : last
      ? (last.reachable ? `TCP ${fmtPingMs(last.ms)}` : '端口不可达')
      : '待测速';
  $('navLatBadge').textContent = sshRtt
    ? `${sshRtt}ms`
    : last && last.reachable
      ? fmtPingMs(last.ms).replace(' ', '')
      : roleTag;
  $('upChip').textContent = alpine.data?.uptimeSec ? `已运行 ${fmtUptime(alpine.data.uptimeSec)}` : exp.text;
  $('syncChip').textContent = `更新于 ${alpine.timeStr || nowTimeStr()}`;

  $('natTitleLine').textContent = `${flag} ${node.name} · ${node.plan || roleLabel}${providerTag}`;
  $('natSubLine').textContent = node.notes || (isVps
    ? '支持自动探测系统/面板能力、多协议节点管理、成员审计与内置 SSH 交互终端'
    : '支持自动发现宿主机新增出口、多厂家出口适配、协议密码修改与隔离官方终端');

  const pingValText = last ? (last.reachable ? fmtPingMs(last.ms) : '超时') : '--';
  const pingTone = !last
    ? 'gray'
    : !last.reachable
      ? 'red'
      : last.ms < HEALTH_THRESHOLDS.natPingGoodMs
        ? 'green'
        : last.ms < HEALTH_THRESHOLDS.natPingWarnMs
          ? 'orange'
          : 'red';
  $('natLatestPingPill').textContent = last ? (last.reachable ? `${fmtPingMs(last.ms)} · 在线` : '不可达') : '等待测速';
  $('natLatestPingPill').className = `pill num ${pingTone}`;

  const traffic = resolveNatTrafficView(node, exitInfo, alpine);
  const thirdCardTitle = isVps ? '探测引擎与可用协议' : '当前生效家宽出口';
  const thirdCardVal = isVps
    ? (cap?.engineLabel || engineMeta.name)
    : (exitInfo?.currentExit || (node.region === 'JP' ? 'Japan SoftBank 家宽' : '标准直连出口'));
  const thirdCardSub = isVps
    ? (cap ? `已支持 ${(cap.supportedProtocols || []).length} 种协议 · ${cap.initSystem || 'linux'}` : `配置提示：${engineMeta.badge}`)
    : (exitInfo?.kind === 'global' || exitInfo?.kind === 'custom'
      ? `当前倍率 ${exitInfo.multiplier || '1×'} · 动态发现 ${(exitInfo.exits || []).length} 个出口`
      : exitInfo?.kind === 'jp'
        ? '面板原生流量计费（无倍率）'
        : `服务商：${node.providerName || node.providerProfileId || '默认'}`);

  $('natKpiGrid').innerHTML = `
    <div class="sub-panel">
      <div class="card-label">TCP 端口存活与握手</div>
      <div class="hero-num num mt-xs">${esc(pingValText)}</div>
      <div class="sub-note">${node.publicIp && node.servicePort ? `${esc(node.publicIp)}:${node.servicePort}` : '点「编辑」补全公网 IP 与端口'}</div>
    </div>
    <div class="sub-panel">
      <div class="flex-between">
        <span class="card-label">本月流量 · ${esc(traffic.sourceLabel)}</span>
        <span class="pill ${traffic.percent >= 80 ? 'orange' : 'blue'} xs num">${traffic.percent}%</span>
      </div>
      <div class="hero-num-sm num mt-xs">${esc(traffic.usedText)} <span class="hero-unit">/ ${esc(traffic.totalText)}</span></div>
      <div class="sub-progress-track"><div class="sub-progress-fill" style="width:${traffic.percent.toFixed(1)}%"></div></div>
      <div class="sub-note">${esc(traffic.subNote)}</div>
    </div>
    <div class="sub-panel">
      <div class="card-label">${esc(thirdCardTitle)}</div>
      <div class="hero-num-sm mt-xs">${esc(thirdCardVal)}</div>
      <div class="sub-note">${esc(thirdCardSub)}</div>
    </div>
    <div class="sub-panel">
      <div class="card-label">月费与 SSH 连接</div>
      <div class="hero-num-sm num mt-xs">¥${Number(node.priceCny || 0).toFixed(1)}<span class="hero-unit">/月</span> · ${node.sshPort > 0 ? `:${node.sshPort}` : '免SSH'}</div>
      <div class="sub-note"><span class="pill ${exp.tone} xs">${esc(exp.text)}</span> ${sshRtt ? `· 往返 ${sshRtt} ms` : ''}</div>
    </div>
  `;
}

function renderNodeCapabilityCard(appState, node) {
  const card = $('natCapCard');
  const body = $('natCapBody');
  if (!card || !body) return;
  if (!node.sshPort || !node.publicIp) {
    card.classList.add('hidden');
    return;
  }
  card.classList.remove('hidden');
  const cache = getCapCache(appState, node.id);
  const cap = cache.data;
  if (!cap) {
    body.innerHTML = cache.error
      ? `<div class="sub-note text-danger">探测失败：${esc(cache.error)}</div>`
      : '<div class="sub-note">正在自动探测该机器的操作系统、Init 服务、防火墙与已安装代理核心/面板...</div>';
    return;
  }
  const protos = resolveSupportedProtocols(cap, []);
  const eng = ENGINE_CATALOG[cap.engineType] || ENGINE_CATALOG.unknown;
  const writeLabel = cap.writeMode === 'read-write' || cap.writeMode === 'direct-json'
    ? '原子读写 + 自动回滚'
    : cap.writeMode === 'panel-sync' || cap.writeMode === 'panel-api'
      ? '面板同步模式'
      : '只读检视';

  body.innerHTML = `
    <div class="cap-strip mb-sm">
      <span class="pill blue">🖥️ ${esc(cap.os || 'Linux')} (${esc(cap.arch || 'amd64')})</span>
      <span class="pill ${eng.tone}">🧩 ${esc(cap.engineLabel || eng.name)}</span>
      <span class="pill gray">⚙️ ${esc(cap.initSystem || 'init')} · 防火墙 ${esc(cap.firewall || 'none')}</span>
      <span class="pill green">🔒 ${esc(writeLabel)}</span>
      ${node.providerName ? `<span class="pill gray">🏷️ ${esc(node.providerName)}</span>` : ''}
    </div>
    <div class="row-wrap">
      <span class="sub-note">动态适配协议 (${protos.length})：</span>
      ${protos.map((p) => `<span class="pill ${p.tone} xs">${esc(p.shortLabel)}</span>`).join('')}
    </div>
  `;
}

function renderExitControlCard(appState, node) {
  const card = $('natExitCard');
  const adapterType = node.exitAdapter?.adapterType || (node.nodeRole === NODE_ROLES.vps ? 'none' : 'auto_host_api');
  if (!node.sshPort || !node.publicIp || node.nodeRole === NODE_ROLES.vps || adapterType === 'none') {
    card.classList.add('hidden');
    return;
  }

  const cache = getExitCache(appState, node.id);
  const exitInfo = cache.data;
  if (!exitInfo || exitInfo.kind === 'none') {
    if (cache.error) {
      card.classList.remove('hidden');
      card.innerHTML = `<div class="notice-box">读取宿主机多出口状态失败：${esc(cache.error)}</div>`;
    } else {
      card.classList.add('hidden');
    }
    return;
  }

  card.classList.remove('hidden');
  const latItems = appState.natExitLatency[node.id] || [];
  const knownCodes = getKnownExitCodes(appState, node.id);
  const exits = normalizeDynamicExits(exitInfo, latItems, knownCodes);
  const curCode = exitInfo.currentExitCode || '';
  const breakdownRows = (exitInfo.breakdown || []).filter((b) => !/^0\.00\s*B$/i.test(b.usageText));
  const adapterMeta = EXIT_ADAPTER_PRESETS[adapterType] || EXIT_ADAPTER_PRESETS.auto_host_api;

  const isMulti = exitInfo.kind === 'global' || exitInfo.kind === 'custom' || exits.length > 2;
  const subText = (exitInfo.kind === 'global' || exitInfo.kind === 'custom') && exitInfo.totalText
    ? `严格单选互斥 · 已动态发现 <strong>${exits.length}</strong> 个出口 · 已计费 <strong>${esc(exitInfo.billedText || '--')}</strong> / ${esc(exitInfo.totalText)}（剩 <strong>${esc(exitInfo.remainText || '--')}</strong>）`
    : `适配器：${esc(adapterMeta.label)} · 已动态发现 <strong>${exits.length}</strong> 个可用出口`;

  card.innerHTML = `
    <div class="card-head">
      <div>
        <h3 class="card-title-lg">${isMulti ? '🌍 宿主机多出口动态单选与计费' : '🇯🇵 宿主机家宽出口单选与流量同步'}</h3>
        <div class="sub-note">${subText}</div>
      </div>
      <div class="toolbar">
        <button class="btn sm primary" data-action="exit-sync-discover" title="从宿主机实时同步最新可用出口列表（自动发现新增地区）">🔄 同步出口列表</button>
        ${exitInfo.kind === 'jp' ? '<button class="btn sm" data-action="nat-scrape-traffic">🪞 同步官方流量</button>' : ''}
        <button class="btn sm" data-action="exit-latency">⚡ 测全出口延迟</button>
        <button class="btn sm" data-action="exit-diag">🩺 落地 IP 与 AI 体检</button>
        <button class="btn sm" data-action="exit-edit-adapter">⚙️ 适配器</button>
      </div>
    </div>

    <div class="exit-grid mb-md">
      ${exits.map((ex) => {
        const active = curCode === ex.code;
        const latPill = ex.reachable === true && ex.ms !== null
          ? `<span class="pill ${ex.ms < 80 ? 'green' : ex.ms < 160 ? 'blue' : 'orange'} xs num">${Number(ex.ms).toFixed(1)} ms</span>`
          : ex.reachable === false
            ? '<span class="pill red xs">不可用</span>'
            : '';
        return `
          <button class="exit-tile ${active ? 'selected' : ''}" data-action="exit-switch" data-code="${esc(ex.code)}" data-label="${esc(ex.label)}" data-mult="${esc(ex.mult)}">
            <div class="exit-tile-main">
              <div class="exit-tile-title">
                ${ex.flag} ${esc(ex.label)}
                <span class="pill gray xs num">${esc(ex.mult)}</span>
                ${ex.isNew ? '<span class="pill green xs exit-new-badge">✨ 新发现</span>' : ''}
              </div>
              <div class="exit-tile-sub num">
                ${isMulti ? `本期实耗：${esc(ex.usageText)}` : esc(ex.mult)}${active ? ' · 当前生效出口' : ''}
              </div>
            </div>
            <div class="exit-tile-right">
              ${latPill}
              ${active ? '<span class="pill blue xs">● 当前</span>' : '<span class="pill gray xs">切换</span>'}
            </div>
          </button>
        `;
      }).join('')}
    </div>

    ${breakdownRows.length ? `
      <div class="sub-note mb-xs">已产生流量的地区实耗明细（${esc(exitInfo.cycle || '')}）：</div>
      <div class="port-grid">
        ${breakdownRows.map((b) => `<div class="port-chip"><strong>${esc(b.label)}</strong><span class="mono num">${esc(b.usageText)} × ${esc(b.multiplier)}</span></div>`).join('')}
      </div>
    ` : ''}
  `;
}

function renderAlpineCard(node, cache) {
  const box = $('natAlpineBody');
  const isVps = node.nodeRole === NODE_ROLES.vps;
  if ($('natPingCardTitle')) {
    $('natPingCardTitle').textContent = isVps ? 'VPS 公网端口实时延迟 (ms)' : 'NAT 公网映射端口实时延迟 (ms)';
  }
  if ($('natAlpineCardTitle')) {
    $('natAlpineCardTitle').textContent = isVps ? 'VPS 轻量 POSIX 托管（可选 SSH）' : 'Alpine 轻量深度托管（可选 SSH）';
  }
  if (!node.sshPort || !node.publicIp) {
    $('natAlpineSub').textContent = '当前为免端口标准模式（零配置开箱即用）';
    box.innerHTML = `
      <div class="ios-list mb-md">
        <div class="ios-row">
          <div>
            <div class="ios-row-title">方式 A：直接用官方 Web 终端管理（推荐）</div>
            <div class="ios-row-desc">无需多占端口映射，点击上方「官方后台」即可在隔离窗口内直接操作远端实例。</div>
          </div>
          <button class="btn sm primary" data-action="nat-open-web">打开终端</button>
        </div>
        <div class="ios-row">
          <div>
            <div class="ios-row-title">方式 B：填写公网 SSH 端口解锁实时监控、能力探测与多出口单选</div>
            <div class="ios-row-desc">在机器编辑中补全公网 IP 与 SSH 端口，即可直控任意新增出口、修改协议密码与查流量。</div>
          </div>
          <button class="btn sm" data-action="nat-edit-inline">去填写</button>
        </div>
      </div>
    `;
    return;
  }

  $('natAlpineSub').textContent = `SSH 直连 ${node.publicIp}:${node.sshPort}（30秒静默节流更新${cache.timeStr ? ` · 上次 ${cache.timeStr}` : ''}）`;

  if (cache.data) {
    const res = cache.data;
    const sb = res.singbox || {};
    box.innerHTML = `
      <div class="ios-list mb-md">
        <div class="ios-row"><span class="ios-row-title">系统与运行时间</span><span class="mono">${esc(res.os)} · ${fmtUptime(res.uptimeSec)}</span></div>
        <div class="ios-row"><span class="ios-row-title">CPU / 内存 / 硬盘</span><span class="mono num">CPU ${res.cpuPercent}% · 内存 ${fmtBytes(res.memory.used)}/${fmtBytes(res.memory.total)} · 盘 ${res.disk.percent}%</span></div>
        <div class="ios-row"><span class="ios-row-title">代理核心进程</span><span class="pill ${sb.active ? 'green' : 'red'}">${sb.active ? `运行中 (${fmtBytes(sb.memoryBytes)})` : '未运行'}</span></div>
        <div class="ios-row"><span class="ios-row-title">核心版本</span><span class="mono">${esc(sb.version || '--')}</span></div>
      </div>
      ${cache.error ? `<div class="sub-note text-danger mb-sm">最近一次后台静默刷新波动：${esc(cache.error)}（已保留上次正常数据）</div>` : ''}
      <div class="toolbar">
        <button class="btn sm" data-action="nat-alpine-act" data-act="check">✅ 语法校验</button>
        <button class="btn sm" data-action="nat-alpine-act" data-act="restart">🔁 重启服务</button>
        <button class="btn sm" data-action="nat-alpine-act" data-act="ports">🔌 监听端口</button>
        <button class="btn sm" data-action="nat-goto-sb">🧩 ${isVps ? '协议与引擎管理' : '改协议/密码'}</button>
      </div>
    `;
    return;
  }

  if (cache.error) {
    box.innerHTML = `<div class="notice-box">连接远端 SSH 失败：${esc(cache.error)}（你仍可直接使用上方「官方后台」）</div>`;
    return;
  }

  box.innerHTML = '<div class="sub-note">首次拉取远端实时指标中...</div>';
}

export async function loadNodeCapabilities(appState, node, force = false) {
  const seq = appState.navSeq;
  const cache = getCapCache(appState, node.id);
  renderNodeCapabilityCard(appState, node);
  if (!node.sshPort || !node.publicIp) return;
  const now = Date.now();
  if (!force && cache.fetchedAt > 0 && now - cache.fetchedAt < CAPABILITY_CACHE_TTL_MS) {
    return;
  }
  if (inFlightCap.has(node.id)) return;
  inFlightCap.add(node.id);
  try {
    const res = await invokeCmd('probe_node_capabilities', { nodeId: node.id });
    cache.data = res;
    cache.error = null;
    cache.fetchedAt = Date.now();
  } catch (err) {
    cache.error = err.message;
    cache.fetchedAt = Date.now();
  } finally {
    inFlightCap.delete(node.id);
    if (appState.activeNodeId === node.id && appState.navSeq === seq) {
      renderNatHeaderAndCards(appState, node);
      renderNodeCapabilityCard(appState, node);
    }
  }
}

async function loadAlpineMetrics(appState, node, force = false) {
  const seq = appState.navSeq;
  const cache = getAlpineCache(appState, node.id);
  renderAlpineCard(node, cache);
  if (!node.sshPort || !node.publicIp) return;

  const now = Date.now();
  if (!force && cache.fetchedAt > 0 && now - cache.fetchedAt < NAT_ALPINE_MIN_POLL_MS) {
    return;
  }
  if (inFlightAlpine.has(node.id)) return;
  inFlightAlpine.add(node.id);

  try {
    const res = await invokeCmd('get_nat_alpine_overview', { nodeId: node.id });
    cache.data = res;
    cache.error = null;
    cache.fetchedAt = Date.now();
    cache.timeStr = nowTimeStr();
  } catch (err) {
    cache.error = err.message;
    cache.fetchedAt = Date.now();
  } finally {
    inFlightAlpine.delete(node.id);
    if (appState.activeNodeId === node.id && appState.navSeq === seq) {
      renderNatHeaderAndCards(appState, node);
      renderAlpineCard(node, cache);
    }
  }
}

async function loadExitStatus(appState, node, force = false, discoverNew = false) {
  const seq = appState.navSeq;
  const adapterType = node.exitAdapter?.adapterType || (node.nodeRole === NODE_ROLES.vps ? 'none' : 'auto_host_api');
  const cache = getExitCache(appState, node.id);
  renderExitControlCard(appState, node);
  if (!node.sshPort || !node.publicIp || node.nodeRole === NODE_ROLES.vps || adapterType === 'none') return;

  const now = Date.now();
  if (!force && !discoverNew && cache.fetchedAt > 0 && now - cache.fetchedAt < NAT_ALPINE_MIN_POLL_MS) {
    return;
  }
  if (inFlightExit.has(node.id)) return;
  inFlightExit.add(node.id);

  try {
    const prevKnown = getKnownExitCodes(appState, node.id);
    const prevExits = cache.data ? normalizeDynamicExits(cache.data, appState.natExitLatency[node.id] || []) : [];
    if (prevKnown.size === 0 && prevExits.length > 0) {
      prevExits.forEach((e) => prevKnown.add(e.code));
    }

    const res = await invokeCmd('get_nat_exit_status', { nodeId: node.id, discoverNew });
    cache.data = res;
    cache.error = null;
    cache.fetchedAt = Date.now();

    const nextExits = normalizeDynamicExits(res, appState.natExitLatency[node.id] || [], prevKnown);
    const newlyFound = nextExits.filter((e) => e.isNew);
    if (discoverNew && newlyFound.length > 0) {
      showToast(`已从宿主机发现 ${newlyFound.length} 个新出口：${newlyFound.map((e) => `${e.flag} ${e.label}`).join('、')}`);
    } else if (discoverNew) {
      showToast(`已同步宿主机出口列表（共 ${nextExits.length} 个可用出口）`);
    }
    if (prevKnown.size === 0) {
      nextExits.forEach((e) => prevKnown.add(e.code));
    }

    if ((res.kind === 'global' || res.kind === 'custom') && res.totalBytes > 0) {
      node.trafficSnapshot = {
        usedBytes: res.usedBytes,
        totalBytes: res.totalBytes,
        usedText: res.billedText,
        totalText: res.totalText,
        percent: res.percent,
        cycleText: res.cycle || '',
        expiresAt: res.expiresAt || '',
        syncedAt: String(Math.floor(Date.now() / 1000)),
        source: 'host-billing',
      };
    } else if (res.kind === 'jp' && node.portalUrl) {
      const stale = Date.now() - (lastAutoTrafficAt[node.id] || 0) > 600000;
      if ((force || stale) && !inFlightAutoTraffic.has(node.id)) {
        inFlightAutoTraffic.add(node.id);
        lastAutoTrafficAt[node.id] = Date.now();
        invokeCmd('sync_dashboard_traffic', { targetKind: 'nat', targetId: node.id, silentOnly: true })
          .then((syncRes) => {
            if (!syncRes.needsWindowReady && syncRes.config) {
              appState.localConfig = syncRes.config;
              const fresh = getActiveNatNode(appState);
              if (fresh && fresh.id === node.id && appState.navSeq === seq) renderNatHeaderAndCards(appState, fresh);
            }
          })
          .catch(() => {})
          .finally(() => inFlightAutoTraffic.delete(node.id));
      }
    }
  } catch (err) {
    cache.error = err.message;
    cache.fetchedAt = Date.now();
  } finally {
    inFlightExit.delete(node.id);
    if (appState.activeNodeId === node.id && appState.navSeq === seq) {
      renderNatHeaderAndCards(appState, node);
      renderExitControlCard(appState, node);
    }
  }
}

export async function pingActiveNat(appState, node) {
  const seq = appState.navSeq;
  if (!node.publicIp || !node.servicePort) {
    $('natPingNote').textContent = '尚未填写公网 IP 与服务端口，点「编辑」补充后自动开启实时 TCP 测速';
    renderNatHeaderAndCards(appState, node);
    return;
  }
  if (inFlightPing.has(node.id)) return;
  inFlightPing.add(node.id);

  try {
    const res = await invokeCmd('tcp_ping_host', { host: node.publicIp, port: Number(node.servicePort) });
    const store = getPingStore(appState, node.id);
    store.last = res;
    if (res.reachable) {
      store.times.push(nowTimeStr());
      store.values.push(Number(res.ms));
      if (store.times.length > MAX_HISTORY_POINTS) {
        store.times.shift();
        store.values.shift();
      }
    }
    if (appState.activeNodeId === node.id && appState.navSeq === seq) {
      const tunHint = res.reachable && res.ms < 2 ? '（本机 TUN 代理快速接管握手）' : '';
      $('natPingNote').textContent = res.reachable
        ? `实测 ${node.publicIp}:${node.servicePort} TCP 通畅（最新 ${fmtPingMs(res.ms)}）${tunHint}`
        : `实测 ${node.publicIp}:${node.servicePort} 失败：${res.error || '不可达'}`;
      renderNatHeaderAndCards(appState, node);
      renderNatPingChart(appState, node.id);
    }
  } catch (err) {
    showToast(err.message, true);
  } finally {
    inFlightPing.delete(node.id);
  }
}

export async function loadNatOverview(appState, forceAlpine = false) {
  const node = getActiveNatNode(appState);
  if (!node) return;
  renderNatHeaderAndCards(appState, node);
  renderNodeCapabilityCard(appState, node);
  renderExitControlCard(appState, node);
  renderNatPingChart(appState, node.id);
  await Promise.all([
    pingActiveNat(appState, node),
    loadAlpineMetrics(appState, node, forceAlpine),
    loadNodeCapabilities(appState, node, forceAlpine),
    loadExitStatus(appState, node, forceAlpine, false),
  ]);
}

export function initNatOverviewEvents(appState, { openNatEditor, switchTab, openTerminalSb }) {
  $('natOpenPtyBtn')?.addEventListener('click', () => openTerminalSb());
  $('natQuickAuditBtn')?.addEventListener('click', () => switchTab('audit'));
  $('natQuickSbBtn')?.addEventListener('click', () => switchTab('singbox'));

  $('natProbeCapBtn')?.addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    const node = getActiveNatNode(appState);
    if (!node) return;
    await loadNodeCapabilities(appState, node, true);
    showToast(`已完成「${node.name}」系统与协议能力探测`);
  }));

  $('natOpenTerminalBtn').addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    const node = getActiveNatNode(appState);
    if (!node) return;
    if (!node.portalUrl) return showToast('请先在「编辑」中填写官方控制台 URL', true);
    try {
      await invokeCmd('open_account_window', {
        profileId: node.providerProfileId || 'nat_main',
        title: `${node.name} · 控制台`,
        url: node.portalUrl || DEFAULT_NAT_PORTAL_URL,
      });
    } catch (err) {
      showToast(err.message, true);
    }
  }));

  $('natPingBtn').addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    const node = getActiveNatNode(appState);
    if (node) await pingActiveNat(appState, node);
  }));

  $('natCopyAddrBtn').addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    const node = getActiveNatNode(appState);
    if (!node) return;
    try {
      if (node.sshPort > 0 && node.publicIp) {
        const cfg = await invokeCmd('get_nat_alpine_config', { nodeId: node.id });
        const firstInb = (cfg.inbounds || [])[0];
        if (firstInb) {
          const link = buildStandardNodeLink(firstInb, cfg.host || node.publicIp, cfg.publicKey || '', node.name);
          await copyToClipboard(link);
          showToast(`已按 ${String(firstInb.type || '').toUpperCase()} 协议复制「${node.name}」标准分享链接`);
          return;
        }
      }
      const text = node.shareLink || (node.publicIp && node.servicePort ? `${node.publicIp}:${node.servicePort}` : node.portalUrl);
      if (!text) return showToast('尚未填写分享链接或公网端口', true);
      await copyToClipboard(text);
      showToast(node.shareLink ? '已复制节点分享链接' : '已复制公网连接地址');
    } catch (err) {
      showToast(err.message, true);
    }
  }));

  $('natEditCurBtn').addEventListener('click', () => {
    const node = getActiveNatNode(appState);
    if (node) openNatEditor(node.id);
  });

  $('natAlpineRefreshBtn').addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    const node = getActiveNatNode(appState);
    if (node) {
      await Promise.all([
        loadAlpineMetrics(appState, node, true),
        loadNodeCapabilities(appState, node, true),
        loadExitStatus(appState, node, true, false),
      ]);
    }
  }));

  $('closeExitDiagBtn').addEventListener('click', () => closeModal('exitDiagModal'));
  $('copyExitDiagBtn').addEventListener('click', async () => {
    try {
      await copyToClipboard(lastDiagText);
      showToast('体检报告已复制到剪贴板');
    } catch (err) {
      showToast(err.message, true);
    }
  });

  $('natExitCard').addEventListener('click', async (ev) => {
    const btn = ev.target.closest('[data-action]');
    if (!btn) return;
    const node = getActiveNatNode(appState);
    if (!node) return;
    const act = btn.dataset.action;

    if (act === 'exit-refresh' || act === 'exit-sync-discover') {
      await withButtonLoading(btn, () => loadExitStatus(appState, node, true, true));
    } else if (act === 'exit-edit-adapter') {
      openNatEditor(node.id);
    } else if (act === 'exit-latency') {
      await withButtonLoading(btn, async () => {
        try {
          const res = await invokeCmd('get_nat_exit_latency', { nodeId: node.id });
          appState.natExitLatency[node.id] = res.items || [];
          renderExitControlCard(appState, node);
          showToast('宿主机 → 全出口延迟测速完成');
        } catch (err) {
          showToast(err.message, true);
        }
      });
    } else if (act === 'exit-diag') {
      $('exitDiagTitle').textContent = `🩺 ${node.name} · 落地 IP 与 AI 网站体检`;
      $('exitDiagBody').innerHTML = '<div class="sub-note empty-cell">正在向宿主机发起实时出口与 AI 网站检测（多出口约 20-45 秒，请稍候）...</div>';
      lastDiagText = '';
      openModal('exitDiagModal');
      try {
        const res = await invokeCmd('run_nat_exit_diag', { nodeId: node.id });
        lastDiagText = res.rawText || '(无返回输出)';
        $('exitDiagBody').innerHTML = `
          <div class="sub-note mb-sm">检测完成，耗时 ${(Number(res.elapsedMs || 0) / 1000).toFixed(1)} 秒</div>
          <pre class="terminal medium">${esc(lastDiagText)}</pre>
        `;
      } catch (err) {
        $('exitDiagBody').innerHTML = `<div class="notice-box">体检失败：${esc(err.message)}</div>`;
      }
    } else if (act === 'exit-switch') {
      const code = btn.dataset.code;
      const label = btn.dataset.label;
      const mult = btn.dataset.mult;
      const curCode = getExitCache(appState, node.id).data?.currentExitCode;
      if (code === curCode) {
        showToast(`当前已处于「${label}」`);
        return;
      }
      const ok = await confirmDialog({
        title: `切换家宽出口至「${label}」`,
        message: `将把 ${node.name} 的唯一出口切换为「${label}」（${mult}），原出口连接会平滑切换至新落地 IP，确认继续？`,
        confirmText: '确认切换',
        danger: false,
      });
      if (!ok) return;
      await withButtonLoading(btn, async () => {
        try {
          const res = await invokeCmd('switch_nat_exit_cmd', { nodeId: node.id, exitCode: code });
          const cache = getExitCache(appState, node.id);
          cache.data = res;
          cache.error = null;
          cache.fetchedAt = Date.now();
          renderNatHeaderAndCards(appState, node);
          renderExitControlCard(appState, node);
          showToast(`已成功切换出口为「${res.currentExit || label}」`);
        } catch (err) {
          showToast(err.message, true);
        }
      });
    } else if (act === 'nat-scrape-traffic') {
      await withButtonLoading(btn, async () => {
        try {
          const res = await invokeCmd('sync_dashboard_traffic', { targetKind: 'nat', targetId: node.id });
          if (res.needsWindowReady) {
            showToast(res.message);
            return;
          }
          if (res.config) appState.localConfig = res.config;
          const fresh = getActiveNatNode(appState);
          if (fresh) renderNatHeaderAndCards(appState, fresh);
          showToast(`已同步官方流量：${res.snapshot.usedText} / ${res.snapshot.totalText}`);
        } catch (err) {
          showToast(err.message, true);
        }
      });
    }
  });

  $('natAlpineBody').addEventListener('click', async (ev) => {
    const btn = ev.target.closest('[data-action]');
    if (!btn) return;
    const node = getActiveNatNode(appState);
    if (!node) return;
    if (btn.dataset.action === 'nat-open-web') {
      $('natOpenTerminalBtn').click();
    } else if (btn.dataset.action === 'nat-edit-inline') {
      openNatEditor(node.id);
    } else if (btn.dataset.action === 'nat-goto-sb') {
      switchTab('singbox');
    } else if (btn.dataset.action === 'nat-alpine-act') {
      const act = btn.dataset.act;
      await withButtonLoading(btn, async () => {
        try {
          const res = await invokeCmd('run_nat_alpine_action', { nodeId: node.id, action: act });
          showToast(res.output || '执行完成');
        } catch (err) {
          showToast(err.message, true);
        }
      });
    }
  });
}
