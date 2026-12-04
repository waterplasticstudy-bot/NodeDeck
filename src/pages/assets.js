/**
 * 续费与多账号中心模块（双模按需流量同步：免订阅仪表盘识别 + 可选单次订阅查流 + 独立 WebView2 沙箱会话隔离）
 */

import { closeModal, confirmDialog, openModal } from '../components/modal.js';
import { showToast } from '../components/toast.js';
import {
  ACCOUNT_CATEGORY_LABELS,
  BILLING_CYCLE_LABELS,
  DEFAULT_HOST_EXIT_API_URL,
  DEFAULT_NAT_PORTAL_URL,
  DEFAULT_NAT_SINGBOX_CONFIG,
  ENGINE_CATALOG,
  HEALTH_THRESHOLDS,
  MAIN_VPS_NODE_ID,
  MACHINE_QUICK_PRESETS,
  TOPOLOGY_ROLE_META,
  NODE_ROLE_LABELS,
  NODE_ROLES,
} from '../constants/ui-constants.js';
import { invokeCmd, openExternal, withButtonLoading } from '../utils/bridge.js';
import {
  accentColorVar,
  billingCycleLabel,
  countryFlag,
  esc,
  fmtBytes,
  fmtPingMs,
  fmtSyncedTime,
  getExpiryMeta,
} from '../utils/format.js';

import { calcDeduplicatedMonthlyCost, findPresetsReferencingNode, getManagedNode, normalizeNodePool, parseQuickImportText } from '../utils/node-pool.js';

const $ = (id) => document.getElementById(id);

let editingAccountId = null;
let editingNatId = null;
let machineRoleFilter = 'all';
let machineProviderFilter = 'all';
let nodesChanged = () => {};
let selectedPresetId = '';
let editorRevision = 0;
const unbindingNodes = new Set();

export function updateAssetsNavBadge(appState) {
  const cfg = appState.localConfig;
  if (!cfg) return;
  const accounts = cfg.providerAccounts || [];
  const nats = normalizeNodePool(cfg);
  let urgent = 0;
  let danger = 0;

  for (const item of [...accounts, ...nats]) {
    const meta = getExpiryMeta(item.expiresAt, item.autoRenew);
    if (meta.urgent) urgent += 1;
    if (meta.tone === 'red') danger += 1;
  }

  const badge = $('navAssetsBadge');
  if (!badge) return;
  if (urgent > 0) {
    badge.textContent = `临期 ${urgent}`;
    badge.className = `nav-badge num ${danger > 0 ? 'danger' : 'warn'}`;
  } else {
    badge.textContent = String(accounts.length + nats.length);
    badge.className = 'nav-badge num';
  }
}

function renderTrafficProgressBlock(snap) {
  if (!snap || !snap.totalBytes) return '';
  const pct = Math.min(100, Number(snap.percent || 0));
  const usedLabel = snap.usedText || fmtBytes(snap.usedBytes);
  const totalLabel = snap.totalText || fmtBytes(snap.totalBytes);
  const srcLabel = snap.source === 'host-billing'
    ? '宿主机计费'
    : snap.source === 'subscription'
      ? '订阅查流'
      : '仪表盘识别';
  const timeLabel = fmtSyncedTime(snap.syncedAt);
  return `
    <div class="sub-progress-wrap">
      <div class="flex-between sub-note num">
        <span>${esc(srcLabel)}${timeLabel ? ` · ${esc(timeLabel)}` : ''}</span>
        <strong>${esc(usedLabel)} / ${esc(totalLabel)} (${pct.toFixed(1)}%)</strong>
      </div>
      <div class="sub-progress-track">
        <div class="sub-progress-fill" style="width:${pct.toFixed(1)}%"></div>
      </div>
      ${snap.cycleText ? `<div class="sub-note">${esc(snap.cycleText)}</div>` : ''}
    </div>
  `;
}

export function renderAssetsPage(appState) {
  const cfg = appState.localConfig;
  if (!cfg) return;
  const accounts = cfg.providerAccounts || [];
  const nats = normalizeNodePool(cfg);
  const sessions = appState.accountSessions || {};

  const { monthlyTotal, yearlyTotal, airportCost, vpsCost, natCost, dedupedCount } = calcDeduplicatedMonthlyCost(cfg);
  const urgentCount = [...accounts, ...nats].filter((item) => getExpiryMeta(item.expiresAt || item.trafficSnapshot?.expiresAt, item.autoRenew).urgent).length;

  const vpsExtraCount = nats.filter((n) => n.nodeRole === NODE_ROLES.vps).length;
  const natOnlyCount = nats.length - vpsExtraCount;
  const activeSessionProfiles = Object.values(sessions).filter(Boolean).length;
  $('assetsMonthlyCost').textContent = `¥${monthlyTotal.toFixed(1)}`;
  $('assetsCostSub').textContent = `约 ¥${yearlyTotal.toFixed(0)}/年 · 订阅 ¥${airportCost.toFixed(0)} · VPS ¥${vpsCost.toFixed(0)} · NAT ¥${natCost.toFixed(0)}${dedupedCount ? ` · 已自动去重 ${dedupedCount} 项关联账单` : ''}`;
  $('assetsTotalCount').textContent = String(accounts.length + nats.length);
  $('assetsCountSub').textContent = `${accounts.length} 个服务商账号 · ${vpsExtraCount} 台 VPS · ${natOnlyCount} 台 NAT`;
  $('assetsUrgentCount').textContent = String(urgentCount);
  $('assetsUrgentSub').textContent = urgentCount > 0 ? '请留意下方标橙/标红卡片续费' : '当前所有资产到期充裕';
  $('assetsSessionCount').textContent = String(activeSessionProfiles);

  $('providerAccountsGrid').innerHTML = accounts.map((acc) => {
    const effectiveExpire = acc.expiresAt || acc.trafficSnapshot?.expiresAt || '';
    const exp = getExpiryMeta(effectiveExpire, acc.autoRenew);
    const signed = Boolean(sessions[acc.profileId]);
    const color = accentColorVar(acc.accentColor);
    const catLabel = ACCOUNT_CATEGORY_LABELS[acc.category] || '服务商';
    const hasPortal = Boolean(acc.portalUrl && acc.portalUrl.trim());
    const hasRenew = Boolean((acc.renewUrl || acc.portalUrl || '').trim());
    const hasSub = Boolean(acc.subscriptionUrl && acc.subscriptionUrl.trim());

    const linkedNodes = nats.filter((node) => node.providerProfileId && node.providerProfileId === acc.profileId);

    return `
      <div class="asset-card ${exp.cardClass}">
        <div class="flex-between">
          <span class="row-inline user-name-lg">
            <span class="color-dot" style="background:${color}"></span>
            ${esc(acc.name)}
          </span>
          <span class="pill ${signed ? 'green' : 'gray'}">${signed ? '🔒 已记登录态' : '⚪ 未登录'}</span>
        </div>

        <div class="row-wrap">
          <span class="pill blue xs">${esc(catLabel)}</span>
          <span class="pill gray xs mono">沙箱: ${esc(acc.profileId)}</span>
          <span class="pill ${exp.tone} xs">${esc(exp.text)}</span>
        </div>

        <div class="flex-between">
          <div>
            <div class="sub-note">${esc(acc.accountLabel || '未设账号备注')}</div>
            <div class="sub-note">${esc(acc.planName || '未填套餐')}</div>
          </div>
          <div class="text-right">
            <div class="asset-price num">${Number(acc.priceCny || 0) > 0 ? `¥${Number(acc.priceCny).toFixed(1)}` : '--'}</div>
            <div class="sub-note">${esc(billingCycleLabel(acc.billingCycle))}${effectiveExpire ? ` · ${esc(effectiveExpire)}` : ''}</div>
          </div>
        </div>

        ${linkedNodes.length ? `<div class="row-wrap">${linkedNodes.map((node) => `<button class="btn sm machine-lineage" data-action="acc-filter-machines" data-id="${esc(acc.id)}" title="查看关联机器">${node.isPrimary ? '⭐' : '🖥️'} ${esc(node.name)}</button>`).join('')}</div>` : ''}
        ${renderTrafficProgressBlock(acc.trafficSnapshot)}
        ${acc.notes ? `<div class="sub-note">${esc(acc.notes)}</div>` : ''}

        <div class="toolbar mt-xs">
          <button class="btn sm primary" data-action="acc-open-isolated" data-id="${esc(acc.id)}" ${hasPortal ? '' : 'disabled'}>🪟 独立窗口</button>
          <button class="btn sm" data-action="acc-scrape-traffic" data-id="${esc(acc.id)}" ${hasPortal ? '' : 'disabled'}>🪞 识别流量</button>
          ${hasSub ? `<button class="btn sm" data-action="acc-sync-sub" data-id="${esc(acc.id)}" title="手动单次拉取 subscription-userinfo，不后台轮询">↻ 订阅查流</button>` : ''}
          <button class="btn sm" data-action="acc-open-browser" data-id="${esc(acc.id)}" ${hasRenew ? '' : 'disabled'}>↗ 续费</button>
          <button class="btn sm" data-action="acc-edit" data-id="${esc(acc.id)}">✏️ 编辑</button>
        </div>
      </div>
    `;
  }).join('') || `
    <div class="card empty-state-box col-span-full">
      <div class="empty-state-icon">💳</div>
      <div class="sub-note">尚未添加服务商账号卡片。点击右上角「＋ 新增账号」即可手动引入任意 VPS / NAT / 代理服务商控制台。</div>
    </div>
  `;

  const providerSel = $('assetsMachineProviderFilter');
  const providers = [...new Set(nats.map((n) => (n.providerName || n.providerProfileId || '未分类厂家').trim()).filter(Boolean))];
  let linkedProfile = machineProviderFilter.startsWith('profile:') ? machineProviderFilter.slice(8) : '';
  if (linkedProfile && !nats.some((n) => n.providerProfileId === linkedProfile)) {
    linkedProfile = '';
    machineProviderFilter = 'all';
  }
  const filterOptions = linkedProfile ? [...providers, machineProviderFilter] : providers;
  if (providerSel) {
    if (machineProviderFilter !== 'all' && !filterOptions.includes(machineProviderFilter)) {
      machineProviderFilter = 'all';
    }
    providerSel.innerHTML = `<option value="all">全部厂家 (${providers.length})</option>${filterOptions.map((p) => `<option value="${esc(p)}">${esc(p.startsWith('profile:') ? `关联账号 ${p.slice(8)}` : p)}</option>`).join('')}`;
    providerSel.value = machineProviderFilter;
  }

  const filteredNats = nats.filter((nat) => {
    const role = nat.nodeRole === NODE_ROLES.vps ? NODE_ROLES.vps : NODE_ROLES.nat;
    const prov = (nat.providerName || nat.providerProfileId || '未分类厂家').trim();
    if (machineRoleFilter !== 'all' && role !== machineRoleFilter) return false;
    if (linkedProfile ? nat.providerProfileId !== linkedProfile : machineProviderFilter !== 'all' && prov !== machineProviderFilter) return false;
    return true;
  });

  $('assetsNatGrid').innerHTML = filteredNats.map((nat) => {
    const role = nat.nodeRole === NODE_ROLES.vps ? NODE_ROLES.vps : NODE_ROLES.nat;
    const isVpsRole = role === NODE_ROLES.vps;
    const prov = (nat.providerName || nat.providerProfileId || '').trim();
    const engHint = nat.engineProfile?.engineHint || 'auto';
    const engMeta = ENGINE_CATALOG[engHint];
    const topoMeta = TOPOLOGY_ROLE_META[nat.topologyRole];
    const exp = getExpiryMeta(nat.expiresAt, nat.autoRenew);
    const flag = countryFlag(nat.region);
    const ping = appState.natPingHist?.[nat.id]?.last;
    const pingText = ping ? (ping.reachable ? fmtPingMs(ping.ms) : '不可达') : '待测速';
    const pingTone = !ping
      ? 'gray'
      : !ping.reachable
        ? 'red'
        : ping.ms < HEALTH_THRESHOLDS.natPingGoodMs
          ? 'green'
          : 'orange';

    return `
      <div class="asset-card ${exp.cardClass}">
        <div class="flex-between">
          <span class="user-name-lg">${flag} ${esc(nat.name)}</span>
          <div class="toolbar">
            <span class="pill ${pingTone} num">${esc(pingText)}</span>
            <span class="pill ${exp.tone}">${esc(exp.text)}</span>
          </div>
        </div>
        <div class="row-wrap">
          <span class="pill ${isVpsRole ? 'blue' : 'purple'} xs">${nat.isPrimary ? '⭐ 主 VPS' : esc(NODE_ROLE_LABELS[role] || '家宽 NAT')}</span>
          ${topoMeta ? `<span class="pill ${esc(topoMeta.color)} xs">${esc(topoMeta.label)}</span>` : ''}
          ${prov ? `<span class="pill gray xs">🏷️ ${esc(prov)}</span>` : ''}
          ${nat.groupName ? `<span class="pill gray xs">${esc(nat.groupName)}</span>` : ''}
          ${engMeta ? `<span class="pill ${engMeta.tone} xs">${esc(engMeta.badge)}</span>` : ''}
          ${nat.billingIncludedInAccount ? '<span class="pill gray xs" title="费用已计入关联服务商账号账单，总月费不重复累加">已含账单</span>' : ''}
        </div>
        <div class="sub-note">${esc(nat.plan || (isVpsRole ? '独立 VPS' : 'LXC IPv4 NAT'))} · <strong class="asset-price">¥${Number(nat.priceCny || 0).toFixed(1)}/${esc(billingCycleLabel(nat.billingCycle))}</strong> · 配额 ${nat.monthlyQuotaGB || '--'} GB</div>
        <div class="sub-note mono">公网入口：${nat.publicIp && nat.servicePort ? `${esc(nat.publicIp)}:${nat.servicePort}` : '点编辑补全公网 IP 与端口'} · SSH ${nat.sshPort ? `:${nat.sshPort}` : '未配'} · <span class="asset-date">到期 ${esc(nat.expiresAt || '--')}</span></div>
        ${renderTrafficProgressBlock(nat.raw?.trafficSnapshot)}
        <div class="toolbar mt-xs">
          <button class="btn sm primary" data-action="nat-goto-monitor" data-id="${esc(nat.id)}">${nat.isPrimary ? '📊 节点总览' : isVpsRole ? '📊 节点与协议管理' : '📊 节点与出口控制'}</button>
          ${!nat.isPrimary && isVpsRole ? `<button class="btn sm" data-action="nat-promote" data-id="${esc(nat.id)}">⭐ 设为主 VPS</button>` : ''}
          ${!isVpsRole ? `<button class="btn sm" data-action="nat-sync-traffic" data-id="${esc(nat.id)}">🪞 同步流量</button><button class="btn sm" data-action="nat-open-portal" data-id="${esc(nat.id)}" ${nat.portalUrl ? '' : 'disabled'}>🖥️ 官方后台</button>` : ''}
          <button class="btn sm" data-action="nat-edit" data-id="${esc(nat.id)}">${nat.isPrimary ? '✏️ 编辑配置' : '✏️ 编辑'}</button>
          <button class="btn sm danger" data-action="nat-unbind" data-id="${esc(nat.id)}">${nat.isPrimary ? '🔓 解绑主 VPS' : '🔓 解绑'}</button>
        </div>
      </div>
    `;
  }).join('') || `
    <div class="card empty-state-box col-span-full">
      <div class="empty-state-icon">🌍</div>
      <div class="sub-note">${nats.length ? '当前筛选条件下没有匹配的机器，请切换角色或厂家过滤器。' : '尚未添加扩展机器。点击右上角「＋ 新增机器 (VPS/NAT)」即可接入任意厂家的 VPS（含 3x-ui / s-ui / sing-box）或家宽 NAT。'}</div>
    </div>
  `;

  updateAssetsNavBadge(appState);
}

export async function loadAssets(appState) {
  const cfg = appState.localConfig;
  if (!cfg) return;
  const profileIds = Array.from(new Set([
    ...(cfg.providerAccounts || []).map((a) => a.profileId),
    ...(cfg.natNodes || []).map((n) => n.providerProfileId),
  ].filter(Boolean)));

  try {
    const { sessions } = await invokeCmd('get_account_sessions_status', { profileIds });
    appState.accountSessions = sessions || {};
  } catch {
    appState.accountSessions = {};
  }
  renderAssetsPage(appState);
}

function openAccountEditor(appState, accId = null) {
  const accounts = appState.localConfig?.providerAccounts || [];
  const acc = accId ? accounts.find((a) => a.id === accId) : null;
  editingAccountId = acc ? acc.id : null;

  $('accModalTitle').textContent = acc ? `编辑「${acc.name}」` : '新增服务商 / 订阅账号';
  $('accName').value = acc?.name || '';
  $('accLabel').value = acc?.accountLabel || '';
  $('accCategory').value = acc?.category || 'airport';
  $('accProfileId').value = acc?.profileId || `acc_${Date.now().toString(36).slice(-5)}`;
  $('accPortalUrl').value = acc?.portalUrl || '';
  $('accRenewUrl').value = acc?.renewUrl || '';
  $('accSubUrl').value = acc?.subscriptionUrl || '';
  $('accPlan').value = acc?.planName || '';
  $('accCycle').value = acc?.billingCycle || 'monthly';
  $('accPrice').value = acc?.priceCny ?? 0;
  $('accExpires').value = acc?.expiresAt || '';
  $('accAccent').value = acc?.accentColor || 'blue';
  $('accAutoRenew').value = String(Boolean(acc?.autoRenew));
  $('accNotes').value = acc?.notes || '';

  $('accDeleteBtn').classList.toggle('hidden', !acc);
  $('accClearSessionBtn').classList.toggle('hidden', !acc);
  openModal('accountEditModal');
}

function syncNatAdapterVisibility() {
  const role = $('natRole')?.value || NODE_ROLES.nat;
  const adapter = $('natExitAdapterType')?.value || 'auto_host_api';
  const showApi = role !== NODE_ROLES.vps && (adapter === 'auto_host_api' || adapter === 'custom_http_json');
  $('natExitApiWrap')?.classList.toggle('hidden', !showApi);
}

/** 所有解绑入口共用预设引用警示、持久化与缓存清理。 */
export async function unbindManagedNode(appState, nodeId) {
  const node = getManagedNode(appState.localConfig, nodeId);
  if (!node || unbindingNodes.has(nodeId)) return false;
  unbindingNodes.add(nodeId);
  try {
    const refs = findPresetsReferencingNode(appState.localConfig, nodeId);
    const ok = await confirmDialog({
      title: `解绑「${node.name}」`,
      message: `确认从 NodeDeck 解绑此机器？${refs.length ? `以下导出方案引用了它，解绑后需要重新选择节点：${refs.join('、')}` : ''}`,
      confirmText: '确认解绑', danger: true,
    });
    if (!ok) return false;
    const current = getManagedNode(appState.localConfig, nodeId);
    if (!current || current.host !== node.host || current.sshPort !== node.sshPort || current.sshUser !== node.sshUser) {
      showToast('机器配置已变化，请重新选择要解绑的机器', true);
      return false;
    }
    if (node.isPrimary) {
      const result = await invokeCmd('unbind_primary_vps');
      appState.localConfig = result.config;
    } else {
      const result = await invokeCmd('save_nat_nodes', { nodes: (appState.localConfig.natNodes || []).filter((item) => item.id !== nodeId) });
      appState.localConfig.natNodes = result.natNodes;
    }
    for (const key of ['nodeCapCache', 'natAlpineCache', 'natExitCache', 'natExitLatency', 'nodeKnownExits', 'natPingHist', 'vpsHistories']) {
      if (appState[key]) delete appState[key][nodeId];
    }
    appState.vpsNoPythonIds?.delete(nodeId);
    closeModal('natEditModal');
    nodesChanged(nodeId);
    renderAssetsPage(appState);
    showToast('机器已解绑');
    return true;
  } catch (err) {
    showToast(err.message, true);
    return false;
  } finally {
    unbindingNodes.delete(nodeId);
  }
}

function topologyOptions(value = '') {
  return `<option value="">未指定</option>${Object.entries(TOPOLOGY_ROLE_META).map(([id, meta]) => `<option value="${esc(id)}" ${id === value ? 'selected' : ''}>${esc(meta.label)}</option>`).join('')}`;
}

function highlightQuickPreset() {
  const role = $('natRole').value;
  const topology = $('natTopologyRole').value;
  if (!selectedPresetId) selectedPresetId = Object.keys(MACHINE_QUICK_PRESETS).find((id) => {
    const preset = MACHINE_QUICK_PRESETS[id];
    return preset.nodeRole === role && (role === NODE_ROLES.nat || preset.topologyRole === topology);
  }) || (role === NODE_ROLES.vps ? 'landing_vps' : 'residential_nat');
  $('natQuickPresets').querySelectorAll('[data-machine-preset]').forEach((button) => {
    const active = button.dataset.machinePreset === selectedPresetId;
    button.classList.toggle('active', active);
    button.setAttribute('aria-pressed', String(active));
  });
}

function applyQuickPreset(id, { forceDefaults = false } = {}) {
  const preset = MACHINE_QUICK_PRESETS[id];
  if (!preset) return;
  const presets = Object.values(MACHINE_QUICK_PRESETS);
  const defaultSshPorts = new Set([0, ...presets.map((p) => Number(p.sshPort))]);
  const defaultCfgPaths = new Set(['', ...presets.map((p) => p.configPath)]);
  const defaultQuotas = new Set([0, ...presets.map((p) => Number(p.monthlyQuotaGB))]);
  selectedPresetId = id;
  $('natRole').value = preset.nodeRole;
  $('natTopologyRole').value = preset.topologyRole;
  $('natExitAdapterType').value = preset.exitAdapterType;
  if (forceDefaults || !$('natSshPort').value.trim() || defaultSshPorts.has(Number($('natSshPort').value))) {
    $('natSshPort').value = preset.sshPort;
  }
  if (forceDefaults || defaultCfgPaths.has($('natSbCfgPath').value.trim())) {
    $('natSbCfgPath').value = preset.configPath;
  }
  if (forceDefaults || !$('natQuota').value.trim() || defaultQuotas.has(Number($('natQuota').value))) {
    $('natQuota').value = preset.monthlyQuotaGB;
  }
  if (preset.exitAdapterType === 'auto_host_api' && !$('natExitApiUrl').value) $('natExitApiUrl').value = DEFAULT_HOST_EXIT_API_URL;
  highlightQuickPreset();
  syncNatAdapterVisibility();
}

function sshFormTarget() {
  return { host: $('natPublicIp').value.trim(), sshPort: Number($('natSshPort').value), user: $('natSshUser').value.trim() || 'root', keyPath: $('natSshKeyPath').value.trim() || undefined };
}

export function openNatEditor(appState, natId = null) {
  editorRevision += 1;
  selectedPresetId = '';
  const nats = appState.localConfig?.natNodes || [];
  const nat = natId ? nats.find((n) => n.id === natId) : null;
  editingNatId = nat ? nat.id : null;

  const role = nat?.nodeRole === NODE_ROLES.vps ? NODE_ROLES.vps : NODE_ROLES.nat;
  const defaultAdapter = role === NODE_ROLES.vps ? 'none' : 'auto_host_api';
  const adapterType = nat?.exitAdapter?.adapterType || defaultAdapter;

  $('natModalTitle').textContent = nat ? `编辑机器「${nat.name}」` : '新增纳管机器 (VPS / NAT)';
  $('natQuickImportInput').value = '';
  $('natQuickPresets').innerHTML = Object.entries(MACHINE_QUICK_PRESETS).map(([id, preset]) => `<button type="button" class="btn machine-preset" data-machine-preset="${esc(id)}">${esc(preset.label || preset.name || id)}</button>`).join('');
  $('natTopologyRole').innerHTML = topologyOptions(nat?.topologyRole);
  $('natSshUser').value = nat?.sshUser || 'root';
  $('natSshKeyPath').value = nat?.sshKeyPath || '';
  $('natRealityPbk').value = nat?.realityPublicKey || '';
  $('natBillingIncluded').checked = Boolean(nat?.billingIncludedInAccount);
  $('natAccountLinkSelect').innerHTML = `<option value="">自定义沙箱 / 不关联</option>${(appState.localConfig?.providerAccounts || []).map((acc) => `<option value="${esc(acc.profileId)}">${esc(acc.name)} · ${esc(acc.profileId)}</option>`).join('')}`;
  $('natAccountLinkSelect').value = (appState.localConfig?.providerAccounts || []).some((account) => account.profileId === nat?.providerProfileId) ? nat.providerProfileId : '';
  $('natAdvancedDetails').open = false;
  const defaultPath = role === NODE_ROLES.vps ? MACHINE_QUICK_PRESETS.landing_vps.configPath : DEFAULT_NAT_SINGBOX_CONFIG;
  const hasAdvanced = nat && (nat.sshKeyPath || nat.realityPublicKey || nat.notes || nat.shareLink ||
    nat.engineProfile?.panelUrl || (nat.sshUser && nat.sshUser !== 'root') ||
    (nat.singboxConfigPath && nat.singboxConfigPath !== defaultPath) || adapterType !== defaultAdapter);
  $('natAdvancedHint').textContent = hasAdvanced ? '已有高级配置' : '';
  $('natName').value = nat?.name || '';
  $('natRole').value = role;
  $('natRegion').value = nat?.region || 'JP';
  $('natProviderName').value = nat?.providerName || '';
  $('natGroupName').value = nat?.groupName || '';
  $('natEngineHint').value = nat?.engineProfile?.engineHint || 'auto';
  $('natPlan').value = nat?.plan || '';
  $('natPortalUrl').value = nat?.portalUrl || DEFAULT_NAT_PORTAL_URL;
  $('natPublicIp').value = nat?.publicIp || '';
  $('natServicePort').value = nat?.servicePort || '';
  $('natPrice').value = nat?.priceCny ?? 0;
  $('natBillingCycle').innerHTML = Object.entries(BILLING_CYCLE_LABELS).map(([id, label]) => `<option value="${esc(id)}">${esc(label)}</option>`).join('');
  $('natBillingCycle').value = nat?.billingCycle || 'monthly';
  $('natExpires').value = nat?.expiresAt || '';
  $('natQuota').value = nat?.monthlyQuotaGB ?? MACHINE_QUICK_PRESETS.residential_nat.monthlyQuotaGB;
  $('natAutoRenew').value = String(nat ? Boolean(nat.autoRenew) : true);
  $('natProfileId').value = nat?.providerProfileId || '';
  $('natSshPort').value = nat?.sshPort ?? (role === NODE_ROLES.vps ? MACHINE_QUICK_PRESETS.landing_vps.sshPort : MACHINE_QUICK_PRESETS.residential_nat.sshPort);
  $('natPanelUrl').value = nat?.engineProfile?.panelUrl || '';
  $('natExitAdapterType').value = adapterType;
  $('natExitApiUrl').value = nat?.exitAdapter?.apiBaseUrl || (adapterType === 'auto_host_api' ? DEFAULT_HOST_EXIT_API_URL : '');
  $('natShareLink').value = nat?.shareLink || '';
  $('natSbCfgPath').value = nat?.engineProfile?.configPath || nat?.singboxConfigPath || defaultPath;
  $('natNotes').value = nat?.notes || '';

  if (!nat) applyQuickPreset('residential_nat', { forceDefaults: true });
  highlightQuickPreset();
  syncNatAdapterVisibility();
  $('natDeleteBtn').textContent = `🔓 解绑此${role === NODE_ROLES.vps ? '独立 VPS' : '家宽 NAT'}`;
  $('natDeleteBtn').classList.toggle('hidden', !nat);
  openModal('natEditModal');
}

export function initAssetsEvents(appState, { onNodesChanged, switchToNode, switchTab }) {
  nodesChanged = onNodesChanged;
  $('addAccountBtn').addEventListener('click', () => openAccountEditor(appState, null));
  $('addNatBtn').addEventListener('click', () => openNatEditor(appState, null));
  $('accCancelBtn').addEventListener('click', () => closeModal('accountEditModal'));
  $('natCancelBtn').addEventListener('click', () => closeModal('natEditModal'));

  $('natRole')?.addEventListener('change', (ev) => {
    if (ev.target.value === NODE_ROLES.vps) {
      $('natExitAdapterType').value = 'none';
      if (!$('natSshPort').value || Number($('natSshPort').value) === 0) {
        $('natSshPort').value = MACHINE_QUICK_PRESETS.landing_vps.sshPort;
      }
    } else if ($('natExitAdapterType').value === 'none') {
      $('natExitAdapterType').value = 'auto_host_api';
      if (!$('natExitApiUrl').value) $('natExitApiUrl').value = DEFAULT_HOST_EXIT_API_URL;
    }
    selectedPresetId = '';
    highlightQuickPreset();
    syncNatAdapterVisibility();
  });
  $('natTopologyRole').addEventListener('change', () => { selectedPresetId = ''; highlightQuickPreset(); });
  $('natExitAdapterType')?.addEventListener('change', syncNatAdapterVisibility);

  $('assetsMachineRoleSeg')?.addEventListener('click', (ev) => {
    const btn = ev.target.closest('[data-role]');
    if (!btn) return;
    machineRoleFilter = btn.dataset.role || 'all';
    $('assetsMachineRoleSeg').querySelectorAll('button').forEach((b) => {
      b.classList.toggle('active', b === btn);
    });
    renderAssetsPage(appState);
  });
  $('assetsMachineProviderFilter')?.addEventListener('change', (ev) => {
    machineProviderFilter = ev.target.value || 'all';
    renderAssetsPage(appState);
  });

  $('accSaveBtn').addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    const name = $('accName').value.trim();
    const profileId = $('accProfileId').value.trim();
    if (!name || !profileId) return showToast('请填写显示名称和隔离沙箱标识', true);

    const list = [...(appState.localConfig?.providerAccounts || [])];
    const existing = editingAccountId ? list.find((x) => x.id === editingAccountId) : null;
    const nextItem = {
      id: editingAccountId || `acc_${Date.now().toString(36)}`,
      profileId,
      name,
      category: $('accCategory').value,
      accentColor: $('accAccent').value,
      accountLabel: $('accLabel').value.trim(),
      portalUrl: $('accPortalUrl').value.trim(),
      renewUrl: $('accRenewUrl').value.trim(),
      subscriptionUrl: $('accSubUrl').value.trim(),
      planName: $('accPlan').value.trim(),
      billingCycle: $('accCycle').value,
      priceCny: Number($('accPrice').value) || 0,
      expiresAt: $('accExpires').value.trim(),
      autoRenew: $('accAutoRenew').value === 'true',
      trafficSnapshot: existing?.trafficSnapshot || null,
      notes: $('accNotes').value.trim(),
    };

    const idx = list.findIndex((x) => x.id === nextItem.id);
    if (idx >= 0) list[idx] = nextItem;
    else list.push(nextItem);

    try {
      const res = await invokeCmd('save_provider_accounts', { accounts: list });
      appState.localConfig.providerAccounts = res.providerAccounts;
      closeModal('accountEditModal');
      showToast(`已保存「${name}」`);
      await loadAssets(appState);
    } catch (err) {
      showToast(err.message, true);
    }
  }));

  $('accDeleteBtn').addEventListener('click', async (ev) => {
    const btn = ev.currentTarget;
    if (!editingAccountId) return;
    const ok = await confirmDialog({
      title: '删除此账号卡片',
      message: '确认从续费台账中移除该卡片？（不会删除远端账号，仅移出本地列表）',
      confirmText: '确认删除',
      danger: true,
    });
    if (!ok) return;
    await withButtonLoading(btn, async () => {
      try {
        const list = (appState.localConfig?.providerAccounts || []).filter((a) => a.id !== editingAccountId);
        const res = await invokeCmd('save_provider_accounts', { accounts: list });
        appState.localConfig.providerAccounts = res.providerAccounts;
        closeModal('accountEditModal');
        showToast('已删除账号卡片');
        await loadAssets(appState);
      } catch (err) {
        showToast(err.message, true);
      }
    });
  });

  $('accClearSessionBtn').addEventListener('click', async (ev) => {
    const btn = ev.currentTarget;
    const profileId = $('accProfileId').value.trim();
    const ok = await confirmDialog({
      title: `清除沙箱「${profileId}」登录态`,
      message: '将关闭该账号的独立窗口并清空其本地 Cookie 与缓存，下次打开需重新登录。',
      confirmText: '确认清除',
      danger: true,
    });
    if (!ok) return;
    await withButtonLoading(btn, async () => {
      try {
        await invokeCmd('clear_account_session', { profileId });
        showToast(`已清空沙箱「${profileId}」登录态`);
        await loadAssets(appState);
      } catch (err) {
        showToast(err.message, true);
      }
    });
  });

  $('natSaveBtn').addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    const name = $('natName').value.trim();
    if (!name) return showToast('请填写机器节点名称', true);
    const list = [...(appState.localConfig?.natNodes || [])];
    const existing = editingNatId ? list.find((n) => n.id === editingNatId) : null;
    const role = $('natRole').value === NODE_ROLES.vps ? NODE_ROLES.vps : NODE_ROLES.nat;
    const cfgPath = $('natSbCfgPath').value.trim() || (role === NODE_ROLES.vps ? MACHINE_QUICK_PRESETS.landing_vps.configPath : MACHINE_QUICK_PRESETS.residential_nat.configPath);
    const adapterType = role === NODE_ROLES.vps ? 'none' : ($('natExitAdapterType').value || 'auto_host_api');
    const servicePort = Number($('natServicePort').value);
    const sshPort = Number($('natSshPort').value);
    if (![servicePort, sshPort].every((port) => Number.isInteger(port) && port >= 0 && port <= 65535)) return showToast('端口须为 0 至 65535 的整数', true);
    const nextNat = {
      ...existing,
      id: editingNatId || `${role}_${Date.now().toString(36)}`,
      name,
      region: $('natRegion').value,
      nodeRole: role,
      topologyRole: $('natTopologyRole').value,
      billingIncludedInAccount: $('natBillingIncluded').checked,
      providerName: $('natProviderName').value.trim(),
      groupName: $('natGroupName').value.trim(),
      plan: $('natPlan').value.trim(),
      providerProfileId: $('natProfileId').value.trim(),
      portalUrl: $('natPortalUrl').value.trim(),
      publicIp: $('natPublicIp').value.trim(),
      servicePort: Number($('natServicePort').value) || 0,
      monthlyQuotaGB: Number($('natQuota').value) || 0,
      billingCycle: $('natBillingCycle').value,
      priceCny: Number($('natPrice').value) || 0,
      expiresAt: $('natExpires').value.trim(),
      autoRenew: $('natAutoRenew').value === 'true',
      shareLink: $('natShareLink').value.trim(),
      sshPort: Number($('natSshPort').value) || 0,
      sshUser: $('natSshUser').value.trim() || 'root',
      sshKeyPath: $('natSshKeyPath').value.trim(),
      singboxConfigPath: cfgPath,
      engineProfile: {
        engineHint: $('natEngineHint').value || 'auto',
        configPath: cfgPath,
        panelUrl: $('natPanelUrl').value.trim(),
        panelToken: existing?.engineProfile?.panelToken || '',
      },
      exitAdapter: {
        adapterType,
        apiBaseUrl: $('natExitApiUrl').value.trim(),
        statusCmd: existing?.exitAdapter?.statusCmd || '',
        switchCmd: existing?.exitAdapter?.switchCmd || '',
        latencyCmd: existing?.exitAdapter?.latencyCmd || '',
      },
      realityPublicKey: $('natRealityPbk').value.trim(),
      trafficSnapshot: existing?.trafficSnapshot || null,
      notes: $('natNotes').value.trim(),
    };
    const idx = list.findIndex((n) => n.id === nextNat.id);
    if (idx >= 0) list[idx] = nextNat;
    else list.push(nextNat);

    try {
      const res = await invokeCmd('save_nat_nodes', { nodes: list });
      appState.localConfig.natNodes = res.natNodes;
      appState.vpsNoPythonIds?.delete(nextNat.id);
      if (appState.natAlpineCache) delete appState.natAlpineCache[nextNat.id];
      if (appState.vpsHistories) delete appState.vpsHistories[nextNat.id];
      if (appState.nodeCapCache) delete appState.nodeCapCache[nextNat.id];
      if (appState.natExitCache) delete appState.natExitCache[nextNat.id];
      closeModal('natEditModal');
      showToast(`已保存节点「${name}」`);
      onNodesChanged();
      await loadAssets(appState);
    } catch (err) {
      showToast(err.message, true);
    }
  }));

  $('natDeleteBtn').addEventListener('click', (ev) => {
    const button = ev.currentTarget;
    const nodeId = editingNatId;
    if (nodeId) withButtonLoading(button, () => unbindManagedNode(appState, nodeId));
  });

  $('natQuickPresets').addEventListener('click', (ev) => {
    const button = ev.target.closest('[data-machine-preset]');
    if (button) applyQuickPreset(button.dataset.machinePreset);
  });
  $('natAccountLinkSelect').addEventListener('change', (ev) => {
    $('natProfileId').value = ev.target.value;
  });
  $('natProfileId').addEventListener('input', () => {
    const val = $('natProfileId').value;
    const matched = Array.from($('natAccountLinkSelect').options).some((opt) => opt.value === val);
    $('natAccountLinkSelect').value = matched ? val : '';
  });
  $('natQuickImportBtn').addEventListener('click', () => {
    const parsed = parseQuickImportText($('natQuickImportInput').value);
    if (!parsed.matched) return showToast(parsed.summary || '未识别到分享链接或 SSH 命令', true);
    const ids = { name: 'natName', publicIp: 'natPublicIp', servicePort: 'natServicePort', sshPort: 'natSshPort', sshUser: 'natSshUser', realityPublicKey: 'natRealityPbk', shareLink: 'natShareLink' };
    let filledAdvanced = false;
    for (const [field, value] of Object.entries(parsed.fields)) {
      if (ids[field] && value !== undefined && value !== '') {
        $(ids[field]).value = value;
        if (['sshUser', 'realityPublicKey', 'shareLink'].includes(field)) filledAdvanced = true;
      }
    }
    if (filledAdvanced) $('natAdvancedHint').textContent = '已填入智能识别结果';
    showToast(parsed.summary);
  });
  $('natSshWizardBtn').addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    try { const result = await invokeCmd('launch_ssh_wizard', sshFormTarget()); showToast(result.message); }
    catch (err) { showToast(err.message, true); }
  }));
  $('natProbeFillBtn').addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    const revision = editorRevision;
    const target = sshFormTarget();
    try {
      const result = await invokeCmd('probe_ssh_quick_fill', target);
      if (revision !== editorRevision || JSON.stringify(target) !== JSON.stringify(sshFormTarget())) return;
      const data = result.data || result;
      if (data.servicePort) $('natServicePort').value = data.servicePort;
      if (data.realityPublicKey) $('natRealityPbk').value = data.realityPublicKey;
      if (data.singboxConfigPath) $('natSbCfgPath').value = data.singboxConfigPath;
      const facts = [data.os, data.arch, data.singboxVersion && `sing-box ${data.singboxVersion}`, data.sni && `SNI ${data.sni}`].filter(Boolean).join(' · ');
      if (facts && !$('natNotes').value.includes(facts)) $('natNotes').value = [$('natNotes').value, facts].filter(Boolean).join(' · ');
      $('natAdvancedHint').textContent = '已填入 SSH 探测结果';
      showToast(`SSH 探测完成${facts ? `：${facts}` : ''}`);
    } catch (err) { showToast(err.message, true); }
  }));

  $('syncAllAssetsTrafficBtn')?.addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    const nats = appState.localConfig?.natNodes || [];
    const accounts = appState.localConfig?.providerAccounts || [];
    const sessions = appState.accountSessions || {};
    let okCount = 0;
    let skipCount = 0;

    showToast('正在静默批量同步全部 NAT 与已登录账号流量...');

    for (const nat of nats) {
      try {
        let done = false;
        if (nat.sshPort > 0 && nat.publicIp) {
          const exitStatus = await invokeCmd('get_nat_exit_status', { nodeId: nat.id });
          if (exitStatus.kind === 'global' && exitStatus.totalBytes > 0) {
            const cfgRes = await invokeCmd('get_config');
            if (cfgRes.config) appState.localConfig = cfgRes.config;
            okCount += 1;
            done = true;
          }
        }
        if (!done && nat.portalUrl && sessions[nat.providerProfileId || 'nat_main']) {
          const res = await invokeCmd('sync_dashboard_traffic', { targetKind: 'nat', targetId: nat.id, silentOnly: true });
          if (!res.needsWindowReady) {
            if (res.config) appState.localConfig = res.config;
            okCount += 1;
            done = true;
          }
        }
        if (!done) skipCount += 1;
      } catch {
        skipCount += 1;
      }
    }

    for (const acc of accounts) {
      try {
        if (acc.subscriptionUrl && acc.subscriptionUrl.trim()) {
          const res = await invokeCmd('sync_subscription_traffic', { accountId: acc.id });
          if (res.config) appState.localConfig = res.config;
          okCount += 1;
        } else if (acc.portalUrl && sessions[acc.profileId]) {
          const res = await invokeCmd('sync_dashboard_traffic', { targetKind: 'account', targetId: acc.id, silentOnly: true });
          if (!res.needsWindowReady) {
            if (res.config) appState.localConfig = res.config;
            okCount += 1;
          } else {
            skipCount += 1;
          }
        } else {
          skipCount += 1;
        }
      } catch {
        skipCount += 1;
      }
    }

    renderAssetsPage(appState);
    showToast(`批量同步完成：成功 ${okCount} 项${skipCount > 0 ? `，未登录/跳过 ${skipCount} 项` : ''}`);
  }));

  $('pingAllNatBtn').addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    const targets = normalizeNodePool(appState.localConfig).filter((n) => n.publicIp && n.servicePort);
    if (!targets.length) {
      showToast('请先为机器节点补全公网 IP 与服务端口', true);
      return;
    }
    await Promise.all(targets.map(async (nat) => {
      try {
        const res = await invokeCmd('tcp_ping_host', { host: nat.publicIp, port: Number(nat.servicePort) });
        if (!appState.natPingHist[nat.id]) appState.natPingHist[nat.id] = { times: [], values: [], last: null };
        appState.natPingHist[nat.id].last = res;
      } catch {
        // 忽略单个超时
      }
    }));
    renderAssetsPage(appState);
    showToast('全部机器端口测速完成');
  }));

  $('providerAccountsGrid').addEventListener('click', async (ev) => {
    const btn = ev.target.closest('[data-action]');
    if (!btn) return;
    const acc = (appState.localConfig?.providerAccounts || []).find((a) => a.id === btn.dataset.id);
    if (!acc) return;

    if (btn.dataset.action === 'acc-filter-machines') {
      machineProviderFilter = `profile:${acc.profileId}`;
      machineRoleFilter = 'all';
      $('assetsMachineRoleSeg').querySelectorAll('[data-role]').forEach((button) => button.classList.toggle('active', button.dataset.role === 'all'));
      renderAssetsPage(appState);
      $('assetsNatGrid').scrollIntoView({ block: 'nearest' });
    } else if (btn.dataset.action === 'acc-open-isolated') {
      await withButtonLoading(btn, async () => {
        try {
          await invokeCmd('open_account_window', {
            profileId: acc.profileId,
            title: `${acc.name} · 独立隔离窗口`,
            url: acc.portalUrl,
          });
          setTimeout(() => loadAssets(appState), 900);
        } catch (err) {
          showToast(err.message, true);
        }
      });
    } else if (btn.dataset.action === 'acc-open-browser') {
      await openExternal(acc.renewUrl || acc.portalUrl);
    } else if (btn.dataset.action === 'acc-scrape-traffic') {
      await withButtonLoading(btn, async () => {
        try {
          const res = await invokeCmd('sync_dashboard_traffic', { targetKind: 'account', targetId: acc.id });
          if (res.needsWindowReady) {
            showToast(res.message);
            setTimeout(() => loadAssets(appState), 900);
            return;
          }
          if (res.config) appState.localConfig = res.config;
          renderAssetsPage(appState);
          showToast(`已从仪表盘识别「${acc.name}」：${res.snapshot.usedText} / ${res.snapshot.totalText}`);
        } catch (err) {
          showToast(err.message, true);
        }
      });
    } else if (btn.dataset.action === 'acc-sync-sub') {
      await withButtonLoading(btn, async () => {
        try {
          const res = await invokeCmd('sync_subscription_traffic', { accountId: acc.id });
          if (res.config) appState.localConfig = res.config;
          renderAssetsPage(appState);
          showToast(`已单次拉取「${acc.name}」流量：${res.snapshot.usedText} / ${res.snapshot.totalText}${res.viaProxy ? '（经本机代理）' : ''}`);
        } catch (err) {
          showToast(err.message, true);
        }
      });
    } else if (btn.dataset.action === 'acc-edit') {
      openAccountEditor(appState, acc.id);
    }
  });

  $('assetsNatGrid').addEventListener('click', async (ev) => {
    const btn = ev.target.closest('[data-action]');
    if (!btn) return;
    const nat = getManagedNode(appState.localConfig, btn.dataset.id);
    if (!nat) return;

    if (btn.dataset.action === 'nat-goto-monitor') {
      switchToNode(nat.id, !nat.isPrimary && nat.nodeRole === NODE_ROLES.vps ? 'singbox' : 'overview');
    } else if (btn.dataset.action === 'nat-sync-traffic') {
      await withButtonLoading(btn, async () => {
        try {
          if (nat.sshPort > 0 && nat.publicIp) {
            const exitStatus = await invokeCmd('get_nat_exit_status', { nodeId: nat.id });
            if (exitStatus.kind === 'global' && exitStatus.totalBytes > 0) {
              const cfgRes = await invokeCmd('get_config');
              if (cfgRes.config) appState.localConfig = cfgRes.config;
              renderAssetsPage(appState);
              showToast(`已读取「${nat.name}」宿主机官方计费：${exitStatus.billedText} / ${exitStatus.totalText}`);
              return;
            }
          }
          const res = await invokeCmd('sync_dashboard_traffic', { targetKind: 'nat', targetId: nat.id });
          if (res.needsWindowReady) {
            showToast(res.message);
            return;
          }
          if (res.config) appState.localConfig = res.config;
          renderAssetsPage(appState);
          showToast(`已识别「${nat.name}」官方流量：${res.snapshot.usedText} / ${res.snapshot.totalText}`);
        } catch (err) {
          showToast(err.message, true);
        }
      });
    } else if (btn.dataset.action === 'nat-open-portal') {
      await withButtonLoading(btn, async () => {
        try {
          await invokeCmd('open_account_window', {
            profileId: nat.providerProfileId || 'nat_main',
            title: `${nat.name} · NAT 控制台`,
            url: nat.portalUrl || DEFAULT_NAT_PORTAL_URL,
          });
        } catch (err) {
          showToast(err.message, true);
        }
      });
    } else if (btn.dataset.action === 'nat-edit') {
      if (nat.isPrimary) switchTab('settings');
      else openNatEditor(appState, nat.id);
    } else if (btn.dataset.action === 'nat-unbind') {
      await withButtonLoading(btn, () => unbindManagedNode(appState, nat.id));
    } else if (btn.dataset.action === 'nat-promote') {
      const ok = await confirmDialog({ title: '设为主 VPS', message: `将「${nat.name}」设为主 VPS，当前主 VPS 将作为独立 VPS 保留。`, confirmText: '确认提升' });
      if (!ok) return;
      await withButtonLoading(btn, async () => {
        try {
          const result = await invokeCmd('promote_node_to_primary', { nodeId: nat.id });
          appState.localConfig = result.config;
          appState.nodeCapCache = {};
          appState.natExitCache = {};
            appState.natExitLatency = {};
            appState.nodeKnownExits = {};
          appState.natAlpineCache = {};
          appState.natPingHist = {};
          appState.vpsHistories = {};
          appState.vpsNoPythonIds?.clear();
          appState.activeNodeId = MAIN_VPS_NODE_ID;
          onNodesChanged();
          renderAssetsPage(appState);
          showToast('已设为主 VPS');
        } catch (err) { showToast(err.message, true); }
      });
    }
  });
}
