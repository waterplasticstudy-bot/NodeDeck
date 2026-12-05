/**
 * 成员流量与实时在线监控页（统一独立 VPS 长连接与 POSIX 降级统计）
 */

import { closeModal, confirmDialog, openModal } from '../components/modal.js';
import { showToast } from '../components/toast.js';
import {
  DEFAULT_NAT_PORTAL_URL,
  DEFAULT_POLL_MS,
  AUDIT_RECENT_LIMIT,
  AUDIT_RECENT_TTL_MS,
  DOMESTIC_LEAK_DOMAIN_RE,
  HEALTH_THRESHOLDS,
  MAIN_VPS_NODE_ID,
  MEMBER_COLORS,
  POST_MUTATION_REFRESH_MS,
} from '../constants/ui-constants.js';
import { invokeCmd, withButtonLoading } from '../utils/bridge.js';
import { annotateHost, countSubnets24, countryFlag, esc, fmtBytes, fmtRate, nowTimeStr } from '../utils/format.js';
import { getManagedNode, isMonitorOnlyNode, isUnifiedVpsNode, normalizeNodePool } from '../utils/node-pool.js';
import { getActiveNatNode } from './nat-overview.js';

const $ = (id) => document.getElementById(id);
let activeQuotaCtx = null;
let hopRequestSeq = 0;
let hopPaused = false;
let hopSnapshots = null;
let hopTimer = null;
let hopInFlight = null;

function availableHopNodes(appState) {
  return normalizeNodePool(appState.localConfig).filter((node) =>
    isUnifiedVpsNode(appState.localConfig, node.id, appState.vpsNoPythonIds));
}

function normalizeAddress(value) {
  return String(value || '').trim().replace(/^\[|\]$/g, '').toLowerCase().replace(/\.$/, '');
}

function targetsMachine(connection, machine) {
  const address = normalizeAddress(machine?.host);
  return Boolean(address && [connection.destIP, connection.host].some((value) => normalizeAddress(value) === address));
}

function localInfrastructure(connection, current) {
  const host = normalizeAddress(connection.destIP || connection.host);
  const octets = host.split('.');
  const loopback = host === 'localhost' || /^::0*1$/.test(host) || (octets.length === 4 && Number(octets[0]) === 127);
  return loopback || (Number(connection.port) === Number(current?.sshPort) && targetsMachine(connection, current));
}

/** 仅根据当前连接观测与受管主机地址标注链路，不从 SNI 推断真实目的 IP。 */
export function describeAuditConnection(config, currentId, connection, wgTunnel = null) {
  const pool = normalizeNodePool(config);
  const current = pool.find((node) => node.id === currentId);
  const destination = pool.find((node) => node.id !== currentId && node.nodeRole === 'vps' && targetsMachine(connection, node));
  const source = pool.find((node) => node.nodeRole === 'vps' && normalizeAddress(node.host) === normalizeAddress(connection.sourceIP));
  const result = { sourceLabel: '', sourceTone: 'gray', targetLabel: '', targetTone: 'gray', directEgress: false, domesticLeak: false };
  const wgFullTunnel = Boolean(wgTunnel?.active && wgTunnel.role === 'client_full_tunnel');
  if (current?.topologyRole === 'front') {
    if (destination?.topologyRole === 'landing') {
      result.targetLabel = `➡️ 转发至 落地·${destination.name} (${connection.destIP || destination.host}:${connection.port})`;
      result.targetTone = 'teal';
    } else if (wgFullTunnel && !localInfrastructure(connection, current)) {
      result.targetLabel = `🛡️ 经 WG 全隧道 (${wgTunnel.interface}) 出站`;
      result.targetTone = 'teal';
    } else if (!destination && !localInfrastructure(connection, current)) {
      result.targetLabel = '⚠️ 前置直出公网';
      result.targetTone = 'orange';
      result.directEgress = true;
    }
  }
  if (current?.topologyRole === 'landing') {
    result.sourceLabel = source?.topologyRole === 'front' ? `🚀 来自 前置·${source.name}` : '🌐 外部/机场来源';
    result.sourceTone = source?.topologyRole === 'front' ? 'blue' : 'gray';
    result.domesticLeak = DOMESTIC_LEAK_DOMAIN_RE.test(String(connection.host || ''));
    if (result.domesticLeak) {
      result.targetLabel = '🇨🇳 疑似国内绕流';
      result.targetTone = 'orange';
    }
  }
  return result;
}

/** 基于按连接 ID 增量差值计算全机与各成员实时上下行速率（字节/秒），连接断开不会产生负数或倒退。 */
export function computeAuditRates(appState, nodeId, data, now = Date.now()) {
  appState.auditRatePrev ??= new Map();
  const prev = appState.auditRatePrev.get(nodeId) || null;
  const currConns = new Map();
  for (const c of data?.connections || []) {
    const cid = String(c.id || '');
    if (!cid) continue;
    currConns.set(cid, {
      user: c.user || '未标注',
      upload: Number(c.upload || 0),
      download: Number(c.download || 0),
    });
  }
  const uploadTotal = Number(data?.uploadTotal || 0);
  const downloadTotal = Number(data?.downloadTotal || 0);
  const result = { hasSample: false, totalUpBps: 0, totalDownBps: 0, users: {} };

  if (prev && now > prev.ts) {
    const dt = (now - prev.ts) / 1000;
    if (dt >= 0.4) {
      result.hasSample = true;
      if (uploadTotal >= prev.uploadTotal) {
        result.totalUpBps = Math.round((uploadTotal - prev.uploadTotal) / dt);
      }
      if (downloadTotal >= prev.downloadTotal) {
        result.totalDownBps = Math.round((downloadTotal - prev.downloadTotal) / dt);
      }
      for (const [cid, curr] of currConns) {
        const old = prev.conns.get(cid);
        const du = old ? (curr.upload >= old.upload ? curr.upload - old.upload : curr.upload) : curr.upload;
        const dd = old ? (curr.download >= old.download ? curr.download - old.download : curr.download) : curr.download;
        const slot = result.users[curr.user] || (result.users[curr.user] = { upBps: 0, downBps: 0 });
        slot.upBps += du / dt;
        slot.downBps += dd / dt;
      }
      for (const slot of Object.values(result.users)) {
        slot.upBps = Math.round(slot.upBps);
        slot.downBps = Math.round(slot.downBps);
      }
    }
  }
  appState.auditRatePrev.set(nodeId, { ts: now, uploadTotal, downloadTotal, conns: currConns });
  return result;
}

/** 最近连接按节点隔离，断开后保留有限时间。仅在成功响应时更新活动状态。 */
export function mergeRecentConnections(appState, nodeId, connections, now = Date.now()) {
  appState.auditRecentConnections ??= new Map();
  const previous = appState.auditRecentConnections.get(nodeId) || new Map();
  const next = new Map();
  for (const [key, row] of previous) {
    if (now - row.lastSeen <= AUDIT_RECENT_TTL_MS) next.set(key, { ...row, ended: true });
  }
  for (const connection of connections || []) {
    const key = String(connection.id || `${connection.user}|${connection.sourceIP}|${connection.destIP}|${connection.host}|${connection.port}|${connection.network}`);
    next.set(key, { ...connection, lastSeen: now, ended: false });
  }
  const rows = [...next.entries()].sort((a, b) => b[1].lastSeen - a[1].lastSeen).slice(0, AUDIT_RECENT_LIMIT);
  const bounded = new Map(rows);
  appState.auditRecentConnections.set(nodeId, bounded);
  return [...bounded.values()];
}

async function auditInvoke(appState, nodeId, command, args, fallback) {
  if (!getManagedNode(appState.localConfig, nodeId)) throw new Error('当前节点已解绑，请重新选择机器');
  if (isUnifiedVpsNode(appState.localConfig, nodeId, appState.vpsNoPythonIds)) {
    try {
      return await invokeCmd(command, { ...args, nodeId });
    } catch (err) {
      if (!(err.code === 'NO_PYTHON3' || String(err.message).includes('NO_PYTHON3')) || nodeId === MAIN_VPS_NODE_ID) throw err;
      appState.vpsNoPythonIds ??= new Set();
      appState.vpsNoPythonIds.add(nodeId);
    }
  }
  return invokeCmd(fallback, { ...args, nodeId });
}

export function renderConnectionsTable(appState) {
  const data = appState.auditData;
  if (!data) return;
  const uf = $('auditUserFilter').value;
  const kw = $('auditSearch').value.trim().toLowerCase();
  const hideSsh = $('hideSelfSsh').checked;
  const current = getManagedNode(appState.localConfig, appState.activeNodeId);

  const source = appState.auditConnPaused && appState.auditPausedNodeId === appState.activeNodeId
    ? (appState.auditPausedConnections || []).filter((row) => appState.auditConnWindow === 'recent' || !row.ended)
    : appState.auditConnWindow === 'recent'
      ? [...(appState.auditRecentConnections?.get(appState.activeNodeId)?.values() || [])].filter((row) => !row.ended || Date.now() - row.lastSeen <= AUDIT_RECENT_TTL_MS)
      : data.connections || [];
  const list = source.filter((c) => {
    if (hideSsh && current && Number(c.port) === Number(current.sshPort) && targetsMachine(c, current)) return false;
    if (uf && c.user !== uf) return false;
    if (kw && !`${c.host}:${c.port} ${c.destIP || ''} ${c.sourceIP} ${c.user}`.toLowerCase().includes(kw)) return false;
    return true;
  });

  $('connCountTag').textContent = `${list.length} 条`;
  $('connTableBody').innerHTML = list.map((c) => {
    const isOwnSsh = Number(c.port) === Number(current?.sshPort) && targetsMachine(c, current);
    const tag = isOwnSsh ? { label: '本机面板 SSH', cls: 'gray' } : annotateHost(c.host, 0);
    const route = describeAuditConnection(appState.localConfig, appState.activeNodeId, c, data.wgTunnel || null);
    return `
      <tr class="${c.suspicious ? 'suspicious' : ''} ${c.ended ? 'audit-ended' : ''}">
        <td><strong>${esc(c.user)}</strong></td>
        <td class="mono">${esc(c.sourceIP)}${route.sourceLabel ? `<div><span class="pill ${route.sourceTone}">${esc(route.sourceLabel)}</span></div>` : ''}</td>
        <td class="mono">
          ${esc(c.host)}:${esc(c.port)}
          ${c.destIP && c.destIP !== c.host ? `<div class="sub-note">目的 IP ${esc(c.destIP)}</div>` : ''}
          ${tag ? `<span class="pill ${tag.cls} ml-sm">${tag.label}</span>` : ''}
          ${c.suspicious ? '<span class="pill red ml-sm">⚠️ 定位域</span>' : ''}
          ${route.targetLabel ? `<div><span class="pill ${route.targetTone}" title="${route.domesticLeak ? '请排查客户端全局模式与国内规则集是否加载' : '根据当前观测的主机名和目的 IP 匹配受管机器'}">${esc(route.targetLabel)}</span></div>` : ''}
        </td>
        <td><span class="pill gray">${esc(String(c.network || '').toUpperCase())}</span></td>
        <td class="mono num">↑ ${fmtBytes(c.upload)} / ↓ ${fmtBytes(c.download)}</td>
        <td>${c.ended ? '<span class="pill gray">已结束</span>' : ''}<button class="btn sm danger" data-action="vps-close" data-node="${esc(appState.activeNodeId)}" data-id="${esc(c.id)}" ${c.ended ? 'disabled' : ''}>掐断</button></td>
      </tr>
    `;
  }).join('') || '<tr><td colspan="6" class="empty-cell">当前无匹配的活跃连接</td></tr>';
}

export async function loadAudit(appState, { silent = false } = {}) {
  const nodeId = appState.activeNodeId;
  const navSeq = appState.navSeq;
  const loadSeq = appState.auditLoadSeq = (appState.auditLoadSeq || 0) + 1;
  const isVps = isUnifiedVpsNode(appState.localConfig, nodeId, appState.vpsNoPythonIds);
  const nat = isVps ? null : getActiveNatNode(appState);
  const current = getManagedNode(appState.localConfig, nodeId);
  const previousNodeId = appState.auditRenderedNodeId;
  const keepFrame = previousNodeId === nodeId && Boolean(appState.auditData?.enabled);
  const sameNodeSilent = silent && keepFrame;
  if (!keepFrame) {
    appState.auditData = null;
    appState.auditRenderedNodeId = '';
    $('auditOnBox').classList.add('hidden');
    $('auditOffBox')?.classList.add('hidden');
    if ($('auditControls')) $('auditControls').innerHTML = '';
    if ($('auditUserCards')) $('auditUserCards').innerHTML = '';
    if ($('connTableBody')) $('connTableBody').innerHTML = '';
  }
  if (previousNodeId !== nodeId) {
    appState.auditConnPaused = false;
    appState.auditPausedConnections = null;
    $('auditConnPauseBtn').textContent = '⏸️ 暂停刷新';
    $('auditConnPauseBtn').classList.remove('primary');
  }
  $('auditHopOpenBtn').classList.toggle('hidden', availableHopNodes(appState).length < 2);
  $('hideSelfSshLabel').textContent = `隐藏面板自身 SSH (:${current?.sshPort || '--'})`;
  if (!current) {
    $('vpsAuditPane').classList.add('hidden');
    $('natAuditPane').classList.remove('hidden');
    $('natAuditPane').innerHTML = '<div class="card empty-state-box">请先添加或选择机器，再查看流量审计</div>';
    return;
  }

  if (!isVps && (!nat || !nat.sshPort || !nat.publicIp)) {
    $('vpsAuditPane').classList.add('hidden');
    $('natAuditPane').classList.remove('hidden');
    const flag = nat ? countryFlag(nat.region) : '🌐';
    const nodeLabel = nat ? `${flag} ${esc(nat.name)}` : '当前 NAT 节点';
    $('natAuditPane').innerHTML = `
      <div class="card empty-state-box">
        <div class="empty-state-icon">🕵️</div>
        <h3 class="card-title-lg mb-sm">${nodeLabel} 需先配置公网 SSH 端口</h3>
        <p class="sub-note empty-state-desc">
          配置 Alpine SSH 端口后即可一键为该 NAT 开启仅监听 <code>127.0.0.1:19091</code> 的零公网暴露在线连接与用户流量监控。
        </p>
        <div class="toolbar toolbar-center">
          <button class="btn primary" data-action="audit-goto-vps">🖥️ 切回主 VPS 查看审计</button>
          <button class="btn" data-action="audit-nat-web">🖥️ 打开该 NAT 官方终端</button>
        </div>
      </div>
    `;
    return;
  }

  $('natAuditPane').classList.add('hidden');
  $('vpsAuditPane').classList.remove('hidden');
  $('auditLogHistoryCard').classList.toggle('hidden', !isVps);

  if (isVps) {
    $('auditScopeTitle').textContent = `${current?.name || '独立 VPS'} · 按成员实时流量与防外泄审计`;
    $('auditScopeSub').textContent = '同一成员并发出现 ≥3 个不同 /24 网段自动标红预警（智能识别前置同段多 IP 负载均衡）';
    $('auditOffTitle').textContent = '尚未开启当前 VPS 本地统计接口';
    $('auditOffDesc').innerHTML = '开启后仅监听在服务器 <code>127.0.0.1</code>（带随机 32 位密钥），公网零暴露，同时自动写入按成员归属的 <code>auth_user</code> 路由标记。';
  } else {
    const flag = countryFlag(nat.region);
    $('auditScopeTitle').textContent = `${flag} ${nat.name} · Alpine NAT 实时在线与用户流量监控`;
    $('auditScopeSub').textContent = '仅在容器内监听 127.0.0.1:19091 本地统计接口，公网零暴露，随时查看谁正在连这台 NAT';
    $('auditOffTitle').textContent = `尚未开启「${nat.name}」本地在线统计`;
    $('auditOffDesc').innerHTML = '开启后仅在 NAT 容器内部监听 <code>127.0.0.1:19091</code>（带随机 32 位密钥），绝不占用公网端口映射，可随时一键关闭。';
  }

  try {
    const { data } = await auditInvoke(appState, nodeId, 'get_audit', {}, 'get_nat_alpine_audit');
    if (appState.activeNodeId !== nodeId || appState.auditLoadSeq !== loadSeq || appState.navSeq !== navSeq) return;
    if (isVps && appState.vpsNoPythonIds?.has(nodeId)) return loadAudit(appState);
    if (data?.apiError) throw new Error(data.apiError);
    if (!data || typeof data.enabled !== 'boolean' || !Array.isArray(data.connections)) throw new Error('审计响应不完整，请重试');
    appState.auditData = data;
    appState.auditRenderedNodeId = nodeId;
    mergeRecentConnections(appState, nodeId, data.connections || []);
    const totalActive = Object.values(data.userSummary || {}).reduce((sum, user) => sum + (Number(user.activeConnections) || 0), 0);
    $('navConnBadge').textContent = String(data.enabled ? Math.max(totalActive, data.connections.length) : 0);
    $('syncChip').textContent = `更新于 ${nowTimeStr()}`;
    if (/等待|同步中|未连接/.test($('connText').textContent)) {
      $('connText').textContent = `${current.name} (${current.host})`;
      $('connDot').className = 'dot green';
    }
    if (data.installed === false || isMonitorOnlyNode(current)) {
      const wg = data.wgTunnel || null;
      $('navConnBadge').textContent = '--';
      $('auditOffBox').classList.remove('hidden');
      $('auditOnBox').classList.add('hidden');
      $('enableAuditBtn')?.classList.add('hidden');
      $('auditControls').innerHTML = wg?.active
        ? `<span class="pill green">🛡️ WireGuard 隧道 (${esc(wg.interface)}${wg.listenPort ? ` · UDP :${esc(wg.listenPort)}` : ''})</span>
           <span class="pill blue num">隧道累计 ↑${fmtBytes(wg.txBytes)} / ↓${fmtBytes(wg.rxBytes)}</span>`
        : '<span class="pill teal">🛡️ 纯系统监控模式</span>';
      $('auditOffTitle').textContent = wg?.active
        ? 'WireGuard 隧道出口机（未安装 sing-box）'
        : '纯系统监控节点（未安装代理内核）';
      $('auditOffDesc').innerHTML = wg?.active
        ? `当前机器通过三层 WireGuard 隧道（<code>${esc(wg.interface)}</code>${wg.handshakeAgeSec != null ? ` · 最近握手 ${wg.handshakeAgeSec}s 前` : ''}）承载全部出口流量，无需在落地端安装 <code>sing-box</code>；按成员 UUID 统计、连接明细与防外泄审计请切换至前置线路机查看。`
        : '当前机器未检测到 <code>/etc/sing-box/config.json</code>，处于纯系统监控模式，无需开启代理审计接口。';
      return;
    }

    if (!data.enabled) {
      $('auditOffBox').classList.remove('hidden');
      $('auditOnBox').classList.add('hidden');
      $('enableAuditBtn')?.classList.remove('hidden');
      $('auditControls').innerHTML = '';
      return;
    }

    $('auditOffBox').classList.add('hidden');
    $('auditOnBox').classList.remove('hidden');
    const isInfo = data.logLevel === 'info';
    const ledger = data.ledger || { installed: false, active: false, users: {} };
    const ledgerUsers = ledger.users || {};
    const quotasMap = appState.localConfig?.memberQuotasGb || {};
    const curNodeId = nodeId;
    const liveRates = computeAuditRates(appState, nodeId, data);

    $('auditControls').innerHTML = `
      <span class="pill green">● 本地统计 (${esc(data.controller)})</span>
      <span class="pill blue num">进程累计 ↑${fmtBytes(data.uploadTotal)} / ↓${fmtBytes(data.downloadTotal)}</span>
      ${liveRates.hasSample ? `<span class="pill teal num">实时 ↑${fmtRate(liveRates.totalUpBps)} / ↓${fmtRate(liveRates.totalDownBps)}</span>` : ''}
      <button class="btn sm primary" data-action="open-remote-panel">📊 远端 sing-box 面板</button>
      ${ledger.active
        ? '<span class="pill purple">📈 持久账本运行中</span><button class="btn sm" data-action="disable-ledger">停用账本</button>'
        : '<button class="btn sm success" data-action="enable-ledger">📈 开启持久化流量账本</button>'}
      <button class="btn sm danger" data-action="disable-audit">关闭统计</button>
    `;
    document.querySelectorAll('#logLevelSeg button').forEach((b) => {
      b.classList.toggle('active', b.dataset.lvl === (isInfo ? 'info' : 'warn'));
    });

    const userNames = Array.from(new Set([
      ...Object.keys(data.userSummary || {}),
      ...Object.keys(ledgerUsers),
    ]));
    const entries = userNames.map((u) => [
      u,
      (data.userSummary && data.userSummary[u]) || {
        activeConnections: 0,
        upload: 0,
        download: 0,
        sourceIPs: [],
        suspiciousHosts: [],
      },
    ]);

    $('auditUserCards').innerHTML = entries.map(([u, st], idx) => {
      const ips = st.sourceIPs || [];
      const subnets = countSubnets24(ips);
      const sameSubnetLB = ips.length >= 2 && subnets === 1;
      const warnShare = subnets >= HEALTH_THRESHOLDS.suspiciousSubnetCount;
      const warnLoc = (st.suspiciousHosts || []).length > 0;
      const lu = ledgerUsers[u] || null;
      const todayUp = Number(lu?.todayUp || 0);
      const todayDown = Number(lu?.todayDown || 0);
      const monthUp = Number(lu?.monthUp || 0);
      const monthDown = Number(lu?.monthDown || 0);
      const totalUp = Number(lu?.totalUp || 0);
      const totalDown = Number(lu?.totalDown || 0);
      const monthTotal = monthUp + monthDown;
      const quotaGb = Number(quotasMap[`${curNodeId}::${u}`] || 0);
      const quotaBytes = quotaGb > 0 ? quotaGb * 1073741824 : 0;
      const quotaPct = quotaBytes > 0 ? (monthTotal * 100) / quotaBytes : 0;
      const quotaTone = quotaPct >= 100 ? 'danger' : quotaPct >= 80 ? 'warn' : 'ok';

      const verdict = warnShare
        ? `疑似外泄（${subnets} 个不同网段同时在线）`
        : warnLoc
          ? '触发疑似定位上报域名'
          : quotaPct >= 100
            ? `已超出本月参考配额 (${quotaGb} GB)`
            : sameSubnetLB
              ? '正常（前置同网段多 IP 负载均衡）'
              : st.activeConnections > 0
                ? '当前在线使用中'
                : '当前空闲无连接';
      return `
        <div class="user-card ${warnShare || warnLoc || quotaPct >= 100 ? 'alert' : ''}">
          <div class="flex-between">
            <span class="row-inline user-name-lg">
              <span class="color-dot" style="background:${MEMBER_COLORS[idx % MEMBER_COLORS.length]}"></span>
              ${esc(u)}
            </span>
            ${warnShare || warnLoc
              ? '<span class="pill red">⚠️ 需核查</span>'
              : quotaPct >= 100
                ? '<span class="pill red">⚠️ 超配额</span>'
                : st.activeConnections > 0
                  ? `<span class="pill green num">${st.activeConnections} 活跃连接</span>`
                  : '<span class="pill gray">空闲</span>'}
          </div>
          <div class="sub-note">状态评估：<strong>${verdict}</strong></div>
          <div class="sub-note num">当前活跃：<strong>↑ ${fmtBytes(st.upload)}</strong> · <strong>↓ ${fmtBytes(st.download)}</strong>${liveRates.hasSample ? ` · 实时 <strong>↑ ${fmtRate(liveRates.users[u]?.upBps || 0)}</strong> / <strong>↓ ${fmtRate(liveRates.users[u]?.downBps || 0)}</strong>` : ''}</div>
          ${(ledger.active || lu) ? `
            <div class="ledger-strip num">
              <div class="ledger-cell" title="今日上传 ${fmtBytes(todayUp)} / 下载 ${fmtBytes(todayDown)}">
                <span class="ledger-lbl">今日累计</span>
                <strong class="ledger-val">${fmtBytes(todayUp + todayDown)}</strong>
              </div>
              <div class="ledger-cell" title="本月上传 ${fmtBytes(monthUp)} / 下载 ${fmtBytes(monthDown)}">
                <span class="ledger-lbl">本月累计</span>
                <strong class="ledger-val">${fmtBytes(monthTotal)}</strong>
              </div>
              <div class="ledger-cell" title="历史总上传 ${fmtBytes(totalUp)} / 总下载 ${fmtBytes(totalDown)}">
                <span class="ledger-lbl">历史总计</span>
                <strong class="ledger-val">${fmtBytes(totalUp + totalDown)}</strong>
              </div>
            </div>
          ` : ''}
          ${quotaGb > 0 ? `
            <div class="quota-bar-wrap num">
              <div class="flex-between" style="font-size:11.5px;">
                <span>本月配额：<strong>${fmtBytes(monthTotal)}</strong> / ${quotaGb} GB</span>
                <strong class="quota-pct ${quotaTone}">${quotaPct.toFixed(1)}%</strong>
              </div>
              <div class="sub-progress-track">
                <div class="sub-progress-fill quota-fill-${quotaTone}" style="width:${Math.min(100, quotaPct).toFixed(1)}%"></div>
              </div>
            </div>
          ` : ''}
          <div class="sub-note num">
            接入 IP（${ips.length} 个 / ${subnets} 网段）：
            ${ips.length ? `<div class="uuid-box mono mt-xs">${ips.map(esc).join(' , ')}</div>` : '无'}
          </div>
          ${warnLoc ? `<span class="pill red">定位域：${st.suspiciousHosts.map(esc).join(', ')}</span>` : ''}
          <div class="toolbar mt-xs">
            ${availableHopNodes(appState).length >= 2 ? `<button class="btn sm" data-action="member-hop" data-user="${esc(u)}">🔗 双跳透视</button>` : ''}
            <button class="btn sm" data-action="member-set-quota" data-user="${esc(u)}" data-quota="${quotaGb || ''}">🎯 ${quotaGb > 0 ? `配额 ${quotaGb}G` : '设月配额'}</button>
            ${(ledger.installed || ledger.active || lu)
              ? `<button class="btn sm" data-action="member-reset-ledger" data-user="${esc(u)}">↺ 清零计数</button>`
              : ''}
          </div>
        </div>
      `;
    }).join('') || '<div class="sub-note">暂无用户记录</div>';

    if (isVps) {
      if (isInfo) {
        $('logLevelHint').textContent = '已读取最近 400 条 sing-box 日志，按成员聚合历史接入 IP';
        const rows = Object.entries(data.recentLogSummary || {});
        $('logHistoryBody').innerHTML = rows.length
          ? `<div class="ios-list">${rows.map(([u, s]) => `
              <div class="ios-row">
                <div>
                  <div class="ios-row-title">${esc(u)} · 近期 ${s.count} 次握手 · ${s.sourceIPs.length} 个来源 IP</div>
                  <div class="ios-row-desc mono">${s.sourceIPs.slice(0, 8).map(esc).join(', ')}</div>
                </div>
                ${s.suspiciousHosts.length ? '<span class="pill red">疑似定位域</span>' : '<span class="pill green">未见异常</span>'}
              </div>
            `).join('')}</div>`
          : '暂无近期连接日志（有流量通过后刷新即可看到）';
      } else {
        $('logLevelHint').textContent = '当前为省盘模式 (warn)；实时连接表已完整工作，如需回溯历史 IP 可切至「历史审计 (info)」';
        $('logHistoryBody').textContent = '当前未记录历史连接明细，零磁盘写入负担。';
      }
    }

    const sel = $('auditUserFilter');
    const prevSel = appState.pendingAuditFilter !== undefined ? appState.pendingAuditFilter : sel.value;
    appState.pendingAuditFilter = undefined;
    const names = Array.from(new Set([...(data.configuredUsers || []), ...(data.connections || []).map((c) => c.user)]));
    if (document.activeElement !== sel) {
      const options = '<option value="">全部用户</option>' + names.map((n) => `<option value="${esc(n)}">${esc(n)}</option>`).join('');
      if (sel.innerHTML !== options) sel.innerHTML = options;
      if (names.includes(prevSel)) sel.value = prevSel;
    }

    if (!appState.auditConnPaused) renderConnectionsTable(appState);
  } catch (err) {
    if (appState.activeNodeId !== nodeId || appState.auditLoadSeq !== loadSeq || appState.navSeq !== navSeq) return;
    showToast(err.message, true);
    if (sameNodeSilent) return;
    appState.auditRenderedNodeId = '';
    $('auditOnBox').classList.add('hidden');
    if ($('auditControls')) $('auditControls').innerHTML = '';
    if ($('auditOffBox')) {
      $('auditOffBox').classList.remove('hidden');
      $('auditOffTitle').textContent = '读取当前节点审计失败';
      $('auditOffDesc').textContent = err.message || '请检查 SSH 连通性或节点配置后重试';
      $('enableAuditBtn')?.classList.add('hidden');
    }
  }
}

function hopConnectionList(connections, currentId, config, wgTunnel = null) {
  if (!connections.length) return '<div class="sub-note">本次采样暂无匹配连接</div>';
  return '<div class="hop-connection-list">' + connections.map((connection) => {
    const tag = annotateHost(connection.host, 0);
    const route = describeAuditConnection(config, currentId, connection, wgTunnel);
    return `<div class="ios-row"><div>
      <div class="ios-row-title mono">${esc(connection.host || connection.destIP)}:${esc(connection.port)}</div>
      <div class="ios-row-desc mono">${esc(connection.sourceIP)} → ${esc(connection.destIP || connection.host)}</div>
      <div class="sub-note num">↑ ${fmtBytes(connection.upload)} · ↓ ${fmtBytes(connection.download)}</div>
      ${tag ? `<span class="pill ${tag.cls} xs">${esc(tag.label)}</span>` : ''}
      ${connection.suspicious ? '<span class="pill red xs">定位域</span>' : ''}
      ${route.targetLabel ? `<span class="pill ${route.targetTone} xs">${esc(route.targetLabel)}</span>` : ''}
    </div></div>`;
  }).join('') + '</div>';
}

function renderHopSnapshots(appState) {
  if (!hopSnapshots) return;
  const { front, landing, left, right, refreshedAt } = hopSnapshots;
  const member = $('hopMemberSelect').value;
  const filterMember = (row) => !member || row.user === member;
  const leftConnections = (left.data?.connections || []).filter(filterMember);
  const rightConnections = (right.data?.connections || []).filter(filterMember);
  const leftWg = left.data?.wgTunnel || null;
  const rightWg = right.data?.wgTunnel || null;
  const wgTunnelMatched = Boolean(
    leftWg?.active
    && leftWg.role === 'client_full_tunnel'
    && normalizeAddress(leftWg.endpointHost) === normalizeAddress(landing.host),
  );
  const forwarded = leftConnections.filter((connection) => targetsMachine(connection, landing));
  const direct = wgTunnelMatched
    ? []
    : leftConnections.filter((connection) => !targetsMachine(connection, landing)
      && !localInfrastructure(connection, front)
      && !normalizeNodePool(appState.localConfig).some((machine) => machine.id !== front.id && targetsMachine(connection, machine)));
  const fromFront = rightConnections.filter((connection) => normalizeAddress(connection.sourceIP) === normalizeAddress(front.host));
  const otherSources = rightConnections.filter((connection) => normalizeAddress(connection.sourceIP) !== normalizeAddress(front.host));
  const ips = [...new Set(leftConnections.map((connection) => connection.sourceIP).filter(Boolean))];
  const volume = leftConnections.reduce((sum, connection) => sum + Number(connection.upload || 0) + Number(connection.download || 0), 0);
  const leftValid = !left.error && left.data?.enabled;
  const rightInstalled = right.data?.installed !== false && !isMonitorOnlyNode(landing);
  const rightValid = !right.error && rightInstalled && right.data?.enabled;
  const failure = (snapshot) => snapshot.error
    ? `<div class="notice-box">${esc(snapshot.error)}</div>`
    : snapshot.data?.installed === false
      ? ''
      : snapshot.data?.enabled === false ? '<div class="notice-box">该机尚未开启本地统计，本次采样不可用于链路判断</div>' : '';

  const col2Body = wgTunnelMatched
    ? `${failure(left)}<div class="hop-metric num">${leftValid ? `${leftConnections.length} 条连接经内核全隧道出站` : '等待有效的前置采样'}</div>
      <span class="pill green">🛡️ WireGuard 全隧道直通 (${esc(leftWg.interface)} → ${esc(leftWg.endpoint)})</span>
      <div class="sub-note mt-xs num">隧道累计 ↑ ${fmtBytes(leftWg.txBytes)} · ↓ ${fmtBytes(leftWg.rxBytes)}${leftWg.handshakeAgeSec != null ? ` · 最近握手 ${leftWg.handshakeAgeSec}s 前` : ''}</div>
      ${hopConnectionList(leftConnections, front.id, appState.localConfig, leftWg)}`
    : `${failure(left)}<div class="hop-metric num">${leftValid ? `${forwarded.length}/${leftConnections.length} 条连接转发至所选落地` : '等待有效的前置采样'}</div>
      ${leftValid ? direct.length ? `<span class="pill orange">⚠️ 前置直出公网 ${direct.length} 条</span>` : '<span class="pill gray">本次采样未见未匹配受管目标的连接</span>' : ''}
      ${direct.length ? `<details open class="mt-xs"><summary>⚠️ 前置直出公网明细 (${direct.length})</summary>${hopConnectionList(direct, front.id, appState.localConfig)}</details>` : ''}
      ${hopConnectionList(forwarded, front.id, appState.localConfig)}`;

  const col3Body = !right.error && !rightInstalled
    ? `<div class="hop-metric num">${wgTunnelMatched ? '✅ 内核 WireGuard 隧道接管出站' : '纯系统 / WireGuard 监控机'}</div>
      <span class="pill teal">${rightWg?.active ? `🛡️ ${esc(rightWg.interface)} · UDP :${esc(rightWg.listenPort || '--')}` : '未安装 sing-box 代理'}</span>
      ${rightWg?.active ? `<div class="sub-note mt-xs num">隧道累计 ↑ ${fmtBytes(rightWg.txBytes)} · ↓ ${fmtBytes(rightWg.rxBytes)}${rightWg.handshakeAgeSec != null ? ` · 最近握手 ${rightWg.handshakeAgeSec}s 前` : ''}</div>` : ''}
      <div class="notice-box mt-xs">落地端由三层 WireGuard 内核直接 NAT 转发，无需安装 <code>sing-box</code> 避免二次加解密开销；按成员统计与防外泄审计全部在前置机完成。</div>`
    : `${failure(right)}<div class="hop-metric num">${rightValid ? `来自所选前置 ${fromFront.length} 条 · 其他来源 ${otherSources.length} 条` : '本次落地采样不可用'}</div>
      ${hopConnectionList(fromFront, landing.id, appState.localConfig)}
      ${otherSources.length ? `<details><summary>其他来源连接 (${otherSources.length})</summary>${hopConnectionList(otherSources, landing.id, appState.localConfig)}</details>` : ''}`;

  $('hopFlowBody').innerHTML = `
    <section class="sub-panel"><h4>① 进前置来源</h4><div class="sub-note">客户端 → ${esc(front.name)}</div>
      ${failure(left)}<div class="hop-metric num">${leftValid ? `${leftConnections.length} 条连接 · ${fmtBytes(volume)}` : '本次采样不可用'}</div>
      <div class="uuid-box mono">${ips.length ? ips.map(esc).join(' , ') : '本次采样暂无来源 IP'}</div>
    </section>
    <section class="sub-panel"><h4>② 前置转发校验</h4><div class="sub-note">${esc(front.name)} → ${esc(landing.name)}</div>
      ${col2Body}
    </section>
    <section class="sub-panel"><h4>③ 落地实际出口</h4><div class="sub-note">${esc(landing.name)} → 目标站点</div>
      ${col3Body}
    </section>`;
  $('hopUpdatedAt').textContent = wgTunnelMatched
    ? `采样于 ${refreshedAt} · 已识别 WireGuard 全隧道 (${leftWg.interface} → ${leftWg.endpoint})`
    : `采样于 ${refreshedAt} · 按同名成员与观测 IP 展示，主机名与 SNAT 可能影响匹配`;
}

async function refreshHopSnapshots(appState) {
  if (hopPaused) return;
  const nodes = availableHopNodes(appState);
  const front = nodes.find((node) => node.id === $('hopFrontSelect').value);
  const landing = nodes.find((node) => node.id === $('hopLandingSelect').value);
  if (!front || !landing || front.id === landing.id) {
    $('hopFlowBody').innerHTML = '<div class="notice-box col-span-full">请选择两台不同且可用的独立 VPS</div>';
    return;
  }
  if (hopInFlight?.frontId === front.id && hopInFlight?.landingId === landing.id) return;
  const request = ++hopRequestSeq;
  hopInFlight = { frontId: front.id, landingId: landing.id, request };
  $('hopUpdatedAt').textContent = '正在并发读取两台 VPS 的当前连接...';
  const capture = async (node) => {
    try {
      const result = await invokeCmd('get_audit', { nodeId: node.id });
      if (result.data?.apiError) throw new Error(result.data.apiError);
      if (!result.data || typeof result.data.enabled !== 'boolean' || !Array.isArray(result.data.connections)) throw new Error('该机审计响应不完整，请刷新重试');
      return { data: result.data };
    } catch (error) {
      return { error: error.code === 'NO_PYTHON3' ? '该机缺少 Python，双跳透视需要 Python 远端探针' : error.message };
    }
  };
  const [left, right] = await Promise.all([capture(front), capture(landing)]);
  if (hopInFlight?.request === request) hopInFlight = null;
  if (request !== hopRequestSeq || hopPaused || !$('hopInspectorModal').classList.contains('show') ||
      front.id !== $('hopFrontSelect').value || landing.id !== $('hopLandingSelect').value) return;
  hopSnapshots = { front, landing, left, right, refreshedAt: nowTimeStr() };
  const users = [...new Set([
    ...(left.data?.configuredUsers || []), ...(right.data?.configuredUsers || []),
    ...(left.data?.connections || []).map((row) => row.user), ...(right.data?.connections || []).map((row) => row.user),
  ].filter(Boolean))];
  const selected = $('hopMemberSelect').value;
  const optionUsers = selected && !users.includes(selected) ? [selected, ...users] : users;
  $('hopMemberSelect').innerHTML = '<option value="">全部成员</option>' +
    optionUsers.map((user) => `<option value="${esc(user)}">${esc(user)}</option>`).join('');
  if (selected) $('hopMemberSelect').value = selected;
  renderHopSnapshots(appState);
}

export async function openHopInspector(appState, username = '') {
  const nodes = availableHopNodes(appState);
  if (nodes.length < 2) return showToast('双跳透视需要两台可用的独立 VPS', true);
  hopPaused = false;
  hopSnapshots = null;
  hopInFlight = null;
  hopRequestSeq++;
  $('hopPauseBtn').textContent = '⏸️ 暂停刷新';
  $('hopPauseBtn').classList.remove('primary');
  const options = nodes.map((node) => `<option value="${esc(node.id)}">${esc(node.name)} · ${esc(node.host)}</option>`).join('');
  $('hopFrontSelect').innerHTML = options;
  $('hopLandingSelect').innerHTML = options;
  const front = nodes.find((node) => node.topologyRole === 'front') || nodes[0];
  const landing = nodes.find((node) => node.id !== front.id && node.topologyRole === 'landing') || nodes.find((node) => node.id !== front.id);
  $('hopFrontSelect').value = front.id;
  $('hopLandingSelect').value = landing.id;
  $('hopMemberSelect').innerHTML = '<option value="">全部成员</option>' +
    (username ? `<option selected value="${esc(username)}">${esc(username)}</option>` : '');
  $('hopProbeResult').textContent = '';
  $('hopFlowBody').innerHTML = '<div class="sub-note col-span-full">正在读取双机连接...</div>';
  openModal('hopInspectorModal');
  clearInterval(hopTimer);
  hopTimer = setInterval(() => {
    if (!$('hopInspectorModal').classList.contains('show')) {
      clearInterval(hopTimer);
      hopTimer = null;
      return;
    }
    if (!document.hidden) refreshHopSnapshots(appState);
  }, appState.pollMs > 0 ? appState.pollMs : DEFAULT_POLL_MS);
  await refreshHopSnapshots(appState);
}

export function initAuditEvents(appState, { reloadOverview, switchToNode }) {
  $('auditConnPauseBtn').addEventListener('click', () => {
    appState.auditConnPaused = !appState.auditConnPaused;
    appState.auditPausedNodeId = appState.activeNodeId;
    const currentRows = [...(appState.auditRecentConnections?.get(appState.activeNodeId)?.values() || [])];
    appState.auditPausedConnections = appState.auditConnPaused ? structuredClone(currentRows) : null;
    $('auditConnPauseBtn').textContent = appState.auditConnPaused ? '▶️ 已暂停(点此恢复)' : '⏸️ 暂停刷新';
    $('auditConnPauseBtn').classList.toggle('primary', appState.auditConnPaused);
    renderConnectionsTable(appState);
  });
  $('auditConnWindowSeg').addEventListener('click', (ev) => {
    const button = ev.target.closest('[data-audit-window]');
    if (!button) return;
    appState.auditConnWindow = button.dataset.auditWindow;
    $('auditConnWindowSeg').querySelectorAll('button').forEach((item) => item.classList.toggle('active', item === button));
    renderConnectionsTable(appState);
  });
  $('auditClearRecentBtn').addEventListener('click', () => {
    appState.auditRecentConnections?.delete(appState.activeNodeId);
    mergeRecentConnections(appState, appState.activeNodeId, appState.auditData?.connections || []);
    if (appState.auditConnPaused) appState.auditPausedConnections = structuredClone(appState.auditData?.connections || []);
    renderConnectionsTable(appState);
  });
  $('auditHopOpenBtn').addEventListener('click', () => openHopInspector(appState, $('auditUserFilter').value));
  $('hopCloseBtn').addEventListener('click', () => {
    hopRequestSeq++;
    clearInterval(hopTimer);
    hopTimer = null;
    closeModal('hopInspectorModal');
  });
  $('hopRefreshBtn').addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, () => refreshHopSnapshots(appState)));
  $('hopPauseBtn').addEventListener('click', () => {
    hopPaused = !hopPaused;
    hopRequestSeq++;
    $('hopPauseBtn').textContent = hopPaused ? '▶️ 已暂停(点此恢复)' : '⏸️ 暂停刷新';
    $('hopPauseBtn').classList.toggle('primary', hopPaused);
    if (!hopPaused) refreshHopSnapshots(appState);
  });
  for (const id of ['hopFrontSelect', 'hopLandingSelect']) {
    $(id).addEventListener('change', () => {
      hopRequestSeq++;
      hopSnapshots = null;
      $('hopProbeResult').textContent = '';
      $('hopFlowBody').innerHTML = '<div class="sub-note col-span-full">等待所选机器的新采样</div>';
      if (!hopPaused) refreshHopSnapshots(appState);
    });
  }
  $('hopMemberSelect').addEventListener('change', () => renderHopSnapshots(appState));
  $('hopProbeBtn').addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    const nodes = availableHopNodes(appState);
    const front = nodes.find((node) => node.id === $('hopFrontSelect').value);
    const landing = nodes.find((node) => node.id === $('hopLandingSelect').value);
    if (!front || !landing || front.id === landing.id) return showToast('请选择两台不同 VPS', true);
    const leftWg = hopSnapshots?.left?.data?.wgTunnel || null;
    const rightInstalled = hopSnapshots?.right?.data?.installed !== false && !isMonitorOnlyNode(landing);
    if (!rightInstalled && leftWg?.active && normalizeAddress(leftWg.endpointHost) === normalizeAddress(landing.host)) {
      await refreshHopSnapshots(appState);
      const freshWg = hopSnapshots?.left?.data?.wgTunnel || leftWg;
      const age = freshWg.handshakeAgeSec;
      const ageText = age === null || age === undefined ? '未知' : `${age}s 前`;
      $('hopProbeResult').textContent = `WG 隧道正常 (${freshWg.interface} → ${freshWg.endpoint} · 最近握手 ${ageText} · 纯三层 UDP 隧道无需 TCP 探测)`;
      return;
    }
    if (!landing.servicePort) return showToast('请先为落地机配置服务端口', true);
    const fromId = front.id;
    const landingId = landing.id;
    $('hopProbeResult').textContent = '正在进行 3 次 TCP 握手...';
    try {
      const response = await invokeCmd('probe_hop_latency', { fromNodeId: fromId, targetHost: landing.host, targetPort: landing.servicePort });
      if (fromId !== $('hopFrontSelect').value || landingId !== $('hopLandingSelect').value || !$('hopInspectorModal').classList.contains('show')) return;
      const result = response.data || response;
      $('hopProbeResult').textContent = result.avgMs === null || result.avgMs === undefined
        ? `无成功握手 · ${result.lossPct ?? 100}% 丢包${result.error ? ` · ${result.error}` : ''}`
        : `avg ${Number(result.avgMs).toFixed(1)}ms · ${result.lossPct}% 丢包`;
    } catch (error) {
      if (fromId === $('hopFrontSelect').value && landingId === $('hopLandingSelect').value) $('hopProbeResult').textContent = error.message;
    }
  }));
  $('natAuditPane').addEventListener('click', async (ev) => {
    const btn = ev.target.closest('[data-action]');
    if (!btn) return;
    if (btn.dataset.action === 'audit-goto-vps') {
      switchToNode(MAIN_VPS_NODE_ID, 'audit');
    } else if (btn.dataset.action === 'audit-nat-web') {
      const node = getActiveNatNode(appState);
      if (!node || !node.portalUrl) return showToast('请先在节点配置中填写官方控制台 URL', true);
      await withButtonLoading(btn, async () => {
        try {
          await invokeCmd('open_account_window', {
            profileId: node.providerProfileId || 'nat_main',
            title: `${node.name} · NAT 控制台`,
            url: node.portalUrl || DEFAULT_NAT_PORTAL_URL,
          });
        } catch (err) {
          showToast(err.message, true);
        }
      });
    }
  });

  $('auditUserFilter').addEventListener('change', () => renderConnectionsTable(appState));
  $('auditSearch').addEventListener('input', () => renderConnectionsTable(appState));
  $('hideSelfSsh').addEventListener('change', () => renderConnectionsTable(appState));

  $('enableAuditBtn').addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    try {
      const nodeId = appState.activeNodeId;
      const res = await auditInvoke(appState, nodeId, 'configure_audit', { enable: true, logLevel: null }, 'configure_nat_alpine_audit');
      showToast(res.message);
      setTimeout(() => { loadAudit(appState); reloadOverview(); }, POST_MUTATION_REFRESH_MS);
    } catch (err) {
      showToast(err.message, true);
    }
  }));

  $('auditControls').addEventListener('click', async (ev) => {
    const btn = ev.target.closest('[data-action]');
    if (!btn) return;
    const act = btn.dataset.action;
    const nodeId = appState.activeNodeId;

    if (act === 'open-remote-panel') {
      await withButtonLoading(btn, async () => {
        try {
          const theme = document.documentElement.getAttribute('data-theme') || 'light';
          const res = await invokeCmd('open_remote_singbox_panel', { nodeId, theme });
          showToast(res.message || `已打开远端 sing-box 面板（仅本机回环 127.0.0.1:${res.localPort}）`);
        } catch (err) {
          showToast(err.message, true);
        }
      });
      return;
    }

    if (act === 'enable-ledger') {
      await withButtonLoading(btn, async () => {
        try {
          const res = await invokeCmd('manage_node_ledger', {
            nodeId,
            action: 'install',
            username: null,
            scope: null,
          });
          showToast(res.message || '已开启持久化流量账本');
          await loadAudit(appState);
        } catch (err) {
          showToast(err.message, true);
        }
      });
      return;
    }

    if (act === 'disable-ledger') {
      const ok = await confirmDialog({
        title: '停用持久化流量账本',
        message: '确认停用该节点的后台持久化记账守护？（已记录的历史账本文件会保留，可随时重新开启）',
        confirmText: '确认停用',
        danger: true,
      });
      if (!ok) return;
      await withButtonLoading(btn, async () => {
        try {
          const res = await invokeCmd('manage_node_ledger', {
            nodeId,
            action: 'disable',
            username: null,
            scope: null,
          });
          showToast(res.message || '已停用持久化流量账本');
          await loadAudit(appState);
        } catch (err) {
          showToast(err.message, true);
        }
      });
      return;
    }

    if (act === 'disable-audit') {
      const ok = await confirmDialog({
        title: '关闭本地统计接口',
        message: '确认关闭该节点 127.0.0.1 本地统计接口并平滑重启 sing-box？',
        confirmText: '确认关闭',
        danger: true,
      });
      if (!ok) return;
      await withButtonLoading(btn, async () => {
        try {
          const res = await auditInvoke(appState, nodeId, 'configure_audit', { enable: false, logLevel: 'warn' }, 'configure_nat_alpine_audit');
          showToast(res.message);
          setTimeout(() => { loadAudit(appState); reloadOverview(); }, POST_MUTATION_REFRESH_MS);
        } catch (err) {
          showToast(err.message, true);
        }
      });
    }
  });

  $('auditUserCards').addEventListener('click', async (ev) => {
    const btn = ev.target.closest('[data-action]');
    if (!btn) return;
    const { action, user: uname, quota } = btn.dataset;
    const nodeId = appState.activeNodeId;
    if (action === 'member-hop') {
      await openHopInspector(appState, uname);
      return;
    }
    if (action === 'member-set-quota') {
      activeQuotaCtx = { nodeId, username: uname };
      $('memberQuotaModalTitle').textContent = `🎯 设置月度流量配额 · ${uname}`;
      $('memberQuotaInput').value = quota || '';
      openModal('memberQuotaModal');
      $('memberQuotaInput').focus();
      return;
    }
    if (action === 'member-reset-ledger') {
      const ok = await confirmDialog({
        title: `清零「${uname}」的流量计数`,
        message: `确认将成员「${uname}」在当前节点的今日、本月与历史总计流量计数全部清零？`,
        confirmText: '全部清零',
        danger: true,
      });
      if (!ok) return;
      await withButtonLoading(btn, async () => {
        try {
          const res = await invokeCmd('manage_node_ledger', {
            nodeId,
            action: 'reset_user',
            username: uname,
            scope: 'all',
          });
          showToast(res.message || `已清零 ${uname} 流量计数`);
          await loadAudit(appState);
        } catch (err) {
          showToast(err.message, true);
        }
      });
    }
  });

  $('cancelMemberQuotaBtn')?.addEventListener('click', () => closeModal('memberQuotaModal'));
  $('clearMemberQuotaBtn')?.addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    if (!activeQuotaCtx) return;
    try {
      const res = await invokeCmd('save_member_quota', {
        nodeId: activeQuotaCtx.nodeId,
        username: activeQuotaCtx.username,
        quotaGb: 0,
      });
      if (appState.localConfig) appState.localConfig.memberQuotasGb = res.memberQuotasGb || {};
      closeModal('memberQuotaModal');
      showToast(`已取消「${activeQuotaCtx.username}」的月度配额限制`);
      await loadAudit(appState);
    } catch (err) {
      showToast(err.message, true);
    }
  }));

  $('saveMemberQuotaBtn')?.addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    if (!activeQuotaCtx) return;
    const val = Number($('memberQuotaInput').value);
    if (!Number.isFinite(val) || val < 0) {
      showToast('请输入有效的 GB 数值（0 表示不限）', true);
      return;
    }
    try {
      const res = await invokeCmd('save_member_quota', {
        nodeId: activeQuotaCtx.nodeId,
        username: activeQuotaCtx.username,
        quotaGb: val,
      });
      if (appState.localConfig) appState.localConfig.memberQuotasGb = res.memberQuotasGb || {};
      closeModal('memberQuotaModal');
      showToast(val > 0 ? `已设置「${activeQuotaCtx.username}」月配额为 ${val} GB` : `已取消「${activeQuotaCtx.username}」月配额`);
      await loadAudit(appState);
    } catch (err) {
      showToast(err.message, true);
    }
  }));

  document.querySelectorAll('#logLevelSeg button').forEach((btn) => btn.addEventListener('click', async () => {
    const nodeId = appState.activeNodeId;
    if (!isUnifiedVpsNode(appState.localConfig, nodeId, appState.vpsNoPythonIds)) return;
    try {
      await auditInvoke(appState, nodeId, 'configure_audit', { enable: true, logLevel: btn.dataset.lvl }, 'configure_nat_alpine_audit');
      showToast(`已切换日志级别为 ${btn.dataset.lvl}`);
      setTimeout(() => loadAudit(appState), POST_MUTATION_REFRESH_MS);
    } catch (err) {
      showToast(err.message, true);
    }
  }));

  $('closeAllConnBtn').addEventListener('click', async (ev) => {
    const btn = ev.currentTarget;
    const nodeId = appState.activeNodeId;
    const ok = await confirmDialog({
      title: '断开当前节点全部活跃连接',
      message: '确认立即切断该节点 sing-box 上的所有活跃连接？',
      confirmText: '断开全部',
      danger: true,
    });
    if (!ok) return;
    await withButtonLoading(btn, async () => {
      try {
        await auditInvoke(appState, nodeId, 'close_vps_conn', { id: '__ALL__' }, 'close_nat_alpine_conn');
        showToast('已断开全部活跃连接');
        await loadAudit(appState);
      } catch (err) {
        showToast(err.message, true);
      }
    });
  });

  $('connTableBody').addEventListener('click', async (ev) => {
    const btn = ev.target.closest('[data-action="vps-close"]');
    if (!btn) return;
    const nodeId = btn.dataset.node;
    if (nodeId !== appState.activeNodeId || btn.disabled) return;
    await withButtonLoading(btn, async () => {
      try {
        await auditInvoke(appState, nodeId, 'close_vps_conn', { id: btn.dataset.id }, 'close_nat_alpine_conn');
        showToast('已掐断该连接');
        await loadAudit(appState);
      } catch (err) {
        showToast(err.message, true);
      }
    });
  });
}
