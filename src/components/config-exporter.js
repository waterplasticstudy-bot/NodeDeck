/**
 * 独立多节点离线客户端配置生成器弹窗（含本机常用方案预设管理、导出前校验、Rust 原生落盘与定位打开）
 */

import {
  DEFAULT_DIALER_PROXY, EXPORT_CUSTOM_EXCLUDE_PRESETS, EXPORT_FORMAT_CATALOG, EXPORT_SCENARIO_TEMPLATES,
  LANDING_ACCESS_MODES, MAIN_VPS_NODE_ID, MANAGED_NODE_ROLE_META, MEDIA_GOOGLE_MODES, MRS_MIRROR_CATALOG,
  STANDALONE_LAYOUT_OPTIONS, TOPOLOGY_ROLE_META,
} from '../constants/ui-constants.js';
import { copyToClipboard, invokeCmd, withButtonLoading } from '../utils/bridge.js';
import {
  APP_ROUTE_CATALOG,
  buildAllPlatformYaml,
  buildBettboxUniversalJs,
  buildStandaloneYaml,
  createAppRouteFromPreset,
  DEFAULT_TEST_URL,
  EXPORT_REGIONS,
  inferRegionsFromCtxs,
  suggestExportFilename,
  validateExportDraft,
} from '../utils/client-export.js';
import { countryFlag, esc, getExportCredentials } from '../utils/format.js';
import { normalizeNodePool } from '../utils/node-pool.js';
import { closeModal, confirmDialog, openModal } from './modal.js';
import { showToast } from './toast.js';

const $ = (id) => document.getElementById(id);
const EXPORT_SUB_STORAGE_KEY = 'nodedeck_last_front_sub_url';
const DEFAULT_APAC_REGIONS = ['HK', 'TW', 'JP', 'SG', 'KR'];

let exportCandidates = [];
let exportMember = '';
let memberLocked = false;
let exportFrontKeys = new Set();
let exportSelectedKeys = new Set();
let selectedExitRegions = new Set();
let selectedFrontRegions = new Set(DEFAULT_APAC_REGIONS);
let exportAppRoutes = [];
const expandedAppRouteIds = new Set();
let exportFilenameEdited = false;
let lastExportSavedPath = '';

/** 收集本地配置中全部受管节点公网 IP（主 VPS + NAT 节点） */
function collectAllManagedIps(appState) {
  const ips = [];
  const host = String(appState?.localConfig?.host || '').trim();
  if (host) ips.push(host);
  for (const n of appState?.localConfig?.natNodes || []) {
    const ip = String(n?.publicIp || '').trim();
    if (ip) ips.push(ip);
  }
  return Array.from(new Set(ips));
}

function renderRegionChips(boxId, activeSet) {
  const box = $(boxId);
  if (!box) return;
  box.innerHTML = EXPORT_REGIONS.map((r) => {
    const active = activeSet.has(r.code) ? ' active' : '';
    return `<button type="button" class="region-chip${active}" data-region-code="${esc(r.code)}">${r.flag} ${esc(r.label)}</button>`;
  }).join('');
}

function splitToCleanList(raw) {
  return String(raw || '')
    .split(/[\r\n,;，；]+/)
    .map((s) => s.trim())
    .filter(Boolean);
}

function calcAppRouteRiskHits(route, selectedLandings) {
  const blocked = new Set(route.blockedRegions || []);
  if (!blocked.size) return [];
  const effective = new Set();
  if (route.targetMode === 'custom_group') {
    const boundKeys = new Set(route.landingKeys || []);
    for (const c of selectedLandings) {
      if (boundKeys.has(c.key)) {
        inferRegionsFromCtxs([c]).forEach((r) => effective.add(r));
      }
    }
    (route.fallbackRegions || []).forEach((r) => effective.add(r));
    if (!boundKeys.size && !(route.fallbackRegions || []).length) {
      inferRegionsFromCtxs(selectedLandings).forEach((r) => effective.add(r));
    }
  } else if (route.targetMode === 'exit') {
    inferRegionsFromCtxs(selectedLandings).forEach((r) => effective.add(r));
  } else if (route.targetMode === 'airport') {
    const frontMode = $('exportFrontRegionMode')?.value || 'apac';
    const regs = frontMode === 'all'
      ? EXPORT_REGIONS.map((r) => r.code)
      : frontMode === 'custom'
        ? [...selectedFrontRegions]
        : DEFAULT_APAC_REGIONS;
    regs.forEach((r) => effective.add(r));
  }
  return (route.blockedRegions || []).filter((r) => effective.has(r));
}

function renderAppCatalogBar() {
  const box = $('exportAppCatalogBar');
  if (!box) return;
  const activePresets = new Set(exportAppRoutes.map((r) => r.presetId).filter(Boolean));
  box.innerHTML = APP_ROUTE_CATALOG.map((item) => {
    const active = activePresets.has(item.id) ? ' active' : '';
    const title = item.note || item.name;
    return `<button type="button" class="region-chip${active}" data-app-preset="${esc(item.id)}" title="${esc(title)}">${esc(item.icon)} ${esc(item.name)}</button>`;
  }).join('');
}

function renderAppRoutesList() {
  const listEl = $('exportAppRoutesList');
  const countEl = $('exportAppRoutesCount');
  if (countEl) countEl.textContent = `${exportAppRoutes.length} 项`;
  if (!listEl) return;

  if (!exportAppRoutes.length) {
    listEl.innerHTML = '<div class="sub-note" style="padding:4px 2px;">暂未添加专属 APP 分流。例如：点击上方 <strong>🟡 Bybit</strong> 或 <strong>🟡 币安 Binance</strong>，可将其锁定到日本/韩国 NAT 或台湾/日韩节点，绝不误走美国节点触发风控。</div>';
    return;
  }

  const selectedLandings = getSelectedExportItems();
  listEl.innerHTML = exportAppRoutes.map((route) => {
    const riskHits = calcAppRouteRiskHits(route, selectedLandings);
    const hasBlockedSpec = (route.blockedRegions || []).length > 0;
    const blockedSet = new Set(route.blockedRegions || []);
    const isCustomGroup = (route.targetMode || 'custom_group') === 'custom_group';
    const isExpanded = expandedAppRouteIds.has(route.id);
    const ruleCnt = (route.domains || []).length + (route.keywords || []).length + (route.processes || []).length;
    const presetMeta = APP_ROUTE_CATALOG.find((p) => p.id === route.presetId);

    const riskBadge = riskHits.length
      ? `<span class="pill red xs">🚨 含禁区 ${esc(riskHits.join('/'))}</span>`
      : hasBlockedSpec
        ? '<span class="pill green xs">✅ 已避开禁区</span>'
        : '';

    const landingChipsHtml = selectedLandings.length
      ? selectedLandings.map((it) => {
        const bound = (route.landingKeys || []).includes(it.key);
        const regs = inferRegionsFromCtxs([it]);
        const isDanger = regs.some((r) => blockedSet.has(r));
        const cls = `app-bind-chip${bound ? ' active' : ''}${isDanger ? ' danger' : ''}`;
        const label = `${countryFlag(it.region)} ${it.nodeName}${selectedLandings.filter((x) => x.nodeName === it.nodeName).length > 1 ? ` · ${it.username}` : ''}`;
        return `<button type="button" class="${cls}" data-app-bind-landing="${esc(route.id)}" data-landing-key="${esc(it.key)}" title="${isDanger ? '该节点属于此 APP 风险禁区，请谨慎绑定' : '点击绑定/取消绑定此自建落地'}">${bound ? '✓ ' : ''}${esc(label)}</button>`;
      }).join('')
      : '<span class="sub-note">请先在上方 ① 勾选自建落地节点</span>';

    const regionChipsHtml = EXPORT_REGIONS.map((reg) => {
      const bound = (route.fallbackRegions || []).includes(reg.code);
      const isDanger = blockedSet.has(reg.code);
      const cls = `app-bind-chip${bound ? ' active' : ''}${isDanger ? ' danger' : ''}`;
      return `<button type="button" class="${cls}" data-app-bind-region="${esc(route.id)}" data-region-code="${esc(reg.code)}" title="${isDanger ? '风控禁区国家' : '叠加该地区机场备选节点'}">${reg.flag} ${esc(reg.label)}</button>`;
    }).join('');

    return `
      <div class="app-route-card${riskHits.length ? ' risk-alert' : ''}" data-app-route-id="${esc(route.id)}">
        <div class="app-route-head">
          <input class="input app-route-icon-in" data-app-field="icon" data-route-id="${esc(route.id)}" value="${esc(route.icon || '📱')}" maxlength="4" title="策略组图标" />
          <input class="input app-route-name-in" data-app-field="name" data-route-id="${esc(route.id)}" value="${esc(route.name || '')}" placeholder="APP 名称（如 Bybit）" />
          <select class="app-route-mode-sel" data-app-field="targetMode" data-route-id="${esc(route.id)}">
            <option value="custom_group"${route.targetMode === 'custom_group' ? ' selected' : ''}>🎯 独立策略组（自选节点/国家）</option>
            <option value="exit"${route.targetMode === 'exit' ? ' selected' : ''}>🛡️ 跟随「落地出口」</option>
            <option value="airport"${route.targetMode === 'airport' ? ' selected' : ''}>⚡ 走「机场直出」</option>
            <option value="direct"${route.targetMode === 'direct' ? ' selected' : ''}>🟢 DIRECT 直连</option>
            <option value="reject"${route.targetMode === 'reject' ? ' selected' : ''}>🔴 REJECT 拦截</option>
          </select>
          ${riskBadge}
          <div style="margin-left:auto;display:flex;gap:6px;">
            <button type="button" class="btn sm" data-app-toggle-rules="${esc(route.id)}">${isExpanded ? '收起规则' : `⚙️ 规则 (${ruleCnt})`}</button>
            <button type="button" class="btn sm danger" data-app-del="${esc(route.id)}" title="移除此 APP 分流">✕</button>
          </div>
        </div>
        ${presetMeta?.note ? `<div class="sub-note" style="font-size:11.5px;">💡 ${esc(presetMeta.note)}</div>` : ''}
        ${isCustomGroup ? `
          <div class="app-route-bind-row">
            <div class="app-route-bind-group">
              <span class="app-route-bind-label">绑定自建落地</span>
              ${landingChipsHtml}
            </div>
            <div class="app-route-bind-group">
              <span class="app-route-bind-label">机场备选国家</span>
              ${regionChipsHtml}
            </div>
          </div>
        ` : ''}
        ${isExpanded ? `
          <div class="app-route-rules-box">
            <div class="field">
              <label>域名后缀 (DOMAIN-SUFFIX，每行或逗号分隔)</label>
              <textarea class="input mono" rows="3" data-app-field="domains" data-route-id="${esc(route.id)}" placeholder="bybit.com&#10;bytick.com">${esc((route.domains || []).join('\n'))}</textarea>
            </div>
            <div class="field">
              <label>域名关键字 (DOMAIN-KEYWORD，可选)</label>
              <textarea class="input mono" rows="3" data-app-field="keywords" data-route-id="${esc(route.id)}" placeholder="例如：bybit">${esc((route.keywords || []).join('\n'))}</textarea>
            </div>
            <div class="field">
              <label>进程/包名 (可选，仅 PC/原生安卓)</label>
              <textarea class="input mono" rows="3" data-app-field="processes" data-route-id="${esc(route.id)}" placeholder="鸿蒙出境易/卓易通靠域名生效，通常留空">${esc((route.processes || []).join('\n'))}</textarea>
            </div>
          </div>
        ` : ''}
      </div>
    `;
  }).join('');
}

function collectExportCandidates(appState) {
  const items = [];
  const machines = new Map(normalizeNodePool(appState.localConfig).map((node) => [node.id, node]));
  const dialer = appState.localConfig?.dialerProxy || DEFAULT_DIALER_PROXY;
  for (const n of appState.allNodesUsers || []) {
    const machine = machines.get(n?.nodeId);
    if (!n?.ok || !machine || machine.host !== n.host) continue;
    for (const inb of n.inbounds || []) {
      const proto = String(inb.type || '').toLowerCase();
      const details = Array.isArray(inb.usersDetail) ? inb.usersDetail : [];
      for (const u of details) {
        const uname = u.name || u.username || inb.tag;
        items.push({
          key: `${n.nodeId}::${inb.tag}::${uname}`,
          nodeId: n.nodeId,
          nodeKind: n.nodeKind,
          nodeRole: machine.nodeRole,
          topologyRole: machine.topologyRole,
          region: n.region || '',
          nodeName: n.name || 'Node',
          inboundTag: inb.tag,
          host: n.host || '',
          proto,
          port: inb.listenPort,
          sni: inb.sni || '',
          shortId: inb.shortId || '',
          publicKey: n.publicKey || '',
          method: inb.method || '',
          username: uname,
          ...getExportCredentials(inb, u),
          flow: u.flow || '',
          dialerProxy: dialer,
        });
      }
    }
  }
  return items;
}

function getSelectedFrontItems() {
  return exportCandidates.filter((it) => exportFrontKeys.has(it.key));
}

function visibleCandidates() {
  return exportCandidates.filter((item) => !exportMember || item.username === exportMember);
}

function selectTopologyCandidates() {
  const candidates = visibleCandidates();
  exportFrontKeys = new Set(candidates.filter((item) => item.topologyRole === 'front').map((item) => item.key));
  exportSelectedKeys = new Set(candidates.filter((item) => item.topologyRole === 'landing').map((item) => item.key));
  if (!exportFrontKeys.size && !exportSelectedKeys.size) {
    exportSelectedKeys = new Set(candidates.filter((item) => item.topologyRole === 'standalone').map((item) => item.key));
  }
}

function renderMemberBar() {
  const members = memberLocked ? [exportMember] : ['', ...new Set(exportCandidates.map((item) => item.username).filter(Boolean))];
  $('exportMemberBar').innerHTML = members.map((name) =>
    `<button type="button" class="region-chip${name === exportMember ? ' active' : ''}" data-export-member="${esc(name)}">${esc(name || '全部成员')}</button>`
  ).join('');
  $('exportMemberTopologyBtn').disabled = !exportMember;
}

function readRoutingOptions() {
  return {
    standaloneLayout: $('exportLayout').value,
    landingAccessMode: $('exportLandingAccessMode')?.value || 'chained',
    allowGroupAirportSelect: Boolean($('exportAllowGroupAirport')?.checked),
    mediaGoogleRegionMode: $('exportMediaMode').value,
    mrsMirrorId: $('exportMirror').value,
    includeCnFallbackDirect: $('exportCnDirect').checked,
  };
}

function setRoutingOptions(options = {}) {
  $('exportLayout').value = Object.hasOwn(STANDALONE_LAYOUT_OPTIONS, options.standaloneLayout) ? options.standaloneLayout : 'standard';
  if ($('exportLandingAccessMode')) {
    $('exportLandingAccessMode').value = Object.hasOwn(LANDING_ACCESS_MODES, options.landingAccessMode) ? options.landingAccessMode : 'chained';
  }
  if ($('exportAllowGroupAirport')) {
    $('exportAllowGroupAirport').checked = Boolean(options.allowGroupAirportSelect);
  }
  $('exportMediaMode').value = Object.hasOwn(MEDIA_GOOGLE_MODES, options.mediaGoogleRegionMode) ? options.mediaGoogleRegionMode : 'default';
  $('exportMirror').value = Object.hasOwn(MRS_MIRROR_CATALOG, options.mrsMirrorId) ? options.mrsMirrorId : 'testingcf';
  $('exportCnDirect').checked = options.includeCnFallbackDirect !== false;
}

function getSelectedExportItems() {
  return exportCandidates.filter((it) => exportSelectedKeys.has(it.key));
}

function exportRoleLabel(item) {
  const role = item.nodeId === MAIN_VPS_NODE_ID ? 'primary' : (item.nodeRole || item.nodeKind);
  return (MANAGED_NODE_ROLE_META[role] || MANAGED_NODE_ROLE_META.nat).label;
}

function topologyBadge(item) {
  const meta = TOPOLOGY_ROLE_META[item.topologyRole];
  if (!meta) return '';
  return `<span class="pill ${esc(meta.color)} xs">${esc(meta.label)}</span>`;
}

function renderFrontChecklist() {
  const box = $('exportFrontChecklist');
  if (!box) return;
  if (!exportCandidates.length) {
    box.innerHTML = '<div class="sub-note" style="grid-column:1/-1;padding:6px 4px;">暂无可用自建中转节点（可留空仅使用机场前置）</div>';
    if ($('exportFrontSelectedCount')) $('exportFrontSelectedCount').textContent = '已选 0 个';
    return;
  }
  box.innerHTML = visibleCandidates().sort((a, b) => Number(b.topologyRole === 'front') - Number(a.topologyRole === 'front')).map((it) => {
    const checked = exportFrontKeys.has(it.key);
    const badge = exportRoleLabel(it);
    return `
      <label class="export-node-item ${checked ? 'checked' : ''} ${it.topologyRole === 'front' ? 'topology-front' : ''}" data-export-front-key="${esc(it.key)}">
        <input type="checkbox" ${checked ? 'checked' : ''} data-export-front-chk="${esc(it.key)}" />
        <div class="export-node-meta">
          <div class="export-node-title">${countryFlag(it.region)} ${esc(it.nodeName)} · ${esc(it.username)} ${topologyBadge(it)}${it.topologyRole === 'front' ? `<span class="pill blue xs">${esc(TOPOLOGY_ROLE_META.front.recommendation)}</span>` : ''}</div>
          <div class="export-node-sub mono">${badge} · ${esc(it.proto.toUpperCase())} :${esc(it.port)} · ${esc(it.host || '--')}</div>
        </div>
      </label>
    `;
  }).join('');
  if ($('exportFrontSelectedCount')) $('exportFrontSelectedCount').textContent = `已选 ${getSelectedFrontItems().length} 个`;
}

function renderExportChecklist() {
  const box = $('exportNodeChecklist');
  if (!exportCandidates.length) {
    box.innerHTML = '<div class="sub-note" style="grid-column:1/-1;padding:6px 4px;">暂无可用落地节点，请先配置并同步节点用户</div>';
    $('exportSelectedCount').textContent = '已选 0 个';
    return;
  }
  box.innerHTML = visibleCandidates().sort((a, b) => Number(b.topologyRole === 'landing') - Number(a.topologyRole === 'landing')).map((it) => {
    const checked = exportSelectedKeys.has(it.key);
    const badge = exportRoleLabel(it);
    return `
      <label class="export-node-item ${checked ? 'checked' : ''} ${it.topologyRole === 'landing' ? 'topology-landing' : ''}" data-export-key="${esc(it.key)}">
        <input type="checkbox" ${checked ? 'checked' : ''} data-export-chk="${esc(it.key)}" />
        <div class="export-node-meta">
          <div class="export-node-title">${countryFlag(it.region)} ${esc(it.nodeName)} · ${esc(it.username)} ${topologyBadge(it)}${it.topologyRole === 'landing' ? `<span class="pill green xs">${esc(TOPOLOGY_ROLE_META.landing.recommendation)}</span>` : ''}</div>
          <div class="export-node-sub mono">${badge} · ${esc(it.proto.toUpperCase())} :${esc(it.port)} · ${esc(it.host || '--')}</div>
        </div>
      </label>
    `;
  }).join('');
  $('exportSelectedCount').textContent = `已选 ${getSelectedExportItems().length} 个`;
}

function renderPresetOptions(appState, activeId = '') {
  const sel = $('exportPresetSelect');
  const presets = appState.localConfig?.exportPresets || [];
  sel.innerHTML = '<option value="">选择已保存方案（一键复原勾选与参数）...</option>' + presets.map((p) => {
    const fmtMeta = EXPORT_FORMAT_CATALOG[p.format] || EXPORT_FORMAT_CATALOG.all_platform_yaml;
    const fmtTag = p.format === 'standalone_yaml' ? '纯自建.yaml' : fmtMeta.ext;
    const fCnt = Array.isArray(p.frontNodeKeys) ? p.frontNodeKeys.length : 0;
    const lCnt = Array.isArray(p.nodeKeys) ? p.nodeKeys.length : 0;
    const nodeDesc = fCnt > 0 ? `${fCnt}前置+${lCnt}落地` : `${lCnt}落地`;
    return `<option value="${esc(p.id)}">${esc(p.name)} (${fmtTag} · ${nodeDesc})</option>`;
  }).join('');
  if (activeId && presets.some((p) => p.id === activeId)) {
    sel.value = activeId;
  }
  $('delExportPresetBtn').disabled = !sel.value;
}

function buildExportOutput(appState) {
  const selectedFronts = getSelectedFrontItems();
  const selected = getSelectedExportItems();
  const format = $('exportFormatSelect')?.value || 'all_platform_yaml';
  const devicePreset = $('exportDevicePreset')?.value || 'universal';
  const includeOpsChannel = Boolean($('exportIncludeOps')?.checked);
  const includeAllManagedIps = Boolean($('exportIncludeAllManagedIps')?.checked);
  const frontSubUrl = $('exportFrontSubUrl')?.value.trim() || '';
  const excludeHighMult = $('exportExcludeHighMult')?.checked !== false;
  const customExclude = $('exportCustomExclude')?.value.trim() || '';
  const exitFallbackMode = $('exportExitFallbackMode')?.value || 'auto';
  const frontRegionMode = $('exportFrontRegionMode')?.value || 'apac';
  const defaultOutboundMode = $('exportDefaultOutbound')?.value || 'landing';
  const testUrl = $('exportTestUrl')?.value.trim() || '';
  const customExitDomains = $('exportCustomExitDomains')?.value || '';
  const customDirectDomains = $('exportCustomDirectDomains')?.value || '';
  const customRejectDomains = $('exportCustomRejectDomains')?.value || '';

  const isYaml = format === 'all_platform_yaml';
  const isStandalone = format === 'standalone_yaml';
  $('exportLayoutWrap').classList.toggle('hidden', !isStandalone);
  $('exportLandingAccessWrap')?.classList.toggle('hidden', isStandalone);
  $('exportGroupAirportWrap')?.classList.toggle('hidden', isStandalone);
  $('exportMediaModeWrap').classList.toggle('hidden', isStandalone);
  $('exportYamlOptsWrap')?.classList.toggle('hidden', !isYaml);
  $('exportAirportConfigSection')?.classList.toggle('hidden', isStandalone);
  $('exportCustomExcludeWrap')?.classList.toggle('hidden', isStandalone);
  $('exportExitRegionsWrap')?.classList.toggle('hidden', isStandalone || exitFallbackMode !== 'custom');
  $('exportFrontRegionsWrap')?.classList.toggle('hidden', isStandalone || frontRegionMode !== 'custom');
  $('exportAllIpsLabel')?.classList.toggle('hidden', !includeOpsChannel);

  const fileInput = $('exportFileNameInput');
  if (!exportFilenameEdited && fileInput) {
    fileInput.value = suggestExportFilename(selected, format, devicePreset, selectedFronts);
  }
  const filename = fileInput?.value.trim() || suggestExportFilename(selected, format, devicePreset, selectedFronts);

  const exportOpts = {
    ...readRoutingOptions(),
    format,
    devicePreset,
    frontCtxs: selectedFronts,
    includeOpsChannel,
    includeAllManagedIps,
    extraManagedIps: collectAllManagedIps(appState),
    frontSubUrl,
    excludeHighMult,
    customExclude,
    exitFallbackMode,
    exitFallbackRegions: [...selectedExitRegions],
    frontRegionMode,
    frontRegions: [...selectedFrontRegions],
    defaultOutboundMode,
    testUrl,
    customExitDomains,
    customDirectDomains,
    customRejectDomains,
    appRoutes: exportAppRoutes,
  };
  const hasAnyNode = selected.length > 0 || (isStandalone && selectedFronts.length > 0);
  const generate = isStandalone ? buildStandaloneYaml : isYaml ? buildAllPlatformYaml : buildBettboxUniversalJs;
  const content = hasAnyNode ? generate(selected, exportOpts) : '# 请先勾选可用节点\n';
  const check = validateExportDraft(selected, { ...exportOpts, generatedContent: hasAnyNode ? content : undefined });

  const vbar = $('exportValidationBar');
  if (vbar) {
    if (check.errors.length) {
      vbar.className = 'export-val-bar err mb-sm';
      vbar.textContent = `⚠️ ${check.errors.join('；')}`;
    } else {
      const frontPart = check.frontCount ? `直连前置 ${check.frontCount} 个 · ` : '';
      const exitLabel = check.resolvedExitRegions.length ? check.resolvedExitRegions.join('+') : '仅自建';
      const appPart = check.appRouteCount ? ` · APP分流 ${check.appRouteCount} 组` : '';
      const customPart = check.customRuleCount ? ` · 规则 ${check.customRuleCount} 条` : '';
      const summary = `${frontPart}落地 ${check.nodeCount} 个 · 备选国 ${exitLabel} · 前置 ${check.resolvedFrontLabel} · 保护IP ${check.ipCount} 个${appPart}${customPart}`;
      if (check.warnings.length) {
        vbar.className = 'export-val-bar warn mb-sm';
        vbar.textContent = `✓ ${summary} ｜ 提示：${check.warnings.join('；')}`;
      } else {
        vbar.className = 'export-val-bar ok mb-sm';
        vbar.textContent = `✅ ${summary}`;
      }
    }
  }

  return { filename, selected, selectedFronts, check, content };
}

function refreshExportPreview(appState) {
  const { content } = buildExportOutput(appState);
  const codeEl = $('exportPreviewCode');
  if (codeEl) codeEl.textContent = content;
}

function populateExportAirportOptions(appState) {
  const sel = $('exportAirportSelect');
  const accs = (appState.localConfig?.providerAccounts || [])
    .filter((a) => a && typeof a.subscriptionUrl === 'string' && a.subscriptionUrl.trim());
  sel.innerHTML = '<option value="">手动输入右侧订阅链接（自动记忆）</option>' + accs.map((a) => (
    `<option value="${esc(a.subscriptionUrl.trim())}">${esc(a.name)}${a.planName ? ` · ${esc(a.planName)}` : ''}</option>`
  )).join('');

  let savedSub = '';
  try { savedSub = localStorage.getItem(EXPORT_SUB_STORAGE_KEY) || ''; } catch { savedSub = ''; }
  if (!savedSub && accs.length === 1) savedSub = accs[0].subscriptionUrl.trim();
  $('exportFrontSubUrl').value = savedSub;
  if (savedSub && accs.some((a) => a.subscriptionUrl.trim() === savedSub)) {
    sel.value = savedSub;
  }
}

export async function openConfigExporter(appState, seedCtx = null) {
  if (!Array.isArray(appState.allNodesUsers) || !appState.allNodesUsers.length) {
    try {
      const res = await invokeCmd('get_all_nodes_users');
      appState.allNodesUsers = res.nodes || [];
    } catch {
      // 允许回退至单节点 seedCtx
    }
  }

  exportMember = seedCtx?.setupTargets ? '' : (seedCtx?.username || '');
  memberLocked = Boolean(seedCtx && !seedCtx.setupTargets);
  exportCandidates = collectExportCandidates(appState).filter((item) => !memberLocked || item.username === exportMember);
  // 搭建向导只导出本次创建的入站，拓扑仅作用于本次客户端配置。
  if (Array.isArray(seedCtx?.setupTargets)) {
    exportCandidates = exportCandidates.flatMap((item) => {
      const target = seedCtx.setupTargets.find((entry) => entry.nodeId === item.nodeId && entry.inboundTag === item.inboundTag);
      return target ? [{ ...item, topologyRole: target.topologyRole }] : [];
    });
    if (seedCtx.setupTargets.some((target) => !exportCandidates.some(
      (item) => item.nodeId === target.nodeId && item.inboundTag === target.inboundTag,
    ))) {
      throw new Error('尚未读取到本次搭建的全部入站凭证，请重试导出。');
    }
  }

  let seedItem = null;
  if (seedCtx) {
    seedItem = exportCandidates.find(
      (c) => c.host === (seedCtx.host || '')
        && Number(c.port) === Number(seedCtx.port)
        && c.username === (seedCtx.username || '')
        && (!seedCtx.proto || c.proto === String(seedCtx.proto).toLowerCase())
        && (!seedCtx.nodeId || c.nodeId === seedCtx.nodeId)
        && (!seedCtx.inboundTag || c.inboundTag === seedCtx.inboundTag),
    );
    if (!seedItem) {
      const machines = normalizeNodePool(appState.localConfig).filter((node) => node.host === seedCtx.host);
      const machine = machines.find((node) => seedCtx.nodeId ? node.id === seedCtx.nodeId : node.name === seedCtx.nodeName)
        || (!seedCtx.nodeId && machines.length === 1 ? machines[0] : null);
      seedItem = { ...seedCtx, key: `seed::${seedCtx.nodeId || seedCtx.host}::${seedCtx.inboundTag || seedCtx.port}::${seedCtx.proto}::${seedCtx.username}`,
        nodeId: machine?.id || seedCtx.nodeId, nodeRole: machine?.nodeRole || seedCtx.nodeRole,
        topologyRole: machine?.topologyRole || seedCtx.topologyRole, region: machine?.region || seedCtx.region || '' };
      exportCandidates.unshift(seedItem);
    }
  }

  selectTopologyCandidates();
  if (seedItem && !exportFrontKeys.has(seedItem.key)) {
    // 未标注角色的入口节点仍作为落地保留，前置和落地始终互斥。
    exportSelectedKeys.add(seedItem.key);
  } else if (!seedCtx && !exportFrontKeys.size && !exportSelectedKeys.size) {
    const natItems = exportCandidates.filter((c) => c.nodeRole === 'nat');
    const defaults = natItems.length ? natItems : exportCandidates;
    defaults.forEach((c) => exportSelectedKeys.add(c.key));
  }

  exportFilenameEdited = false;
  const setupTemplate = seedCtx?.setupTargets ? EXPORT_SCENARIO_TEMPLATES.standalone_minimal : undefined;
  setRoutingOptions(setupTemplate);
  renderMemberBar();
  lastExportSavedPath = '';
  $('exportSavedBar').classList.add('hidden');
  $('exportSavedBar').textContent = '';
  $('exportPresetNameInput').value = '';

  $('exportModalTitle').textContent = seedCtx
    ? `📦 生成客户端配置文件 · ${seedCtx.nodeName || ''} (${seedCtx.username || ''})`
    : '📦 离线生成客户端配置文件（支持多节点组合与方案预设）';
  const includeOps = Boolean(seedCtx && String(seedCtx.username || '').toLowerCase() === 'me');
  if ($('exportFormatSelect')) $('exportFormatSelect').value = setupTemplate?.format || 'all_platform_yaml';
  if ($('exportDevicePreset')) $('exportDevicePreset').value = 'universal';
  if ($('exportIncludeOps')) $('exportIncludeOps').checked = includeOps;
  if ($('exportIncludeAllManagedIps')) $('exportIncludeAllManagedIps').checked = includeOps;
  if ($('exportExcludeHighMult')) $('exportExcludeHighMult').checked = true;
  if ($('exportCustomExclude')) $('exportCustomExclude').value = '';
  if ($('exportExitFallbackMode')) $('exportExitFallbackMode').value = 'auto';
  if ($('exportFrontRegionMode')) $('exportFrontRegionMode').value = 'apac';
  if ($('exportDefaultOutbound')) $('exportDefaultOutbound').value = 'landing';
  if ($('exportTestUrl')) $('exportTestUrl').value = DEFAULT_TEST_URL;
  if ($('exportCustomExitDomains')) $('exportCustomExitDomains').value = '';
  if ($('exportCustomDirectDomains')) $('exportCustomDirectDomains').value = '';
  if ($('exportCustomRejectDomains')) $('exportCustomRejectDomains').value = '';
  if ($('exportCustomRulesDetails')) $('exportCustomRulesDetails').open = false;

  selectedExitRegions = new Set(inferRegionsFromCtxs(getSelectedExportItems()));
  selectedFrontRegions = new Set(DEFAULT_APAC_REGIONS);
  exportAppRoutes = [];
  expandedAppRouteIds.clear();
  renderRegionChips('exportExitRegionsBox', selectedExitRegions);
  renderRegionChips('exportFrontRegionsBox', selectedFrontRegions);
  renderAppCatalogBar();
  renderAppRoutesList();

  populateExportAirportOptions(appState);
  renderPresetOptions(appState);
  renderFrontChecklist();
  renderExportChecklist();
  refreshExportPreview(appState);
  openModal('clientExportModal');
}

/** 从本机 Mihomo 实时连接表一键将漏网根域名带入离线配置生成器（APP 分流或强制走落地出口） */
export async function openConfigExporterWithDomain(appState, rootDomain, mode = 'app_route') {
  const dom = String(rootDomain || '').trim().toLowerCase();
  if (!dom) return;
  await openConfigExporter(appState, null);

  if (mode === 'custom_exit') {
    const ta = $('exportCustomExitDomains');
    if (ta) {
      const existing = splitToCleanList(ta.value);
      if (!existing.includes(dom)) existing.push(dom);
      ta.value = existing.join('\n');
    }
    if ($('exportCustomRulesDetails')) $('exportCustomRulesDetails').open = true;
    refreshExportPreview(appState);
    showToast(`已将「${dom}」填入「强制走落地出口」，可直接点保存重新导出`);
    return;
  }

  // 智能匹配 APP_ROUTE_CATALOG 预设（如 byd3c3.com -> Bybit）；未命中则创建专属自定义 APP 分流并展开规则箱
  const matchedPreset = APP_ROUTE_CATALOG.find((p) => (
    (p.domains || []).some((d) => dom === d || dom.endsWith(`.${d}`))
    || (p.keywords || []).some((k) => dom.includes(k))
  ));
  let targetRoute = matchedPreset
    ? exportAppRoutes.find((r) => r.presetId === matchedPreset.id)
    : null;
  if (!targetRoute && matchedPreset) {
    targetRoute = createAppRouteFromPreset(matchedPreset.id, getSelectedExportItems());
    if (targetRoute) exportAppRoutes.push(targetRoute);
  }
  if (!targetRoute) {
    const labelBase = dom.split('.')[0].toUpperCase();
    targetRoute = {
      id: `app_from_conn_${Date.now().toString(36)}`,
      presetId: '',
      name: labelBase.length <= 16 ? labelBase : dom,
      icon: '🎯',
      domains: [dom],
      keywords: [],
      processes: [],
      targetMode: 'custom_group',
      landingKeys: [],
      fallbackRegions: ['JP', 'TW', 'KR'],
      blockedRegions: [],
    };
    exportAppRoutes.push(targetRoute);
  } else if (!targetRoute.domains.includes(dom)) {
    targetRoute.domains.push(dom);
  }

  expandedAppRouteIds.add(targetRoute.id);
  renderAppCatalogBar();
  renderAppRoutesList();
  refreshExportPreview(appState);
  showToast(`已将「${dom}」加入「${targetRoute.icon} ${targetRoute.name}」APP 专属分流`);
}

export function initConfigExporter(appState) {
  for (const [id, catalog] of [
    ['exportLayout', STANDALONE_LAYOUT_OPTIONS],
    ['exportLandingAccessMode', LANDING_ACCESS_MODES],
    ['exportMediaMode', MEDIA_GOOGLE_MODES],
    ['exportMirror', MRS_MIRROR_CATALOG],
  ]) {
    $(id).innerHTML = Object.entries(catalog).map(([key, value]) => `<option value="${esc(key)}">${esc(value.label)}</option>`).join('');
  }
  $('exportScenarioBar').innerHTML = Object.entries(EXPORT_SCENARIO_TEMPLATES).map(([key, item]) =>
    `<button type="button" class="region-chip" data-export-scenario="${esc(key)}">${esc(item.label)}</button>`
  ).join('');
  $('exportScenarioBar').addEventListener('click', (event) => {
    const template = EXPORT_SCENARIO_TEMPLATES[event.target.closest('[data-export-scenario]')?.dataset.exportScenario];
    if (!template) return;
    $('exportFormatSelect').value = template.format;
    $('exportDefaultOutbound').value = template.defaultOutboundMode;
    if (template.exitFallbackMode && $('exportExitFallbackMode')) {
      $('exportExitFallbackMode').value = template.exitFallbackMode;
    }
    $('exportExcludeHighMult').checked = true;
    setRoutingOptions(template);
    exportFilenameEdited = false;
    refreshExportPreview(appState);
  });
  const refreshSelection = () => {
    renderMemberBar();
    renderFrontChecklist();
    renderExportChecklist();
    renderAppRoutesList();
    refreshExportPreview(appState);
  };
  $('exportMemberBar').addEventListener('click', (event) => {
    const button = event.target.closest('[data-export-member]');
    if (!button || memberLocked) return;
    exportMember = button.dataset.exportMember;
    const visible = visibleCandidates();
    exportFrontKeys = new Set(visible.filter((item) => exportFrontKeys.has(item.key)).map((item) => item.key));
    exportSelectedKeys = new Set(visible.filter((item) => exportSelectedKeys.has(item.key)).map((item) => item.key));
    refreshSelection();
  });
  $('exportMemberTopologyBtn').addEventListener('click', () => {
    if (!exportMember) return;
    selectTopologyCandidates();
    refreshSelection();
  });
  $('closeExportConfigBtn')?.addEventListener('click', () => closeModal('clientExportModal'));

  $('exportFrontChecklist')?.addEventListener('change', (ev) => {
    const chk = ev.target.closest('input[data-export-front-chk]');
    if (!chk) return;
    const key = chk.dataset.exportFrontChk;
    if (chk.checked) {
      exportFrontKeys.add(key);
      if (exportSelectedKeys.delete(key)) {
        renderExportChecklist();
        showToast('已将该节点切换为直连前置（自动移出落地列表以防自环）');
      }
    } else {
      exportFrontKeys.delete(key);
    }
    const tile = chk.closest('.export-node-item');
    if (tile) tile.classList.toggle('checked', chk.checked);
    if ($('exportFrontSelectedCount')) $('exportFrontSelectedCount').textContent = `已选 ${getSelectedFrontItems().length} 个`;
    refreshExportPreview(appState);
  });

  $('exportClearFrontBtn')?.addEventListener('click', () => {
    exportFrontKeys.clear();
    renderFrontChecklist();
    refreshExportPreview(appState);
  });

  $('exportNodeChecklist')?.addEventListener('change', (ev) => {
    const chk = ev.target.closest('input[data-export-chk]');
    if (!chk) return;
    const key = chk.dataset.exportChk;
    if (chk.checked) {
      exportSelectedKeys.add(key);
      if (exportFrontKeys.delete(key)) {
        renderFrontChecklist();
        showToast('已将该节点切换为链式落地（自动移出前置列表以防自环）');
      }
    } else {
      exportSelectedKeys.delete(key);
    }
    const tile = chk.closest('.export-node-item');
    if (tile) tile.classList.toggle('checked', chk.checked);
    if ($('exportSelectedCount')) $('exportSelectedCount').textContent = `已选 ${getSelectedExportItems().length} 个`;
    renderAppRoutesList();
    refreshExportPreview(appState);
  });

  $('exportSelectAllBtn')?.addEventListener('click', () => {
    visibleCandidates().forEach((c) => {
      if (!exportFrontKeys.has(c.key)) exportSelectedKeys.add(c.key);
    });
    renderExportChecklist();
    renderAppRoutesList();
    refreshExportPreview(appState);
  });

  $('exportClearAllBtn')?.addEventListener('click', () => {
    exportSelectedKeys.clear();
    renderExportChecklist();
    renderAppRoutesList();
    refreshExportPreview(appState);
  });

  $('exportPresetSelect')?.addEventListener('change', () => {
    const pid = $('exportPresetSelect').value;
    if ($('delExportPresetBtn')) $('delExportPresetBtn').disabled = !pid;
    if (!pid) return;
    const preset = (appState.localConfig?.exportPresets || []).find((p) => p.id === pid);
    if (!preset) return;
    if (!memberLocked) exportMember = '';
    renderMemberBar();
    setRoutingOptions(preset);
    exportFrontKeys = new Set(
      (preset.frontNodeKeys || []).filter((k) => exportCandidates.some((c) => c.key === k)),
    );
    exportSelectedKeys = new Set(
      (preset.nodeKeys || []).filter((k) => !exportFrontKeys.has(k) && exportCandidates.some((c) => c.key === k)),
    );
    if ($('exportFormatSelect')) $('exportFormatSelect').value = preset.format || 'all_platform_yaml';
    if ($('exportDevicePreset')) $('exportDevicePreset').value = preset.devicePreset || 'universal';
    if ($('exportFrontSubUrl')) $('exportFrontSubUrl').value = preset.frontSubUrl || '';
    if ($('exportExcludeHighMult')) $('exportExcludeHighMult').checked = preset.excludeHighMult !== false;
    if ($('exportCustomExclude')) $('exportCustomExclude').value = preset.customExclude || '';
    if ($('exportIncludeOps')) $('exportIncludeOps').checked = Boolean(preset.includeOps);
    if ($('exportIncludeAllManagedIps')) $('exportIncludeAllManagedIps').checked = Boolean(preset.includeAllManagedIps);
    if ($('exportExitFallbackMode')) $('exportExitFallbackMode').value = preset.exitFallbackMode || 'auto';
    if ($('exportFrontRegionMode')) {
      $('exportFrontRegionMode').value = preset.frontRegionMode || (preset.preferApac === false ? 'all' : 'apac');
    }
    if ($('exportDefaultOutbound')) {
      $('exportDefaultOutbound').value = preset.defaultOutboundMode === 'airport' ? 'airport' : 'landing';
    }
    if ($('exportTestUrl')) $('exportTestUrl').value = preset.testUrl || DEFAULT_TEST_URL;
    if ($('exportCustomExitDomains')) $('exportCustomExitDomains').value = preset.customExitDomains || '';
    if ($('exportCustomDirectDomains')) $('exportCustomDirectDomains').value = preset.customDirectDomains || '';
    if ($('exportCustomRejectDomains')) $('exportCustomRejectDomains').value = preset.customRejectDomains || '';
    if ($('exportCustomRulesDetails')) {
      $('exportCustomRulesDetails').open = Boolean(
        preset.customExitDomains || preset.customDirectDomains || preset.customRejectDomains,
      );
    }

    selectedExitRegions = new Set(
      Array.isArray(preset.exitFallbackRegions)
        ? preset.exitFallbackRegions
        : inferRegionsFromCtxs(getSelectedExportItems()),
    );
    selectedFrontRegions = new Set(
      Array.isArray(preset.frontRegions) ? preset.frontRegions : DEFAULT_APAC_REGIONS,
    );
    exportAppRoutes = Array.isArray(preset.appRoutes)
      ? preset.appRoutes.map((r, idx) => ({
        id: r.id || `app_loaded_${idx}_${Date.now().toString(36)}`,
        presetId: r.presetId || '',
        name: r.name || '',
        icon: r.icon || '📱',
        domains: Array.isArray(r.domains) ? [...r.domains] : splitToCleanList(r.domains),
        keywords: Array.isArray(r.keywords) ? [...r.keywords] : splitToCleanList(r.keywords),
        processes: Array.isArray(r.processes) ? [...r.processes] : splitToCleanList(r.processes),
        targetMode: r.targetMode || 'custom_group',
        landingKeys: Array.isArray(r.landingKeys) ? [...r.landingKeys] : [],
        fallbackRegions: Array.isArray(r.fallbackRegions) ? [...r.fallbackRegions] : [],
        blockedRegions: Array.isArray(r.blockedRegions) ? [...r.blockedRegions] : [],
      }))
      : [];
    expandedAppRouteIds.clear();
    renderRegionChips('exportExitRegionsBox', selectedExitRegions);
    renderRegionChips('exportFrontRegionsBox', selectedFrontRegions);
    renderAppCatalogBar();
    renderAppRoutesList();

    if ($('exportPresetNameInput')) $('exportPresetNameInput').value = preset.name || '';
    if (preset.filename && $('exportFileNameInput')) {
      $('exportFileNameInput').value = preset.filename;
      exportFilenameEdited = true;
    } else {
      exportFilenameEdited = false;
    }
    renderFrontChecklist();
    renderExportChecklist();
    refreshExportPreview(appState);
    showToast(`已载入方案「${preset.name}」`);
  });

  $('saveExportPresetBtn')?.addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    const name = $('exportPresetNameInput')?.value.trim() || '';
    if (!name) return showToast('请先在左侧填写方案名称（如：云悠前置+丽萨落地）', true);
    const selectedFronts = getSelectedFrontItems();
    const selected = getSelectedExportItems();
    const fmt = $('exportFormatSelect')?.value || 'all_platform_yaml';
    if (!selected.length && !(fmt === 'standalone_yaml' && selectedFronts.length)) {
      return showToast('请先勾选至少 1 个落地节点（纯自建模式可勾选前置/落地）', true);
    }

    const list = [...(appState.localConfig?.exportPresets || [])];
    const existing = list.find((p) => p.name === name);
    const nextPreset = {
      ...readRoutingOptions(),
      id: existing?.id || `exp_${Date.now().toString(36)}`,
      name,
      format: fmt,
      devicePreset: $('exportDevicePreset')?.value || 'universal',
      frontNodeKeys: selectedFronts.map((c) => c.key),
      nodeKeys: selected.map((c) => c.key),
      frontSubUrl: $('exportFrontSubUrl')?.value.trim() || '',
      excludeHighMult: $('exportExcludeHighMult')?.checked !== false,
      customExclude: $('exportCustomExclude')?.value.trim() || '',
      includeOps: Boolean($('exportIncludeOps')?.checked),
      includeAllManagedIps: Boolean($('exportIncludeAllManagedIps')?.checked),
      exitFallbackMode: $('exportExitFallbackMode')?.value || 'auto',
      exitFallbackRegions: [...selectedExitRegions],
      frontRegionMode: $('exportFrontRegionMode')?.value || 'apac',
      frontRegions: [...selectedFrontRegions],
      defaultOutboundMode: $('exportDefaultOutbound')?.value || 'landing',
      testUrl: $('exportTestUrl')?.value.trim() || DEFAULT_TEST_URL,
      customExitDomains: $('exportCustomExitDomains')?.value.trim() || '',
      customDirectDomains: $('exportCustomDirectDomains')?.value.trim() || '',
      customRejectDomains: $('exportCustomRejectDomains')?.value.trim() || '',
      appRoutes: exportAppRoutes.map((r) => ({
        id: r.id,
        presetId: r.presetId || '',
        name: r.name || '',
        icon: r.icon || '',
        domains: Array.isArray(r.domains) ? r.domains : splitToCleanList(r.domains),
        keywords: Array.isArray(r.keywords) ? r.keywords : splitToCleanList(r.keywords),
        processes: Array.isArray(r.processes) ? r.processes : splitToCleanList(r.processes),
        targetMode: r.targetMode || 'custom_group',
        landingKeys: Array.isArray(r.landingKeys) ? r.landingKeys : [],
        fallbackRegions: Array.isArray(r.fallbackRegions) ? r.fallbackRegions : [],
        blockedRegions: Array.isArray(r.blockedRegions) ? r.blockedRegions : [],
      })),
      filename: $('exportFileNameInput')?.value.trim() || '',
    };
    const idx = list.findIndex((p) => p.id === nextPreset.id);
    if (idx >= 0) list[idx] = nextPreset;
    else list.push(nextPreset);

    try {
      const res = await invokeCmd('save_export_presets', { presets: list });
      if (appState.localConfig) appState.localConfig.exportPresets = res.exportPresets;
      renderPresetOptions(appState, nextPreset.id);
      showToast(`已保存本机方案「${name}」（仅存本机 config.json）`);
    } catch (err) {
      showToast(err.message, true);
    }
  }));

  $('delExportPresetBtn')?.addEventListener('click', async (ev) => {
    const btn = ev.currentTarget;
    const pid = $('exportPresetSelect')?.value || '';
    if (!pid) return;
    const preset = (appState.localConfig?.exportPresets || []).find((p) => p.id === pid);
    const ok = await confirmDialog({
      title: `删除导出方案「${preset?.name || pid}」`,
      message: '确认从本机配置中移除该常用导出方案？（不会删除已导出的文件）',
      confirmText: '确认删除',
      danger: true,
    });
    if (!ok) return;
    await withButtonLoading(btn, async () => {
      try {
        const list = (appState.localConfig?.exportPresets || []).filter((p) => p.id !== pid);
        const res = await invokeCmd('save_export_presets', { presets: list });
        if (appState.localConfig) appState.localConfig.exportPresets = res.exportPresets;
        if ($('exportPresetNameInput')) $('exportPresetNameInput').value = '';
        renderPresetOptions(appState, '');
        showToast('已删除导出方案');
      } catch (err) {
        showToast(err.message, true);
      }
    });
  });

  $('exportAirportSelect')?.addEventListener('change', () => {
    const v = $('exportAirportSelect').value.trim();
    if (v) {
      if ($('exportFrontSubUrl')) $('exportFrontSubUrl').value = v;
      try { localStorage.setItem(EXPORT_SUB_STORAGE_KEY, v); } catch { /* ignore */ }
      refreshExportPreview(appState);
    }
  });

  $('exportFrontSubUrl')?.addEventListener('input', () => {
    const v = $('exportFrontSubUrl').value.trim();
    try { localStorage.setItem(EXPORT_SUB_STORAGE_KEY, v); } catch { /* ignore */ }
    refreshExportPreview(appState);
  });

  $('exportFileNameInput')?.addEventListener('input', () => {
    exportFilenameEdited = Boolean($('exportFileNameInput').value.trim());
  });

  const appendCustomExclude = (token) => {
    const el = $('exportCustomExclude');
    if (!el) return;
    const cur = el.value.trim();
    const parts = cur ? cur.split('|').map((s) => s.trim()).filter(Boolean) : [];
    for (const seg of token.split('|')) {
      if (seg && !parts.includes(seg)) parts.push(seg);
    }
    el.value = parts.join('|');
    refreshExportPreview(appState);
  };

  $('exportPresetGeckoBtn')?.addEventListener('click', () => appendCustomExclude(EXPORT_CUSTOM_EXCLUDE_PRESETS.gecko));
  $('exportPresetSpecialBtn')?.addEventListener('click', () => appendCustomExclude(EXPORT_CUSTOM_EXCLUDE_PRESETS.special));
  $('exportPresetClearBtn')?.addEventListener('click', () => {
    if ($('exportCustomExclude')) $('exportCustomExclude').value = '';
    refreshExportPreview(appState);
  });
  $('exportCustomExclude')?.addEventListener('input', () => refreshExportPreview(appState));

  const bindRegionBox = (boxId, activeSet) => {
    $(boxId)?.addEventListener('click', (ev) => {
      const btn = ev.target.closest('button[data-region-code]');
      if (!btn) return;
      const code = btn.dataset.regionCode;
      if (!code) return;
      if (activeSet.has(code)) {
        activeSet.delete(code);
        btn.classList.remove('active');
      } else {
        activeSet.add(code);
        btn.classList.add('active');
      }
      refreshExportPreview(appState);
    });
  };
  bindRegionBox('exportExitRegionsBox', selectedExitRegions);
  bindRegionBox('exportFrontRegionsBox', selectedFrontRegions);

  $('exportAppCatalogBar')?.addEventListener('click', (ev) => {
    const btn = ev.target.closest('button[data-app-preset]');
    if (!btn) return;
    const presetId = btn.dataset.appPreset;
    if (!presetId) return;
    const existIdx = exportAppRoutes.findIndex((r) => r.presetId === presetId);
    if (existIdx >= 0) {
      const removed = exportAppRoutes.splice(existIdx, 1)[0];
      expandedAppRouteIds.delete(removed.id);
      renderAppCatalogBar();
      renderAppRoutesList();
      refreshExportPreview(appState);
      return;
    }
    const created = createAppRouteFromPreset(presetId, getSelectedExportItems());
    if (!created) return;
    exportAppRoutes.push(created);
    renderAppCatalogBar();
    renderAppRoutesList();
    refreshExportPreview(appState);
    if ((created.blockedRegions || []).length) {
      showToast(`已添加「${created.icon} ${created.name}」专属分流（已自动避开 ${created.blockedRegions.join('/')} 禁区）`);
    }
  });

  $('addCustomAppRouteBtn')?.addEventListener('click', () => {
    const id = `app_custom_${Date.now().toString(36)}`;
    exportAppRoutes.push({
      id,
      presetId: '',
      name: `自定义 APP ${exportAppRoutes.length + 1}`,
      icon: '📱',
      domains: [],
      keywords: [],
      processes: [],
      targetMode: 'custom_group',
      landingKeys: [],
      fallbackRegions: ['JP', 'TW'],
      blockedRegions: [],
    });
    expandedAppRouteIds.add(id);
    renderAppRoutesList();
    refreshExportPreview(appState);
  });

  $('clearAppRoutesBtn')?.addEventListener('click', () => {
    if (!exportAppRoutes.length) return;
    exportAppRoutes = [];
    expandedAppRouteIds.clear();
    renderAppCatalogBar();
    renderAppRoutesList();
    refreshExportPreview(appState);
  });

  $('exportAppRoutesList')?.addEventListener('click', (ev) => {
    const delBtn = ev.target.closest('[data-app-del]');
    if (delBtn) {
      const rid = delBtn.dataset.appDel;
      exportAppRoutes = exportAppRoutes.filter((r) => r.id !== rid);
      expandedAppRouteIds.delete(rid);
      renderAppCatalogBar();
      renderAppRoutesList();
      refreshExportPreview(appState);
      return;
    }
    const toggleBtn = ev.target.closest('[data-app-toggle-rules]');
    if (toggleBtn) {
      const rid = toggleBtn.dataset.appToggleRules;
      if (expandedAppRouteIds.has(rid)) expandedAppRouteIds.delete(rid);
      else expandedAppRouteIds.add(rid);
      renderAppRoutesList();
      return;
    }
    const landBtn = ev.target.closest('[data-app-bind-landing]');
    if (landBtn) {
      const route = exportAppRoutes.find((r) => r.id === landBtn.dataset.appBindLanding);
      const lk = landBtn.dataset.landingKey;
      if (!route || !lk) return;
      const list = Array.isArray(route.landingKeys) ? [...route.landingKeys] : [];
      const idx = list.indexOf(lk);
      if (idx >= 0) list.splice(idx, 1);
      else list.push(lk);
      route.landingKeys = list;
      renderAppRoutesList();
      refreshExportPreview(appState);
      return;
    }
    const regBtn = ev.target.closest('[data-app-bind-region]');
    if (regBtn) {
      const route = exportAppRoutes.find((r) => r.id === regBtn.dataset.appBindRegion);
      const code = regBtn.dataset.regionCode;
      if (!route || !code) return;
      const list = Array.isArray(route.fallbackRegions) ? [...route.fallbackRegions] : [];
      const idx = list.indexOf(code);
      if (idx >= 0) list.splice(idx, 1);
      else list.push(code);
      route.fallbackRegions = list;
      renderAppRoutesList();
      refreshExportPreview(appState);
    }
  });

  $('exportAppRoutesList')?.addEventListener('input', (ev) => {
    const fieldEl = ev.target.closest('[data-app-field]');
    if (!fieldEl || fieldEl.tagName === 'SELECT') return;
    const route = exportAppRoutes.find((r) => r.id === fieldEl.dataset.routeId);
    if (!route) return;
    const field = fieldEl.dataset.appField;
    if (field === 'name' || field === 'icon') {
      route[field] = fieldEl.value;
    } else if (field === 'domains' || field === 'keywords' || field === 'processes') {
      route[field] = splitToCleanList(fieldEl.value);
    }
    refreshExportPreview(appState);
  });

  $('exportAppRoutesList')?.addEventListener('change', (ev) => {
    const sel = ev.target.closest('select[data-app-field="targetMode"]');
    if (!sel) return;
    const route = exportAppRoutes.find((r) => r.id === sel.dataset.routeId);
    if (!route) return;
    route.targetMode = sel.value;
    renderAppRoutesList();
    refreshExportPreview(appState);
  });

  $('clientExportModal')?.addEventListener('click', (ev) => {
    const btn = ev.target.closest('[data-export-test-url]');
    if (!btn) return;
    const url = btn.dataset.exportTestUrl || '';
    if ($('exportTestUrl')) $('exportTestUrl').value = url;
    refreshExportPreview(appState);
  });

  [
    'exportTestUrl',
    'exportCustomExitDomains',
    'exportCustomDirectDomains',
    'exportCustomRejectDomains',
  ].forEach((id) => {
    $(id)?.addEventListener('input', () => refreshExportPreview(appState));
  });

  [
    'exportFormatSelect',
    'exportLayout', 'exportLandingAccessMode', 'exportAllowGroupAirport',
    'exportMediaMode', 'exportMirror', 'exportCnDirect',
    'exportDevicePreset',
    'exportIncludeOps',
    'exportIncludeAllManagedIps',
    'exportExcludeHighMult',
    'exportExitFallbackMode',
    'exportFrontRegionMode',
    'exportDefaultOutbound',
  ].forEach((id) => {
    $(id)?.addEventListener('change', () => {
      if (id === 'exportFormatSelect') exportFilenameEdited = false;
      refreshExportPreview(appState);
    });
  });

  $('copyExportConfigBtn')?.addEventListener('click', async () => {
    const { content, selected, selectedFronts, check } = buildExportOutput(appState);
    const totalCount = selected.length + (selectedFronts?.length || 0);
    if (!totalCount || !check.ok) return showToast(check.errors[0] || '请先勾选有效节点', true);
    try {
      await copyToClipboard(content);
      showToast(`已复制含 ${selectedFronts?.length ? `${selectedFronts.length}前置+` : ''}${selected.length}落地的完整配置到剪贴板`);
    } catch (err) {
      showToast(err.message, true);
    }
  });

  $('downloadExportConfigBtn')?.addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    const { filename, content, selected, selectedFronts, check } = buildExportOutput(appState);
    const totalCount = selected.length + (selectedFronts?.length || 0);
    if (!totalCount || !check.ok) return showToast(check.errors[0] || '请先勾选有效节点', true);
    try {
      const res = await invokeCmd('save_export_file', { filename, content });
      lastExportSavedPath = res.filePath || '';
      const bar = $('exportSavedBar');
      if (bar) {
        bar.innerHTML = `✅ 已生成并写入本地：<code class="mono">${esc(res.filePath || res.fileName)}</code>（${Math.max(1, Math.round((res.size || content.length) / 1024))} KB）`;
        bar.classList.remove('hidden');
      }
      showToast(`配置文件已真实保存：${res.fileName}`);
    } catch (err) {
      showToast(err.message, true);
    }
  }));

  $('openExportDirBtn')?.addEventListener('click', async () => {
    try {
      await invokeCmd('open_export_folder', { filePath: lastExportSavedPath || null });
    } catch (err) {
      showToast(err.message, true);
    }
  });
}
