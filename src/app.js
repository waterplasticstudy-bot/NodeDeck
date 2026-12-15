/**
 * NodeDeck 前端应用主入口：多节点路由调度、竞态防护、Ctrl+K 命令面板、主题/现场记忆与定时轮询
 */

import { renderOverviewCharts } from './components/area-chart.js';
import { initConfigExporter, openConfigExporter, openConfigExporterWithDomain } from './components/config-exporter.js';
import { closeModal, initModals, openModal } from './components/modal.js';
import { initQrModalEvents } from './components/qr-modal.js';
import { showToast } from './components/toast.js';
import {
  DEFAULT_POLL_MS,
  MAIN_VPS_NODE_ID,
  NODE_ROLES,
  TAB_TITLES,
  THEME_STORAGE_KEY,
  TOP_STATUS_DEFAULTS,
} from './constants/ui-constants.js';
import { initAssetsEvents, loadAssets, openNatEditor, unbindManagedNode, updateAssetsNavBadge } from './pages/assets.js';
import { initAuditEvents, loadAudit } from './pages/audit.js';
import { initLogsEvents, loadLogs } from './pages/logs.js';
import { initMihomoEvents, loadMihomo } from './pages/mihomo.js';
import { initNatOverviewEvents, loadNatOverview, renderNatPingChart } from './pages/nat-overview.js';
import { hideBanner, initOverviewEvents, loadOverview, showEmptyOverview } from './pages/overview.js';
import { applyAppearancePrefs, initSettingsEvents, loadAppearancePrefs, loadConfigUI } from './pages/settings.js';
import { initSingboxEvents, loadSingboxConfig } from './pages/singbox.js';
import {
  fitActiveTerminal,
  initTerminalEvents,
  loadTerminal,
  openTerminalWithCmd,
} from './pages/terminal.js';
import { initUsersEvents, loadUsers } from './pages/users.js';
import { isDemoMode, onTrayRefresh, setDemoMode, syncNativeTheme, withButtonLoading } from './utils/bridge.js';
import { getDemoSeedHistories, resetDemoState } from './utils/demo-mock.js';
import { countryFlag, esc } from './utils/format.js';
import { filterNodePool, getManagedNode, isUnifiedVpsNode, listProviders, normalizeNodePool } from './utils/node-pool.js';

const LAST_NODE_STORAGE_KEY = 'nodedeck_last_node_id';
const LAST_POLL_STORAGE_KEY = 'nodedeck_last_poll_ms';

const appState = {
  tab: 'overview',
  activeNodeId: MAIN_VPS_NODE_ID,
  timer: null,
  pollMs: DEFAULT_POLL_MS,
  navSeq: 0,
  times: [],
  cpuHist: [],
  memHist: [],
  rxHist: [],
  txHist: [],
  peakMbps: 0,
  vpsHistories: {},
  vpsNoPythonIds: new Set(),
  natPingHist: {},
  natAlpineCache: {},
  natExitCache: {},
  natExitLatency: {},
  nodeCapCache: {},
  nodeKnownExits: {},
  nodeFilterRole: 'all',
  nodeFilterProvider: 'all',
  isAutoPolling: false,
  accountSessions: {},
  usersViewMode: 'matrix',
  allNodesUsers: [],
  rawLogs: '',
  auditData: null,
  auditRenderedNodeId: '',
  mhData: null,
  mhFilter: 'all',
  lastOverview: null,
  localConfig: null,
  antiChinaEnabled: false,
  clashApiEnabled: false,
  pendingAuditFilter: undefined,
};

function clearRuntimeHistories() {
  appState.times = [];
  appState.cpuHist = [];
  appState.memHist = [];
  appState.rxHist = [];
  appState.txHist = [];
  appState.peakMbps = 0;
  appState.vpsHistories = {};
  appState.vpsNoPythonIds = new Set();
  appState.natPingHist = {};
  appState.natAlpineCache = {};
  appState.natExitCache = {};
  appState.natExitLatency = {};
  appState.nodeCapCache = {};
  appState.nodeKnownExits = {};
  appState.lastOverview = null;
  appState.allNodesUsers = [];
  appState.auditData = null;
  appState.auditRenderedNodeId = '';
  appState.auditRecentConnections?.clear();
  appState.auditPausedConnections = null;
  appState.auditLoadSeq = (appState.auditLoadSeq || 0) + 1;
}

function seedHistoriesIfDemo() {
  clearRuntimeHistories();
  if (!isDemoMode()) return;
  const seed = getDemoSeedHistories();
  appState.times = seed.times;
  appState.cpuHist = seed.cpuHist;
  appState.memHist = seed.memHist;
  appState.rxHist = seed.rxHist;
  appState.txHist = seed.txHist;
  appState.peakMbps = Math.max(...seed.rxHist, ...seed.txHist);
  appState.vpsHistories[MAIN_VPS_NODE_ID] = {
    times: [...seed.times],
    cpuHist: [...seed.cpuHist],
    memHist: [...seed.memHist],
    rxHist: [...seed.rxHist],
    txHist: [...seed.txHist],
    peakMbps: appState.peakMbps,
  };
  appState.natPingHist = seed.natPingHist;
  appState.natExitLatency = seed.natExitLatency;
}

function syncSideHost() {
  const node = getManagedNode(appState.localConfig, appState.activeNodeId);
  const text = node?.nodeRole === NODE_ROLES.nat && node.host && node.servicePort
    ? `${node.host}:${node.servicePort}` : node?.host;
  document.getElementById('sideHost').textContent = text || (node ? '待补全地址' : '未绑定节点');
}

function syncDemoToggleUI() {
  const active = isDemoMode();
  const btn = document.getElementById('demoToggleBtn');
  const badge = document.getElementById('demoToggleBadge');
  if (btn) btn.classList.toggle('active', active);
  if (badge) {
    badge.textContent = active ? '演示中' : '关闭';
    badge.className = `pill ${active ? 'blue' : 'gray'} xs`;
  }
}

function applyTheme(theme) {
  const normalized = theme === 'dark' ? 'dark' : 'light';
  document.documentElement.setAttribute('data-theme', normalized);
  localStorage.setItem(THEME_STORAGE_KEY, normalized);
  document.querySelectorAll('#themeSeg button').forEach((btn) => {
    btn.classList.toggle('active', btn.dataset.themeVal === normalized);
  });
  syncNativeTheme(normalized);
}

function renderNodeSwitcher() {
  const sel = document.getElementById('nodeSwitcher');
  const pillsEl = document.getElementById('quickNodePills');
  const provSel = document.getElementById('nodeProviderFilter');

  const pool = normalizeNodePool(appState.localConfig);
  const exists = pool.some((n) => n.id === appState.activeNodeId);
  const hasNat = pool.some((node) => node.nodeRole === NODE_ROLES.nat);
  if (!hasNat && appState.nodeFilterRole === NODE_ROLES.nat) appState.nodeFilterRole = 'all';
  document.querySelectorAll('#nodeRoleFilterSeg [data-role-filter]').forEach((button) => {
    button.classList.toggle('hidden', button.dataset.roleFilter === NODE_ROLES.nat && !hasNat);
    button.classList.toggle('active', button.dataset.roleFilter === appState.nodeFilterRole);
  });
  if (!exists) appState.activeNodeId = pool[0]?.id || '';
  syncSideHost();
  for (const id of ['quickEditNodeBtn', 'quickUnbindNodeBtn', 'quickOpenSbBtn']) {
    document.getElementById(id).disabled = !pool.length;
  }

  const providers = listProviders(appState.localConfig);
  if (provSel) {
    if (appState.nodeFilterProvider !== 'all' && !providers.includes(appState.nodeFilterProvider)) {
      appState.nodeFilterProvider = 'all';
    }
    provSel.innerHTML = `<option value="all">全部厂家 (${providers.length})</option>${providers.map((p) => `<option value="${esc(p)}">${esc(p)}</option>`).join('')}`;
    provSel.value = appState.nodeFilterProvider;
  }

  const roleTagFor = (n) => (n.isPrimary ? '主 VPS' : n.nodeRole === NODE_ROLES.vps ? 'VPS' : 'NAT');

  if (sel) {
    sel.innerHTML = pool.map((n) => {
      const prov = n.providerName && !n.isPrimary ? ` · ${n.providerName}` : '';
      return `<option value="${esc(n.id)}">${countryFlag(n.region)} ${esc(n.name)} (${roleTagFor(n)}${esc(prov)})</option>`;
    }).join('') || '<option value="">暂未绑定节点</option>';
    sel.disabled = !pool.length;
    sel.value = appState.activeNodeId;
  }

  if (pillsEl) {
    const visible = filterNodePool(pool, {
      role: appState.nodeFilterRole,
      provider: appState.nodeFilterProvider,
    });
    pillsEl.innerHTML = visible.map((it) => `
      <button class="quick-node-pill ${appState.activeNodeId === it.id ? 'active' : ''}" type="button" data-quick-node="${esc(it.id)}" title="${esc(it.providerName || '')}${it.groupName ? ` · ${esc(it.groupName)}` : ''}">
        <span>${countryFlag(it.region)}</span>
        <span>${esc(it.name)}</span>
        <span class="qn-tag">${esc(roleTagFor(it))}</span>
      </button>
    `).join('') || '<span class="sub-note">当前筛选无匹配节点</span>';
  }
}

async function loadActiveOverview(force = false) {
  const mySeq = appState.overviewLoadSeq = (appState.overviewLoadSeq || 0) + 1;
  const targetId = appState.activeNodeId;
  if (!targetId) {
    document.getElementById('vpsOverviewPane').classList.add('hidden');
    document.getElementById('natOverviewPane').classList.add('hidden');
    showEmptyOverview();
    return;
  }
  const useVpsPane = isUnifiedVpsNode(appState.localConfig, targetId, appState.vpsNoPythonIds);
  document.getElementById('vpsOverviewPane').classList.toggle('hidden', !useVpsPane);
  document.getElementById('natOverviewPane').classList.toggle('hidden', useVpsPane);
  if (useVpsPane) {
    await loadOverview(appState, force, {
      onFallbackNat: () => {
        if (appState.activeNodeId !== targetId) return;
        document.getElementById('vpsOverviewPane').classList.add('hidden');
        document.getElementById('natOverviewPane').classList.remove('hidden');
        hideBanner();
        loadNatOverview(appState, true);
      },
    });
  } else {
    hideBanner();
    await loadNatOverview(appState, force);
  }
  return mySeq === appState.overviewLoadSeq;
}

async function refreshCurrentTab(force = false) {
  switch (appState.tab) {
    case 'overview':
      await loadActiveOverview(force);
      break;
    case 'mihomo':
      await loadMihomo(appState);
      break;
    case 'terminal':
      await loadTerminal(appState);
      break;
    case 'singbox':
      await loadSingboxConfig(appState);
      break;
    case 'users':
      await loadUsers(appState);
      break;
    case 'audit':
      await loadAudit(appState);
      break;
    case 'logs':
      await loadLogs(appState);
      break;
    case 'assets':
      await loadAssets(appState);
      break;
    case 'settings':
      await loadConfigUI(appState);
      break;
    default:
      break;
  }
}

function switchTab(tabName, filterUser = null) {
  const needsNode = ['logs', 'audit', 'terminal', 'singbox'].includes(tabName);
  const validTab = TAB_TITLES[tabName] && (!needsNode || appState.activeNodeId) ? tabName : 'overview';
  document.querySelectorAll('.nav-btn').forEach((btn) => {
    btn.classList.toggle('active', btn.dataset.tab === validTab);
  });
  document.querySelectorAll('.tab').forEach((section) => {
    section.classList.toggle('active', section.id === `tab-${validTab}`);
  });
  appState.tab = validTab;
  document.getElementById('pageHeading').textContent = TAB_TITLES[validTab] || '节点总览';
  if (validTab === 'audit' && filterUser !== null) {
    appState.pendingAuditFilter = filterUser;
  }
  refreshCurrentTab();
  if (validTab === 'terminal') {
    requestAnimationFrame(() => fitActiveTerminal());
  }
}

function resetTopStatusStrip({ empty = false } = {}) {
  const connDot = document.getElementById('connDot');
  const sbDot = document.getElementById('sbDot');
  if (sbDot) sbDot.className = 'dot';
  if (connDot) connDot.className = empty ? 'dot' : 'dot orange';
  const values = empty
    ? {
        connText: TOP_STATUS_DEFAULTS.emptyConn,
        sbText: TOP_STATUS_DEFAULTS.emptySb,
        latChip: TOP_STATUS_DEFAULTS.latPlaceholder,
        upChip: TOP_STATUS_DEFAULTS.upPlaceholder,
        syncChip: TOP_STATUS_DEFAULTS.syncEmpty,
        navLatBadge: TOP_STATUS_DEFAULTS.badgePlaceholder,
        navUserBadge: TOP_STATUS_DEFAULTS.badgePlaceholder,
        navConnBadge: TOP_STATUS_DEFAULTS.badgePlaceholder,
        navInbBadge: TOP_STATUS_DEFAULTS.badgePlaceholder,
      }
    : {
        connText: TOP_STATUS_DEFAULTS.syncingConn,
        sbText: TOP_STATUS_DEFAULTS.syncingSb,
        latChip: TOP_STATUS_DEFAULTS.latPlaceholder,
        upChip: TOP_STATUS_DEFAULTS.upPlaceholder,
        syncChip: TOP_STATUS_DEFAULTS.syncWaiting,
        navLatBadge: TOP_STATUS_DEFAULTS.badgePlaceholder,
        navUserBadge: TOP_STATUS_DEFAULTS.badgePlaceholder,
        navConnBadge: TOP_STATUS_DEFAULTS.badgePlaceholder,
        navInbBadge: TOP_STATUS_DEFAULTS.badgePlaceholder,
      };
  for (const [id, value] of Object.entries(values)) {
    const el = document.getElementById(id);
    if (el) el.textContent = value;
  }
}

function switchToNode(nodeId, targetTab = null) {
  if (!getManagedNode(appState.localConfig, nodeId)) return;
  appState.activeNodeId = nodeId;
  appState.navSeq++;
  appState.lastOverview = null;
  appState.auditData = null;
  appState.auditRenderedNodeId = '';
  syncSideHost();
  resetTopStatusStrip({ empty: false });
  if (!isDemoMode()) {
    try { localStorage.setItem(LAST_NODE_STORAGE_KEY, nodeId); } catch { /* ignore */ }
  }
  const sel = document.getElementById('nodeSwitcher');
  if (sel) sel.value = nodeId;
  document.querySelectorAll('#quickNodePills [data-quick-node]').forEach((btn) => {
    btn.classList.toggle('active', btn.dataset.quickNode === nodeId);
  });
  const svcOut = document.getElementById('svcOutput');
  if (svcOut) {
    svcOut.textContent = '';
    svcOut.classList.add('hidden');
  }
  if ((targetTab || appState.tab) !== 'overview') void loadActiveOverview(false);
  if (targetTab) switchTab(targetTab);
  else refreshCurrentTab();
}

async function toggleDemoModeState(enable) {
  if (!window.__TAURI__?.core?.invoke && !enable) {
    showToast('当前在浏览器预览中，仅支持演示模式；请编译运行 NodeDeck.exe 管理真实服务器');
    return;
  }
  setDemoMode(enable);
  if (enable) resetDemoState();
  syncDemoToggleUI();
  seedHistoriesIfDemo();
  appState.activeNodeId = MAIN_VPS_NODE_ID;
  await loadConfigUI(appState);
  renderNodeSwitcher();
  updateAssetsNavBadge(appState);
  await Promise.all([refreshCurrentTab(true), loadMihomo(appState)]);
  showToast(enable ? '已切换至交互式演示模式（全模拟 RFC 5737 数据）' : '已退出演示模式，恢复连接本地真实配置');
}

function resetTimer() {
  clearInterval(appState.timer);
  if (appState.pollMs > 0) {
    appState.timer = setInterval(async () => {
      if (document.hidden || appState.isAutoPolling || document.querySelector('.modal-bg.show')) {
        return;
      }
      appState.isAutoPolling = true;
      try {
        if (appState.tab === 'overview') await loadActiveOverview(false);
        else if (appState.tab === 'mihomo' && appState.mhData?.connected) await loadMihomo(appState);
        else if (appState.activeNodeId && appState.tab === 'audit' && appState.auditData?.enabled !== false) {
          await loadAudit(appState, { silent: true });
        }
      } finally {
        appState.isAutoPolling = false;
      }
    }, appState.pollMs);
  }
}

/** Ctrl+K 快速跳转命令面板 */
function buildPaletteActions() {
  const actions = [
    { icon: '📦', title: '离线生成客户端配置文件', sub: '支持多节点组合打包与常用方案预设 (.yaml / .js)', run: () => openConfigExporter(appState, null) },
    { icon: '📊', title: '前往 · 节点总览', sub: '实时监控主 VPS / NAT 系统与出口状态', run: () => switchTab('overview') },
    { icon: '💻', title: '前往 · 本机 Mihomo', sub: '切换策略组、全组测速与 AI 连通性探测', run: () => switchTab('mihomo') },
    { icon: '⌨️', title: '打开 · 交互终端与 sing-box 脚本 (sb)', sub: '内置免密 SSH 多标签终端 + 右侧快捷命令面板', run: () => { switchTab('terminal'); openTerminalWithCmd(appState, 'sb'); } },
    { icon: '🕵️', title: '前往 · 成员流量与在线监控', sub: '查看活跃连接、防外泄预警与定位域拦截', run: () => switchTab('audit') },
    { icon: '🧩', title: '前往 · sing-box 节点与协议', sub: '增删改入站协议、端口、密钥与历史备份回滚', run: () => switchTab('singbox') },
    { icon: '👥', title: '前往 · 用户与节点归属', sub: '全节点用户矩阵、二维码与配置生成', run: () => switchTab('users') },
    { icon: '📜', title: '前往 · 日志与运维', sub: '查看高亮运行日志、语法校验与一键重启', run: () => switchTab('logs') },
    { icon: '💳', title: '前往 · 续费与多账号', sub: '隔离沙箱登录、流量识别与月均支出汇总', run: () => switchTab('assets') },
    { icon: '⚙️', title: '前往 · 本机与节点配置', sub: '修改主机、地区、私钥路径与 Mihomo 控制口', run: () => switchTab('settings') },
    {
      icon: '🌗',
      title: '切换浅色 / 深色外观主题',
      sub: '同步更新 Windows 原生标题栏外观',
      run: () => applyTheme(document.documentElement.getAttribute('data-theme') === 'dark' ? 'light' : 'dark'),
    },
    { icon: '↻', title: '立即刷新当前页面', sub: '快捷键 Ctrl+R / F5', run: () => refreshCurrentTab(true) },
  ];
  const pool = normalizeNodePool(appState.localConfig);
  for (const node of pool) {
    const roleTag = node.isPrimary ? '主 VPS' : node.nodeRole === NODE_ROLES.vps ? 'VPS' : 'NAT';
    const subHost = node.host ? `${node.host}${node.servicePort ? `:${node.servicePort}` : ''}` : '待补全地址';
    actions.push({
      icon: countryFlag(node.region),
      title: `切换节点 · ${node.name} (${roleTag})`,
      sub: `${subHost} · ${node.providerName || '未分类厂家'}${node.groupName ? ` · ${node.groupName}` : ''}`,
      run: () => switchToNode(node.id, 'overview'),
    });
  }
  return actions;
}

function initCommandPalette() {
  const input = document.getElementById('cmdPaletteInput');
  const listEl = document.getElementById('cmdPaletteList');
  let filtered = [];
  let activeIdx = 0;

  const render = () => {
    const kw = (input.value || '').trim().toLowerCase();
    const all = buildPaletteActions();
    filtered = kw
      ? all.filter((a) => `${a.title} ${a.sub}`.toLowerCase().includes(kw))
      : all;
    activeIdx = Math.min(activeIdx, Math.max(0, filtered.length - 1));
    listEl.innerHTML = filtered.map((a, idx) => `
      <button class="cmd-item ${idx === activeIdx ? 'active' : ''}" type="button" data-cmd-idx="${idx}">
        <span class="cmd-icon">${a.icon}</span>
        <span class="cmd-meta">
          <span class="cmd-title">${esc(a.title)}</span>
          <span class="cmd-sub">${esc(a.sub)}</span>
        </span>
      </button>
    `).join('') || '<div class="sub-note empty-cell">无匹配命令</div>';
  };

  const openPalette = () => {
    input.value = '';
    activeIdx = 0;
    render();
    openModal('cmdPaletteModal');
    setTimeout(() => input.focus(), 20);
  };

  document.getElementById('openCmdPaletteBtn')?.addEventListener('click', openPalette);
  input.addEventListener('input', () => {
    activeIdx = 0;
    render();
  });
  input.addEventListener('keydown', (ev) => {
    if (!filtered.length) return;
    if (ev.key === 'ArrowDown') {
      ev.preventDefault();
      activeIdx = (activeIdx + 1) % filtered.length;
      render();
    } else if (ev.key === 'ArrowUp') {
      ev.preventDefault();
      activeIdx = (activeIdx - 1 + filtered.length) % filtered.length;
      render();
    } else if (ev.key === 'Enter') {
      ev.preventDefault();
      const act = filtered[activeIdx];
      closeModal('cmdPaletteModal');
      if (act) act.run();
    }
  });
  listEl.addEventListener('click', (ev) => {
    const btn = ev.target.closest('[data-cmd-idx]');
    if (!btn) return;
    const act = filtered[Number(btn.dataset.cmdIdx)];
    closeModal('cmdPaletteModal');
    if (act) act.run();
  });

  document.addEventListener('keydown', (ev) => {
    if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === 'k') {
      ev.preventDefault();
      if (document.getElementById('cmdPaletteModal')?.classList.contains('show')) {
        closeModal('cmdPaletteModal');
      } else {
        openPalette();
      }
      return;
    }
    if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === 'r') {
      ev.preventDefault();
      refreshCurrentTab(true);
      showToast('已刷新当前页面');
      return;
    }
    if (ev.key === 'F5') {
      ev.preventDefault();
      refreshCurrentTab(true);
      showToast('已刷新当前页面');
    }
  });
}

function initPasswordToggles() {
  document.addEventListener('click', (ev) => {
    const btn = ev.target.closest('[data-toggle-pass]');
    if (!btn) return;
    const target = document.getElementById(btn.dataset.togglePass);
    if (!target) return;
    const hidden = target.type === 'password';
    target.type = hidden ? 'text' : 'password';
    btn.textContent = hidden ? '🙈' : '👁️';
    btn.title = hidden ? '隐藏内容' : '显示明文';
  });
}

async function bootstrap() {
  initModals();
  initQrModalEvents();
  initConfigExporter(appState);
  initCommandPalette();
  initPasswordToggles();

  const params = new URLSearchParams(window.location.search);
  const initialTheme = params.get('theme') || localStorage.getItem(THEME_STORAGE_KEY) || 'light';
  applyTheme(initialTheme);
  applyAppearancePrefs(loadAppearancePrefs(), false);
  syncDemoToggleUI();
  seedHistoriesIfDemo();

  // 恢复上次轮询频率偏好
  const savedPoll = Number(localStorage.getItem(LAST_POLL_STORAGE_KEY));
  if ([0, 5000, 10000, 30000].includes(savedPoll) && localStorage.getItem(LAST_POLL_STORAGE_KEY) !== null) {
    appState.pollMs = savedPoll;
    document.querySelectorAll('#pollSeg button').forEach((b) => {
      b.classList.toggle('active', Number(b.dataset.ms) === savedPoll);
    });
  }

  document.querySelectorAll('#themeSeg button').forEach((btn) => {
    btn.addEventListener('click', () => applyTheme(btn.dataset.themeVal));
  });

  document.getElementById('demoToggleBtn').addEventListener('click', () => {
    toggleDemoModeState(!isDemoMode());
  });

  document.querySelectorAll('.nav-btn').forEach((btn) => {
    btn.addEventListener('click', () => switchTab(btn.dataset.tab));
  });

  document.getElementById('nodeSwitcher').addEventListener('change', (ev) => {
    switchToNode(ev.target.value);
  });

  document.getElementById('quickNodePills')?.addEventListener('click', (ev) => {
    const btn = ev.target.closest('[data-quick-node]');
    if (!btn) return;
    const nextId = btn.dataset.quickNode;
    if (!nextId) return;
    if (nextId !== appState.activeNodeId) {
      switchToNode(nextId);
    } else if (appState.tab === 'overview') {
      refreshCurrentTab(true);
    } else {
      appState.navSeq++;
      resetTopStatusStrip({ empty: false });
      void loadActiveOverview(true);
    }
  });

  document.getElementById('nodeRoleFilterSeg')?.addEventListener('click', (ev) => {
    const btn = ev.target.closest('[data-role-filter]');
    if (!btn) return;
    appState.nodeFilterRole = btn.dataset.roleFilter || 'all';
    document.querySelectorAll('#nodeRoleFilterSeg button').forEach((b) => {
      b.classList.toggle('active', b === btn);
    });
    renderNodeSwitcher();
  });

  document.getElementById('nodeProviderFilter')?.addEventListener('change', (ev) => {
    appState.nodeFilterProvider = ev.target.value || 'all';
    renderNodeSwitcher();
  });

  document.querySelectorAll('#pollSeg button').forEach((btn) => {
    btn.addEventListener('click', () => {
      document.querySelectorAll('#pollSeg button').forEach((b) => b.classList.remove('active'));
      btn.classList.add('active');
      appState.pollMs = Number(btn.dataset.ms);
      try { localStorage.setItem(LAST_POLL_STORAGE_KEY, String(appState.pollMs)); } catch { /* ignore */ }
      resetTimer();
    });
  });

  document.getElementById('refreshBtn').addEventListener('click', (ev) => {
    withButtonLoading(ev.currentTarget, async () => {
      await refreshCurrentTab(true);
      if (['assets', 'settings'].includes(appState.tab) && appState.activeNodeId) {
        await loadActiveOverview(true);
      }
    });
  });

  const ctx = {
    switchTab,
    switchToNode,
    applyAppearancePrefs,
    toggleDemoMode: (on) => toggleDemoModeState(on),
    reloadOverview: () => loadActiveOverview(true),
    reloadMihomo: () => loadMihomo(appState),
    reloadConfigUI: () => loadConfigUI(appState),
    refreshNodeSwitcher: () => renderNodeSwitcher(),
    openNatEditor: (natId, prefill = null) => openNatEditor(appState, natId, prefill),
    openConfigExporter: (seedCtx = null) => openConfigExporter(appState, seedCtx),
    openConfigExporterWithDomain: (domain, mode = 'app_route') => openConfigExporterWithDomain(appState, domain, mode),
    openTerminalSb: () => {
      switchTab('terminal');
      openTerminalWithCmd(appState, 'sb');
    },
    openTerminalShell: () => {
      switchTab('terminal');
      loadTerminal(appState, { autoConnect: true, initialCmd: null });
    },
    onNodesChanged: (removedId = null) => {
      appState.navSeq++;
      appState.lastOverview = null;
      appState.auditData = null;
      appState.auditRenderedNodeId = '';
      appState.auditRecentConnections?.clear();
      appState.auditPausedConnections = null;
      appState.allNodesUsers = [];
      hideBanner();
      renderNodeSwitcher();
      updateAssetsNavBadge(appState);
      resetTopStatusStrip({ empty: !appState.activeNodeId });
      if (!appState.activeNodeId) {
        if (['logs', 'audit', 'terminal', 'singbox'].includes(appState.tab)) switchTab('overview');
        else if (appState.tab === 'overview') showEmptyOverview();
        else if (appState.tab === 'settings') loadConfigUI(appState);
        return;
      }
      if (appState.tab === 'settings') {
        loadConfigUI(appState);
        void loadActiveOverview(true);
      } else if (appState.tab === 'assets') {
        void loadActiveOverview(true);
      } else if (appState.tab === 'overview') {
        refreshCurrentTab(true);
      } else {
        void loadActiveOverview(true);
        refreshCurrentTab(true);
      }
      void removedId;
    },
  };

  document.getElementById('quickOpenSbBtn')?.addEventListener('click', () => ctx.openTerminalSb());
  document.getElementById('sidebarAddNodeBtn').addEventListener('click', () => openNatEditor(appState));
  document.getElementById('quickAddNodeBtn').addEventListener('click', () => openNatEditor(appState));
  document.getElementById('quickEditNodeBtn').addEventListener('click', () => {
    if (appState.activeNodeId) openNatEditor(appState, appState.activeNodeId);
  });
  document.getElementById('quickUnbindNodeBtn').addEventListener('click', () => unbindManagedNode(appState, appState.activeNodeId));

  initOverviewEvents(appState, ctx);
  initNatOverviewEvents(appState, ctx);
  initMihomoEvents(appState, ctx);
  initTerminalEvents(appState, ctx);
  initAuditEvents(appState, ctx);
  initSingboxEvents(appState, ctx);
  initUsersEvents(appState, ctx);
  initLogsEvents(appState, ctx);
  initAssetsEvents(appState, ctx);
  initSettingsEvents(appState, ctx);

  let resizeTimer = null;
  const scheduleAdaptiveReflow = () => {
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(() => {
      if (appState.tab === 'overview') {
        if (!appState.activeNodeId) return;
        if (isUnifiedVpsNode(appState.localConfig, appState.activeNodeId, appState.vpsNoPythonIds)) renderOverviewCharts(appState);
        else renderNatPingChart(appState, appState.activeNodeId);
      } else if (appState.tab === 'terminal') {
        fitActiveTerminal();
      }
    }, 70);
  };
  window.addEventListener('resize', scheduleAdaptiveReflow);
  if (typeof ResizeObserver === 'function') {
    const mainEl = document.querySelector('.main');
    if (mainEl) new ResizeObserver(scheduleAdaptiveReflow).observe(mainEl);
  }

  onTrayRefresh(() => {
    loadActiveOverview(true);
    loadMihomo(appState);
  });

  try {
    await loadConfigUI(appState);
  } catch {
    // 兜底初始化
  }
  const reqNode = params.get('node') || (!isDemoMode() ? localStorage.getItem(LAST_NODE_STORAGE_KEY) : null);
  if (reqNode) {
    appState.activeNodeId = reqNode;
  }
  renderNodeSwitcher();
  updateAssetsNavBadge(appState);

  await loadActiveOverview();
  const reqTab = params.get('tab');
  if (reqTab && TAB_TITLES[reqTab] && reqTab !== 'overview') {
    switchTab(reqTab);
  }
  loadMihomo(appState);
  if (params.get('demo') !== '1') {
    resetTimer();
  }
}

bootstrap();
