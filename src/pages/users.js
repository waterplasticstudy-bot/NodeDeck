/**
 * 全节点用户归属矩阵 + 当前节点精细用户管理（统一支持主 VPS + 全部 Alpine NAT · 联动离线配置生成器与离线二维码）
 */

import { openConfigExporter } from '../components/config-exporter.js';
import { closeModal, confirmDialog, openModal } from '../components/modal.js';
import { openQrModal } from '../components/qr-modal.js';
import { showToast } from '../components/toast.js';
import {
  DEFAULT_DIALER_PROXY,
  DEFAULT_NAT_PORTAL_URL,
  MAIN_VPS_NODE_ID,
  MANAGED_NODE_ROLE_META,
  MEMBER_COLORS,
  POST_MUTATION_REFRESH_MS,
} from '../constants/ui-constants.js';
import { copyToClipboard, invokeCmd, withButtonLoading } from '../utils/bridge.js';
import {
  buildMihomoYaml,
  buildStandardNodeLink,
  countryFlag,
  esc,
  fmtBytes,
  getExportCredentials,
  randomHex,
  randomSs2022Key,
  randomUuidV4,
  resolveSingleNodeDialer,
} from '../utils/format.js';
import { getActiveNatNode } from './nat-overview.js';
import { getManagedNode, isMonitorOnlyNode, isUnifiedVpsNode } from '../utils/node-pool.js';

const $ = (id) => document.getElementById(id);

let activeUserModalCtx = null;
let vpsUsersCache = null;

function nodeRoleMeta(node) {
  const role = node.nodeId === MAIN_VPS_NODE_ID ? 'primary' : (node.nodeRole || node.nodeKind);
  return MANAGED_NODE_ROLE_META[role] || MANAGED_NODE_ROLE_META.nat;
}

function isSs2022Eih(proto, method = '') {
  return String(proto || '').toLowerCase() === 'shadowsocks'
    && String(method || '').toLowerCase().startsWith('2022-blake3-');
}

function supportsMultiUser(inb) {
  const proto = String(inb?.type || '').toLowerCase();
  return proto !== 'shadowsocks' || isSs2022Eih(proto, inb?.method);
}

function openNodeUserModal(ctx) {
  activeUserModalCtx = ctx;
  const isVless = ctx.proto === 'vless';
  const isSS = ctx.proto === 'shadowsocks';
  const isEih = isSs2022Eih(ctx.proto, ctx.method);
  const isEdit = Boolean(ctx.origName || ctx.vpsUuid);

  $('nodeUserModalTitle').textContent = isEdit
    ? `编辑用户「${ctx.origName || ctx.username}」`
    : `新增用户 · ${ctx.nodeName} [${ctx.tag}]`;
  $('nodeUserModalSub').textContent = isEih
    ? `节点：${ctx.nodeName} · SS-2022 EIH 单端口多用户 :${ctx.port}（导出时自动拼装 ServerPSK:UserPSK，自动同步分人统计）`
    : `节点：${ctx.nodeName} · 协议：${ctx.proto.toUpperCase()} :${ctx.port}（修改后自动备份并平滑重启）`;
  $('nodeUserNameWrap').classList.toggle('hidden', isSS && !isEih);
  $('nodeUserNameInput').value = ctx.username || '';
  $('nodeUserPassInput').value = ctx.password || '';
  $('nodeUserPassLabel').textContent = isVless
    ? 'UUID（留空保留原值或自动生成 UUIDv4）'
    : isEih
      ? '用户独立 PSK（16 字节 Base64，留空保留原值或自动生成；导出自动拼接服务端主密钥）'
      : isSS
        ? 'Shadowsocks 密钥（留空自动生成）'
        : '访问密码（留空保留原值或自动生成 24 位强密码）';

  openModal('nodeUserModal');
  if (!isSS || isEih) $('nodeUserNameInput').focus();
}

// 只有某一端的全部节点均成功读取，才可判断该端确实缺少成员凭证。
export function getCredentialGaps(nodes) {
  const endpoints = new Map();
  const gaps = new Map();
  for (const role of ['front', 'landing']) {
    const machines = nodes.filter((node) => node.nodeRole === 'vps' && node.topologyRole === role && node.installed !== false);
    if (!machines.length) return gaps;
    const names = new Set();
    for (const machine of machines.filter((node) => node.ok)) {
      for (const inbound of machine.inbounds || []) {
        for (const user of inbound.usersDetail || []) names.add(user.name || user.username || inbound.tag);
      }
    }
    endpoints.set(role, { names, complete: machines.every((node) => node.ok) });
  }
  for (const [role, other, label] of [['front', 'landing', '缺落地凭证'], ['landing', 'front', '缺前置凭证']]) {
    const opposite = endpoints.get(other);
    if (!opposite.complete) continue;
    for (const name of endpoints.get(role).names) if (!opposite.names.has(name)) gaps.set(name, label);
  }
  return gaps;
}

function renderMatrixView(appState) {
  const nodes = appState.allNodesUsers || [];
  const gaps = getCredentialGaps(nodes);
  const kw = $('matrixUserSearch').value.trim().toLowerCase();
  const nodeFilter = $('matrixNodeFilter').value;

  const sel = $('matrixNodeFilter');
  const prevVal = sel.value;
  sel.innerHTML = '<option value="">全部节点 (VPS + NAT)</option>' + nodes.map((n) => (
    `<option value="${esc(n.nodeId)}">${countryFlag(n.region)} ${esc(n.name)} (${nodeRoleMeta(n).label})</option>`
  )).join('');
  if (nodes.some((n) => n.nodeId === prevVal)) sel.value = prevVal;

  let totalUsers = 0;
  let visibleNodes = 0;

  const cardsHtml = nodes
    .filter((n) => !nodeFilter || n.nodeId === nodeFilter)
    .map((n) => {
      const flag = countryFlag(n.region);
      if (!n.ok) {
        visibleNodes += 1;
        return `
          <div class="card mb-md">
            <div class="card-head">
              <div class="row-inline">
                <strong class="user-name-lg">${flag} ${esc(n.name)}</strong>
                <span class="pill ${nodeRoleMeta(n).color}">${nodeRoleMeta(n).label}</span>
              </div>
              <span class="pill orange">未就绪</span>
            </div>
            <div class="notice-box">${esc(n.error || '无法读取该节点配置')}</div>
          </div>
        `;
      }

      const managedNode = getManagedNode(appState.localConfig, n.nodeId);
      if (n.installed === false || isMonitorOnlyNode(managedNode)) {
        if (kw) return '';
        visibleNodes += 1;
        return `
          <div class="card mb-md">
            <div class="card-head">
              <div class="row-inline">
                <strong class="user-name-lg">${flag} ${esc(n.name)}</strong>
                <span class="pill ${nodeRoleMeta(n).color}">${nodeRoleMeta(n).label}</span>
                <span class="pill teal">🛡️ 纯监控 / 隧道出口</span>
                <span class="pill gray mono">${esc(n.host || '--')}</span>
              </div>
              <button class="btn sm" data-action="mx-goto-node" data-node="${esc(n.nodeId)}">🧩 查看状态</button>
            </div>
            <div class="sub-note">该节点未安装代理内核（例如 WireGuard 全隧道家宽出口），成员凭证与连接门禁统一由前置线路机托管。</div>
          </div>
        `;
      }

      const rows = [];
      for (const inb of n.inbounds || []) {
        const proto = String(inb.type || '').toLowerCase();
        const details = Array.isArray(inb.usersDetail) ? inb.usersDetail : [];
        for (const u of details) {
          const uname = u.name || u.username || inb.tag;
          const cred = proto === 'vless' ? (u.uuid || '') : (u.password || inb.password || '');
          const searchStr = `${n.name} ${inb.tag} ${proto} ${inb.listenPort} ${uname}`.toLowerCase();
          if (kw && !searchStr.includes(kw)) continue;
          totalUsers += 1;
          rows.push({ inb, proto, u, uname, cred });
        }
      }

      if (kw && !rows.length) return '';
      visibleNodes += 1;
      const firstInb = (n.inbounds || [])[0];

      return `
        <div class="card mb-md">
          <div class="card-head">
            <div>
              <div class="row-inline">
                <strong class="user-name-lg">${flag} ${esc(n.name)}</strong>
                <span class="pill ${nodeRoleMeta(n).color}">${nodeRoleMeta(n).label}</span>
                <span class="pill gray mono">${esc(n.host || '--')}</span>
              </div>
              <div class="sub-note mt-xs">共 ${(n.inbounds || []).length} 个入站 · 匹配 ${rows.length} 条使用用户</div>
            </div>
            <div class="toolbar">
              ${firstInb && supportsMultiUser(firstInb)
                ? `<button class="btn sm primary" data-action="mx-add" data-node="${esc(n.nodeId)}" data-tag="${esc(firstInb.tag)}">＋ 加用户</button>`
                : ''}
              <button class="btn sm" data-action="mx-goto-node" data-node="${esc(n.nodeId)}">🧩 节点协议</button>
            </div>
          </div>

          <div class="ios-list">
            ${rows.map((r) => `
              <div class="matrix-user-row">
                <div>
                  <div class="row-inline">
                    <strong>${esc(r.uname)}</strong>
                    ${gaps.has(r.uname) ? `<span class="pill orange xs">⚠️ ${gaps.get(r.uname)}</span>` : ''}
                    <span class="pill blue xs">${esc(r.proto.toUpperCase())} :${esc(r.inb.listenPort)}</span>
                    <span class="pill gray xs mono">${esc(r.inb.tag)}</span>
                  </div>
                  <div class="matrix-cred-line mono">凭证：${esc(r.cred ? `${r.cred.slice(0, 12)}••••` : '(无密码)')}</div>
                </div>
                <div class="toolbar">
                  <button class="btn sm" data-action="mx-edit" data-node="${esc(n.nodeId)}" data-tag="${esc(r.inb.tag)}" data-user="${esc(r.uname)}">✏️ 改名/密码</button>
                  <button class="btn sm" data-action="mx-copy-link" data-node="${esc(n.nodeId)}" data-tag="${esc(r.inb.tag)}" data-user="${esc(r.uname)}">📋 链接</button>
                  <button class="btn sm" data-action="mx-qr" data-node="${esc(n.nodeId)}" data-tag="${esc(r.inb.tag)}" data-user="${esc(r.uname)}">📱 二维码</button>
                  <button class="btn sm" data-action="mx-copy-yaml" data-node="${esc(n.nodeId)}" data-tag="${esc(r.inb.tag)}" data-user="${esc(r.uname)}">📋 YAML</button>
                  <button class="btn sm primary" data-action="mx-export" data-node="${esc(n.nodeId)}" data-tag="${esc(r.inb.tag)}" data-user="${esc(r.uname)}">📦 生成配置</button>
                  ${supportsMultiUser(r.inb) && (r.inb.usersDetail || []).length > 1
                    ? `<button class="btn sm danger" data-action="mx-del" data-node="${esc(n.nodeId)}" data-tag="${esc(r.inb.tag)}" data-user="${esc(r.uname)}">移除</button>`
                    : ''}
                </div>
              </div>
            `).join('') || '<div class="ios-row"><span class="sub-note">该节点暂无匹配用户</span></div>'}
          </div>
        </div>
      `;
    })
    .filter(Boolean)
    .join('');

  $('allNodesUsersGrid').innerHTML = cardsHtml || `
    <div class="card empty-state-box">
      <div class="empty-state-icon">👥</div>
      <div class="sub-note">暂无已配置的节点或匹配用户。请先在「本机与节点配置」绑定主 VPS，或在「续费与多账号」中添加 NAT 实例。</div>
    </div>
  `;
  $('matrixSummaryText').textContent = `已汇总 ${visibleNodes} 台节点 · 共 ${totalUsers} 条用户归属记录`;
  $('navUserBadge').textContent = String(totalUsers);
}

async function loadMatrixUsers(appState) {
  const seq = appState.usersLoadSeq;
  const revision = appState.navSeq;
  $('matrixSummaryText').textContent = '正在并发拉取全部纳管节点的用户清单...';
  try {
    const res = await invokeCmd('get_all_nodes_users');
    if (seq !== appState.usersLoadSeq || revision !== appState.navSeq) return;
    appState.allNodesUsers = res.nodes || [];
    renderMatrixView(appState);
  } catch (err) {
    $('matrixSummaryText').textContent = `拉取失败：${err.message}`;
    showToast(err.message, true);
  }
}

async function loadCurrentNatUsers(appState, node) {
  const loadSeq = appState.usersLoadSeq;
  const unifiedVps = isUnifiedVpsNode(appState.localConfig, node.id, appState.vpsNoPythonIds);
  const flag = countryFlag(node.region);
  const pane = $('natUsersPane');
  if (!node.sshPort || !node.publicIp) {
    pane.innerHTML = `
      <div class="card empty-state-box">
        <div class="empty-state-icon">👥</div>
        <h3 class="card-title-lg mb-sm">${flag} ${esc(node.name)} · 用户与凭证管理</h3>
        <p class="sub-note empty-state-desc">
          该 NAT 节点尚未配置公网 SSH 映射端口。填入 SSH 端口后即可在面板内直接查看、增删和修改该机所有使用用户与密码。
        </p>
        <div class="toolbar toolbar-center">
          <button class="btn primary" data-action="users-nat-web">🖥️ 打开官方 Web 终端</button>
          <button class="btn" data-action="users-goto-vps">🖥️ 切回主 VPS</button>
        </div>
      </div>
    `;
    return;
  }

  pane.innerHTML = `<div class="card"><div class="sub-note">正在读取${unifiedVps ? '独立 VPS' : '当前节点'}的用户与凭证清单...</div></div>`;
  try {
    let data;
    if (unifiedVps) {
      try {
        const res = await invokeCmd('get_singbox_config', { nodeId: node.id });
        data = res.data || res;
      } catch (err) {
        if (err.code === 'NO_PYTHON3' || String(err.message).includes('NO_PYTHON3')) {
          appState.vpsNoPythonIds ??= new Set();
          appState.vpsNoPythonIds.add(node.id);
          data = await invokeCmd('get_nat_alpine_config', { nodeId: node.id });
        } else {
          throw err;
        }
      }
    } else {
      data = await invokeCmd('get_nat_alpine_config', { nodeId: node.id });
    }
    if (appState.activeNodeId !== node.id || appState.usersLoadSeq !== loadSeq) return;
    if (data?.installed === false || isMonitorOnlyNode(node)) {
      pane.innerHTML = `
        <div class="card empty-state-box">
          <div class="empty-state-icon">🛡️</div>
          <h3 class="card-title-lg mb-sm">${flag} ${esc(node.name)} · 纯系统 / 隧道监控节点</h3>
          <p class="sub-note empty-state-desc">该机器未安装 <code>sing-box</code> 代理内核，成员 UUID 与凭证请切换至前置线路机统一管理。</p>
        </div>
      `;
      return;
    }
    const inbs = data.inbounds || [];
    pane.innerHTML = inbs.map((inb) => {
      const proto = String(inb.type || '').toLowerCase();
      const users = inb.usersDetail || [];
      return `
        <div class="card mb-md">
          <div class="card-head">
            <div>
              <h3 class="card-title-lg">${flag} ${esc(node.name)} · ${esc(inb.tag)} (${esc(proto.toUpperCase())} :${esc(inb.listenPort)})</h3>
              <div class="sub-note">共 ${users.length} 个使用用户 · 支持原地改名、改密码、离线二维码与一键生成客户端配置</div>
            </div>
            ${supportsMultiUser(inb)
              ? `<button class="btn sm primary" data-action="nat-u-add" data-tag="${esc(inb.tag)}" data-proto="${esc(proto)}" data-method="${esc(inb.method || '')}" data-port="${esc(inb.listenPort)}">＋ 新增用户</button>`
              : ''}
          </div>
          <div class="ios-list">
            ${users.map((u) => {
              const uname = u.username || u.name || inb.tag;
              const cred = proto === 'vless' ? (u.uuid || '') : (u.password || inb.password || '');
              const editCred = isSs2022Eih(proto, inb.method) ? (u.userPassword || '') : cred;
              return `
                <div class="matrix-user-row">
                  <div>
                    <div class="row-inline"><strong>${esc(uname)}</strong><span class="pill green xs">启用中</span></div>
                    <div class="matrix-cred-line mono">凭证：${esc(cred)}</div>
                  </div>
                  <div class="toolbar">
                    <button class="btn sm" data-action="nat-u-edit" data-tag="${esc(inb.tag)}" data-proto="${esc(proto)}" data-method="${esc(inb.method || '')}" data-port="${esc(inb.listenPort)}" data-user="${esc(uname)}" data-cred="${esc(editCred)}">✏️ 改名/密码</button>
                    <button class="btn sm" data-action="nat-u-link" data-tag="${esc(inb.tag)}" data-user="${esc(uname)}">📋 链接</button>
                    <button class="btn sm" data-action="nat-u-qr" data-tag="${esc(inb.tag)}" data-user="${esc(uname)}">📱 二维码</button>
                    <button class="btn sm" data-action="nat-u-yaml" data-tag="${esc(inb.tag)}" data-user="${esc(uname)}">📋 YAML</button>
                    <button class="btn sm primary" data-action="nat-u-export" data-tag="${esc(inb.tag)}" data-user="${esc(uname)}">📦 生成配置</button>
                    ${supportsMultiUser(inb) && users.length > 1
                      ? `<button class="btn sm danger" data-action="nat-u-del" data-tag="${esc(inb.tag)}" data-user="${esc(uname)}">移除</button>`
                      : ''}
                  </div>
                </div>
              `;
            }).join('') || '<div class="ios-row"><span class="sub-note">暂无用户</span></div>'}
          </div>
        </div>
      `;
    }).join('') || '<div class="card"><div class="sub-note">当前 NAT 暂无入站节点</div></div>';
    pane.dataset.cfgJson = JSON.stringify({ host: data.host, publicKey: data.publicKey, name: node.name, inbounds: inbs });
  } catch (err) {
    if (appState.activeNodeId !== node.id || appState.usersLoadSeq !== loadSeq) return;
    pane.innerHTML = `<div class="card"><div class="notice-box">读取 NAT 用户失败：${esc(err.message)}</div></div>`;
  }
}

async function loadCurrentVpsUsers(appState) {
  const loadSeq = appState.usersLoadSeq;
  try {
    const [res, aud] = await Promise.all([
      invokeCmd('get_users'),
      invokeCmd('get_audit', { nodeId: MAIN_VPS_NODE_ID }).catch(() => null),
    ]);
    if (appState.activeNodeId !== MAIN_VPS_NODE_ID || appState.usersLoadSeq !== loadSeq) return;
    vpsUsersCache = res;
    const liveMap = aud?.data?.userSummary || {};
    appState.antiChinaEnabled = Boolean(res.antiChinaEnabled);

    const antiBtn = $('toggleAntiChinaBtn');
    antiBtn.textContent = appState.antiChinaEnabled ? '🛡️ 防定位拦截：已开启' : '🛡️ 防定位拦截：未开启';
    antiBtn.className = `btn ${appState.antiChinaEnabled ? 'success' : ''}`;
    $('usersMetaLine').textContent = `监听端口 :${res.listenPort} · SNI ${res.sni} · ShortID ${res.shortId} · 活跃 ${res.activeUsers.length} 人 / 已暂停 ${res.disabledUsers.length} 人`;

    const pseudoInb = {
      type: 'vless',
      tag: 'vless-in',
      listenPort: res.listenPort,
      sni: res.sni,
      shortId: res.shortId,
    };
    const vpsHost = appState.localConfig?.host || '';
    const vpsPbk = appState.localConfig?.realityPublicKey || '';
    const vpsName = appState.localConfig?.name || 'Primary VPS';
    const dialer = resolveSingleNodeDialer(
      getManagedNode(appState.localConfig, MAIN_VPS_NODE_ID),
      appState.localConfig?.dialerProxy || DEFAULT_DIALER_PROXY,
    );

    $('activeUsersGrid').innerHTML = res.activeUsers.map((u, idx) => {
      const lm = liveMap[u.name] || { activeConnections: 0, upload: 0, download: 0, sourceIPs: [] };
      const online = lm.activeConnections > 0;
      const yaml = buildMihomoYaml(pseudoInb, vpsHost, vpsPbk, vpsName, u, dialer);
      return `
        <div class="user-card">
          <div class="flex-between">
            <span class="row-inline user-name-lg">
              <span class="color-dot" style="background:${MEMBER_COLORS[idx % MEMBER_COLORS.length]}"></span>
              ${esc(u.name || '未命名')}
            </span>
            ${online ? `<span class="pill green num">● 在线 ${lm.activeConnections}</span>` : '<span class="pill gray">空闲</span>'}
          </div>
          <div class="uuid-box mono">${esc(u.uuid)}</div>
          <div class="sub-note num">活跃流量 ↑${fmtBytes(lm.upload)} / ↓${fmtBytes(lm.download)} · 来源 IP ${lm.sourceIPs.length} 个</div>
          <div class="toolbar mt-xs">
            <button class="btn sm primary" data-action="copy-vless" data-link="${esc(u.vlessLink)}" data-name="${esc(u.name)}">📋 链接</button>
            <button class="btn sm" data-action="vps-qr" data-link="${esc(u.vlessLink)}" data-name="${esc(u.name)}">📱 二维码</button>
            <button class="btn sm" data-action="copy-yaml" data-yaml="${esc(yaml)}" data-name="${esc(u.name)}">📋 YAML</button>
            <button class="btn sm" data-action="export-vps-u" data-uuid="${esc(u.uuid)}" data-name="${esc(u.name)}">📦 生成配置</button>
            <button class="btn sm" data-action="edit-vps-u" data-uuid="${esc(u.uuid)}" data-name="${esc(u.name)}">✏️ 改名/UUID</button>
            <button class="btn sm" data-action="pause-user" data-uuid="${esc(u.uuid)}" data-name="${esc(u.name)}">暂停</button>
            <button class="btn sm danger" data-action="delete-user" data-uuid="${esc(u.uuid)}" data-name="${esc(u.name)}">删除</button>
          </div>
        </div>
      `;
    }).join('') || '<div class="sub-note">暂无活跃成员</div>';

    $('disabledUsersGrid').innerHTML = res.disabledUsers.map((u) => `
      <div class="user-card paused">
        <div class="flex-between">
          <strong class="user-name-lg">${esc(u.name || '未命名')}</strong>
          <span class="pill orange">已暂停</span>
        </div>
        <div class="uuid-box mono">${esc(u.uuid)}</div>
        <div class="sub-note">暂停于 ${esc(u.disabledAt || '--')}</div>
        <div class="toolbar">
          <button class="btn sm success" data-action="resume-user" data-uuid="${esc(u.uuid)}" data-name="${esc(u.name)}">恢复使用</button>
          <button class="btn sm danger" data-action="delete-user" data-uuid="${esc(u.uuid)}" data-name="${esc(u.name)}">彻底删除</button>
        </div>
      </div>
    `).join('') || '<div class="sub-note">暂无已暂停成员</div>';
  } catch (err) {
    showToast(err.message, true);
  }
}

export async function loadUsers(appState) {
  appState.usersLoadSeq = (appState.usersLoadSeq || 0) + 1;
  const mode = appState.usersViewMode || 'matrix';
  document.querySelectorAll('#usersViewSeg button').forEach((b) => {
    b.classList.toggle('active', b.dataset.uv === mode);
  });

  if (mode === 'matrix') {
    $('allNodesUsersPane').classList.remove('hidden');
    $('vpsUsersPane').classList.add('hidden');
    $('natUsersPane').classList.add('hidden');
    await loadMatrixUsers(appState);
    return;
  }

  $('allNodesUsersPane').classList.add('hidden');
  const isVps = appState.activeNodeId === MAIN_VPS_NODE_ID && Boolean(getManagedNode(appState.localConfig, appState.activeNodeId));
  $('vpsUsersPane').classList.toggle('hidden', !isVps);
  $('natUsersPane').classList.toggle('hidden', isVps);

  if (isVps) {
    await loadCurrentVpsUsers(appState);
  } else {
    const node = getActiveNatNode(appState);
    if (node) await loadCurrentNatUsers(appState, node);
    else $('natUsersPane').innerHTML = '<div class="card empty-state-box">请先添加或选择机器</div>';
  }
}

function findMatrixEntry(appState, nodeId, tag, uname) {
  const node = (appState.allNodesUsers || []).find((n) => n.nodeId === nodeId);
  const inb = (node?.inbounds || []).find((i) => i.tag === tag);
  const user = (inb?.usersDetail || []).find((u) => (u.name || u.username || inb.tag) === uname);
  return { node, inb, user };
}

export function initUsersEvents(appState, { reloadOverview, switchToNode }) {
  document.querySelectorAll('#usersViewSeg button').forEach((btn) => {
    btn.addEventListener('click', () => {
      appState.usersViewMode = btn.dataset.uv;
      loadUsers(appState);
    });
  });

  $('openBatchExportBtn').addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, () => openConfigExporter(appState, null)));
  $('refreshMatrixBtn').addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, () => loadUsers(appState)));
  $('matrixUserSearch').addEventListener('input', () => renderMatrixView(appState));
  $('matrixNodeFilter').addEventListener('change', () => renderMatrixView(appState));

  $('cancelNodeUserBtn').addEventListener('click', () => closeModal('nodeUserModal'));
  $('genNodeUserPassBtn').addEventListener('click', () => {
    if (!activeUserModalCtx) return;
    if (activeUserModalCtx.proto === 'vless') $('nodeUserPassInput').value = randomUuidV4();
    else if (activeUserModalCtx.proto === 'shadowsocks') $('nodeUserPassInput').value = randomSs2022Key();
    else $('nodeUserPassInput').value = randomHex(24);
  });

  $('saveNodeUserBtn').addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    const ctx = activeUserModalCtx;
    if (!ctx) return;
    const username = $('nodeUserNameInput').value.trim();
    const password = $('nodeUserPassInput').value.trim();
    const needName = ctx.proto !== 'shadowsocks' || isSs2022Eih(ctx.proto, ctx.method);
    if (needName && !username) {
      showToast('请输入用户名', true);
      return;
    }
    try {
      if (ctx.vpsUuid) {
        const res = await invokeCmd('edit_vps_user', {
          uuid: ctx.vpsUuid,
          name: username,
          newUuid: password && password !== ctx.vpsUuid ? password : null,
        });
        showToast(res.message);
      } else {
        const res = await invokeCmd('mutate_node_inbound', {
          nodeId: ctx.nodeId,
          payload: {
            op: 'upsert_user',
            tag: ctx.tag,
            origTag: null,
            proto: null,
            port: null,
            sni: null,
            method: null,
            username: username || ctx.tag,
            password: password || null,
            origName: ctx.origName || null,
          },
        });
        showToast(res.message);
      }
      closeModal('nodeUserModal');
      setTimeout(() => { loadUsers(appState); reloadOverview(); }, POST_MUTATION_REFRESH_MS);
    } catch (err) {
      showToast(err.message, true);
    }
  }));

  $('allNodesUsersGrid').addEventListener('click', async (ev) => {
    const btn = ev.target.closest('[data-action]');
    if (!btn) return;
    const { action, node: nodeId, tag, user: uname } = btn.dataset;
    const { node, inb, user } = findMatrixEntry(appState, nodeId, tag, uname);

    if (action === 'mx-goto-node') {
      switchToNode(nodeId, 'singbox');
      return;
    }
    if (action === 'mx-add' && node && inb) {
      openNodeUserModal({
        nodeId,
        nodeName: node.name,
        tag: inb.tag,
        proto: String(inb.type || '').toLowerCase(),
        method: inb.method || '',
        port: inb.listenPort,
        username: '',
        password: '',
        origName: '',
      });
      return;
    }
    if (action === 'mx-edit' && node && inb) {
      const proto = String(inb.type || '').toLowerCase();
      const editPass = proto === 'vless'
        ? (user?.uuid || '')
        : isSs2022Eih(proto, inb.method)
          ? (user?.userPassword || '')
          : (user?.password || inb.password || '');
      openNodeUserModal({
        nodeId,
        nodeName: node.name,
        tag: inb.tag,
        proto,
        method: inb.method || '',
        port: inb.listenPort,
        username: uname,
        password: editPass,
        origName: uname,
      });
      return;
    }
    if (action === 'mx-export' && node && inb) {
      const proto = String(inb.type || '').toLowerCase();
      await openConfigExporter(appState, {
        nodeId,
        inboundTag: inb.tag,
        nodeName: node.name,
        host: node.host || '',
        proto,
        port: inb.listenPort,
        sni: inb.sni || '',
        shortId: inb.shortId || '',
        publicKey: node.publicKey || '',
        method: inb.method || '',
        username: uname,
        ...getExportCredentials(inb, user || {}),
        flow: user?.flow || '',
        dialerProxy: appState.localConfig?.dialerProxy || DEFAULT_DIALER_PROXY,
      });
      return;
    }
    if (action === 'mx-qr' && node && inb) {
      const link = buildStandardNodeLink(inb, node.host || '', node.publicKey || '', node.name, user);
      openQrModal({
        title: `📱 ${node.name} · ${uname} (${String(inb.type || '').toUpperCase()})`,
        link,
      });
      return;
    }
    if ((action === 'mx-copy-link' || action === 'mx-copy-yaml') && node && inb) {
      const protoTag = String(inb.type || '').toUpperCase();
      const dialer = resolveSingleNodeDialer(
        getManagedNode(appState.localConfig, nodeId) || node,
        appState.localConfig?.dialerProxy || DEFAULT_DIALER_PROXY,
      );
      const text = action === 'mx-copy-link'
        ? buildStandardNodeLink(inb, node.host || '', node.publicKey || '', node.name, user)
        : buildMihomoYaml(inb, node.host || '', node.publicKey || '', node.name, user, dialer);
      try {
        await copyToClipboard(text);
        showToast(action === 'mx-copy-link'
          ? `已按 ${protoTag} 协议复制「${node.name}-${uname}」分享链接`
          : `已按 ${protoTag} 协议复制「${node.name}-${uname}」${dialer ? '链式' : '直连'} Mihomo YAML`);
      } catch (err) {
        showToast(err.message, true);
      }
      return;
    }
    if (action === 'mx-del' && node && inb) {
      const ok = await confirmDialog({
        title: `移除用户「${uname}」`,
        message: `确认从 ${node.name} [${tag}] 移除用户「${uname}」？将自动备份配置并重启服务。`,
        confirmText: '确认移除',
        danger: true,
      });
      if (!ok) return;
      await withButtonLoading(btn, async () => {
        try {
          const res = await invokeCmd('mutate_node_inbound', {
            nodeId,
            payload: { op: 'delete_user', tag, username: uname, origTag: null, proto: null, port: null, sni: null, method: null, password: null, origName: null },
          });
          showToast(res.message);
          setTimeout(() => loadUsers(appState), POST_MUTATION_REFRESH_MS);
        } catch (err) {
          showToast(err.message, true);
        }
      });
    }
  });

  $('natUsersPane').addEventListener('click', async (ev) => {
    const btn = ev.target.closest('[data-action]');
    if (!btn) return;
    const act = btn.dataset.action;
    if (act === 'users-goto-vps') {
      switchToNode(MAIN_VPS_NODE_ID, 'users');
      return;
    }
    const node = getActiveNatNode(appState);
    if (!node) return;

    if (act === 'users-nat-web') {
      if (!node.portalUrl) return showToast('请先在节点配置中填写官方控制台 URL', true);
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
      return;
    }
    if (act === 'nat-u-add') {
      openNodeUserModal({
        nodeId: node.id,
        nodeName: node.name,
        tag: btn.dataset.tag,
        proto: btn.dataset.proto,
        method: btn.dataset.method || '',
        port: Number(btn.dataset.port),
        username: '',
        password: '',
        origName: '',
      });
      return;
    }
    if (act === 'nat-u-edit') {
      openNodeUserModal({
        nodeId: node.id,
        nodeName: node.name,
        tag: btn.dataset.tag,
        proto: btn.dataset.proto,
        method: btn.dataset.method || '',
        port: Number(btn.dataset.port),
        username: btn.dataset.user,
        password: btn.dataset.cred,
        origName: btn.dataset.user,
      });
      return;
    }
    if (act === 'nat-u-export') {
      const snap = JSON.parse($('natUsersPane').dataset.cfgJson || '{}');
      const inb = (snap.inbounds || []).find((i) => i.tag === btn.dataset.tag);
      const u = (inb?.usersDetail || []).find((x) => (x.username || x.name || inb.tag) === btn.dataset.user);
      if (!inb) return;
      const proto = String(inb.type || '').toLowerCase();
      await openConfigExporter(appState, {
        nodeId: node.id,
        inboundTag: inb.tag,
        nodeName: snap.name || node.name,
        host: snap.host || '',
        proto,
        port: inb.listenPort,
        sni: inb.sni || '',
        shortId: inb.shortId || '',
        publicKey: snap.publicKey || '',
        method: inb.method || '',
        username: btn.dataset.user,
        ...getExportCredentials(inb, u || {}),
        flow: u?.flow || '',
        dialerProxy: appState.localConfig?.dialerProxy || DEFAULT_DIALER_PROXY,
      });
      return;
    }
    if (act === 'nat-u-qr') {
      const snap = JSON.parse($('natUsersPane').dataset.cfgJson || '{}');
      const inb = (snap.inbounds || []).find((i) => i.tag === btn.dataset.tag);
      const u = (inb?.usersDetail || []).find((x) => (x.username || x.name || inb.tag) === btn.dataset.user);
      if (!inb) return;
      const link = buildStandardNodeLink(inb, snap.host || '', snap.publicKey || '', snap.name || node.name, u);
      openQrModal({
        title: `📱 ${snap.name || node.name} · ${btn.dataset.user} (${String(inb.type || '').toUpperCase()})`,
        link,
      });
      return;
    }
    if (act === 'nat-u-link' || act === 'nat-u-yaml') {
      const snap = JSON.parse($('natUsersPane').dataset.cfgJson || '{}');
      const inb = (snap.inbounds || []).find((i) => i.tag === btn.dataset.tag);
      const u = (inb?.usersDetail || []).find((x) => (x.username || x.name || inb.tag) === btn.dataset.user);
      if (!inb) return;
      const dialer = resolveSingleNodeDialer(node, appState.localConfig?.dialerProxy || DEFAULT_DIALER_PROXY);
      const text = act === 'nat-u-link'
        ? buildStandardNodeLink(inb, snap.host || '', snap.publicKey || '', snap.name || node.name, u)
        : buildMihomoYaml(inb, snap.host || '', snap.publicKey || '', snap.name || node.name, u, dialer);
      try {
        await copyToClipboard(text);
        showToast(act === 'nat-u-link' ? '已复制标准节点链接' : `已复制${dialer ? '链式' : '直连'} Mihomo / Clash YAML`);
      } catch (err) {
        showToast(err.message, true);
      }
      return;
    }
    if (act === 'nat-u-del') {
      const { tag, user: uname } = btn.dataset;
      const ok = await confirmDialog({
        title: `移除用户「${uname}」`,
        message: `确认从 ${node.name} [${tag}] 移除用户「${uname}」？`,
        confirmText: '确认移除',
        danger: true,
      });
      if (!ok) return;
      await withButtonLoading(btn, async () => {
        try {
          const res = await invokeCmd('mutate_node_inbound', {
            nodeId: node.id,
            payload: { op: 'delete_user', tag, username: uname, origTag: null, proto: null, port: null, sni: null, method: null, password: null, origName: null },
          });
          showToast(res.message);
          setTimeout(() => loadUsers(appState), POST_MUTATION_REFRESH_MS);
        } catch (err) {
          showToast(err.message, true);
        }
      });
    }
  });

  $('openAddUserBtn').addEventListener('click', () => {
    $('newUserName').value = '';
    $('newUserUuid').value = '';
    openModal('addUserModal');
    $('newUserName').focus();
  });

  $('cancelAddUser').addEventListener('click', () => closeModal('addUserModal'));

  $('confirmAddUser').addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    if (appState.activeNodeId !== MAIN_VPS_NODE_ID) return showToast('请切回主 VPS 后再操作', true);
    const name = $('newUserName').value.trim();
    const uuid = $('newUserUuid').value.trim();
    if (!name) {
      showToast('请输入成员昵称', true);
      return;
    }
    try {
      const res = await invokeCmd('add_user', { name, uuid: uuid || null });
      closeModal('addUserModal');
      showToast(res.message);
      setTimeout(() => { loadUsers(appState); reloadOverview(); }, POST_MUTATION_REFRESH_MS);
    } catch (err) {
      showToast(err.message, true);
    }
  }));

  $('toggleAntiChinaBtn').addEventListener('click', (ev) => withButtonLoading(ev.currentTarget, async () => {
    if (appState.activeNodeId !== MAIN_VPS_NODE_ID) return showToast('请切回主 VPS 后再操作', true);
    try {
      const res = await invokeCmd('toggle_antichina', { enable: !appState.antiChinaEnabled });
      showToast(res.message);
      setTimeout(() => { loadUsers(appState); reloadOverview(); }, POST_MUTATION_REFRESH_MS);
    } catch (err) {
      showToast(err.message, true);
    }
  }));

  async function handleCardClick(ev) {
    if (appState.activeNodeId !== MAIN_VPS_NODE_ID) return;
    const btn = ev.target.closest('[data-action]');
    if (!btn) return;
    const { action, uuid, name, link, yaml } = btn.dataset;

    if (action === 'copy-vless') {
      try {
        await copyToClipboard(link);
        showToast(`已复制「${name}」标准节点分享链接`);
      } catch (err) {
        showToast(err.message, true);
      }
      return;
    }

    if (action === 'vps-qr') {
      openQrModal({
        title: `📱 ${appState.localConfig?.name || '主 VPS'} · ${name} (VLESS)`,
        link,
      });
      return;
    }

    if (action === 'copy-yaml') {
      try {
        await copyToClipboard(yaml);
        showToast(`已复制「${name}」Mihomo / Clash YAML`);
      } catch (err) {
        showToast(err.message, true);
      }
      return;
    }

    if (action === 'export-vps-u') {
      await openConfigExporter(appState, {
        nodeId: MAIN_VPS_NODE_ID,
        nodeName: appState.localConfig?.name || 'Primary VPS',
        host: appState.localConfig?.host || '',
        proto: 'vless',
        port: vpsUsersCache?.listenPort || 8443,
        sni: vpsUsersCache?.sni || '',
        shortId: vpsUsersCache?.shortId || '',
        publicKey: appState.localConfig?.realityPublicKey || '',
        username: name,
        credential: uuid,
        flow: vpsUsersCache?.activeUsers?.find((user) => user.uuid === uuid)?.flow || '',
        dialerProxy: appState.localConfig?.dialerProxy || DEFAULT_DIALER_PROXY,
      });
      return;
    }

    if (action === 'edit-vps-u') {
      openNodeUserModal({
        vpsUuid: uuid,
        nodeId: MAIN_VPS_NODE_ID,
        nodeName: appState.localConfig?.name || '主 VPS',
        tag: 'vless-in',
        proto: 'vless',
        port: vpsUsersCache?.listenPort || 8443,
        username: name,
        password: uuid,
        origName: name,
      });
      return;
    }

    if (action === 'pause-user' || action === 'resume-user') {
      const enable = action === 'resume-user';
      const ok = await confirmDialog({
        title: enable ? `恢复成员「${name}」` : `暂停成员「${name}」`,
        message: enable
          ? '确认恢复该成员的 UUID 接入权限？恢复后约 1 秒生效。'
          : '确认暂停该成员？停用后立即断开并拒绝新连接，不影响其他成员。',
        confirmText: enable ? '确认恢复' : '确认暂停',
        danger: !enable,
      });
      if (!ok) return;
      await withButtonLoading(btn, async () => {
        try {
          const res = await invokeCmd('toggle_user', { uuid, enable });
          showToast(res.message);
          setTimeout(() => { loadUsers(appState); reloadOverview(); }, POST_MUTATION_REFRESH_MS);
        } catch (err) {
          showToast(err.message, true);
        }
      });
      return;
    }

    if (action === 'delete-user') {
      const ok = await confirmDialog({
        title: `彻底删除成员「${name}」`,
        message: '此操作会永久移除该成员 UUID 且无法自动找回，确认继续？',
        confirmText: '彻底删除',
        danger: true,
      });
      if (!ok) return;
      await withButtonLoading(btn, async () => {
        try {
          const res = await invokeCmd('delete_user', { uuid });
          showToast(res.message);
          setTimeout(() => { loadUsers(appState); reloadOverview(); }, POST_MUTATION_REFRESH_MS);
        } catch (err) {
          showToast(err.message, true);
        }
      });
    }
  }

  $('activeUsersGrid').addEventListener('click', handleCardClick);
  $('disabledUsersGrid').addEventListener('click', handleCardClick);
}
