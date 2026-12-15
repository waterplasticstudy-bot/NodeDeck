/**
 * 主 VPS 系统总览页、首次开箱引导与出口 IP 体检弹窗模块
 */

import { renderOverviewCharts } from '../components/area-chart.js';
import { closeModal, openModal } from '../components/modal.js';
import { setHealthPill, setRing } from '../components/ring-card.js';
import { showToast } from '../components/toast.js';
import { openSetupWizard } from '../components/setup-wizard.js';
import {
  CAPABILITY_CACHE_TTL_MS,
  DEFAULT_MONTHLY_QUOTA_GB,
  DEFAULT_PORT_BANDWIDTH_MBPS,
  ENGINE_CATALOG,
  EXTERNAL_IP_CHECKERS,
  HEALTH_THRESHOLDS,
  MAIN_VPS_NODE_ID,
  MAX_HISTORY_POINTS,
  MEMBER_COLORS,
  POST_MUTATION_REFRESH_MS,
  SSH_PASSWORD_AUTH_META,
  TOP_STATUS_DEFAULTS,
} from '../constants/ui-constants.js';
import { copyToClipboard, invokeCmd, isDemoMode, openExternal, withButtonLoading } from '../utils/bridge.js';
import {
  annotatePort,
  countryFlag,
  countSubnets24,
  esc,
  fmtBytes,
  fmtMbps,
  fmtMbpsNum,
  fmtUptime,
  nowTimeStr,
} from '../utils/format.js';
import { getManagedNode, isMonitorOnlyNode, isUnifiedVpsNode, normalizeNodePool, resolveSupportedProtocols } from '../utils/node-pool.js';

const $ = (id) => document.getElementById(id);

function showBanner(html, isErr = false) {
  const banner = $('setupBanner');
  banner.innerHTML = html;
  banner.className = `banner show${isErr ? ' error' : ''}`;
}

export function hideBanner() {
  $('setupBanner').className = 'banner';
}

export function showEmptyOverview() {
  $('connDot').className = 'dot';
  $('connText').textContent = TOP_STATUS_DEFAULTS.emptyConn;
  $('sbDot').className = 'dot';
  $('sbText').textContent = TOP_STATUS_DEFAULTS.emptySb;
  $('latChip').textContent = TOP_STATUS_DEFAULTS.latPlaceholder;
  $('upChip').textContent = TOP_STATUS_DEFAULTS.upPlaceholder;
  $('syncChip').textContent = TOP_STATUS_DEFAULTS.syncEmpty;
  $('navLatBadge').textContent = TOP_STATUS_DEFAULTS.badgePlaceholder;
  $('navUserBadge').textContent = TOP_STATUS_DEFAULTS.badgePlaceholder;
  $('navConnBadge').textContent = TOP_STATUS_DEFAULTS.badgePlaceholder;
  $('navInbBadge').textContent = TOP_STATUS_DEFAULTS.badgePlaceholder;
  showBanner(`<div class="flex-between"><strong>尚未绑定机器</strong>
    <div class="toolbar"><button class="btn primary sm" data-action="setup-wizard">从零搭建连接</button>
    <button class="btn sm" data-action="add-machine">＋ 添加 VPS / NAT</button>
    <button class="btn sm" data-action="goto-settings">⚙️ 配置主 VPS</button></div></div>`);
}

function fmtHandshakeAge(ageSec) {
  if (ageSec === null || ageSec === undefined || !Number.isFinite(ageSec)) return '从未握手';
  if (ageSec < 60) return `${Math.round(ageSec)}s 前`;
  if (ageSec < 3600) return `${Math.floor(ageSec / 60)}m ${Math.round(ageSec % 60)}s 前`;
  return `${Math.floor(ageSec / 3600)}h 前`;
}

function renderOverviewMembers(ml, { sbInstalled = true, wg = null, nodePool = [] } = {}) {
  const bar = $('memberStorageBar');
  const strip = $('overviewMemberStrip');
  const titleEl = $('overviewMemberTitle');
  const subEl = $('overviewMemberSub');

  if (!sbInstalled) {
    if (titleEl) titleEl.textContent = wg?.active ? 'WireGuard 隧道对端与流量分布' : '节点监控摘要';
    if (subEl) {
      subEl.textContent = wg?.active
        ? `接口 ${wg.interface} (UDP :${wg.listenPort || '--'}) · 自动反查接入节点名称 · 超过 ${HEALTH_THRESHOLDS.wgHandshakeWarnSec}s 无握手预警`
        : '当前节点处于纯系统监控模式（未安装代理内核）';
    }
    const allPeers = (wg?.interfaces || []).flatMap((iface) => (iface.peers || []).map((p) => ({ ...p, ifaceName: iface.name })));
    if (wg?.active && allPeers.length) {
      const totalWgBytes = allPeers.reduce((acc, p) => acc + (p.rxBytes || 0) + (p.txBytes || 0), 0);
      $('liveTotalPill').textContent = `${wg.interface} · ${allPeers.length} 对端 · 累计 ${fmtBytes(totalWgBytes)}`;
      $('navConnBadge').textContent = `${allPeers.length}P`;
      if (totalWgBytes > 0) {
        bar.innerHTML = allPeers.map((p, idx) => {
          const bytes = (p.rxBytes || 0) + (p.txBytes || 0);
          if (bytes <= 0) return '';
          const pct = Math.max(4, (bytes / totalWgBytes) * 100);
          const matched = p.endpointHost ? nodePool.find((n) => n.publicIp === p.endpointHost) : null;
          const label = matched?.name || p.endpointHost || p.allowedIps?.[0] || `Peer ${idx + 1}`;
          return `<div class="storage-seg" style="width:${pct.toFixed(1)}%;background:${MEMBER_COLORS[idx % MEMBER_COLORS.length]}" title="${esc(label)}: ${fmtBytes(bytes)}"></div>`;
        }).join('');
      } else {
        bar.innerHTML = '<div class="storage-seg" style="width:100%;background:var(--teal)"></div>';
      }
      strip.innerHTML = allPeers.map((p, idx) => {
        const color = MEMBER_COLORS[idx % MEMBER_COLORS.length];
        const matched = p.endpointHost ? nodePool.find((n) => n.publicIp === p.endpointHost) : null;
        const peerName = matched?.name || (p.endpointHost ? `对端 ${p.endpointHost}` : `Peer #${idx + 1}`);
        const tunnelIp = (p.allowedIps || []).join(', ') || '--';
        const age = p.handshakeAgeSec;
        const healthy = age !== null && age !== undefined && age <= HEALTH_THRESHOLDS.wgHandshakeWarnSec;
        const peerBytes = (p.rxBytes || 0) + (p.txBytes || 0);
        const sharePct = totalWgBytes > 0 ? ((peerBytes / totalWgBytes) * 100).toFixed(1) : '0.0';
        return `
          <div class="member-mini ${healthy ? '' : 'alert'}">
            <div class="flex-between mb-xs">
              <span class="row-inline text-strong">
                <span class="color-dot" style="background:${color}"></span>
                ${esc(peerName)}
              </span>
              <span class="pill ${healthy ? 'green' : 'red'} num">${healthy ? `● 正常 · ${fmtHandshakeAge(age)}` : `⚠️ ${fmtHandshakeAge(age)}`}</span>
            </div>
            <div class="sub-note num">隧道流量：↑ ${fmtBytes(p.txBytes || 0)} · ↓ ${fmtBytes(p.rxBytes || 0)}（占比 ${sharePct}%）</div>
            <div class="sub-note mono mt-xs">内网 ${esc(tunnelIp)} · 对端 ${esc(p.endpoint || '等待握手')} · Key ${esc(p.publicKeyPrefix || '--')}…</div>
          </div>
        `;
      }).join('');
      return;
    }

    $('liveTotalPill').textContent = wg?.active ? `WG 隧道 · ${wg.interface}` : '纯系统监控';
    $('navConnBadge').textContent = '--';
    bar.innerHTML = '<div class="storage-seg" style="width:100%;background:var(--teal)"></div>';
    strip.innerHTML = wg?.active
      ? `<div class="sub-note col-span-full">当前节点为 <strong>WireGuard 隧道出口机</strong>（接口 <code>${esc(wg.interface)}</code> · UDP <code>:${esc(wg.listenPort || '--')}</code> · 累计 ↑ ${fmtBytes(wg.txBytes)} / ↓ ${fmtBytes(wg.rxBytes)}），尚未检测到活跃对端。</div>`
      : '<div class="sub-note col-span-full">当前节点处于纯系统监控模式（未安装代理内核），仅采集 CPU、内存、带宽、防火墙与 SSH 安全指标。</div>';
    return;
  }

  if (titleEl) titleEl.textContent = '成员实时在线与流量分布';
  if (subEl) subEl.textContent = '独立 UUID 门禁 · 点击任意成员卡片直达详细连接审计';
  if (!ml) {
    $('liveTotalPill').textContent = '统计未开启';
    $('navConnBadge').textContent = '--';
    bar.innerHTML = '<div class="storage-seg" style="width:100%;background:var(--ring-track)"></div>';
    strip.innerHTML = '<div class="sub-note col-span-full">打开下方「本机防外泄流量统计」开关即可实时查看每位成员的在线状态、流量占比与前置接入 IP。</div>';
    return;
  }

  const entries = Object.entries(ml.members || {});
  $('liveTotalPill').textContent = `活跃 ${ml.totalConnections} 条 · 累计 ${fmtBytes(ml.uploadTotal + ml.downloadTotal)}`;
  $('navConnBadge').textContent = ml.totalConnections;

  const totalLive = entries.reduce((acc, [, s]) => acc + (s.upload || 0) + (s.download || 0), 0);
  if (totalLive > 0) {
    bar.innerHTML = entries.map(([u, s], idx) => {
      const bytes = (s.upload || 0) + (s.download || 0);
      if (bytes <= 0) return '';
      const pct = Math.max(4, (bytes / totalLive) * 100);
      return `<div class="storage-seg" style="width:${pct.toFixed(1)}%;background:${MEMBER_COLORS[idx % MEMBER_COLORS.length]}" title="${esc(u)}: ${fmtBytes(bytes)}"></div>`;
    }).join('');
  } else {
    bar.innerHTML = '<div class="storage-seg" style="width:100%;background:var(--ring-track)"></div>';
  }

  strip.innerHTML = entries.map(([u, s], idx) => {
    const color = MEMBER_COLORS[idx % MEMBER_COLORS.length];
    const ips = s.sourceIPs || [];
    const subnets = countSubnets24(ips);
    const sameSubnetLB = ips.length >= 2 && subnets === 1;
    const susp = (s.suspiciousHosts || []).length > 0;
    const warn = subnets >= HEALTH_THRESHOLDS.suspiciousSubnetCount || susp;
    const online = s.activeConnections > 0;
    return `
      <div class="member-mini ${warn ? 'alert' : ''}" data-action="goto-audit-user" data-user="${esc(u)}">
        <div class="flex-between mb-xs">
          <span class="row-inline text-strong">
            <span class="color-dot" style="background:${color}"></span>
            ${esc(u)}
          </span>
          ${warn
            ? '<span class="pill red">⚠️ 异地多IP预警</span>'
            : online
              ? `<span class="pill green num">● 在线 · ${s.activeConnections} 连接</span>`
              : '<span class="pill gray">离线空闲</span>'}
        </div>
        <div class="sub-note num">实时流量：↑ ${fmtBytes(s.upload)} · ↓ ${fmtBytes(s.download)}</div>
        <div class="sub-note num">
          前置接入 IP：<strong>${ips.length} 个</strong>
          ${sameSubnetLB ? '<span class="pill blue xs ml-xs">同段负载均衡</span>' : ''}
          ${ips.length
            ? `<div class="mono mt-xs">${esc(ips.slice(0, 2).join(', '))}${ips.length > 2 ? '…' : ''}</div>`
            : '（当前无接入）'}
        </div>
      </div>
    `;
  }).join('');
}

function getVpsHist(appState, nodeId) {
  if (!appState.vpsHistories) appState.vpsHistories = {};
  if (!appState.vpsHistories[nodeId]) {
    appState.vpsHistories[nodeId] = {
      times: [],
      cpuHist: [],
      memHist: [],
      rxHist: [],
      txHist: [],
      peakMbps: 0,
    };
  }
  return appState.vpsHistories[nodeId];
}

function getProviderNameForNode(appState, nodeId) {
  if (nodeId === MAIN_VPS_NODE_ID) return appState.localConfig?.providerName || '';
  const hit = (appState.localConfig?.natNodes || []).find((n) => n.id === nodeId);
  return hit?.providerName || '';
}

function renderVpsCapabilityStrip(appState, nodeId = appState.activeNodeId || MAIN_VPS_NODE_ID) {
  const box = $('vpsCapBody');
  if (!box) return;
  const cache = appState.nodeCapCache?.[nodeId];
  const cap = cache?.data;
  if (!cap) {
    box.innerHTML = cache?.error
      ? `<span class="sub-note text-danger">探测失败：${esc(cache.error)}</span>`
      : '<span class="sub-note">点击右侧「🔍 重新探测」自动识别本机 OS、Init 服务、防火墙与已安装代理核心/面板</span>';
    return;
  }
  const current = getManagedNode(appState.localConfig, nodeId);
  const monitorOnly = isMonitorOnlyNode(current) && (!cap.engineType || cap.engineType === 'unknown');
  const eng = monitorOnly ? ENGINE_CATALOG.monitor_only : (ENGINE_CATALOG[cap.engineType] || ENGINE_CATALOG.unknown);
  const protos = monitorOnly ? [] : resolveSupportedProtocols(cap, []);
  const providerName = getProviderNameForNode(appState, nodeId);
  box.innerHTML = `
    <div class="cap-strip mb-xs">
      <span class="pill blue">🖥️ ${esc(cap.os || 'Linux')} (${esc(cap.arch || 'amd64')})</span>
      <span class="pill ${eng.tone}">🧩 ${esc(monitorOnly ? eng.name : (cap.engineLabel || eng.name))}</span>
      <span class="pill gray">⚙️ ${esc(cap.initSystem || 'systemd')} · 防火墙 ${esc(cap.firewall || 'ufw')}</span>
      ${providerName ? `<span class="pill gray">🏷️ ${esc(providerName)}</span>` : ''}
    </div>
    <div class="row-wrap">
      ${monitorOnly
        ? '<span class="sub-note">纯系统 / WireGuard 隧道监控模式（未安装代理内核，仅保留系统与隧道指标）</span>'
        : `<span class="sub-note">动态支持协议 (${protos.length})：</span>${protos.map((p) => `<span class="pill ${p.tone} xs">${esc(p.shortLabel)}</span>`).join('')}`}
    </div>
  `;
}

async function probeVpsCapabilities(appState, force = false, nodeId = appState.activeNodeId || MAIN_VPS_NODE_ID) {
  if (!appState.nodeCapCache) appState.nodeCapCache = {};
  const cache = appState.nodeCapCache[nodeId] || { data: null, error: null, fetchedAt: 0 };
  appState.nodeCapCache[nodeId] = cache;
  if (!force && cache.fetchedAt > 0 && Date.now() - cache.fetchedAt < CAPABILITY_CACHE_TTL_MS) {
    if (appState.activeNodeId === nodeId) renderVpsCapabilityStrip(appState, nodeId);
    return;
  }
  try {
    const res = await invokeCmd('probe_node_capabilities', { nodeId });
    cache.data = res;
    cache.error = null;
    cache.fetchedAt = Date.now();
  } catch (err) {
    cache.error = err.message;
    cache.fetchedAt = Date.now();
  }
  if (appState.activeNodeId === nodeId) {
    renderVpsCapabilityStrip(appState, nodeId);
  }
}

export async function loadOverview(appState, forceSecurity = false, opts = {}) {
  const targetNodeId = appState.activeNodeId;
  if (!isUnifiedVpsNode(appState.localConfig, targetNodeId, appState.vpsNoPythonIds)) return;
  const seq = appState.navSeq;
  const hist = getVpsHist(appState, targetNodeId);
  renderOverviewCharts(appState);
  renderVpsCapabilityStrip(appState, targetNodeId);
  try {
    const { data } = await invokeCmd('get_overview', { forceSecurity, nodeId: targetNodeId });
    if (appState.activeNodeId !== targetNodeId || seq !== appState.navSeq) return;
    appState.lastOverview = data;
    if (isDemoMode()) {
      showBanner(`
        <div class="flex-between">
          <div>
            <strong>🎭 当前处于交互式演示模式 (Demo Mode)：</strong>展示数据均为 RFC 5737 虚构示例，可随意点击切换节点、修改用户或体验多出口控制。
          </div>
          <button class="btn sm" data-action="exit-demo-mode">退出演示</button>
        </div>
      `, false);
    } else {
      hideBanner();
    }

    $('connDot').className = 'dot green';
    $('connText').textContent = `${data.serverName} (${data.host})`;

    const currentNode = getManagedNode(appState.localConfig, targetNodeId);
    const sb = data.singbox;
    const wg = data.wgTunnel || null;
    const sbInstalled = sb.installed !== false && !isMonitorOnlyNode(currentNode);
    appState.antiChinaEnabled = Boolean(sb.config.antiChinaEnabled);
    appState.clashApiEnabled = Boolean(sb.config.clashApiEnabled);
    if (!sbInstalled) {
      if (wg?.active) {
        $('sbDot').className = 'dot green';
        $('sbText').textContent = `WireGuard 隧道正常 · ${wg.interface}${wg.listenPort ? ` (UDP :${wg.listenPort})` : ''}`;
      } else {
        $('sbDot').className = 'dot';
        $('sbText').textContent = '纯系统监控模式（未装代理）';
      }
      $('navUserBadge').textContent = '--';
    } else {
      $('sbDot').className = `dot ${sb.active ? 'green' : 'red'}`;
      $('sbText').textContent = sb.active
        ? `sing-box 正常 · ${sb.config.userCount} 成员${wg?.active ? ` · WG ${wg.interface}` : ''}`
        : `sing-box 异常 (${sb.status})`;
      $('navUserBadge').textContent = sb.config.userCount;
    }

    const lat = data.sshLatencyMs;
    const latLabel = lat < HEALTH_THRESHOLDS.latencyGoodMs
      ? '优秀'
      : lat < HEALTH_THRESHOLDS.latencyWarnMs
        ? '正常'
        : '偏高';
    $('latChip').textContent = `往返 ${lat} ms · ${latLabel}`;
    $('navLatBadge').textContent = `${lat}ms`;
    $('upChip').textContent = `已运行 ${fmtUptime(data.uptimeSec)}`;
    $('syncChip').textContent = `更新于 ${nowTimeStr()}`;

    const cpu = data.cpu.percent;
    $('cpuVal').textContent = cpu.toFixed(cpu >= 10 ? 0 : 1);
    $('cpuSub').innerHTML = `${data.cpu.cores} 核 · 负载 <strong>${data.cpu.load.join(' / ')}</strong>`;
    const cpuTone = cpu >= HEALTH_THRESHOLDS.cpuDangerPct ? 'red' : cpu >= HEALTH_THRESHOLDS.cpuWarnPct ? 'orange' : 'green';
    const cpuColor = cpuTone === 'red' ? 'var(--red)' : cpuTone === 'orange' ? 'var(--orange)' : 'var(--blue)';
    setRing($('cpuRing'), cpu, cpuColor);
    setHealthPill($('cpuHealth'), cpuTone === 'red' ? '高负载' : cpuTone === 'orange' ? '中等' : '极轻负载', cpuTone);

    const mem = data.memory.percent;
    $('memVal').textContent = mem.toFixed(1);
    $('memSub').innerHTML = sbInstalled
      ? `<strong>${fmtBytes(data.memory.used)}</strong> / ${fmtBytes(data.memory.total)} · sing-box 占 ${fmtBytes(sb.memoryBytes)}`
      : `<strong>${fmtBytes(data.memory.used)}</strong> / ${fmtBytes(data.memory.total)}${wg?.active ? ` · WG ${esc(wg.interface)} 运行中` : ' · 纯监控无代理'}`;
    const memTone = mem >= HEALTH_THRESHOLDS.memDangerPct ? 'red' : mem >= HEALTH_THRESHOLDS.memWarnPct ? 'orange' : 'green';
    const memColor = memTone === 'red' ? 'var(--red)' : memTone === 'orange' ? 'var(--orange)' : 'var(--purple)';
    setRing($('memRing'), mem, memColor);
    setHealthPill($('memHealth'), memTone === 'red' ? '紧张' : memTone === 'orange' ? '偏高' : '健康余量', memTone);

    const dsk = data.disk.percent;
    $('diskVal').textContent = dsk.toFixed(1);
    $('diskSub').innerHTML = `已用 ${fmtBytes(data.disk.used)} · 剩余 <strong>${fmtBytes(data.disk.free)}</strong>`;
    const dskDanger = dsk >= HEALTH_THRESHOLDS.diskDangerPct;
    setRing($('diskRing'), dsk, dskDanger ? 'var(--red)' : 'var(--teal)');
    setHealthPill($('diskHealth'), dskDanger ? '空间紧张' : '空间充裕', dskDanger ? 'red' : 'green');

    const monthly = data.network.monthlyBilled;
    const useMonthly = Boolean(monthly && (monthly.rxBytes > 0 || monthly.txBytes > 0));
    const statRxBytes = useMonthly ? monthly.rxBytes : data.network.rxBytes;
    const statTxBytes = useMonthly ? monthly.txBytes : data.network.txBytes;
    const rxGB = statRxBytes / (1024 ** 3);
    const txGB = statTxBytes / (1024 ** 3);
    const biGB = rxGB + txGB;
    const uniGB = biGB / 2;
    const days = useMonthly ? Math.max(1, new Date().getDate()) : Math.max(0.1, data.uptimeSec / 86400);
    const billingMode = data.trafficBillingMode || currentNode?.trafficBillingMode || 'bidirectional';
    const isUnidirectional = billingMode === 'unidirectional';
    const billedGB = isUnidirectional ? Math.max(rxGB, txGB) : biGB;
    const dailyDisplay = isUnidirectional ? (billedGB / days) : (uniGB / days);
    const quota = data.monthlyQuotaGB || DEFAULT_MONTHLY_QUOTA_GB;
    const tPct = Math.min(100, (billedGB / quota) * 100);
    const quotaLabel = quota >= 1000 ? `${(quota / 1000).toFixed(quota % 1000 === 0 ? 0 : 1)}TB` : `${quota}GB`;
    $('trafficCardLabel').textContent = useMonthly
      ? (isUnidirectional ? `本月单向 (vnstat) · ${quotaLabel}配额` : `本月双向 (vnstat) · ${quotaLabel}配额`)
      : (isUnidirectional ? `开机单向计费 · ${quotaLabel}配额` : `开机双向流量 · ${quotaLabel}配额`);
    $('trafficVal').textContent = billedGB.toFixed(billedGB < HEALTH_THRESHOLDS.trafficFinePrecisionGB ? 2 : 1);
    $('trafficSub').innerHTML = isUnidirectional
      ? `入站 <strong>${fmtBytes(statRxBytes)}</strong> · 出站 <strong>${fmtBytes(statTxBytes)}</strong> · 日均 ${dailyDisplay.toFixed(1)} GB`
      : `折算单向约 <strong>${uniGB.toFixed(1)} GB</strong> · 日均 ${dailyDisplay.toFixed(1)} GB`;
    const trafficWarn = tPct >= HEALTH_THRESHOLDS.trafficWarnPct;
    setRing($('trafficRing'), Math.max(2, tPct), trafficWarn ? 'var(--orange)' : 'var(--green)');
    setHealthPill($('trafficHealth'), `已用 ${tPct.toFixed(1)}%`, trafficWarn ? 'orange' : 'green');

    const rxM = fmtMbpsNum(data.network.rxBps);
    const txM = fmtMbpsNum(data.network.txBps);
    hist.peakMbps = Math.max(hist.peakMbps, rxM, txM);
    hist.times.push(nowTimeStr());
    hist.cpuHist.push(cpu);
    hist.memHist.push(mem);
    hist.rxHist.push(rxM);
    hist.txHist.push(txM);
    if (hist.times.length > MAX_HISTORY_POINTS) {
      hist.times.shift();
      hist.cpuHist.shift();
      hist.memHist.shift();
      hist.rxHist.shift();
      hist.txHist.shift();
    }
    $('legCpu').textContent = `${cpu.toFixed(1)}%`;
    $('legMem').textContent = `${mem.toFixed(1)}%`;
    $('legRx').textContent = fmtMbps(data.network.rxBps);
    $('legTx').textContent = fmtMbps(data.network.txBps);
    const portBw = Number(data.portBandwidthMbps || currentNode?.portBandwidthMbps) || DEFAULT_PORT_BANDWIDTH_MBPS;
    $('netPeakNote').textContent = `端口参考上限 ${portBw} Mbps · 本次观测峰值 ${hist.peakMbps.toFixed(2)} Mbps`;
    const retrans = data.network.tcpRetrans;
    const retransPill = $('tcpRetransPill');
    if (Number.isFinite(retrans?.totalPct)) {
      const hasWindow = Number.isFinite(retrans.deltaPct);
      const windowText = hasWindow ? `（窗口 ${retrans.deltaPct.toFixed(2)}%）` : '';
      const rate = hasWindow ? retrans.deltaPct : retrans.totalPct;
      setHealthPill(retransPill, `TCP 重传 累计 ${retrans.totalPct.toFixed(2)}%${windowText}`,
        rate >= HEALTH_THRESHOLDS.tcpRetransWarnPct ? 'orange num' : 'gray num');
    } else {
      retransPill.textContent = '';
      retransPill.classList.add('hidden');
    }
    const drops = data.network.nicDrops;
    const dropsPill = $('nicDropsPill');
    if (dropsPill) {
      if (drops && (Number.isFinite(drops.rxDrops) || Number.isFinite(drops.txDrops))) {
        const totalDrops = Number(drops.rxDrops || 0) + Number(drops.txDrops || 0);
        const totalErrs = Number(drops.rxErrs || 0) + Number(drops.txErrs || 0);
        const hasDropWin = Number.isFinite(drops.rxDropDelta) || Number.isFinite(drops.txDropDelta);
        const dropDelta = Number(drops.rxDropDelta || 0) + Number(drops.txDropDelta || 0);
        const errDelta = Number(drops.rxErrDelta || 0) + Number(drops.txErrDelta || 0);
        const dropPct = Number.isFinite(drops.rxDropPct) ? drops.rxDropPct : null;
        const winText = hasDropWin
          ? `（窗口 +${dropDelta}${dropPct !== null && dropDelta > 0 ? ` · ${dropPct.toFixed(2)}%` : ''}）`
          : '';
        const errText = totalErrs > 0 ? ` · 错包 ${totalErrs}` : '';
        const dropTone = (dropDelta >= HEALTH_THRESHOLDS.nicDropDangerDelta || errDelta > 0)
          ? 'red num'
          : (dropDelta >= HEALTH_THRESHOLDS.nicDropWarnDelta
            || (dropPct !== null && dropPct >= HEALTH_THRESHOLDS.nicDropWarnPct)
            || (!hasDropWin && totalDrops >= HEALTH_THRESHOLDS.nicDropDangerDelta))
            ? 'orange num'
            : 'gray num';
        const udp = data.network.udpStats;
        const udpTip = udp
          ? ` ｜ UDP 错包 ${udp.inErrors || 0} / 缓冲溢出 ${udp.rcvbufErrors || 0} / 无端口 ${udp.noPorts || 0}`
          : '';
        dropsPill.title = `网卡 ${data.network.iface || '--'}：RX 丢包 ${drops.rxDrops || 0} / TX 丢包 ${drops.txDrops || 0} / RX 错包 ${drops.rxErrs || 0} / TX 错包 ${drops.txErrs || 0}${udpTip}`;
        setHealthPill(dropsPill, `网卡丢包 ${totalDrops}${winText}${errText}`, dropTone);
      } else {
        dropsPill.textContent = '';
        dropsPill.classList.add('hidden');
      }
    }
    const tcpStates = data.network.tcpStates;
    const tcpStatesPill = $('tcpStatesPill');
    if (tcpStatesPill) {
      if (tcpStates && Number.isFinite(tcpStates.established)) {
        const synTone = Number(tcpStates.synRecv || 0) >= HEALTH_THRESHOLDS.synRecvWarnCount ? 'orange num' : 'gray num';
        setHealthPill(
          tcpStatesPill,
          `TCP 活跃 ${tcpStates.established} · 半开 ${tcpStates.synRecv || 0} · TW ${tcpStates.timeWait || 0}`,
          synTone,
        );
      } else {
        tcpStatesPill.textContent = '';
        tcpStatesPill.classList.add('hidden');
      }
    }
    const ct = data.network.conntrack;
    const ctPill = $('conntrackPill');
    if (ctPill) {
      if (ct && Number(ct.max) > 0) {
        const ctPct = Number(ct.percent || 0);
        const ctTone = ctPct >= HEALTH_THRESHOLDS.conntrackDangerPct
          ? 'red num'
          : ctPct >= HEALTH_THRESHOLDS.conntrackWarnPct
            ? 'orange num'
            : 'gray num';
        setHealthPill(ctPill, `NAT 连接 ${ct.count} / ${ct.max} (${ctPct.toFixed(1)}%)`, ctTone);
      } else {
        ctPill.textContent = '';
        ctPill.classList.add('hidden');
      }
    }
    const wgRatePill = $('wgRatePill');
    const hasWgRate = Boolean(wg?.active && (Number.isFinite(wg.rxBps) || Number.isFinite(wg.txBps)));
    if (wgRatePill) {
      if (hasWgRate) {
        setHealthPill(wgRatePill, `WG ${wg.interface} ↑ ${fmtMbps(wg.txBps || 0)} · ↓ ${fmtMbps(wg.rxBps || 0)}`, 'teal num');
      } else {
        wgRatePill.textContent = '';
        wgRatePill.classList.add('hidden');
      }
    }
    const floodPill = $('floodWarnPill');
    if (floodPill) {
      const physRx = Number(data.network.rxBps || 0);
      const wgTotal = hasWgRate ? Number(wg.rxBps || 0) + Number(wg.txBps || 0) : 0;
      const rxDropDelta = Number(drops?.rxDropDelta || 0);
      const rxDropsTotal = Number(drops?.rxDrops || 0);
      const suspectedFlood = Boolean(
        hasWgRate
        && wg.role === 'client_full_tunnel'
        && physRx >= HEALTH_THRESHOLDS.floodMinRxBps
        && physRx >= wgTotal * HEALTH_THRESHOLDS.floodRatioWarn
        && (rxDropDelta > 0 || rxDropsTotal >= HEALTH_THRESHOLDS.nicDropDangerDelta),
      );
      if (suspectedFlood) {
        floodPill.title = `物理口 ${data.network.iface || 'eth0'} 入站 ${fmtMbps(physRx)} 远高于 WG 隧道总吞吐 ${fmtMbps(wgTotal)}，且存在网卡丢包，疑似外部 UDP 泛洪打流量`;
        setHealthPill(floodPill, '⚠️ 物理口疑似外部无效流量/泛洪', 'red num');
      } else {
        floodPill.textContent = '';
        floodPill.classList.add('hidden');
      }
    }
    renderOverviewCharts(appState);

    renderOverviewMembers(data.memberLive, { sbInstalled, wg, nodePool: normalizeNodePool(appState.localConfig) });

    $('ovAntiChinaSwitch').classList.toggle('on', sbInstalled && appState.antiChinaEnabled);
    $('ovAuditSwitch').classList.toggle('on', sbInstalled && appState.clashApiEnabled);
    $('ovAntiChinaSwitch').disabled = !sbInstalled;
    $('ovAuditSwitch').disabled = !sbInstalled;

    const sec = data.security;
    $('secCheckTime').textContent = sec.checkedAt ? `最近复检 ${sec.checkedAt}（每 60 秒自动更新）` : '已开启实时守护';
    $('f2bDesc').textContent = `近 24h 拦下 ${sec.failedSsh24h} 次公网爆破 · 累计拉黑 ${sec.fail2banTotal} 个恶意 IP`;
    $('f2bPill').textContent = sec.fail2banActive ? `封禁中 ${sec.fail2banCurrent} IP` : '未运行';
    $('f2bPill').className = `pill num ${sec.fail2banActive ? 'green' : 'red'}`;
    const auth = Object.hasOwn(SSH_PASSWORD_AUTH_META, sec.sshPasswordAuth)
      ? SSH_PASSWORD_AUTH_META[sec.sshPasswordAuth] : SSH_PASSWORD_AUTH_META.unknown;
    setHealthPill($('sshPasswordAuthPill'), auth.label, auth.tone);

    const portCtx = {
      sshPort: data.sshPort,
      servicePort: sbInstalled ? (data.servicePort || sb.config.listenPort) : 0,
      wgPort: wg?.listenPort || 0,
    };
    const seenUfwKeys = new Set();
    const ufwChips = [];
    for (const rule of sec.ufwRules || []) {
      const info = annotatePort(rule, portCtx);
      const key = `${info.port}|${info.desc}`;
      if (seenUfwKeys.has(key)) continue;
      seenUfwKeys.add(key);
      ufwChips.push(`<div class="port-chip"><span class="mono text-strong">${esc(info.port)}</span><span class="pill ${info.tone}">${esc(info.desc)}</span></div>`);
    }
    $('ufwPorts').innerHTML = ufwChips.length
      ? ufwChips.join('')
      : '<span class="sub-note">未检测到 UFW 放行规则</span>';

    $('sysOsLine').textContent = `${data.os} · 内核 ${data.kernel}`;
    if (!sbInstalled) {
      $('sbVerRow').textContent = wg?.active
        ? `WireGuard (${wg.role === 'server' ? '隧道服务端' : '隧道节点'} · ${wg.peerCount || 0} 对端)`
        : '未安装代理内核（纯系统监控）';
      $('sbPortRow').textContent = wg?.active
        ? `${wg.interface} · UDP :${wg.listenPort || '--'}${wg.endpoint ? ` ↔ ${wg.endpoint}` : ''} · ↑${fmtBytes(wg.txBytes)} / ↓${fmtBytes(wg.rxBytes)}`
        : '仅 SSH 系统监控';
    } else {
      $('sbVerRow').textContent = `${sb.version.replace('sing-box version ', 'v')} (${fmtBytes(sb.memoryBytes)})`;
      $('sbPortRow').textContent = `TCP :${sb.config.listenPort} · Reality (${sb.config.sni})${wg?.active ? ` · WG ${wg.interface}${wg.endpoint ? ` → ${wg.endpoint}` : ''}` : ''}`;
    }
    $('recentLogins').textContent = sec.recentLogins.length ? sec.recentLogins.join('\n') : '暂无记录';
    probeVpsCapabilities(appState, forceSecurity, targetNodeId);
  } catch (err) {
    if (appState.activeNodeId !== targetNodeId || seq !== appState.navSeq) return;
    if (err.code === 'NO_PYTHON3' && targetNodeId !== MAIN_VPS_NODE_ID) {
      if (!appState.vpsNoPythonIds) appState.vpsNoPythonIds = new Set();
      appState.vpsNoPythonIds.add(targetNodeId);
      if (typeof opts.onFallbackNat === 'function') {
        opts.onFallbackNat();
        return;
      }
    }
    $('connDot').className = 'dot red';
    $('connText').textContent = TOP_STATUS_DEFAULTS.errorConn;
    $('sbDot').className = err.code === 'NO_HOST' ? 'dot' : 'dot red';
    $('sbText').textContent = err.code === 'NO_HOST' ? TOP_STATUS_DEFAULTS.noHostSb : TOP_STATUS_DEFAULTS.errorSb;
    $('latChip').textContent = TOP_STATUS_DEFAULTS.latPlaceholder;
    $('upChip').textContent = TOP_STATUS_DEFAULTS.upPlaceholder;
    $('syncChip').textContent = TOP_STATUS_DEFAULTS.syncFailed;
    if (err.code === 'NO_SSH_KEY' || err.code === 'AUTH_FAILED') {
      showBanner(`
        <div class="flex-between">
          <div>
            <strong>需配置 SSH 免密登录</strong>。向导会将本机公钥安装到当前节点的 SSH 用户。<br />
            <span class="sub-note">详情：${esc(err.message)}</span>
          </div>
          <button class="btn primary sm" data-action="launch-ssh-wizard">一键配置 SSH 免密</button>
        </div>
      `, false);
    } else if (err.code === 'NO_HOST') {
      showBanner(`
        <div class="flex-between">
          <div>
            <strong>👋 欢迎使用 NodeDeck！</strong>当前尚未绑定服务器。你可以手动引入自己的 VPS / NAT / 多账号，或先开启零隐私演示模式体验完整界面。
          </div>
          <div class="toolbar">
            <button class="btn primary sm" data-action="goto-settings">⚙️ 配置主 VPS</button>
            <button class="btn sm" data-action="add-machine">＋ 添加 VPS / NAT</button>
            <button class="btn sm" data-action="enter-demo-mode">🎭 体验演示模式</button>
          </div>
        </div>
      `, false);
    } else {
      showBanner(`<strong>连接失败：</strong>${esc(err.message)}`, true);
    }
  }
}

export async function openIpCheckSheet(appState = null) {
  const nodeId = appState?.activeNodeId || MAIN_VPS_NODE_ID;
  openModal('ipCheckModal');
  const body = $('ipCheckBody');
  body.innerHTML = '<div class="sub-note empty-cell">正在从服务器实时联合查询 ipinfo + ip-api...</div>';
  try {
    const { data: d } = await invokeCmd('check_vps_ip', { nodeId });
    const flag = countryFlag(d.countryCode);
    const hostOk = d.hosting === false;
    const proxyOk = d.proxy === false;
    const regionLabel = [d.country, d.region, d.city].filter(Boolean).join(' · ') || '归属地未知';
    body.innerHTML = `
      <div class="ip-hero-box">
        <div>
          <div class="sub-note">VPS 当前唯一公网出口 IP</div>
          <div class="ip-hero-val mono num">${flag} ${esc(d.ip || '--')}</div>
          <div class="sub-note mt-xs">${esc(regionLabel)} ${d.postal ? `(${esc(d.postal)})` : ''}</div>
        </div>
        <button class="btn sm primary" data-action="copy-ip" data-ip="${esc(d.ip || '')}">📋 复制</button>
      </div>
      <div class="row-wrap mb-md">
        <span class="pill ${hostOk ? 'green' : 'orange'}">${hostOk ? '✅ 非机房 (hosting: false)' : '⚠️ 机房标记'}</span>
        <span class="pill ${proxyOk ? 'green' : 'red'}">${proxyOk ? '✅ 非代理 (proxy: false)' : '⚠️ 代理标记'}</span>
        <span class="pill blue">${flag} ${esc(d.city || d.country || '未知地区')}</span>
      </div>
      <div class="ios-list mb-lg">
        <div class="ios-row"><span class="ios-row-title">运营商 / ASN</span><span class="mono text-right">${esc(d.org || '--')}</span></div>
        <div class="ios-row"><span class="ios-row-title">ISP 名称</span><span>${esc(d.isp || '--')}</span></div>
        <div class="ios-row"><span class="ios-row-title">时区</span><span class="mono">${esc(d.timezone || '--')}</span></div>
        <div class="ios-row"><span class="ios-row-title">经纬度坐标</span><span class="mono num">${esc(d.loc || '--')}</span></div>
      </div>
      <div class="toolbar toolbar-between">
        <span class="sub-note">深入交叉验证：</span>
        <div class="toolbar">
          ${EXTERNAL_IP_CHECKERS.map((chk, idx) => `
            <button class="btn sm" data-action="open-ip-checker" data-idx="${idx}" data-ip="${esc(d.ip || '')}">${esc(chk.label)}</button>
          `).join('')}
        </div>
      </div>
    `;
  } catch (err) {
    body.innerHTML = `<div class="sub-note text-danger empty-cell">检测失败：${esc(err.message)}</div>`;
  }
}

export function initOverviewEvents(appState, { switchTab, toggleDemoMode, openTerminalSb, openNatEditor }) {
  $('overviewSetupWizardBtn')?.addEventListener('click', () => openSetupWizard(appState, openNatEditor));
  $('goAuditBtn').addEventListener('click', () => switchTab('audit'));
  $('ovOpenSbBtn')?.addEventListener('click', () => openTerminalSb());
  $('vpsProbeCapBtn')?.addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    await probeVpsCapabilities(appState, true, appState.activeNodeId || MAIN_VPS_NODE_ID);
    showToast('已完成当前 VPS 系统与引擎能力探测');
  }));
  $('forceSecBtn').addEventListener('click', (ev) => {
    withButtonLoading(ev.currentTarget, async () => {
      showToast('正在全量复检安全状态...');
      await loadOverview(appState, true);
    });
  });

  $('ovAntiChinaSwitch').addEventListener('click', async (ev) => {
    const sw = ev.currentTarget;
    sw.disabled = true;
    try {
      const res = await invokeCmd('toggle_antichina', {
        enable: !appState.antiChinaEnabled,
        nodeId: appState.activeNodeId || MAIN_VPS_NODE_ID,
      });
      showToast(res.message);
      setTimeout(() => loadOverview(appState), POST_MUTATION_REFRESH_MS);
    } catch (err) {
      showToast(err.message, true);
    } finally {
      sw.disabled = false;
    }
  });

  $('ovAuditSwitch').addEventListener('click', async (ev) => {
    const sw = ev.currentTarget;
    sw.disabled = true;
    try {
      const res = await invokeCmd('configure_audit', {
        enable: !appState.clashApiEnabled,
        logLevel: null,
        nodeId: appState.activeNodeId || MAIN_VPS_NODE_ID,
      });
      showToast(res.message);
      setTimeout(() => loadOverview(appState), POST_MUTATION_REFRESH_MS);
    } catch (err) {
      showToast(err.message, true);
    } finally {
      sw.disabled = false;
    }
  });

  $('quickIpBtn').addEventListener('click', () => openIpCheckSheet(appState));
  $('closeIpModal').addEventListener('click', () => closeModal('ipCheckModal'));

  $('ipCheckBody').addEventListener('click', async (ev) => {
    const btn = ev.target.closest('[data-action]');
    if (!btn) return;
    if (btn.dataset.action === 'copy-ip') {
      try {
        await copyToClipboard(btn.dataset.ip);
        showToast('已复制出口 IP');
      } catch (err) {
        showToast(err.message, true);
      }
    } else if (btn.dataset.action === 'open-ip-checker') {
      const checker = EXTERNAL_IP_CHECKERS[Number(btn.dataset.idx)];
      if (checker) await openExternal(checker.buildUrl(btn.dataset.ip));
    }
  });

  $('overviewMemberStrip').addEventListener('click', (ev) => {
    const card = ev.target.closest('[data-action="goto-audit-user"]');
    if (card) switchTab('audit', card.dataset.user);
  });

  $('setupBanner').addEventListener('click', async (ev) => {
    const btn = ev.target.closest('[data-action]');
    if (!btn) return;
    const act = btn.dataset.action;
    if (act === 'setup-wizard') {
      openSetupWizard(appState, openNatEditor);
    } else if (act === 'goto-settings') {
      switchTab('settings');
    } else if (act === 'add-machine') {
      openNatEditor();
    } else if (act === 'enter-demo-mode') {
      await toggleDemoMode(true);
    } else if (act === 'exit-demo-mode') {
      await toggleDemoMode(false);
    } else if (act === 'launch-ssh-wizard') {
      await withButtonLoading(btn, async () => {
        try {
          const res = await invokeCmd('launch_ssh_wizard', { nodeId: appState.activeNodeId });
          showToast(res.message);
        } catch (err) {
          showToast(err.message, true);
        }
      });
    }
  });
}
