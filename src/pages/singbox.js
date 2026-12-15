/**
 * 全协议动态入站管理（11 种协议自适应：按机器探测到的系统与 sing-box / sb / s-ui / 3x-ui / Xray 面板动态同步）
 */

import { closeModal, confirmDialog, openModal } from '../components/modal.js';
import { openQrModal } from '../components/qr-modal.js';
import { showToast } from '../components/toast.js';
import { openSetupWizard } from '../components/setup-wizard.js';
import {
  CAPABILITY_CACHE_TTL_MS,
  DEFAULT_DIALER_PROXY,
  DEFAULT_NAT_PORTAL_URL,
  DEFAULT_NAT_SINGBOX_CONFIG,
  DEFAULT_SNI,
  DEFAULT_VPS_SINGBOX_CONFIG,
  ENGINE_CATALOG,
  INBOUND_PRESETS,
  MAIN_VPS_NODE_ID,
  POST_MUTATION_REFRESH_MS,
  PROTOCOL_REGISTRY,
} from '../constants/ui-constants.js';
import { copyToClipboard, invokeCmd, withButtonLoading } from '../utils/bridge.js';
import {
  buildMihomoYaml,
  buildStandardNodeLink,
  countryFlag,
  describeSingboxRule,
  esc,
  randomHex,
  randomSs2022Key,
  randomUuidV4,
  resolveSingleNodeDialer,
} from '../utils/format.js';
import { getManagedNode, isMonitorOnlyNode, isUnifiedVpsNode, resolveSupportedProtocols } from '../utils/node-pool.js';
import { getActiveNatNode } from './nat-overview.js';

const $ = (id) => document.getElementById(id);

let currentSbData = null;
let editingInboundOrigTag = null;

function getNodeCapCache(appState, nodeId) {
  if (!appState.nodeCapCache) appState.nodeCapCache = {};
  if (!appState.nodeCapCache[nodeId]) {
    appState.nodeCapCache[nodeId] = { data: null, error: null, fetchedAt: 0 };
  }
  return appState.nodeCapCache[nodeId];
}

function getActiveSupportedProtocols(appState) {
  const cap = getNodeCapCache(appState, appState.activeNodeId).data;
  return resolveSupportedProtocols(cap, currentSbData?.inbounds || []);
}

function populateProtocolSelect(appState, ensureProto = null) {
  const sel = $('newInbProto');
  if (!sel) return;
  const list = getActiveSupportedProtocols(appState);
  const byId = new Map(list.map((p) => [p.id, p]));
  if (ensureProto && PROTOCOL_REGISTRY[ensureProto] && !byId.has(ensureProto)) {
    byId.set(ensureProto, PROTOCOL_REGISTRY[ensureProto]);
  }
  sel.innerHTML = [...byId.values()].map((p) => `
    <option value="${esc(p.id)}">${esc(p.label)}（${esc(p.desc)}）</option>
  `).join('');
}

function updateModalFieldsForProto(proto) {
  const meta = PROTOCOL_REGISTRY[proto] || PROTOCOL_REGISTRY.socks;
  $('newInbSniField').classList.toggle('hidden', !meta.needsSni);
  $('newInbUserField').classList.toggle('hidden', !meta.needsUser);
  $('newInbPassField').classList.toggle('hidden', false);

  if (proto === 'vless' || proto === 'vmess') {
    $('newInbUserLabel').textContent = '首个成员名（修改现有多用户入站时保留原成员）';
    $('newInbPassLabel').textContent = 'UUID（留空自动生成标准 UUIDv4）';
  } else if (meta.credType === 'ss2022') {
    $('newInbUserLabel').textContent = proto === 'wireguard' ? 'Peer 标识名称' : '用户名';
    $('newInbPassLabel').textContent = proto === 'wireguard'
      ? 'WireGuard 私钥 / 预共享密钥（Base64，留空自动生成）'
      : 'Shadowsocks-2022 密钥（16 字节 Base64，留空自动生成）';
  } else if (proto === 'tuic') {
    $('newInbUserLabel').textContent = '首个成员名';
    $('newInbPassLabel').textContent = 'TUIC UUID / 密码（留空自动生成 UUIDv4）';
  } else if (proto === 'hysteria2' || proto === 'trojan' || proto === 'anytls') {
    $('newInbUserLabel').textContent = '首个成员名';
    $('newInbPassLabel').textContent = `${meta.shortLabel} 认证密码（留空自动生成 24 位强密码）`;
  } else {
    $('newInbUserLabel').textContent = '首个使用用户名';
    $('newInbPassLabel').textContent = '访问密码（留空自动生成 24 位强密码）';
  }
}

function openInboundModal(appState, inb = null, forcedProto = null) {
  const isVps = isUnifiedVpsNode(appState.localConfig, appState.activeNodeId, appState.vpsNoPythonIds);
  const managed = getManagedNode(appState.localConfig, appState.activeNodeId);
  const nat = isVps ? null : getActiveNatNode(appState);
  editingInboundOrigTag = inb ? inb.tag : null;

  const supported = getActiveSupportedProtocols(appState);
  const fallbackProto = supported[0]?.id || (isVps ? 'vless' : 'socks');
  const defaultProto = inb
    ? String(inb.type || '').toLowerCase()
    : (forcedProto && PROTOCOL_REGISTRY[forcedProto] ? forcedProto : (isVps ? 'vless' : fallbackProto));
  const preset = INBOUND_PRESETS[defaultProto] || INBOUND_PRESETS.socks;

  populateProtocolSelect(appState, defaultProto);

  const scopeName = managed?.name || (isVps ? (appState.localConfig?.name || '独立 VPS') : (nat?.name || '纳管节点'));
  $('inbModalTitle').textContent = inb
    ? `编辑节点「${inb.tag}」(${scopeName})`
    : `新增入站节点 (${scopeName})`;
  $('newInbProto').value = defaultProto;
  $('newInbProto').disabled = Boolean(inb && isVps && inb.isPrimary);
  $('newInbTag').value = inb ? inb.tag : preset.tag;
  $('newInbPort').value = String(inb ? inb.listenPort : (nat?.servicePort || preset.port));
  $('newInbSni').value = inb?.sni || preset.sni || DEFAULT_SNI;

  const firstUser = Array.isArray(inb?.usersDetail) && inb.usersDetail[0] ? inb.usersDetail[0] : null;
  $('newInbUser').value = firstUser ? (firstUser.username || firstUser.name || '') : (preset.username || 'user');
  $('newInbPass').value = inb
    ? (inb.type === 'shadowsocks' ? (inb.password || '') : (firstUser?.password || firstUser?.uuid || inb.password || ''))
    : '';
  if ($('sbSkipUfw')) $('sbSkipUfw').checked = false;
  $('sbSkipUfwWrap')?.classList.toggle('hidden', !isVps);

  const cap = getNodeCapCache(appState, appState.activeNodeId).data;
  const eng = ENGINE_CATALOG[cap?.engineType] || ENGINE_CATALOG['sing-box'];
  $('inbModalHint').innerHTML = isVps
    ? `⚠️ 当前检测引擎：<strong>${esc(cap?.engineLabel || eng.name)}</strong>。每次保存自动创建历史备份并校验语法，修改端口会自动同步 UFW 规则（请同步检查云厂商网页安全组）。`
    : `⚠️ 当前检测引擎：<strong>${esc(cap?.engineLabel || eng.name)}</strong>。每次保存自动创建历史备份并执行语法校验；NAT 仅公网已映射端口（如 :${nat?.servicePort || 25000}）可直接外连，新增其他端口需同步在服务商后台添加映射。`;

  updateModalFieldsForProto(defaultProto);
  openModal('addInbModal');
}

function renderCapMatrixCard(appState) {
  const summaryEl = $('sbCapSummary');
  const gridEl = $('sbCapMatrixGrid');
  if (!summaryEl || !gridEl) return;

  const cache = getNodeCapCache(appState, appState.activeNodeId);
  const cap = cache.data;
  const protos = resolveSupportedProtocols(cap, currentSbData?.inbounds || []);
  const engId = cap?.engineType || 'sing-box';
  const eng = ENGINE_CATALOG[engId] || ENGINE_CATALOG.unknown;

  if (cap) {
    const cliHint = cap.cliCmd || eng.cliCmd || 'sb';
    summaryEl.innerHTML = `
      已探测：<strong>${esc(cap.os || 'Linux')}</strong> (${esc(cap.arch || 'amd64')} · ${esc(cap.initSystem || 'systemd')})
      · 引擎 <span class="pill ${eng.tone} xs">${esc(cap.engineLabel || eng.name)}</span>
      · 快捷命令 <code>${esc(cliHint)}</code>
      · 动态支持 <strong>${protos.length}</strong> 种协议（点击任意协议芯片快速新增）
    `;
  } else if (cache.error) {
    summaryEl.textContent = `引擎探测失败（已降级为默认协议集）：${cache.error}`;
  } else {
    summaryEl.textContent = `正在探测当前机器的系统与脚本/面板能力... 当前可用 ${protos.length} 种协议`;
  }

  gridEl.innerHTML = protos.map((p) => `
    <button class="proto-chip ${p.deployedCount > 0 ? 'deployed' : ''}" type="button" data-quick-proto="${esc(p.id)}" title="${esc(p.desc)}">
      <span class="proto-chip-name">${esc(p.shortLabel)}</span>
      ${p.deployedCount > 0 ? `<span class="pill green xs num">已部署 ${p.deployedCount}</span>` : '<span class="pill gray xs">＋ 添加</span>'}
    </button>
  `).join('');
}

async function ensureNodeCapabilities(appState, nodeId, force = false) {
  const seq = appState.navSeq;
  const cache = getNodeCapCache(appState, nodeId);
  if (!force && cache.fetchedAt > 0 && Date.now() - cache.fetchedAt < CAPABILITY_CACHE_TTL_MS) {
    renderCapMatrixCard(appState);
    return cache.data;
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
  if (appState.activeNodeId === nodeId && appState.navSeq === seq) {
    renderCapMatrixCard(appState);
  }
  return cache.data;
}

function renderInboundDetailsRows(inb, proto) {
  const firstUser = (inb.usersDetail || [])[0] || {};
  const userPills = (inb.users || []).map((u) => `<span class="pill gray ml-xs">${esc(u)}</span>`).join('') || '--';

  if (proto === 'vless') {
    const isoParts = [
      inb.handshakeBindInterface ? `bind_interface=${inb.handshakeBindInterface}` : '',
      inb.handshakeInet4Bind ? `inet4_bind=${inb.handshakeInet4Bind}` : '',
      inb.maxTimeDifference ? `max_time_diff=${inb.maxTimeDifference}` : '',
    ].filter(Boolean);
    return `
      <div class="ios-row"><span class="ios-row-title">伪装域名 (SNI)</span><span class="mono">${esc(inb.sni || '--')}</span></div>
      <div class="ios-row"><span class="ios-row-title">ShortID</span><span class="mono">${esc(inb.shortId || '--')}</span></div>
      ${isoParts.length ? `<div class="ios-row"><span class="ios-row-title">Reality 回落保护</span><span class="mono"><span class="pill teal xs">${esc(isoParts.join(' · '))}</span></span></div>` : ''}
      <div class="ios-row"><span class="ios-row-title">授权用户 (${inb.userCount}人)</span><span>${userPills}</span></div>
    `;
  }
  if (proto === 'shadowsocks') {
    return `
      <div class="ios-row"><span class="ios-row-title">加密套件</span><span class="mono">${esc(inb.method || '--')}${String(inb.method || '').startsWith('2022-blake3-') ? ' <span class="pill blue xs ml-xs">支持 EIH 多用户</span>' : ''}</span></div>
      <div class="ios-row"><span class="ios-row-title">服务端主密钥</span><span class="mono">${esc((inb.password || '').slice(0, 10))}••••</span></div>
      <div class="ios-row"><span class="ios-row-title">授权用户 (${inb.userCount}人)</span><span>${(inb.users || []).map((u) => `<span class="pill purple ml-xs">${esc(u)}</span>`).join('') || '--'}</span></div>
    `;
  }
  if (proto === 'socks' || proto === 'http' || proto === 'mixed') {
    return `
      <div class="ios-row"><span class="ios-row-title">使用用户 (${inb.userCount}人)</span><span>${(inb.users || []).map((u) => `<span class="pill blue ml-xs">${esc(u)}</span>`).join('') || '无鉴权'}</span></div>
      <div class="ios-row"><span class="ios-row-title">首个凭证</span><span class="mono">${esc(firstUser.username || '--')} / ${esc((firstUser.password || '').slice(0, 8))}••••</span></div>
    `;
  }
  if (proto === 'hysteria2' || proto === 'tuic' || proto === 'trojan' || proto === 'anytls') {
    const cred = firstUser.password || firstUser.uuid || inb.password || '';
    return `
      <div class="ios-row"><span class="ios-row-title">TLS / SNI</span><span class="mono">${esc(inb.sni || DEFAULT_SNI)}</span></div>
      <div class="ios-row"><span class="ios-row-title">授权用户 (${inb.userCount || 1}人)</span><span>${userPills}</span></div>
      <div class="ios-row"><span class="ios-row-title">认证凭证</span><span class="mono">${esc(cred.slice(0, 10))}••••</span></div>
    `;
  }
  if (proto === 'vmess') {
    const uuid = firstUser.uuid || firstUser.password || '';
    return `
      <div class="ios-row"><span class="ios-row-title">传输 / SNI</span><span class="mono">${esc(inb.sni || 'tcp / ws')}</span></div>
      <div class="ios-row"><span class="ios-row-title">授权用户 (${inb.userCount || 1}人)</span><span>${userPills}</span></div>
      <div class="ios-row"><span class="ios-row-title">首个 UUID</span><span class="mono">${esc(uuid.slice(0, 12))}••••</span></div>
    `;
  }
  if (proto === 'wireguard') {
    return `
      <div class="ios-row"><span class="ios-row-title">Peer 数量</span><span class="mono">${inb.userCount || 1} 个端点</span></div>
      <div class="ios-row"><span class="ios-row-title">密钥状态</span><span class="mono">${esc((inb.password || firstUser.password || '').slice(0, 10))}••••</span></div>
    `;
  }
  return `<div class="ios-row"><span class="ios-row-title">协议类型</span><span class="mono">${esc(proto)}</span></div>`;
}

function renderSingboxData(appState, data, scopeMeta) {
  currentSbData = { ...data, scopeMeta };
  const inbs = data.inbounds || [];
  $('navInbBadge').textContent = String(inbs.length);

  const cap = getNodeCapCache(appState, scopeMeta.nodeId).data;
  const eng = ENGINE_CATALOG[cap?.engineType] || ENGINE_CATALOG['sing-box'];
  $('sbScopeTitle').textContent = `${scopeMeta.flag} ${scopeMeta.name} · 协议与入站管理 (${eng.badge})`;
  $('sbScopeSub').innerHTML = scopeMeta.isVps
    ? '按机器实测内核/面板动态解锁协议 · 每次修改自动备份 → 语法校验 → 自动同步防火墙 → 平滑重启'
    : `零 Python SSH 原子变更 (${esc(scopeMeta.cfgPath)}) · 自动备份与回滚 · 支持全协议链接与 Mihomo YAML`;
  $('sbOpenNatTermBtn').classList.toggle('hidden', scopeMeta.isVps);
  $('sbJsonTitle').textContent = `完整配置只读检查（${scopeMeta.cfgPath}）`;

  const dnsServer = (data.dns?.servers || []).map((s) => `${s.type}${s.server ? `://${s.server}` : ''} (${s.tag || 'dns'})`).join(', ');
  $('sbDnsSub').textContent = `DNS：${dnsServer || '--'} · 策略：${data.dns?.strategy || 'default'} · 日志：${data.log?.level || 'default'}`;

  renderCapMatrixCard(appState);

  $('sbInboundsGrid').innerHTML = inbs.map((inb, idx) => {
    const proto = String(inb.type || '').toLowerCase();
    const meta = PROTOCOL_REGISTRY[proto];
    const tone = meta?.tone || 'gray';
    const shortLabel = meta?.shortLabel || proto.toUpperCase();
    const canDelete = !(inbs.length <= 1 || (scopeMeta.isVps && inb.isPrimary));

    return `
      <div class="card">
        <div class="card-head">
          <div class="row-inline">
            <strong class="user-name-lg">${esc(inb.tag)}</strong>
            <span class="pill ${tone}">${esc(shortLabel)}</span>
            ${inb.isPrimary ? '<span class="pill green">主入口</span>' : '<span class="pill gray">扩展</span>'}
          </div>
          <span class="pill blue mono">:${esc(inb.listenPort)}</span>
        </div>
        <div class="ios-list mb-md">
          ${renderInboundDetailsRows(inb, proto)}
        </div>
        <div class="toolbar">
          <button class="btn sm primary" data-action="edit-inb" data-idx="${idx}">✏️ 编辑协议/密码</button>
          <button class="btn sm" data-action="goto-users">👥 管理用户</button>
          <button class="btn sm" data-action="copy-link" data-idx="${idx}">📋 链接</button>
          <button class="btn sm" data-action="show-qr" data-idx="${idx}">📱 二维码</button>
          <button class="btn sm" data-action="copy-yaml" data-idx="${idx}">📋 YAML</button>
          ${canDelete
            ? `<button class="btn sm danger" data-action="del-inb" data-tag="${esc(inb.tag)}" data-port="${esc(inb.listenPort)}">🗑️</button>`
            : '<span class="sub-note">受保护</span>'}
        </div>
      </div>
    `;
  }).join('') || '<div class="sub-note">当前配置暂无入站节点</div>';

  $('sbRulesList').innerHTML = (data.rules || []).length
    ? data.rules.map((r, idx) => {
      const desc = describeSingboxRule(r);
      return `
        <div class="ios-row">
          <div>
            <div class="ios-row-title">${idx + 1}. ${esc(desc.title)}</div>
            <div class="ios-row-desc">${esc(desc.desc)}</div>
          </div>
          <span class="pill ${desc.tone}">生效中</span>
        </div>
      `;
    }).join('')
    : '<div class="ios-row"><span class="sub-note">当前采用默认直出规则 (final: direct)</span></div>';

  $('sbBackupsList').innerHTML = (data.backups || []).length
    ? data.backups.map((b) => `
        <div class="ios-row">
          <span class="mono">${esc(b)}</span>
          <button class="btn sm" data-action="restore-bak" data-backup="${esc(b)}">↺ 一键回滚</button>
        </div>
      `).join('')
    : '<div class="ios-row"><span class="sub-note">暂无历史备份（首次在面板修改后自动生成）</span></div>';

  $('sbRawJson').textContent = data.rawJson || '';
}

export async function loadSingboxConfig(appState) {
  const nodeId = appState?.activeNodeId || MAIN_VPS_NODE_ID;
  const seq = appState?.navSeq;
  const isVps = isUnifiedVpsNode(appState?.localConfig, nodeId, appState?.vpsNoPythonIds);
  const managed = getManagedNode(appState?.localConfig, nodeId);

  if (isVps) {
    const flag = countryFlag(managed?.region || appState.localConfig?.region || 'US');
    const name = managed?.name || appState.localConfig?.name || '独立 VPS';
    const cfgPath = managed?.engineProfile?.configPath || DEFAULT_VPS_SINGBOX_CONFIG;
    $('natSingboxPane').classList.add('hidden');
    $('vpsSingboxPane').classList.remove('hidden');
    $('sbRawJson').textContent = '正在经 SSH 探测引擎并读取入站配置与备份清单...';
    try {
      const [{ data }] = await Promise.all([
        invokeCmd('get_singbox_config', { nodeId }),
        ensureNodeCapabilities(appState, nodeId, false),
      ]);
      if (appState.activeNodeId !== nodeId || appState.navSeq !== seq) return;
      if (data?.installed === false || isMonitorOnlyNode(managed)) {
        currentSbData = null;
        $('navInbBadge').textContent = '--';
        $('vpsSingboxPane').classList.add('hidden');
        $('natSingboxPane').classList.remove('hidden');
        const wg = data?.wgTunnel || null;
        $('natSingboxPane').innerHTML = `
          <div class="card empty-state-box">
            <div class="empty-state-icon">🛡️</div>
            <h3 class="card-title-lg mb-sm">${flag} ${esc(name)} · ${wg?.active ? 'WireGuard 隧道出口机' : '纯系统监控模式'}</h3>
            <p class="sub-note empty-state-desc">
              ${wg?.active
                ? `该机器未安装 <code>sing-box</code> 代理内核，通过内核 WireGuard 隧道（<code>${esc(wg.interface)}</code> · UDP <code>:${esc(wg.listenPort || '--')}</code>）直接转发上游线路流量，零额外加解密开销。所有入站协议与成员管理请在前置线路机操作。`
                : `未在服务器检测到 <code>${esc(cfgPath)}</code>。该机器当前处于纯系统监控模式，如需部署代理内核可在内置 SSH 终端中操作。`}
            </p>
            <div class="toolbar toolbar-center">
              <button class="btn primary" data-action="vps-sb-terminal">⌨️ 打开 SSH 交互终端</button>
              <button class="btn" data-action="vps-sb-edit">⚙️ 编辑节点配置</button>
            </div>
          </div>
        `;
        return;
      }
      renderSingboxData(appState, data, {
        isVps: true,
        nodeId,
        flag,
        name,
        cfgPath,
      });
    } catch (err) {
      if (appState.activeNodeId !== nodeId || appState.navSeq !== seq) return;
      if ((err.code === 'NO_PYTHON3' || String(err.message).includes('NO_PYTHON3')) && nodeId !== MAIN_VPS_NODE_ID) {
        appState.vpsNoPythonIds ??= new Set();
        appState.vpsNoPythonIds.add(nodeId);
        return loadSingboxConfig(appState);
      }
      showToast(err.message, true);
    }
    return;
  }

  const node = getActiveNatNode(appState);
  if (!node) return;
  const flag = countryFlag(node.region);

  if (!node.sshPort || !node.publicIp) {
    $('vpsSingboxPane').classList.add('hidden');
    $('natSingboxPane').classList.remove('hidden');
    $('natSingboxPane').innerHTML = `
      <div class="card empty-state-box">
        <div class="empty-state-icon">🧩</div>
        <h3 class="card-title-lg mb-sm">${flag} ${esc(node.name)} · 协议与入站配置维护</h3>
        <p class="sub-note empty-state-desc">
          该节点尚未配置公网 SSH 端口。填入 SSH 端口后即可自动探测已安装脚本/面板（sing-box / s-ui / 3x-ui / Xray）并在线管理全部协议，或先打开官方 Web 终端操作 <code>${esc(node.singboxConfigPath || DEFAULT_NAT_SINGBOX_CONFIG)}</code>。
        </p>
        <div class="toolbar toolbar-center">
          <button class="btn primary" data-action="nat-sb-terminal">🖥️ 打开官方 Web 终端</button>
          <button class="btn" data-action="nat-sb-edit">⚙️ 配置 SSH 端口</button>
        </div>
      </div>
    `;
    return;
  }

  $('natSingboxPane').classList.add('hidden');
  $('vpsSingboxPane').classList.remove('hidden');
  $('sbRawJson').textContent = '正在经 SSH 探测引擎并读取入站配置与备份清单...';
  try {
    const [data] = await Promise.all([
      invokeCmd('get_nat_alpine_config', { nodeId: node.id }),
      ensureNodeCapabilities(appState, node.id, false),
    ]);
    if (appState.activeNodeId !== node.id || appState.navSeq !== seq) return;
    renderSingboxData(appState, data, {
      isVps: false,
      nodeId: node.id,
      flag,
      name: node.name,
      cfgPath: node.engineProfile?.configPath || node.singboxConfigPath || DEFAULT_NAT_SINGBOX_CONFIG,
    });
  } catch (err) {
    if (appState.activeNodeId !== node.id || appState.navSeq !== seq) return;
    showToast(err.message, true);
  }
}

export function initSingboxEvents(appState, { switchTab, reloadOverview, openNatEditor, openConfigExporter, openTerminalSb }) {
  $('singboxSetupWizardBtn')?.addEventListener('click', () => openSetupWizard(appState, openNatEditor));
  $('sbOpenExportBtn')?.addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, () => openConfigExporter(null)));
  $('sbOpenCliBtn')?.addEventListener('click', () => openTerminalSb());
  $('sbReprobeCapBtn')?.addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    await ensureNodeCapabilities(appState, appState.activeNodeId, true);
    showToast('已重新探测当前机器的系统与可用协议能力');
  }));
  $('sbCapMatrixGrid')?.addEventListener('click', (ev) => {
    const btn = ev.target.closest('[data-quick-proto]');
    if (!btn) return;
    openInboundModal(appState, null, btn.dataset.quickProto);
  });

  $('sbOpenRemotePanelBtn')?.addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    try {
      const theme = document.documentElement.getAttribute('data-theme') || 'light';
      const res = await invokeCmd('open_remote_singbox_panel', { nodeId: appState.activeNodeId, theme });
      showToast(res.message || `已经 SSH 加密回环隧道打开远端监控面板 (127.0.0.1:${res.localPort})`);
    } catch (err) {
      showToast(err.message, true);
    }
  }));

  $('natSingboxPane').addEventListener('click', async (ev) => {
    const btn = ev.target.closest('[data-action]');
    if (!btn) return;
    if (btn.dataset.action === 'vps-sb-terminal') {
      openTerminalSb();
      return;
    }
    if (btn.dataset.action === 'vps-sb-edit') {
      if (appState.activeNodeId) openNatEditor(appState.activeNodeId);
      return;
    }
    const node = getActiveNatNode(appState);
    if (!node) return;
    if (btn.dataset.action === 'nat-sb-terminal') {
      if (!node.portalUrl) return showToast('请先在节点配置中填写官方控制台 URL', true);
      await withButtonLoading(btn, async () => {
        try {
          await invokeCmd('open_account_window', {
            profileId: node.providerProfileId || 'nat_main',
            title: `${node.name} · 官方控制台`,
            url: node.portalUrl || DEFAULT_NAT_PORTAL_URL,
          });
        } catch (err) {
          showToast(err.message, true);
        }
      });
    } else if (btn.dataset.action === 'nat-sb-edit') {
      openNatEditor(node.id);
    }
  });

  $('sbOpenNatTermBtn').addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    const node = getActiveNatNode(appState);
    if (!node || !node.portalUrl) return showToast('请先在节点配置中填写官方控制台 URL', true);
    try {
      await invokeCmd('open_account_window', {
        profileId: node.providerProfileId || 'nat_main',
        title: `${node.name} · 官方控制台`,
        url: node.portalUrl || DEFAULT_NAT_PORTAL_URL,
      });
    } catch (err) {
      showToast(err.message, true);
    }
  }));

  $('openAddInbBtn').addEventListener('click', () => openInboundModal(appState, null));

  $('newInbProto').addEventListener('change', (ev) => {
    const proto = ev.target.value;
    updateModalFieldsForProto(proto);
    if (!editingInboundOrigTag) {
      const preset = INBOUND_PRESETS[proto] || INBOUND_PRESETS.socks;
      $('newInbTag').value = preset.tag;
      if (isUnifiedVpsNode(appState.localConfig, appState.activeNodeId, appState.vpsNoPythonIds)) {
        $('newInbPort').value = String(preset.port);
      }
      if (preset.sni) $('newInbSni').value = preset.sni;
    }
  });

  $('genInbPassBtn').addEventListener('click', () => {
    const proto = $('newInbProto').value;
    const meta = PROTOCOL_REGISTRY[proto] || PROTOCOL_REGISTRY.socks;
    if (meta.credType === 'uuid') $('newInbPass').value = randomUuidV4();
    else if (meta.credType === 'ss2022') $('newInbPass').value = randomSs2022Key();
    else $('newInbPass').value = randomHex(24);
  });

  $('cancelAddInb').addEventListener('click', () => closeModal('addInbModal'));

  $('confirmAddInb').addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    const proto = $('newInbProto').value;
    const tag = $('newInbTag').value.trim();
    const port = Number($('newInbPort').value);
    const sni = $('newInbSni').value.trim();
    const username = $('newInbUser').value.trim();
    const password = $('newInbPass').value.trim();
    if (!tag || !port) {
      showToast('请填写节点标识和监听端口', true);
      return;
    }
    try {
      const payload = {
        op: editingInboundOrigTag ? 'edit' : 'add',
        origTag: editingInboundOrigTag,
        proto,
        tag,
        port,
        sni: sni || null,
        method: null,
        username: username || null,
        password: password || null,
        origName: null,
        skipUfw: Boolean($('sbSkipUfw')?.checked),
      };
      const res = await invokeCmd('mutate_node_inbound', { nodeId: appState.activeNodeId, payload });
      closeModal('addInbModal');
      if (res.realityPublicKey && appState.activeNodeId !== MAIN_VPS_NODE_ID) {
        const node = getActiveNatNode(appState);
        if (node) node.realityPublicKey = res.realityPublicKey;
      }
      showToast(res.message || '节点保存成功');
      setTimeout(() => { loadSingboxConfig(appState); reloadOverview(); }, POST_MUTATION_REFRESH_MS);
    } catch (err) {
      showToast(err.message, true);
    }
  }));

  $('copySbJsonBtn').addEventListener('click', async () => {
    try {
      await copyToClipboard($('sbRawJson').textContent);
      showToast('已复制脱敏配置文件内容');
    } catch (err) {
      showToast(err.message, true);
    }
  });

  $('sbInboundsGrid').addEventListener('click', async (ev) => {
    const btn = ev.target.closest('[data-action]');
    if (!btn || !currentSbData) return;
    const act = btn.dataset.action;

    if (act === 'goto-users') {
      appState.usersViewMode = 'current';
      switchTab('users');
      return;
    }

    if (act === 'edit-inb') {
      const inb = (currentSbData.inbounds || [])[Number(btn.dataset.idx)];
      if (inb) openInboundModal(appState, inb);
      return;
    }

    if (act === 'show-qr') {
      const inb = (currentSbData.inbounds || [])[Number(btn.dataset.idx)];
      if (!inb) return;
      const link = buildStandardNodeLink(inb, currentSbData.host || '', currentSbData.publicKey || '', currentSbData.scopeMeta?.name || '');
      openQrModal({
        title: `📱 ${currentSbData.scopeMeta?.name || ''} · ${inb.tag} (${String(inb.type || '').toUpperCase()})`,
        link,
      });
      return;
    }

    if (act === 'copy-link' || act === 'copy-yaml') {
      const inb = (currentSbData.inbounds || [])[Number(btn.dataset.idx)];
      if (!inb) return;
      const host = currentSbData.host || '';
      const pbk = currentSbData.publicKey || '';
      const nodeName = currentSbData.scopeMeta?.name || '';
      const dialer = resolveSingleNodeDialer(
        currentSbData.scopeMeta,
        appState.localConfig?.dialerProxy || DEFAULT_DIALER_PROXY,
      );
      const text = act === 'copy-link'
        ? buildStandardNodeLink(inb, host, pbk, nodeName)
        : buildMihomoYaml(inb, host, pbk, nodeName, null, dialer);
      const protoTag = String(inb.type || '').toUpperCase();
      try {
        await copyToClipboard(text);
        showToast(act === 'copy-link'
          ? `已复制 ${protoTag} 分享链接（${inb.tag}）`
          : `已复制 ${protoTag} ${dialer ? '链式' : '直连'} Mihomo / Clash YAML`);
      } catch (err) {
        showToast(err.message, true);
      }
      return;
    }

    if (act === 'del-inb') {
      const { tag, port } = btn.dataset;
      const ok = await confirmDialog({
        title: `删除入站节点「${tag}」`,
        message: `确认删除端口 :${port} 入站节点？面板将自动备份并校验配置后重启服务。`,
        confirmText: '确认删除',
        danger: true,
      });
      if (!ok) return;
      await withButtonLoading(btn, async () => {
        try {
          const res = await invokeCmd('mutate_node_inbound', {
            nodeId: appState.activeNodeId,
            payload: { op: 'delete', tag, origTag: null, proto: null, port: null, sni: null, method: null, username: null, password: null, origName: null },
          });
          showToast(res.message);
          setTimeout(() => { loadSingboxConfig(appState); reloadOverview(); }, POST_MUTATION_REFRESH_MS);
        } catch (err) {
          showToast(err.message, true);
        }
      });
    }
  });

  $('sbBackupsList').addEventListener('click', async (ev) => {
    const btn = ev.target.closest('[data-action="restore-bak"]');
    if (!btn) return;
    const { backup } = btn.dataset;
    const isVps = isUnifiedVpsNode(appState.localConfig, appState.activeNodeId, appState.vpsNoPythonIds);
    const ok = await confirmDialog({
      title: '恢复历史备份配置',
      message: `确认将当前节点的配置文件还原为 ${backup} 并重启服务？`,
      confirmText: '确认还原',
      danger: true,
    });
    if (!ok) return;
    await withButtonLoading(btn, async () => {
      try {
        const res = isVps
          ? await invokeCmd('restore_singbox_backup', { backup, nodeId: appState.activeNodeId })
          : await invokeCmd('restore_nat_alpine_backup', { nodeId: appState.activeNodeId, backup });
        showToast(res.message || '已还原历史备份');
        setTimeout(() => { loadSingboxConfig(appState); reloadOverview(); }, POST_MUTATION_REFRESH_MS);
      } catch (err) {
        showToast(err.message, true);
      }
    });
  });
}
