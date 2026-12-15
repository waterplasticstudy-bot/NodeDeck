/** 新手搭建闭环。仅保存内存草稿，所有网页操作复用系统浏览器入口。 */
import {
  DEFAULT_SNI, EXTERNAL_GUIDE_LINKS,
  PROTOCOL_TLS_REQUIREMENTS, SETUP_WIZARD_DEFAULTS as DEFAULTS, SETUP_WIZARD_MODES,
} from '../constants/ui-constants.js';
import { copyToClipboard, invokeCmd, isDemoMode, openExternal, withButtonLoading } from '../utils/bridge.js';
import { buildStandardNodeLink, esc, getExportCredentials, randomHex, randomSs2022Key, randomUuidV4 } from '../utils/format.js';
import { normalizeNodePool } from '../utils/node-pool.js';
import { openConfigExporter } from './config-exporter.js';
import { closeModal, confirmDialog, openModal } from './modal.js';
import { openQrModal } from './qr-modal.js';
import { showToast } from './toast.js';

const $ = (id) => document.getElementById(id);
let session = null;
let initialized = false;

function freshEndpoint(nodeId = '') {
  return {
    nodeId, proto: DEFAULTS.protocol, port: DEFAULTS.servicePort,
    tag: `setup-${randomUuidV4().slice(0, 8)}`, domain: '', certMode: DEFAULTS.certMode,
    email: '', provider: 'letsencrypt', certificatePath: '', keyPath: '',
    certificatePem: '', keyPem: '', wsPath: DEFAULTS.wsPath, wsHost: '',
    sni: isDemoMode() ? 'example.com' : DEFAULT_SNI, upgrade: false, skipUfw: false, preflight: null, dns: null,
    installed: false, created: false, error: '', result: null, connection: null,
  };
}

function endpoints() {
  return session.endpoints.slice(0, SETUP_WIZARD_MODES[session.mode].roles.length);
}

function machine(endpoint) {
  return normalizeNodePool(session.appState.localConfig).find((node) => node.id === endpoint.nodeId);
}

function needsDomain(endpoint) {
  return PROTOCOL_TLS_REQUIREMENTS[endpoint.proto].category !== 'no_domain';
}

function field(index, key, label, value, attributes = '') {
  return `<div class="field"><label for="setup-${index}-${key}">${esc(label)}</label><input class="input" id="setup-${index}-${key}" data-endpoint="${index}" data-field="${key}" value="${esc(value ?? '')}" ${attributes}></div>`;
}

function select(index, key, label, value, options) {
  return `<div class="field"><label for="setup-${index}-${key}">${esc(label)}</label><select id="setup-${index}-${key}" data-endpoint="${index}" data-field="${key}">${options.map(([id, name]) => `<option value="${esc(id)}"${id === value ? ' selected' : ''}>${esc(name)}</option>`).join('')}</select></div>`;
}

function action(label, name, index, extra = '') {
  return `<button type="button" class="btn sm" data-setup-action="${name}" data-endpoint="${index}" ${extra}>${esc(label)}</button>`;
}

function links(group) {
  return `<div class="toolbar">${EXTERNAL_GUIDE_LINKS[group].map((link, index) => `<button type="button" class="btn sm" data-setup-action="external" data-link-group="${group}" data-link-index="${index}">${esc(link.label)} ↗</button>`).join('')}</div>`;
}

function renderPreflight(endpoint) {
  const report = endpoint.preflight;
  if (!report) return '<p class="sub-note">先配置 SSH 免密，再运行只读体检。</p>';
  return `<div class="notice-box"><strong>${esc(report.distro || report.os)} · ${esc(report.arch)} · ${esc(report.init)}</strong>
    <p>sing-box ${esc(report.singboxVersion || '尚未安装')} · AnyTLS ${report.supportsAnytls ? '可用' : `需要 ${DEFAULTS.minAnytlsVersion}+`}</p>
    <p>SSH ${esc((report.sshPorts || []).join('、') || '未确认')} · UFW ${esc(report.ufwStatus || '未安装')} · WireGuard ${report.wgInstalled && report.wireguardKernel ? '可用' : '未就绪'}</p>
    ${(report.listeners || []).length ? `<details><summary>80 / 443 当前监听占用</summary><pre class="setup-output">${esc(report.listeners.join('\n'))}</pre></details>` : '<p>体检未发现 80 / 443 监听占用。</p>'}</div>`;
}

function renderMachine(endpoint, index) {
  const choices = normalizeNodePool(session.appState.localConfig)
    .filter((node) => node.nodeRole === 'vps' && node.host && node.sshPort > 0)
    .map((node) => [node.id, `${node.name} · ${node.host}`]);
  return `${select(index, 'nodeId', '选择已纳管 VPS', endpoint.nodeId, [['', '请选择或新增 VPS'], ...choices])}
    <div class="toolbar">${action('新增 VPS', 'new-machine', index)}${action('编辑机器', 'edit-machine', index, endpoint.nodeId ? '' : 'disabled')}
    ${action('SSH 免密', 'ssh', index, endpoint.nodeId ? '' : 'disabled')}${action('一键体检', 'preflight', index, endpoint.nodeId ? '' : 'disabled')}</div>${renderPreflight(endpoint)}`;
}

function renderProtocol(endpoint, index) {
  const domain = needsDomain(endpoint);
  const noDomain = Object.entries(PROTOCOL_TLS_REQUIREMENTS).filter(([, meta]) => meta.category === 'no_domain');
  const withDomain = Object.entries(PROTOCOL_TLS_REQUIREMENTS).filter(([, meta]) => meta.category !== 'no_domain');
  const groups = [['无域名', noDomain], ['有域名 TLS', withDomain]];
  return `<div class="field"><label for="setup-${index}-proto">协议</label><select id="setup-${index}-proto" data-endpoint="${index}" data-field="proto">${groups.map(([label, entries]) => `<optgroup label="${label}">${entries.map(([id, meta]) => `<option value="${id}"${id === endpoint.proto ? ' selected' : ''}>${esc(meta.label)}</option>`).join('')}</optgroup>`).join('')}</select></div>
    <div class="form-grid">${field(index, 'port', '服务端口', endpoint.port, 'type="number" min="1" max="65535"')}${field(index, 'tag', '入站标识', endpoint.tag, 'maxlength="32" pattern="[a-zA-Z0-9_-]{2,32}"')}</div>
    ${endpoint.proto === 'vless' ? field(index, 'sni', 'Reality 握手域名', endpoint.sni) : ''}
    ${domain ? select(index, 'certMode', 'TLS 证书模式', endpoint.certMode, [['acme_native', '自动申请 ACME'], ['existing_files', '远端已有证书文件'], ['origin_pem', '粘贴 Origin PEM']]) : ''}
    ${domain && endpoint.certMode === 'acme_native' ? `<div class="form-grid">${field(index, 'email', 'ACME 联系邮箱', endpoint.email, 'type="email" autocomplete="email"')}${select(index, 'provider', '证书签发机构', endpoint.provider, [['letsencrypt', "Let's Encrypt"], ['zerossl', 'ZeroSSL']])}</div><p class="sub-note">HTTP 验证需要公网 80/TCP 到达本机，证书续期也需保持可达。</p>` : ''}
    ${domain && endpoint.certMode === 'existing_files' ? `<div class="form-grid">${field(index, 'certificatePath', '远端证书路径', endpoint.certificatePath, `placeholder="${DEFAULTS.certDirectory}/example.com.crt"`)}${field(index, 'keyPath', '远端私钥路径', endpoint.keyPath, `placeholder="${DEFAULTS.certDirectory}/example.com.key"`)}</div>` : ''}
    ${domain && endpoint.certMode === 'origin_pem' ? `<div class="notice-box">Origin 证书仅适合受信任它的客户端或 Cloudflare CDN。公网客户端通常不信任 Cloudflare Origin CA，请先在客户端配置对应 CA。</div><div class="form-grid"><div class="field"><label for="setup-${index}-certificatePem">证书 PEM</label><textarea id="setup-${index}-certificatePem" data-endpoint="${index}" data-field="certificatePem" rows="5" autocomplete="off" spellcheck="false">${esc(endpoint.certificatePem)}</textarea></div><div class="field"><label for="setup-${index}-keyPem">私钥 PEM</label><textarea id="setup-${index}-keyPem" data-endpoint="${index}" data-field="keyPem" rows="5" autocomplete="off" spellcheck="false">${esc(endpoint.keyPem)}</textarea></div></div><p class="sub-note">PEM 仅保留在本次向导内存中，经 SSH 标准输入发送。关闭向导会清除。</p>` : ''}
    ${endpoint.proto === 'vmess' ? `<div class="form-grid">${field(index, 'wsPath', 'WebSocket 路径', endpoint.wsPath)}${field(index, 'wsHost', 'WebSocket Host（留空使用域名）', endpoint.wsHost)}</div>` : ''}
    <label class="setup-check"><input type="checkbox" data-endpoint="${index}" data-field="upgrade"${endpoint.upgrade ? ' checked' : ''}>升级已满足要求的 sing-box</label>`;
}

function renderDns(endpoint, index) {
  const domain = needsDomain(endpoint);
  const node = machine(endpoint);
  const meta = PROTOCOL_TLS_REQUIREMENTS[endpoint.proto];
  const report = endpoint.dns;
  return `${domain ? field(index, 'domain', '服务域名', endpoint.domain, 'placeholder="example.com" autocomplete="off"') : '<div class="notice-box">本协议直接使用 VPS 地址，无需配置服务域名。</div>'}
    <p class="sub-note">${meta.category === 'gray_cloud' ? 'DNS 必须使用“仅 DNS / 灰云”，代理记录会阻断此协议。' : meta.category === 'cdn' ? 'VMess-WS 可使用橙云 CDN，须使用 CDN 支持的 HTTPS 端口，建议 443。' : 'Reality 使用握手域名，SS-2022 使用 VPS 地址。'}</p>
    <pre class="setup-output">${esc(domain ? `${node?.host?.includes(':') ? 'AAAA' : 'A'}  ${endpoint.domain || 'example.com'}  →  ${node?.host || ''}\n` : '')}${esc(portList(endpoint))}</pre>
    <div class="toolbar">${action('复制 DNS 记录', 'copy-dns', index, domain ? '' : 'disabled')}${action('复制端口清单', 'copy-ports', index)}${action('检测 DNS 与端口', 'dns', index)}</div>
    <label class="setup-check"><input type="checkbox" data-endpoint="${index}" data-field="skipUfw"${endpoint.skipUfw ? ' checked' : ''}>由我手动配置防火墙，跳过自动 UFW 放行</label>
    <p class="sub-note">自动放行前会先确认并保护当前 SSH 端口。云安全组需要在云商控制台单独放行。TCP 握手只反映检测时的 TCP 可达性，UDP 协议需要客户端实连。</p>
    ${renderPreflight(endpoint)}
    ${report ? `<div class="notice-box ${report.matches ? 'setup-success' : 'setup-warning'}"><strong>${domain ? (report.matches ? 'DNS 已匹配目标 IP' : 'DNS 尚未匹配目标 IP') : '端口检测结果'}</strong><p>${esc((report.ips || []).join('、') || '未解析到地址')}</p>${report.warning ? `<p class="setup-warning">${esc(report.warning)}</p>` : ''}<ul>${(report.ports || []).map((port) => `<li>${port.port}/TCP · ${port.reachable ? `可达 ${port.latencyMs ?? ''} ms` : '未连通'}${port.port === Number(endpoint.port) && !endpoint.created ? '（创建服务前可能尚未监听）' : ''}</li>`).join('')}</ul></div>` : ''}`;
}

function portList(endpoint) {
  const transport = PROTOCOL_TLS_REQUIREMENTS[endpoint.proto].transport;
  const lines = [`服务  ${endpoint.port}/${transport === 'tcp_udp' ? 'TCP + UDP' : transport.toUpperCase()}`];
  if (needsDomain(endpoint) && endpoint.certMode === 'acme_native') lines.push('ACME 验证及续期  80/TCP、443/TCP');
  lines.push(`保护 SSH  ${(endpoint.preflight?.sshPorts || []).join('、') || '体检尚未确认'}/TCP`);
  return lines.join('\n');
}

function renderExecution(endpoint, index) {
  return `<div class="notice-box"><p>${esc(PROTOCOL_TLS_REQUIREMENTS[endpoint.proto].label)} · ${endpoint.port} · ${esc(endpoint.tag)}</p>
    <p>${esc(needsDomain(endpoint) ? `${endpoint.domain} · ${endpoint.certMode}` : '无服务域名')} · ${endpoint.skipUfw ? '手动防火墙' : '保护 SSH 后自动放行 UFW'}</p>
    <p>官方来源安装${endpoint.upgrade ? ' / 升级' : '（满足版本则跳过）'} → 备份 → 校验 → 原子替换 → 重载，失败回滚</p>
    <p>完成后将本机服务端口登记为 ${endpoint.port}，供后续连通诊断使用。</p></div>
    <div class="toolbar">${action(endpoint.installed ? '装核完成' : '仅执行装核 / 重试', 'install', index, endpoint.installed ? 'disabled' : '')}${action(endpoint.created ? '入站已创建' : '仅创建入站 / 重试', 'create', index, !endpoint.installed || endpoint.created ? 'disabled' : '')}</div>
    <p role="status" class="${endpoint.error ? 'setup-warning' : 'sub-note'}">${esc(endpoint.progress || endpoint.error || (endpoint.created ? '本端已完成，可测试连接。' : endpoint.installed ? endpoint.installMessage : '等待确认执行。'))}</p>`;
}

function renderConnection(endpoint, index) {
  const result = endpoint.connection;
  return `<p>${esc(PROTOCOL_TLS_REQUIREMENTS[endpoint.proto].label)} · ${esc(machine(endpoint)?.host || '')} · ${endpoint.port}</p>
    <div class="toolbar">${action('测试连通', 'connect', index)}${action('节点二维码', 'qr', index, endpoint.result ? '' : 'disabled')}</div>
    ${result ? `<div class="notice-box"><pre class="setup-output">${esc(result)}</pre></div>` : ''}
    ${PROTOCOL_TLS_REQUIREMENTS[endpoint.proto].transport === 'udp' ? '<p class="sub-note">Hysteria 2 / TUIC 使用 UDP，请通过客户端导入后确认实际握手。</p>' : ''}`;
}

function render() {
  if (!session) return;
  const roles = SETUP_WIZARD_MODES[session.mode].roles;
  const renderers = [renderMachine, renderProtocol, renderDns, renderExecution, renderConnection];
  $('setupWizardSteps').innerHTML = DEFAULTS.steps.map((label, index) => `<li class="${index === session.step ? 'active' : index < session.step ? 'done' : ''}"${index === session.step ? ' aria-current="step"' : ''}>${esc(label)}</li>`).join('');
  $('setupWizardBody').innerHTML = `${session.busy && session.busyMessage ? `<div class="notice-box" role="status">${esc(session.busyMessage)}</div>` : ''}${session.step === 0 ? `<div class="field"><label for="setupWizardMode">连接拓扑</label><select id="setupWizardMode">${Object.entries(SETUP_WIZARD_MODES).map(([id, mode]) => `<option value="${id}"${id === session.mode ? ' selected' : ''}>${esc(mode.label)}</option>`).join('')}</select></div>` : ''}
    <div class="setup-endpoints">${endpoints().map((endpoint, index) => `<section class="sub-panel"><h4>${esc(session.mode === 'single' ? '直连 VPS' : roles[index] === 'front' ? '前置 VPS' : '落地 VPS')} ${machine(endpoint) ? `· ${esc(machine(endpoint).name)}` : ''}</h4>${renderers[session.step](endpoint, index)}</section>`).join('')}</div>
    ${session.step === 2 ? `<section class="sub-panel"><h4>DNS 控制台</h4>${links('dns')}<h4>云安全组</h4>${links('firewall')}</section>` : ''}
    ${session.step === 3 ? `<label class="setup-check"><input id="setupExecutionConfirmed" type="checkbox"${session.confirmed ? ' checked' : ''}>我已核对上述机器、域名、端口和证书，确认执行远端变更</label><div class="toolbar">${action('按顺序执行全部未完成步骤', 'execute', 0, session.confirmed ? '' : 'disabled')}</div>` : ''}
    ${session.step === 4 ? `<div class="toolbar">${action(session.mode === 'chain' ? '生成双机链式客户端配置' : '生成客户端配置', 'export', 0)}${session.mode === 'chain' ? action('测试前置 → 落地 TCP', 'hop', 0) : ''}</div>${session.hop ? `<pre class="setup-output">${esc(session.hop)}</pre>` : ''}<section class="sub-panel"><h4>客户端下载</h4>${links('clients')}</section>` : ''}`;
  const hasCompleted = endpoints().some((endpoint) => endpoint.created);
  $('setupWizardBack').disabled = session.step === 0 || session.step === 4 || session.busy || (session.step === 1 && hasCompleted);
  if (hasCompleted && session.step < 3) {
    $('setupWizardBody').querySelectorAll('.setup-endpoints > section').forEach((panel, index) => {
      if (endpoints()[index].created) panel.replaceChildren(panel.querySelector('h4'), document.createTextNode('本端已完成，无需重复执行。'));
    });
  }
  $('setupWizardNext').textContent = session.step === 4 ? '完成' : '下一步';
  $('setupWizardNext').disabled = session.busy;
  $('setupWizardClose').disabled = session.busy;
  if (session.busy) $('setupWizardBody').querySelectorAll('input,select,textarea,button').forEach((el) => { el.disabled = true; });
}

function validateStep() {
  if (session.step === 0) {
    const selected = endpoints();
    if (selected.some((endpoint) => !machine(endpoint) || !endpoint.preflight)) throw new Error('请为每台 VPS 完成只读体检。');
    if (new Set(selected.map((endpoint) => machine(endpoint).host.toLowerCase())).size !== selected.length) throw new Error('双机链式需要两台不同主机。');
  }
  if (session.step === 1) {
    for (const endpoint of endpoints()) {
      if (endpoint.created) continue;
      const port = Number(endpoint.port);
      if (!Number.isInteger(port) || (port !== DEFAULTS.servicePort && port < DEFAULTS.minHighPort) || port > 65535) throw new Error('服务端口必须为 443 或 1024–65535。');
      if (!/^[a-zA-Z0-9_-]{2,32}$/.test(endpoint.tag)) throw new Error('入站标识须为 2–32 位字母、数字、短横线或下划线。');
      if (needsDomain(endpoint) && endpoint.certMode === 'acme_native' && !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(endpoint.email)) throw new Error('请填写有效的 ACME 联系邮箱。');
      if (needsDomain(endpoint) && endpoint.certMode === 'existing_files' && (!endpoint.certificatePath.startsWith('/') || !endpoint.keyPath.startsWith('/'))) throw new Error('请填写远端证书与私钥的绝对路径。');
      if (needsDomain(endpoint) && endpoint.certMode === 'origin_pem' && (!endpoint.certificatePem.trim() || !endpoint.keyPem.trim())) throw new Error('请粘贴完整的证书与私钥 PEM。');
    }
  }
  if (session.step === 2) {
    for (const endpoint of endpoints()) {
      if (endpoint.created) continue;
      if (!endpoint.skipUfw && !endpoint.preflight?.sshPorts?.length) throw new Error('未确认 SSH 端口，自动防火墙操作已阻断。请修复体检或选择手动配置防火墙。');
      if (needsDomain(endpoint) && !endpoint.dns) throw new Error('请先检测每个服务域名的 DNS。');
      if (needsDomain(endpoint) && PROTOCOL_TLS_REQUIREMENTS[endpoint.proto].category === 'gray_cloud' && (!endpoint.dns.matches || endpoint.dns.cloudflare)) throw new Error('该协议需要灰云域名正确解析到本机，请修正 DNS 后重试。');
      if (needsDomain(endpoint) && !endpoint.dns.matches && !endpoint.dns.cloudflare) throw new Error('域名未解析到目标 IP，请修正 DNS 后重试。');
    }
  }
  if (session.step === 3 && endpoints().some((endpoint) => !endpoint.created)) throw new Error('请先完成装核与入站创建，失败步骤可以单独重试。');
}

async function install(endpoint) {
  const report = await invokeCmd('install_singbox_node', { nodeId: endpoint.nodeId, req: { upgrade: endpoint.upgrade } });
  endpoint.installed = true;
  endpoint.installMessage = report.message || '装核完成，等待创建入站。';
  endpoint.error = '';
  endpoint.preflight = { ...endpoint.preflight, singboxVersion: report.version || endpoint.preflight?.singboxVersion, configPath: report.configPath || endpoint.preflight?.configPath };
}

function mutationPayload(endpoint) {
  if (!endpoint.password) endpoint.password = endpoint.proto === 'shadowsocks' ? randomSs2022Key() : ['vless', 'vmess'].includes(endpoint.proto) ? randomUuidV4() : randomHex(24);
  const payload = {
    op: 'add', setup: true, proto: endpoint.proto, tag: endpoint.tag, port: Number(endpoint.port),
    username: DEFAULTS.username, password: endpoint.password, skipUfw: endpoint.skipUfw,
    sni: needsDomain(endpoint) ? endpoint.domain : endpoint.sni,
    method: endpoint.proto === 'shadowsocks' ? '2022-blake3-aes-128-gcm' : undefined,
    ...(needsDomain(endpoint) ? { certMode: endpoint.certMode, domain: endpoint.domain } : {}),
    ...(needsDomain(endpoint) && endpoint.certMode === 'acme_native' ? { email: endpoint.email, provider: endpoint.provider } : {}),
    ...(needsDomain(endpoint) && endpoint.certMode === 'existing_files' ? { certificatePath: endpoint.certificatePath, keyPath: endpoint.keyPath } : {}),
    ...(needsDomain(endpoint) && endpoint.certMode === 'origin_pem' ? { certificatePem: endpoint.certificatePem, keyPem: endpoint.keyPem } : {}),
    ...(endpoint.proto === 'vmess' ? { wsPath: endpoint.wsPath, wsHost: endpoint.wsHost || endpoint.domain } : {}),
  };
  return Object.fromEntries(Object.entries(payload).filter(([, value]) => value !== '' && value !== undefined));
}

async function create(endpoint) {
  if (!endpoint.installed) throw new Error('请先完成本端装核。');
  let { data: report } = await invokeCmd('get_singbox_config', { nodeId: endpoint.nodeId });
  let inbound = report.inbounds?.find((item) => item.tag === endpoint.tag);
  if (inbound) {
    if (inbound.type !== endpoint.proto || Number(inbound.listenPort) !== Number(endpoint.port)
      || (needsDomain(endpoint) && inbound.sni !== endpoint.domain)) throw new Error('入站标识已被其他配置使用，请返回更换标识。');
    if (!endpoint.attemptedCreate) throw new Error('该标识已经存在，请返回更换入站标识。');
    const member = inbound.usersDetail?.[0];
    const actual = ['vmess', 'vless'].includes(endpoint.proto) ? member?.uuid : member?.password;
    if (!actual || actual !== endpoint.password) throw new Error('远端入站与本次请求的凭证不一致，请核对入站标识。');
    await invokeCmd('mutate_node_inbound', { nodeId: endpoint.nodeId, payload: {
      op: 'sync_setup', setup: true, tag: endpoint.tag, proto: endpoint.proto,
      port: Number(endpoint.port), publicKey: endpoint.generatedKey,
    } });
    report.publicKey = endpoint.generatedKey || report.publicKey;
  } else {
    endpoint.attemptedCreate = true;
    const result = await invokeCmd('mutate_node_inbound', { nodeId: endpoint.nodeId, payload: mutationPayload(endpoint) });
    endpoint.generatedKey = result.publicKey;
    ({ data: report } = await invokeCmd('get_singbox_config', { nodeId: endpoint.nodeId }));
    report.publicKey = report.publicKey || result.publicKey || '';
    inbound = report.inbounds?.find((item) => item.tag === endpoint.tag);
    if (!inbound) throw new Error('远端已响应，请重试读取入站以确认结果。');
  }
  if (endpoint.proto === 'vless' && !report.publicKey) {
    throw new Error('远端已创建 Reality 入站。请在机器编辑中补全对应的公钥，再重试读取。');
  }
  endpoint.result = { inbound, publicKey: report.publicKey };
  endpoint.error = '';
  endpoint.certificatePem = '';
  endpoint.keyPem = '';
  session.appState.allNodesUsers = [];
  const config = await invokeCmd('get_config');
  session.appState.localConfig = config.config || config;
  endpoint.created = true;
  if (session.appState.nodeCapCache) delete session.appState.nodeCapCache[endpoint.nodeId];
}

async function runChange(endpoint, kind) {
  if (!session.confirmed) throw new Error('请先勾选确认远端变更清单。');
  endpoint.progress = kind === 'install' ? '正在检查版本、安装并验证服务…' : '正在校验并应用入站配置…';
  render();
  try {
    if (kind === 'install') await install(endpoint);
    else await create(endpoint);
  } catch (error) {
    if (error.code === 'CONFIG_SAVE_ERR' && error.raw) endpoint.generatedKey = error.raw;
    endpoint.error = error.message;
    throw error;
  } finally {
    endpoint.progress = '';
    render();
  }
}

async function exportSetup() {
  const roles = SETUP_WIZARD_MODES[session.mode].roles;
  session.appState.allNodesUsers = [];
  const last = endpoints().at(-1);
  const node = machine(last);
  const user = last.result.inbound.usersDetail?.[0] || {};
  await openConfigExporter(session.appState, {
    host: node.host, nodeId: node.id, nodeName: node.name, inboundTag: last.tag,
    proto: last.proto, port: Number(last.port), username: user.name || user.username || DEFAULTS.username,
    ...getExportCredentials(last.result.inbound, user),
    setupTargets: endpoints().map((endpoint, index) => ({ nodeId: endpoint.nodeId, inboundTag: endpoint.tag, topologyRole: roles[index] })),
  });
}

async function handleAction(button) {
  const name = button.dataset.setupAction;
  const index = Number(button.dataset.endpoint || 0);
  const endpoint = endpoints()[index];
  if (name === 'external') return openExternal(EXTERNAL_GUIDE_LINKS[button.dataset.linkGroup][Number(button.dataset.linkIndex)].url);
  if (name === 'new-machine' || name === 'edit-machine') {
    session.editingIndex = index;
    session.openMachineEditor(name === 'edit-machine' ? endpoint.nodeId : null, { nodeRole: 'vps' });
    return;
  }
  if (name === 'ssh') {
    await invokeCmd('launch_ssh_wizard', { nodeId: endpoint.nodeId });
    showToast('SSH 配置窗口已打开，完成后返回运行体检。');
    return;
  }
  if (name === 'copy-dns') {
    const host = machine(endpoint).host;
    await copyToClipboard(`${host.includes(':') ? 'AAAA' : 'A'}\t${endpoint.domain || 'example.com'}\t${host}`);
    return showToast('已复制 DNS 记录');
  }
  if (name === 'copy-ports') {
    await copyToClipboard(portList(endpoint));
    return showToast('已复制端口清单');
  }
  if (name === 'preflight') {
    endpoint.preflight = null;
    endpoint.preflight = await invokeCmd('preflight_setup_node', { nodeId: endpoint.nodeId });
  }
  if (name === 'dns') {
    endpoint.dns = null;
    const host = machine(endpoint).host;
    if (needsDomain(endpoint) && !endpoint.domain.trim()) throw new Error('请填写服务域名。');
    const ports = needsDomain(endpoint) && endpoint.certMode === 'acme_native'
      ? [...new Set([...DEFAULTS.challengePorts, Number(endpoint.port)])]
      : [Number(endpoint.port)];
    if (needsDomain(endpoint)) {
      endpoint.dns = await invokeCmd('verify_domain_dns', { domain: endpoint.domain, expectedIp: host,
        requireGrayCloud: PROTOCOL_TLS_REQUIREMENTS[endpoint.proto].category === 'gray_cloud', checkPorts: ports });
    } else {
      const checks = await Promise.all(ports.map(async (port) => {
        try {
          const result = await invokeCmd('tcp_ping_host', { host, port });
          return { port, reachable: result.ok !== false && result.reachable !== false && result.alive !== false && !result.error, latencyMs: result.latencyMs ?? result.ms };
        } catch { return { port, reachable: false }; }
      }));
      endpoint.dns = { ips: [host], matches: true, ports: checks };
    }
  }
  if (name === 'install' || name === 'create') await runChange(endpoint, name);
  if (name === 'execute') {
    for (const item of endpoints()) {
      if (!item.installed) await runChange(item, 'install');
      if (!item.created) await runChange(item, 'create');
    }
    showToast('全部入站已创建，可进入连通测试。');
  }
  if (name === 'connect') {
    const response = await invokeCmd('tcp_ping_host', { host: machine(endpoint).host, port: Number(endpoint.port) });
    endpoint.connection = response.reachable
      ? `TCP 可达 · ${response.ms ?? response.latencyMs} ms`
      : `TCP 未连通 · ${response.error || '请核对端口监听与安全组'}`;
  }
  if (name === 'qr') {
    const link = buildStandardNodeLink(endpoint.result.inbound, machine(endpoint).host, endpoint.result.publicKey || '', machine(endpoint).name);
    if (!link) throw new Error('缺少分享所需的入站凭证，请重新读取配置。');
    openQrModal({ title: `${machine(endpoint).name} · ${endpoint.tag}`, link });
  }
  if (name === 'export') await exportSetup();
  if (name === 'hop') {
    const [front, landing] = endpoints();
    const response = await invokeCmd('probe_hop_latency', { fromNodeId: front.nodeId, targetHost: machine(landing).host, targetPort: Number(landing.port) });
    session.hop = `前置 → 落地 · ${response.avgMs == null ? 'TCP 未连通' : '平均 ' + response.avgMs + ' ms'} · 丢包 ${response.lossPct}%${response.error ? ' · ' + response.error : ''}`;
  }
}

function updateField(target) {
  if (!session || session.busy) return;
  if (target.id === 'setupWizardMode') {
    session.mode = target.value;
    session.confirmed = false;
    return render();
  }
  if (target.id === 'setupExecutionConfirmed') {
    session.confirmed = target.checked;
    return render();
  }
  const endpoint = session.endpoints[Number(target.dataset.endpoint)];
  const key = target.dataset.field;
  if (!endpoint || !key) return;
  endpoint[key] = target.type === 'checkbox'
    ? target.checked
    : (key === 'certificatePem' || key === 'keyPem' ? target.value.replace(/\r\n?/g, '\n').trim() : target.value.trim());
  if (['nodeId', 'proto', 'domain', 'port'].includes(key)) endpoint.dns = null;
  session.confirmed = false;
  if (key === 'nodeId') Object.assign(endpoint, freshEndpoint(target.value));
  if (key === 'upgrade') endpoint.installed = false;
  if (key === 'certMode') {
    endpoint.certificatePem = '';
    endpoint.keyPem = '';
  }
  if (key === 'proto') {
    endpoint.password = '';
    endpoint.certificatePem = '';
    endpoint.keyPem = '';
    endpoint.port = DEFAULTS.servicePort;
    endpoint.certMode = DEFAULTS.certMode;
  }
  if (['nodeId', 'proto', 'certMode'].includes(key)) render();
}

function initialize() {
  if (initialized) return;
  initialized = true;
  $('setupWizardBody').addEventListener('change', (event) => updateField(event.target));
  $('setupWizardBody').addEventListener('input', (event) => {
    if (event.target.matches('input:not([type="checkbox"]), textarea')) updateField(event.target);
  });
  $('setupWizardBody').addEventListener('click', (event) => {
    const button = event.target.closest('[data-setup-action]');
    if (!button || !session || session.busy) return;
    const actionName = button.dataset.setupAction;
    const busyLabels = {
      preflight: '正在执行只读体检，请稍候…',
      dns: '正在通过 DoH 检测解析与端口连通…',
      install: '正在检查版本并执行官方安装…',
      create: '正在校验并创建入站配置…',
      execute: '正在按顺序执行远端安装与配置…',
      connect: '正在执行 TCP 握手测速…',
      hop: '正在探测前置 → 落地连通延迟…',
    };
    withButtonLoading(button, async () => {
      session.busy = true;
      session.busyMessage = busyLabels[actionName] || '';
      render();
      try { await handleAction(button); } catch (error) { showToast(error.message, true); }
      finally { if (session) { session.busy = false; session.busyMessage = ''; render(); } }
    });
  });
  $('setupWizardBack').addEventListener('click', () => { if (!session?.busy && session.step > 0) { session.step -= 1; render(); } });
  $('setupWizardNext').addEventListener('click', (event) => withButtonLoading(event.currentTarget, async () => {
    if (!session || session.busy) return;
    try {
      validateStep();
      if (session.step === 4) return closeModal('setupWizardModal');
      if (session.step === 2) {
        session.busy = true;
        render();
        for (const endpoint of endpoints()) {
          if (endpoint.created || endpoint.attemptedCreate || !endpoint.preflight.configExists) continue;
          const { data: report } = await invokeCmd('get_singbox_config', { nodeId: endpoint.nodeId });
          if (report.inbounds?.some((inbound) => inbound.tag === endpoint.tag)) throw new Error(`入站标识 ${endpoint.tag} 已存在，请返回选择新的标识。`);
          if (report.inbounds?.some((inbound) => Number(inbound.listenPort) === Number(endpoint.port))) throw new Error(`${machine(endpoint).name} 的端口 ${endpoint.port} 已被占用，请返回更换。`);
        }
      }
      session.step += 1;
      $('setupWizardTitle').focus();
    } catch (error) { showToast(error.message, true); }
    finally { if (session) { session.busy = false; render(); } }
  }));
  $('setupWizardClose').addEventListener('click', async () => {
    if (session?.busy) return;
    if (session?.step > 0 && !await confirmDialog({ title: '关闭搭建向导', message: '内存草稿与 PEM 将清除，已经完成的远端变更会保留。', confirmText: '关闭向导' })) return;
    closeModal('setupWizardModal');
  });
  window.addEventListener('nodedeck:machine-saved', (event) => {
    if (!session || session.editingIndex == null) return;
    session.endpoints[session.editingIndex] = freshEndpoint(event.detail.nodeId);
    session.editingIndex = null;
    render();
  });
  new MutationObserver(() => {
    if (!session || $('setupWizardModal').classList.contains('show')) return;
    if (session.busy) { openModal('setupWizardModal'); return; }
    session = null;
    $('setupWizardBody').replaceChildren();
    $('setupWizardSteps').replaceChildren();
  }).observe($('setupWizardModal'), { attributes: true, attributeFilter: ['class'] });
}

export function openSetupWizard(appState, openMachineEditor) {
  initialize();
  if (!session) {
    const nodes = normalizeNodePool(appState.localConfig).filter((node) => node.nodeRole === 'vps' && node.host && node.sshPort > 0);
    const first = nodes.find((node) => node.id === appState.activeNodeId) || nodes[0];
    session = { appState, openMachineEditor, mode: 'single', step: 0, confirmed: false, busy: false,
      endpoints: [freshEndpoint(first?.id || ''), freshEndpoint(nodes.find((node) => node.id !== first?.id)?.id || '')] };
  } else session.openMachineEditor = openMachineEditor;
  render();
  openModal('setupWizardModal');
  $('setupWizardTitle').focus();
}
