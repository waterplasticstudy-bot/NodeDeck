/**
 * NodeDeck 全链路离线质量门禁脚本 (v1.1.0)
 * 1. 前后端静态交叉审计：ES Import / DOM ID / Tauri Command / Demo Mock / 禁用原生弹窗
 * 2. 导出引擎与倍率正则回归：YAML / Bettbox JS (VM 沙箱实跑) / 单节点 YAML / 导出前校验
 * 3. 离线 ISO/IEC 18004 二维码全链路解码闭环校验（解析 SVG → 校验定位符/时序/BCH/RS 伴随式 → 解码字节与原文逐字比对）
 * 4. 开源仓库隐私防泄漏扫描（调用 scripts/privacy-check.mjs）
 */
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import vm from 'node:vm';

const ROOT = path.resolve(import.meta.dirname, '..');
const SRC_DIR = path.join(ROOT, 'src');
const INDEX_HTML = path.join(SRC_DIR, 'index.html');
const LIB_RS = path.join(ROOT, 'src-tauri', 'src', 'lib.rs');
const DEMO_MOCK_JS = path.join(SRC_DIR, 'utils', 'demo-mock.js');

const failures = [];
let passCount = 0;

function check(label, fn) {
  try {
    fn();
    passCount += 1;
    console.log(`  ✓ ${label}`);
  } catch (err) {
    failures.push(`${label}: ${err.message}`);
    console.error(`  ✗ ${label}: ${err.message}`);
  }
}

async function checkAsync(label, fn) {
  try {
    await fn();
    passCount += 1;
    console.log(`  ✓ ${label}`);
  } catch (err) {
    failures.push(`${label}: ${err.message}`);
    console.error(`  ✗ ${label}: ${err.message}`);
  }
}

function collectFiles(dir, ext) {
  const out = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.isDirectory() && entry.name === 'vendor') continue;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...collectFiles(full, ext));
    else if (entry.name.endsWith(ext)) out.push(full);
  }
  return out;
}

console.log('=== [1/4] 前后端静态交叉审计 ===');
const jsFiles = collectFiles(SRC_DIR, '.js');
const htmlText = fs.readFileSync(INDEX_HTML, 'utf8');
const libRsText = fs.readFileSync(LIB_RS, 'utf8');
const demoMockText = fs.readFileSync(DEMO_MOCK_JS, 'utf8');

check('所有 JS 文件 ES Import 路径均存在', () => {
  const missing = [];
  for (const file of jsFiles) {
    const text = fs.readFileSync(file, 'utf8');
    for (const m of text.matchAll(/import\s+(?:[\s\S]*?\s+from\s+)?['"](\.[^'"]+)['"]/g)) {
      const target = path.resolve(path.dirname(file), m[1]);
      if (!fs.existsSync(target)) {
        missing.push(`${path.relative(ROOT, file)} -> ${m[1]}`);
      }
    }
  }
  assert.equal(missing.length, 0, `缺失模块:\n${missing.join('\n')}`);
});

check('前端源码零原生 alert / confirm / prompt 调用', () => {
  const hits = [];
  for (const file of jsFiles) {
    const raw = fs.readFileSync(file, 'utf8').replace(/\/\*[\s\S]*?\*\//g, (m) => m.replace(/[^\n]/g, ' '));
    const lines = raw.split(/\r?\n/);
    lines.forEach((line, i) => {
      const stripped = line.replace(/\/\/.*$/, '');
      if (/\b(?:window\.)?(?:alert|confirm|prompt)\s*\(/.test(stripped)) {
        hits.push(`${path.relative(ROOT, file)}:${i + 1}`);
      }
    });
  }
  assert.equal(hits.length, 0, `发现原生阻塞弹窗: ${hits.join(', ')}`);
});

check('所有静态 getElementById(...) 目标 ID 均存在于 HTML 或动态模板中', () => {
  const knownIds = new Set();
  for (const hfile of collectFiles(SRC_DIR, '.html')) {
    const htxt = fs.readFileSync(hfile, 'utf8');
    for (const m of htxt.matchAll(/\bid="([^"]+)"/g)) knownIds.add(m[1]);
  }
  for (const file of jsFiles) {
    const text = fs.readFileSync(file, 'utf8');
    for (const m of text.matchAll(/\bid="([A-Za-z0-9_-]+)"/g)) knownIds.add(m[1]);
  }
  const missing = [];
  for (const file of jsFiles) {
    const text = fs.readFileSync(file, 'utf8');
    for (const m of text.matchAll(/getElementById\(\s*['"]([A-Za-z0-9_-]+)['"]\s*\)/g)) {
      if (!knownIds.has(m[1])) {
        missing.push(`${path.relative(ROOT, file)} -> #${m[1]}`);
      }
    }
  }
  assert.equal(missing.length, 0, `未定义 DOM ID:\n${missing.join('\n')}`);
});

check('所有前端 invokeCmd(...) 均已在 Rust lib.rs 注册且在 demo-mock.js 覆盖', () => {
  const handlerMatch = libRsText.match(/generate_handler!\[([\s\S]*?)\]/);
  assert.ok(handlerMatch, '未找到 tauri::generate_handler!');
  const rustCmds = new Set(
    handlerMatch[1]
      .split(',')
      .map((s) => s.trim().split('::').pop())
      .filter((s) => s && !s.startsWith('//')),
  );
  const demoCmds = new Set([...demoMockText.matchAll(/case\s+'([a-z0-9_]+)':/g)].map((m) => m[1]));

  const missingRust = [];
  const missingDemo = [];
  for (const file of jsFiles) {
    const text = fs.readFileSync(file, 'utf8');
    for (const m of text.matchAll(/invokeCmd\(\s*['"]([a-z0-9_]+)['"]/g)) {
      const cmd = m[1];
      if (!rustCmds.has(cmd)) missingRust.push(`${path.relative(ROOT, file)} -> ${cmd}`);
      if (!demoCmds.has(cmd)) missingDemo.push(`${path.relative(ROOT, file)} -> ${cmd}`);
    }
  }
  assert.equal(missingRust.length, 0, `未在 Rust 注册的命令:\n${missingRust.join('\n')}`);
  assert.equal(missingDemo.length, 0, `未在 demo-mock.js 覆盖的命令:\n${missingDemo.join('\n')}`);
});

check('确认弹窗始终位于顶层且禁止在 await confirmDialog 后读取失效的 ev.currentTarget', () => {
  const cssText = fs.readFileSync(path.join(SRC_DIR, 'styles', 'components.css'), 'utf8');
  assert.match(cssText, /#confirmModal\s*\{[^}]*z-index:\s*950/, 'confirmModal 必须设置高于普通模态框的 z-index');
  const confirmPos = htmlText.indexOf('id="confirmModal"');
  const accModalPos = htmlText.indexOf('id="accountEditModal"');
  const expModalPos = htmlText.indexOf('id="clientExportModal"');
  assert.ok(confirmPos > accModalPos && confirmPos > expModalPos, 'confirmModal 在 DOM 中应挂载在普通模态框之后');
  const badHits = [];
  for (const file of jsFiles) {
    const text = fs.readFileSync(file, 'utf8');
    if (/await\s+confirmDialog\([\s\S]{0,420}?withButtonLoading\(\s*ev\.currentTarget/.test(text)) {
      badHits.push(path.relative(ROOT, file));
    }
  }
  assert.equal(badHits.length, 0, `检测到 await confirmDialog 后使用失效 ev.currentTarget: ${badHits.join(', ')}`);
});

check('开源仓库无残留 __pycache__ / exports / 个人 config.json', () => {
  assert.equal(fs.existsSync(path.join(ROOT, 'src-tauri', 'assets', '__pycache__')), false);
  assert.equal(fs.existsSync(path.join(ROOT, 'exports')), false);
  assert.equal(fs.existsSync(path.join(ROOT, 'config.json')), false);
});

check('远端 SSH 脚本强制 LF 且 Rust 发送前统一清洗 CR (防 Windows CRLF 触发 sh: not found)', () => {
  const alpineSh = fs.readFileSync(path.join(ROOT, 'src-tauri', 'assets', 'remote_agent_alpine.sh'), 'utf8');
  const remotePy = fs.readFileSync(path.join(ROOT, 'src-tauri', 'assets', 'remote_agent.py'), 'utf8');
  assert.equal(alpineSh.includes('\r'), false, 'remote_agent_alpine.sh 不得包含 CR (\\r) 字符');
  assert.equal(remotePy.includes('\r'), false, 'remote_agent.py 不得包含 CR (\\r) 字符');
  assert.ok(remotePy.endsWith('\n'), 'remote_agent.py 必须以 LF 结束');
  const alpineSshRs = fs.readFileSync(path.join(ROOT, 'src-tauri', 'src', 'alpine', 'ssh.rs'), 'utf8');
  const sshClientRs = fs.readFileSync(path.join(ROOT, 'src-tauri', 'src', 'ssh_client.rs'), 'utf8');
  assert.ok(alpineSshRs.includes(".replace('\\r', \"\")"), 'alpine/ssh.rs 发送前必须执行 .replace(\'\\r\', "") 清洗');
  assert.ok(sshClientRs.includes(".replace('\\r', \"\")"), 'ssh_client.rs 发送前必须执行 .replace(\'\\r\', "") 清洗');
});

console.log('\n=== [2/4] 导出引擎、倍率过滤与 Demo Mock 回归 ===');
const clientExport = await import(pathToFileURL(path.join(SRC_DIR, 'utils', 'client-export.js')).href);
const formatMod = await import(pathToFileURL(path.join(SRC_DIR, 'utils', 'format.js')).href);
const demoMod = await import(pathToFileURL(path.join(SRC_DIR, 'utils', 'demo-mock.js')).href);
const setupUi = await import('../src/constants/ui-constants.js');

check('搭建向导 · 三入口、纯 Rust 核心、外链和协议矩阵一致', () => {
  const wizard = fs.readFileSync(path.join(SRC_DIR, 'components', 'setup-wizard.js'), 'utf8');
  for (const page of ['overview', 'assets', 'singbox']) {
    assert.ok(htmlText.includes('id="' + page + 'SetupWizardBtn"'));
    assert.ok(fs.readFileSync(path.join(SRC_DIR, 'pages', page + '.js'), 'utf8').includes('openSetupWizard('));
  }
  for (const file of ['provision.rs', 'dns_check.rs']) {
    const source = fs.readFileSync(path.join(ROOT, 'src-tauri', 'src', file), 'utf8');
    assert.doesNotMatch(source, /\btauri\s*::|\bAppHandle\b|\buse\s+tauri\b/);
  }
  for (const name of ['preflight_setup_node', 'install_singbox_node', 'verify_domain_dns']) {
    assert.ok(libRsText.includes('commands::' + name));
    assert.ok(wizard.includes("invokeCmd('" + name + "'"));
    assert.ok(demoMockText.includes("case '" + name + "'"));
  }
  assert.doesNotMatch(wizard, /window\.open|open_account_window|<iframe|<webview/i);
  assert.ok(wizard.includes('openExternal('));
  assert.equal(setupUi.EXTERNAL_GUIDE_LINKS.dns.length, 4);
  assert.ok(Object.values(setupUi.EXTERNAL_GUIDE_LINKS).flat().every(({ url }) => new URL(url).protocol === 'https:'));
  assert.equal(setupUi.SETUP_WIZARD_DEFAULTS.steps.length, 5);
  assert.deepEqual(setupUi.SETUP_WIZARD_MODES.chain.roles, ['front', 'landing']);
  assert.equal(setupUi.PROTOCOL_TLS_REQUIREMENTS.vmess.category, 'cdn');
  for (const proto of ['hysteria2', 'tuic', 'anytls', 'trojan']) {
    assert.equal(setupUi.PROTOCOL_TLS_REQUIREMENTS[proto].category, 'gray_cloud');
  }
});

await checkAsync('搭建 Demo · 预检、幂等安装、灰云与橙云提示、端口去重', async () => {
  demoMod.resetDemoState();
  const { demoInvoke } = demoMod;
  const nodeId = 'vps_main';
  const before = await demoInvoke('preflight_setup_node', { nodeId });
  assert.deepEqual(before.sshPorts, [22]);
  const install = (upgrade) => demoInvoke('install_singbox_node', { nodeId, req: { upgrade } });
  assert.equal((await install(false)).skipped, false);
  assert.equal((await install(false)).skipped, true);
  assert.equal((await install(true)).skipped, false);
  assert.equal((await demoInvoke('preflight_setup_node', { nodeId })).supportsAnytls, true);
  const verify = (domain, requireGrayCloud = true) => demoInvoke('verify_domain_dns', {
    domain, requireGrayCloud, expectedIp: '198.51.100.10', checkPorts: [443, 80, 443],
  });
  const ok = await verify('example.com');
  assert.ok(ok.matches && !ok.cloudflare);
  assert.deepEqual(ok.ports.map((item) => item.port), [80, 443]);
  assert.match((await verify('cdn.example.com')).warning, /灰云/);
  assert.equal((await verify('cdn.example.com', false)).warning, '');
  assert.deepEqual((await verify('pending.example.com')).ips, []);
  await assert.rejects(verify('example.com;id'));
  demoMod.resetDemoState();
});

await checkAsync('搭建 Demo · 七协议、三证书模式、WS 链接与 YAML、单端重试和双机诊断', async () => {
  demoMod.resetDemoState();
  const { demoInvoke } = demoMod;
  const nodeId = 'vps_demo_sui';
  const modes = [
    { certMode: 'acme_native', email: 'admin@example.com', provider: 'letsencrypt' },
    { certMode: 'existing_files', certificatePath: '/etc/example.com.crt', keyPath: '/etc/example.com.key' },
    { certMode: 'origin_pem', certificatePem: 'demo-cert-only', keyPem: 'demo-key-only' },
  ];
  for (const [i, proto] of ['vless', 'shadowsocks', 'hysteria2', 'tuic', 'anytls', 'trojan', 'vmess'].entries()) {
    const tag = 'test-' + proto;
    const payload = { op: 'add', setup: true, tag, proto, port: 22000 + i, username: 'demo',
      ...(i >= 2 ? { domain: 'example.com', ...modes[i % modes.length] } : { sni: 'example.com' }),
      ...(proto === 'vmess' ? { wsHost: 'ws.example.com', wsPath: '/setup-ws' } : {}),
    };
    const result = await demoInvoke('mutate_node_inbound', { nodeId, payload });
    if (proto === 'vless') assert.ok(result.publicKey);
    await assert.rejects(demoInvoke('mutate_node_inbound', { nodeId, payload }));
    const { data } = await demoInvoke('get_singbox_config', { nodeId });
    const inb = data.inbounds.find((item) => item.tag === tag);
    assert.equal(inb.type, proto);
    assert.ok(inb.usersDetail.length);
    if (proto === 'tuic') assert.ok(inb.usersDetail[0].uuid && inb.usersDetail[0].password);
    if (i >= 2) assert.equal(inb.certMode, payload.certMode);
    assert.doesNotMatch(JSON.stringify(data), /demo-key-only|demo-cert-only/);
    const uri = formatMod.buildStandardNodeLink(inb, data.host, data.publicKey);
    assert.ok(uri.startsWith((proto === 'shadowsocks' ? 'ss' : proto) + '://'));
    if (proto === 'vmess') {
      const link = JSON.parse(Buffer.from(uri.slice(8), 'base64').toString('utf8'));
      assert.deepEqual([link.net, link.path, link.host, link.add], ['ws', '/setup-ws', 'ws.example.com', 'example.com']);
      const yaml = formatMod.buildMihomoYaml(inb, data.host);
      for (const part of ['network: ws', 'ws-opts:', '/setup-ws', 'ws.example.com']) assert.ok(yaml.includes(part));
    }
  }
  const hop = await demoInvoke('probe_hop_latency', { fromNodeId: 'vps_main', targetHost: '198.51.100.45', targetPort: 22006 });
  assert.equal(hop.samplesMs.length, 3);
  demoMod.resetDemoState();
});
const { CORE_CN_FALLBACK_DOMAINS, EXPORT_QUIC_BLOCK_RULE, DEFAULT_SNIPPETS, TERM_PASTE_GUARD } = await import('../src/constants/ui-constants.js');

check('默认终端命令使用现行账本路径，新增终端和体检控件均有唯一 HTML 入口', () => {
  const obsolete = ['/var/lib/nodedeck', 'ledger.json'].join('/');
  const assets = path.join(ROOT, 'src-tauri', 'assets');
  const sources = [...jsFiles, INDEX_HTML, ...collectFiles(assets, '.py'), ...collectFiles(assets, '.sh'),
    ...collectFiles(path.join(ROOT, 'src-tauri', 'src'), '.rs'), ...collectFiles(path.join(ROOT, 'scripts'), '.mjs')];
  for (const file of sources) assert.ok(!fs.readFileSync(file, 'utf8').includes(obsolete), path.relative(ROOT, file));
  const ledger = DEFAULT_SNIPPETS.find((s) => s.id === 'builtin_ledger').command;
  assert.match(ledger, /cat \/var\/lib\/nodedeck\/traffic_ledger\.json[^|]+\|\| cat \/etc\/sing-box\/traffic_ledger\.json/);
  assert.equal(DEFAULT_SNIPPETS.find((s) => s.id === 'builtin_tcp').command, "ss -tin '( sport = :443 or sport = :8443 )' 2>/dev/null | head -n 60");
  for (const id of ['termRightPasteBtn', 'sshPasswordAuthPill', 'tcpRetransPill']) {
    assert.equal(htmlText.split('id="' + id + '"').length - 1, 1, id);
  }
});

await checkAsync('终端粘贴保留原文，换行和长文本需确认，取消或会话变化时丢弃', async () => {
  const terminal = fs.readFileSync(path.join(SRC_DIR, 'pages', 'terminal.js'), 'utf8');
  const fn = terminal.match(/async function pasteTextToTab\([\s\S]*?^\}/m)[0];
  const tab = { status: 'connected', sessionId: 'sample', term: { focus() {} } };
  const writes = [];
  let approval;
  const dialogs = [];
  const paste = vm.runInNewContext(fn + '\npasteTextToTab', {
    tabs: [tab], TERM_PASTE_GUARD, showToast() {}, sendToTab: (_, text) => writes.push(text),
    confirmDialog: (dialog) => { dialogs.push(dialog); return new Promise((resolve) => { approval = resolve; }); },
  });
  const single = 'x'.repeat(TERM_PASTE_GUARD.longTextChars);
  await paste(tab, single);
  assert.deepEqual(writes, [single]);
  assert.equal(dialogs.length, 0);
  for (const input of ['a\rb', 'a\nb', 'a\r\nb', single + 'x']) {
    const before = dialogs.length;
    const pending = paste(tab, input);
    assert.equal(dialogs.length, before + 1);
    assert.equal(writes.length, 1);
    assert.ok(dialogs.at(-1).message.includes(input.length + ' 字符'));
    assert.ok(dialogs.at(-1).message.includes((input === single + 'x' ? 1 : 2) + ' 行'));
    approval(false);
    await pending;
  }
  const approved = paste(tab, 'a\r\nb');
  approval(true);
  await approved;
  const disconnected = paste(tab, 'late\n');
  tab.status = 'closed';
  approval(true);
  await disconnected;
  assert.deepEqual(writes, [single, 'a\r\nb']);
});

check('Python 探针区分窗口零重传与计数器回退', () => {
  const candidates = process.env.PYTHON ? [[process.env.PYTHON]] : [
    ...(process.platform === 'win32' ? [['py', '-3']] : []), ['python3'], ['python'],
  ];
  const python = candidates.find(([exe, ...args]) =>
    spawnSync(exe, [...args, '--version'], { encoding: 'utf8' }).stdout?.startsWith('Python 3.'));
  assert.ok(python, '运行 TCP 重传回归需要 Python 3，请安装或用 PYTHON 指定解释器路径');
  const fixture = String.raw`
import io, json, runpy, sys
from contextlib import redirect_stdout
from unittest.mock import mock_open, patch

# 探针启动时输出 ready 并读取 stdin；回归只调用其真实采样函数。
with redirect_stdout(io.StringIO()), patch("sys.stdin", io.StringIO()):
    sample = runpy.run_path(sys.argv[1])["get_tcp_retrans"]

deltas = []
for out, retrans in [(100, 5), (120, 5), (140, 4), (90, 5)]:
    snmp = f"Tcp: OutSegs RetransSegs\nTcp: {out} {retrans}\n"
    with patch("builtins.open", mock_open(read_data=snmp)):
        deltas.append(sample()["deltaPct"])
print(json.dumps(deltas))
`;
  const [exe, ...args] = python;
  const result = spawnSync(exe, [...args, '-I', '-B', '-', path.join(ROOT, 'src-tauri', 'assets', 'remote_agent.py')],
    { input: fixture, encoding: 'utf8' });
  assert.equal(result.status, 0, result.error?.message || result.stderr);
  assert.deepEqual(JSON.parse(result.stdout), [null, 0, null, null]);
});

await checkAsync('Demo 主机和扩展 VPS 的总览包含 SSH 鉴权及双层 TCP 重传率', async () => {
  const { config } = await demoMod.demoInvoke('get_config');
  const extra = config.natNodes.find((node) => node.nodeRole === 'vps');
  for (const [nodeId, auth] of [['vps_main', 'no'], [extra.id, 'yes']]) {
    const { data } = await demoMod.demoInvoke('get_overview', { nodeId });
    assert.equal(data.security.sshPasswordAuth, auth);
    assert.ok(Number.isFinite(data.network.tcpRetrans.totalPct));
    assert.ok(Number.isFinite(data.network.tcpRetrans.deltaPct));
  }
});

const sampleLandingJp = {
  nodeName: 'JP-Demo-NAT',
  proto: 'socks5',
  host: '203.0.113.21',
  port: 25000,
  username: 'demo_user',
  credential: 'demo_password_jp',
};
const sampleLandingKr = {
  nodeName: 'KR-Demo-NAT',
  proto: 'vless',
  host: '198.51.100.10',
  port: 8443,
  username: 'Alice',
  credential: '11111111-4444-4aaa-8bbb-000000000001',
  flow: 'xtls-rprx-vision',
  sni: 'www.microsoft.com',
  publicKey: 'DemoPublicKeyX25519Placeholder1234567890ABCD',
  shortId: 'a1b2c3d4',
};

check('单节点 YAML 渲染复用唯一真源（format.buildMihomoYaml === client-export.renderSingleProxyYaml）', () => {
  const fromFmt = formatMod.buildMihomoYaml(
    {
      tag: 'socks-in',
      type: 'socks',
      listenPort: sampleLandingJp.port,
      usersDetail: [{ username: sampleLandingJp.username, password: sampleLandingJp.credential }],
    },
    sampleLandingJp.host,
    '',
    sampleLandingJp.nodeName,
    { username: sampleLandingJp.username, password: sampleLandingJp.credential },
    'Proxy',
  );
  assert.match(fromFmt, /type:\s*socks5/);
  assert.match(fromFmt, /dialer-proxy:\s*"Proxy"/);
  assert.match(fromFmt, /server:\s*"203\.0\.113\.21"/);
  assert.match(fromFmt, /port:\s*25000/);
});

check('validateExportDraft 准确拦截非法草稿与正则错误并放行合法节点', () => {
  const emptyDraft = clientExport.validateExportDraft([], { format: 'all_platform_yaml', customExclude: '[unclosed' });
  assert.equal(emptyDraft.ok, false);
  assert.equal(emptyDraft.errors.length, 2);

  const warnDraft = clientExport.validateExportDraft([{ nodeName: 'NoPbk', proto: 'vless', host: '', port: 8443 }], {
    format: 'all_platform_yaml',
    frontSubUrl: '',
  });
  assert.equal(warnDraft.ok, true);
  assert.ok(warnDraft.warnings.length >= 3);

  const okDraft = clientExport.validateExportDraft([sampleLandingJp, sampleLandingKr], {
    format: 'all_platform_yaml',
    frontSubUrl: 'https://example.com/sub?token=demo_token_only',
  });
  assert.equal(okDraft.ok, true);
  assert.equal(okDraft.errors.length, 0);
  assert.equal(okDraft.nodeCount, 2);
});

check('全平台 YAML 导出（自用版 + 占位模板版）结构完整且防回环 IP 注入正确', () => {
  const yamlSelf = clientExport.buildAllPlatformYaml([sampleLandingJp, sampleLandingKr], {
    frontSubUrl: 'https://example.com/sub?token=demo_token_only',
    excludeHighMult: true,
    customExclude: '1💎',
    includeOpsChannel: true,
  });
  assert.match(yamlSelf, /name:\s*"落地-JP-Demo-NAT\(链式\)"/);
  assert.match(yamlSelf, /name:\s*"落地-KR-Demo-NAT\(链式\)"/);
  assert.match(yamlSelf, /reality-opts:/);
  assert.match(yamlSelf, /proxy-providers:/);
  assert.match(yamlSelf, /IP-CIDR,203\.0\.113\.21\/32,🔧 运维通道,no-resolve/);
  assert.match(yamlSelf, /DOMAIN-SUFFIX,geomobileservices-pa\.googleapis\.com,REJECT/);
  assert.match(yamlSelf, /DOMAIN-SUFFIX,stun\.miwifi\.com,REJECT/);
  assert.match(yamlSelf, /DOMAIN-SUFFIX,stun\.l\.google\.com,落地出口/);
  assert.ok(!yamlSelf.includes('"+.stun.*.*"'), 'fake-ip-filter 不应再放行通配符 STUN');
  assert.match(yamlSelf, /exclude-filter:/);
  assert.match(yamlSelf, /1💎/);

  const yamlTemplate = clientExport.buildAllPlatformYaml([sampleLandingJp], {
    frontSubUrl: '',
  });
  assert.ok(yamlTemplate.includes('REPLACE_WITH_FRONT_AIRPORT_SUB_URL'));
});

check('v1.2.0 DIY 自由定制：落地出口备选 3 模式 + 省流分流 + 自定义规则箱 + Go RE2 零非法前瞻', () => {
  const badRe2 = clientExport.validateExportDraft([sampleLandingJp], {
    format: 'all_platform_yaml',
    customExclude: '(?!foo)bar',
    testUrl: 'ftp://bad.example.com',
    customExitDomains: 'not a valid domain!!!',
  });
  assert.equal(badRe2.ok, false);
  assert.ok(badRe2.errors.length >= 3, '应同时拦截 Go RE2 非法语法、非法测速 URL 和非法域名');

  // 1) YAML custom(JP+KR) + airport 省流模式 + 自定义规则 + 额外防回环 IP + 自定义测速 URL
  const yamlDiy = clientExport.buildAllPlatformYaml([sampleLandingJp, sampleLandingKr], {
    frontSubUrl: 'https://example.com/sub?token=demo_token_only',
    exitFallbackMode: 'custom',
    exitFallbackRegions: ['JP', 'KR'],
    frontRegionMode: 'custom',
    frontRegions: ['HK', 'SG'],
    defaultOutboundMode: 'airport',
    includeOpsChannel: true,
    includeAllManagedIps: true,
    extraManagedIps: ['192.0.2.99'],
    testUrl: 'https://cp.cloudflare.com/generate_204',
    customExitDomains: 'custom-ai.example.com',
    customDirectDomains: 'corp.example.cn',
    customRejectDomains: 'ads.example.net',
  });
  assert.match(yamlDiy, /dialer-proxy: "前置代理"/);
  assert.ok(!yamlDiy.includes('dialer-proxy: "Proxy"'), '自包含全平台 YAML 必须绑定内建「前置代理」防 not found 报错');
  assert.match(yamlDiy, /IP-CIDR,192\.0\.2\.99\/32,🔧 运维通道,no-resolve/);
  assert.match(yamlDiy, /DOMAIN-SUFFIX,custom-ai\.example\.com,落地出口/);
  assert.match(yamlDiy, /DOMAIN-SUFFIX,corp\.example\.cn,DIRECT/);
  assert.match(yamlDiy, /DOMAIN-SUFFIX,ads\.example\.net,REJECT/);
  assert.match(yamlDiy, /url: "https:\/\/cp\.cloudflare\.com\/generate_204"/);
  assert.ok(!/(?:\(\?=|\(\?!|\(\?<=|\(\?<!)/.test(yamlDiy), 'YAML 不得包含 Go RE2 不支持的前瞻/后顾语法');

  // 2) YAML none 模式（仅自建落地）
  const yamlNone = clientExport.buildAllPlatformYaml([sampleLandingJp], {
    frontSubUrl: 'https://example.com/sub?token=demo_token_only',
    exitFallbackMode: 'none',
  });
  const exitSection = yamlNone.slice(yamlNone.indexOf('- name: "落地出口"'), yamlNone.indexOf('- name: "🤖 AI 服务"'));
  assert.ok(!exitSection.includes('use:'), 'none 模式下落地出口不应混入 front_airport');

  // 3) JS custom(JP+KR) VM 实跑验证：落地出口只含日韩备选，绝不含美国节点
  const jsDiy = clientExport.buildBettboxUniversalJs([sampleLandingJp, sampleLandingKr], {
    exitFallbackMode: 'custom',
    exitFallbackRegions: ['JP', 'KR'],
    defaultOutboundMode: 'airport',
    customExitDomains: 'custom-ai.example.com',
  });
  const ctx = {};
  vm.createContext(ctx);
  vm.runInContext(`${jsDiy}\nthis.__main = main;`, ctx);
  const out = ctx.__main({
    proxies: [
      { name: '🇭🇰 香港 1x', type: 'vless', server: '198.51.100.1', port: 443 },
      { name: '🇯🇵 日本 东京 1x', type: 'vless', server: '198.51.100.2', port: 443 },
      { name: '🇰🇷 韩国 首尔 1x', type: 'vless', server: '198.51.100.3', port: 443 },
      { name: '🇺🇸 美国 洛杉矶 1x', type: 'vless', server: '198.51.100.4', port: 443 },
    ],
    'proxy-groups': [],
    rules: [],
  });
  const exitGrp = out['proxy-groups'].find((g) => g.name === '落地出口');
  const mediaGrp = out['proxy-groups'].find((g) => g.name.includes('YouTube'));
  assert.ok(exitGrp.proxies.includes('🇯🇵 日本 东京 1x') && exitGrp.proxies.includes('🇰🇷 韩国 首尔 1x'));
  assert.ok(!exitGrp.proxies.includes('🇺🇸 美国 洛杉矶 1x'), 'JP+KR 定制模式下落地出口不得混入美国节点');
  assert.equal(mediaGrp.proxies[0], '🚀 机场直出', '省流模式下流媒体应优先机场直出');
  assert.ok(out.rules.includes('DOMAIN-SUFFIX,custom-ai.example.com,落地出口'));
});

check('自定义 APP 专属分流与防风控护栏（Bybit 自动避美/港/新、YAML & JS 独立策略组、优先级与进程模式）', () => {
  const sampleUsVps = {
    key: 'vps::vless::me',
    nodeName: 'Demo-US-VPS',
    region: 'US',
    proto: 'vless',
    host: '198.51.100.55',
    port: 8443,
    username: 'me',
    credential: '11111111-4444-4aaa-8bbb-000000000002',
    sni: 'www.microsoft.com',
    publicKey: 'DemoPublicKeyX25519Placeholder1234567890ABCD',
    shortId: 'a1b2c3d4',
  };
  const jpWithKey = { ...sampleLandingJp, key: 'nat_jp::ss::jp', region: 'JP' };
  const krWithKey = { ...sampleLandingKr, key: 'nat_kr::vless::kr', region: 'KR' };
  const allThree = [sampleUsVps, jpWithKey, krWithKey];

  // 1) 预设创建 Bybit 时必须自动排除 US 节点，仅保留安全节点 (JP/KR)
  const bybitRoute = clientExport.createAppRouteFromPreset('bybit', allThree);
  assert.ok(bybitRoute, '应找到 bybit 预设');
  assert.ok(!bybitRoute.landingKeys.includes(sampleUsVps.key), 'Bybit 不应自动绑定 US 节点');
  assert.ok(bybitRoute.landingKeys.includes(jpWithKey.key), 'Bybit 应自动绑定 JP 节点');
  assert.ok(bybitRoute.landingKeys.includes(krWithKey.key), 'Bybit 应自动绑定 KR 节点');

  // 2) 故意把 Bybit 绑定到 US 节点时，必须触发风控预警
  const riskyCheck = clientExport.validateExportDraft(allThree, {
    format: 'all_platform_yaml',
    frontSubUrl: 'https://example.com/sub?token=demo_token_only',
    appRoutes: [{ ...bybitRoute, landingKeys: [sampleUsVps.key], fallbackRegions: ['US'] }],
  });
  assert.equal(riskyCheck.ok, true);
  assert.ok(riskyCheck.warnings.some((w) => w.includes('风控预警') && w.includes('Bybit')), '绑定 US 节点必须弹出 Bybit 风控预警');

  // 3) 绑定纯安全节点（JP/KR NAT + JP/KR/TW 备选）+ 自定义 APP（仅自建锁死，不混机场）+ 快捷模式
  const lockedCustom = {
    id: 'app_custom_broker',
    name: '自定义券商',
    icon: '🏦',
    domains: ['broker.example.com'],
    keywords: ['brokerx'],
    processes: ['BrokerApp.exe'],
    targetMode: 'custom_group',
    landingKeys: [jpWithKey.key],
    fallbackRegions: [],
    blockedRegions: [],
  };
  const jmAirport = clientExport.createAppRouteFromPreset('jmcomic', allThree);
  const safeCheck = clientExport.validateExportDraft(allThree, {
    format: 'all_platform_yaml',
    frontSubUrl: 'https://example.com/sub?token=demo_token_only',
    appRoutes: [bybitRoute, lockedCustom, jmAirport],
  });
  assert.equal(safeCheck.ok, true);
  assert.equal(safeCheck.appRouteCount, 3);
  assert.ok(!safeCheck.warnings.some((w) => w.includes('风控预警')), '安全日韩台绑定不应误报风控预警');

  // 4) 全平台 YAML 输出检查：独立策略组、规则排在 AI/Google 之前、含进程规则时自动启用 strict
  const yamlApp = clientExport.buildAllPlatformYaml(allThree, {
    frontSubUrl: 'https://example.com/sub?token=demo_token_only',
    appRoutes: [bybitRoute, lockedCustom, jmAirport],
  });
  assert.match(yamlApp, /find-process-mode: strict/);
  assert.match(yamlApp, /- name: "🟡 Bybit"/);
  assert.match(yamlApp, /- name: "🏦 自定义券商"/);
  const bybitIdx = yamlApp.indexOf('DOMAIN-SUFFIX,bybit.com,🟡 Bybit');
  const aiIdx = yamlApp.indexOf('DOMAIN-SUFFIX,openai.com,🤖 AI 服务');
  assert.ok(bybitIdx > 0 && aiIdx > bybitIdx, 'APP 专属规则必须优先于通用/AI 规则');
  assert.match(yamlApp, /PROCESS-NAME,BrokerApp\.exe,🏦 自定义券商/);
  assert.match(yamlApp, /DOMAIN-KEYWORD,jmcomic,🚀 机场直出/);
  const brokerBlock = yamlApp.slice(yamlApp.indexOf('- name: "🏦 自定义券商"'), yamlApp.indexOf('- name: "🤖 AI 服务"'));
  assert.ok(!brokerBlock.includes('use:'), '未选备选国家时自定义 APP 策略组不得混入机场节点');

  // 5) Bettbox JS VM 实跑验证：🟡 Bybit 策略组绝对不含美国/香港/新加坡节点
  const jsApp = clientExport.buildBettboxUniversalJs(allThree, {
    appRoutes: [bybitRoute, lockedCustom, jmAirport],
  });
  const appCtx = {};
  vm.createContext(appCtx);
  vm.runInContext(`${jsApp}\nthis.__main = main;`, appCtx);
  const appOut = appCtx.__main({
    proxies: [
      { name: '🇺🇸 美国 洛杉矶 1x', type: 'vless', server: '198.51.100.1', port: 443 },
      { name: '🇭🇰 香港 1x', type: 'vless', server: '198.51.100.2', port: 443 },
      { name: '🇸🇬 新加坡 1x', type: 'vless', server: '198.51.100.3', port: 443 },
      { name: '🇯🇵 日本 东京 1x', type: 'vless', server: '198.51.100.4', port: 443 },
      { name: '🇹🇼 台湾 台北 1x', type: 'vless', server: '198.51.100.5', port: 443 },
      { name: '🇰🇷 韩国 首尔 1x', type: 'vless', server: '198.51.100.6', port: 443 },
    ],
    'proxy-groups': [],
    rules: [],
  });
  const bybitGrp = appOut['proxy-groups'].find((g) => g.name === '🟡 Bybit');
  const brokerGrp = appOut['proxy-groups'].find((g) => g.name === '🏦 自定义券商');
  assert.ok(bybitGrp, 'JS 输出应包含 🟡 Bybit 策略组');
  assert.ok(bybitGrp.proxies.includes('落地-JP-Demo-NAT(链式)'));
  assert.ok(bybitGrp.proxies.includes('🇯🇵 日本 东京 1x') && bybitGrp.proxies.includes('🇹🇼 台湾 台北 1x'));
  assert.ok(!bybitGrp.proxies.includes('落地-Demo-US-VPS(链式)'), '🟡 Bybit 严禁混入美国自建 VPS');
  assert.ok(!bybitGrp.proxies.includes('🇺🇸 美国 洛杉矶 1x'), '🟡 Bybit 严禁混入美国机场节点');
  assert.ok(!bybitGrp.proxies.includes('🇭🇰 香港 1x'), '🟡 Bybit 严禁混入香港机场节点');
  assert.ok(!bybitGrp.proxies.includes('🇸🇬 新加坡 1x'), '🟡 Bybit 严禁混入新加坡机场节点');
  assert.deepEqual(Array.from(brokerGrp.proxies), ['落地-JP-Demo-NAT(链式)'], '仅锁自建节点时自定义 APP 策略组应严格纯净');
  assert.equal(appOut['find-process-mode'], 'strict');
  assert.ok(appOut.rules.includes('DOMAIN-SUFFIX,bybit.com,🟡 Bybit'));
  assert.ok(appOut.rules.includes('DOMAIN-SUFFIX,byd3c3.com,🟡 Bybit'), '必须拦截 Bybit 轮换域名 byd3c3.com');
  assert.ok(appOut.rules.includes('DOMAIN-KEYWORD,bybit,🟡 Bybit'));
  assert.ok(appOut.rules.includes('RULE-SET,app_bybit,🟡 Bybit'), '应挂载官方每日更新 geosite/bybit.mrs');
  assert.ok(appOut['rule-providers'].app_bybit?.url.endsWith('geosite/bybit.mrs'));
  assert.match(yamlApp, /DOMAIN-SUFFIX,byd3c3\.com,🟡 Bybit/);
  assert.match(yamlApp, /RULE-SET,app_bybit,🟡 Bybit/);
  assert.match(yamlApp, /geosite\/bybit\.mrs/);
});

check('Bettbox 覆写 JS 在 VM 沙箱实跑通过，高倍率过滤精准放行 <=1x 且剔除 >1x', () => {
  const jsCode = clientExport.buildBettboxUniversalJs([sampleLandingJp, sampleLandingKr], {
    excludeHighMult: true,
    preferApac: true,
    customExclude: '1💎',
  });
  const ctx = {};
  vm.createContext(ctx);
  vm.runInContext(`${jsCode}\nthis.__main = main;`, ctx);

  const mockAirportNodes = [
    { name: '🇭🇰 香港 0.01x 省流', type: 'vless', server: '198.51.100.1', port: 443 },
    { name: '🇹🇼 台湾 0.5倍率', type: 'vless', server: '198.51.100.2', port: 443 },
    { name: '🇯🇵 日本 0.9x 神秘优化', type: 'vless', server: '198.51.100.3', port: 443 },
    { name: '🇸🇬 新加坡 1x 💎', type: 'vless', server: '198.51.100.4', port: 443 },
    { name: '🇰🇷 韩国 1.0x 原生', type: 'vless', server: '198.51.100.5', port: 443 },
    { name: '🇭🇰 香港 100Mbps', type: 'vless', server: '198.51.100.6', port: 443 },
    { name: '🇺🇸 美国 1x 欧美节点', type: 'vless', server: '198.51.100.15', port: 443 },
    { name: '🇯🇵 日本家宽1💎', type: 'hysteria2', server: '198.51.100.7', port: 443 },
    { name: '🇭🇰 香港 IPLC 1.05x', type: 'vless', server: '198.51.100.8', port: 443 },
    { name: '🇯🇵 东京专线 1.5x', type: 'vless', server: '198.51.100.9', port: 443 },
    { name: '🇸🇬 专线 2倍率', type: 'vless', server: '198.51.100.11', port: 443 },
    { name: '🇭🇰 香港 ×3', type: 'vless', server: '198.51.100.12', port: 443 },
    { name: '🇯🇵 高倍 8.0x', type: 'vless', server: '198.51.100.13', port: 443 },
    { name: '剩余流量：999 GB', type: 'ss', server: '198.51.100.14', port: 443 },
  ];

  const out = ctx.__main({ proxies: mockAirportNodes, 'proxy-groups': [], rules: [] });
  const frontAuto = out['proxy-groups'].find((g) => g.name.includes('前置测速'));
  assert.ok(frontAuto, '应生成前置测速组');
  const kept = new Set(frontAuto.proxies);

  for (const okName of [
    '🇭🇰 香港 0.01x 省流',
    '🇹🇼 台湾 0.5倍率',
    '🇯🇵 日本 0.9x 神秘优化',
    '🇸🇬 新加坡 1x 💎',
    '🇰🇷 韩国 1.0x 原生',
    '🇭🇰 香港 100Mbps',
  ]) {
    assert.ok(kept.has(okName), `应保留 <=1x 亚太前置节点: ${okName}`);
  }
  for (const dropName of [
    '🇺🇸 美国 1x 欧美节点',
    '🇯🇵 日本家宽1💎',
    '🇭🇰 香港 IPLC 1.05x',
    '🇯🇵 东京专线 1.5x',
    '🇸🇬 专线 2倍率',
    '🇭🇰 香港 ×3',
    '🇯🇵 高倍 8.0x',
    '剩余流量：999 GB',
  ]) {
    assert.ok(!kept.has(dropName), `应排除非亚太/>1x/信息/自定义正则节点: ${dropName}`);
  }
});

await checkAsync('Demo Mock 核心指令（含 v1.1.0 整组测速与导出预设）运行零异常', async () => {
  demoMod.resetDemoState();
  const cfg = await demoMod.demoInvoke('get_config');
  assert.equal(cfg.ok, true);
  assert.equal(cfg.config.region, 'US');
  assert.ok(Array.isArray(cfg.config.exportPresets));

  const saved = await demoMod.demoInvoke('save_export_presets', {
    presets: [{ id: 'p1', name: 'Test', format: 'yaml', landingKeys: [], subscriptionUrl: '', excludeHighMultiplier: true, customExcludeRegex: '' }],
  });
  assert.equal(saved.ok, true);
  assert.equal(saved.exportPresets.length, 1);

  const grpDelay = await demoMod.demoInvoke('test_mihomo_group_delay', { group: 'Proxy', testUrl: 'https://cp.cloudflare.com/generate_204', timeoutMs: 3000 });
  assert.equal(grpDelay.ok, true);
  assert.ok(grpDelay.testedCount >= 4);

  const rulesRes = await demoMod.demoInvoke('get_mihomo_rules');
  assert.equal(rulesRes.ok, true);
  assert.ok(Array.isArray(rulesRes.rules) && rulesRes.rules.length > 0);
  assert.ok(Array.isArray(rulesRes.providers) && rulesRes.providers.length > 0);

  const allUsers = await demoMod.demoInvoke('get_all_nodes_users');
  assert.equal(allUsers.ok, true);
  assert.equal(allUsers.nodes[0].region, 'US');

  // v1.3.0: 持久化账本、配额与远端隧道面板演示命令回归
  const qRes = await demoMod.demoInvoke('save_member_quota', { nodeId: 'vps_main', username: 'Alice', quotaGb: 250 });
  assert.equal(qRes.ok, true);
  assert.equal(qRes.memberQuotasGb['vps_main::Alice'], 250);
  const lRes = await demoMod.demoInvoke('manage_node_ledger', { nodeId: 'vps_main', action: 'reset_user', username: 'Alice', scope: 'all' });
  assert.equal(lRes.ok, true);
  const pRes = await demoMod.demoInvoke('open_remote_singbox_panel', { nodeId: 'vps_main', theme: 'light' });
  assert.equal(pRes.ok, true);
  const pollRes = await demoMod.demoInvoke('poll_remote_singbox_panel', { nodeId: 'vps_main', includeRules: true });
  assert.equal(pollRes.ok, true);

  // v1.4.0: 交互终端 PTY 与快捷命令持久化演示回归
  const snipRes = await demoMod.demoInvoke('save_terminal_snippets', {
    snippets: [{ id: 's1', title: 'sb 面板', command: 'sb', scope: 'all' }],
  });
  assert.equal(snipRes.ok, true);
  assert.equal(snipRes.terminalSnippets.length, 1);
  const ptyRes = await demoMod.demoInvoke('pty_open', { nodeId: 'vps_main', cols: 110, rows: 30 });
  assert.equal(ptyRes.ok, true);
  assert.ok(ptyRes.sessionId);
  assert.equal((await demoMod.demoInvoke('pty_write', { sessionId: ptyRes.sessionId, data: 'sb\r' })).ok, true);
  assert.equal((await demoMod.demoInvoke('pty_resize', { sessionId: ptyRes.sessionId, cols: 120, rows: 36 })).ok, true);
  assert.equal((await demoMod.demoInvoke('pty_close', { sessionId: ptyRes.sessionId })).ok, true);
});

check('v1.3.0: SS-2022 EIH 多用户链接/YAML 拼装与根域名提取器回归', () => {
  assert.equal(formatMod.extractRootDomain('ws2.byd3c3.com'), 'byd3c3.com');
  assert.equal(formatMod.extractRootDomain('api.sub.example.co.uk:443'), 'example.co.uk');
  assert.equal(formatMod.extractRootDomain('203.0.113.21'), '');
  assert.equal(formatMod.extractRootDomain(''), '');

  const eihPass = 'AAAAAAAAAAAAAAAAAAAAAA==:BBBBBBBBBBBBBBBBBBBBBB==';
  const ssInb = {
    tag: 'ss2022-demo',
    type: 'shadowsocks',
    listenPort: 25000,
    method: '2022-blake3-aes-128-gcm',
    password: 'AAAAAAAAAAAAAAAAAAAAAA==',
    usersDetail: [{ name: 'DemoUserA', username: 'DemoUserA', password: eihPass, userPassword: 'BBBBBBBBBBBBBBBBBBBBBB==' }],
  };
  const ssLink = formatMod.buildStandardNodeLink(ssInb, '203.0.113.21', '', 'DemoNAT', ssInb.usersDetail[0]);
  assert.ok(ssLink.startsWith('ss://'), '应生成标准 ss:// 链接');
  const b64Part = ssLink.slice(5, ssLink.indexOf('@')).replace(/-/g, '+').replace(/_/g, '/');
  const decoded = Buffer.from(b64Part, 'base64').toString('utf8');
  assert.equal(decoded, `2022-blake3-aes-128-gcm:${eihPass}`);

  const ssYaml = formatMod.buildMihomoYaml(ssInb, '203.0.113.21', '', 'DemoNAT', ssInb.usersDetail[0], '前置代理');
  assert.match(ssYaml, /type:\s*ss/);
  assert.match(ssYaml, /cipher:\s*"2022-blake3-aes-128-gcm"/);
  assert.ok(ssYaml.includes(`password: "${eihPass}"`), 'Mihomo YAML 必须完整保留 server_psk:user_psk');
});

const nodePoolMod = await import(pathToFileURL(path.join(SRC_DIR, 'utils', 'node-pool.js')).href);
check('节点池只含已绑定的机器，统一 VPS 判定遵守 SSH 与 Python 能力', () => {
  const legacy = { id: 'legacy', publicIp: '203.0.113.4', sshPort: 22 };
  const vps = { ...legacy, id: 'extra', nodeRole: 'vps', topologyRole: 'landing', priceCny: 60,
    monthlyQuotaGB: 500, providerProfileId: 'account', billingIncludedInAccount: true };
  const cfg = { host: ' ', natNodes: [legacy, vps] };
  assert.equal(nodePoolMod.isPrimaryBound(cfg), false);
  assert.deepEqual(nodePoolMod.normalizeNodePool({}), []);
  assert.deepEqual(nodePoolMod.normalizeNodePool(cfg).map((n) => n.id), ['legacy', 'extra']);
  assert.equal(nodePoolMod.isUnifiedVpsNode(cfg, 'vps_main'), false);
  assert.equal(nodePoolMod.isUnifiedVpsNode(cfg, 'extra'), true);
  assert.equal(nodePoolMod.isUnifiedVpsNode(cfg, 'extra', new Set(['extra'])), false);
  assert.equal(nodePoolMod.isUnifiedVpsNode(cfg, 'legacy'), false);
  for (const patch of [{ publicIp: '' }, { sshPort: 0 }]) {
    assert.equal(nodePoolMod.isUnifiedVpsNode({ natNodes: [{ ...vps, ...patch }] }, 'extra'), false);
  }
  cfg.host = '198.51.100.7';
  assert.equal(nodePoolMod.isPrimaryBound(cfg), true);
  assert.equal(nodePoolMod.isUnifiedVpsNode(cfg, 'vps_main'), true);
  const normalized = nodePoolMod.getManagedNode(cfg, 'extra');
  for (const key of ['topologyRole', 'monthlyQuotaGB', 'priceCny', 'providerProfileId', 'billingIncludedInAccount']) {
    assert.equal(normalized[key], vps[key]);
  }
});

check('智能粘贴支持七种链接、两种 SS 编码、IPv6 和两种 SSH 参数顺序', () => {
  const parse = nodePoolMod.parseQuickImportText;
  for (const kind of ['vless', 'trojan', 'ss', 'socks', 'socks5', 'hy2', 'hysteria2']) {
    const link = kind + '://demo@example.com:8443?pbk=demo-public#' + encodeURIComponent('测试机');
    assert.deepEqual(parse(link).fields, { publicIp: 'example.com', servicePort: 8443,
      name: '测试机', realityPublicKey: 'demo-public', shareLink: link });
    assert.equal(parse(link).kind, kind);
  }
  const ss = 'ss://' + Buffer.from('method:demo@203.0.113.5:8388').toString('base64url') + '#legacy';
  assert.equal(parse(ss).fields.publicIp, '203.0.113.5');
  assert.equal(parse('ss://' + btoa('method:demo') + '@example.com:8388').fields.servicePort, 8388);
  for (const raw of ['ssh -p 35174 root@203.0.113.10', 'ssh root@203.0.113.10 -p 35174', 'root@203.0.113.10:35174']) {
    assert.deepEqual(parse(raw).fields, { sshUser: 'root', publicIp: '203.0.113.10', sshPort: 35174 });
  }
  assert.equal(parse('ssh admin@[::ffff:203.0.113.10]').fields.publicIp, '::ffff:203.0.113.10');
  for (const bad of ['', 'ssh -p 0 root@example.com', 'ssh root@example.com -p 65536', 'ssh -o Foo=bar example.com',
    'ssh root@example.com;echo', 'ssh example.com\nunexpected', 'vless://demo@example.com:70000']) {
    assert.equal(parse(bad).matched, false);
  }
});

check('方案引用按完整节点 ID 扫描前置和落地；月费账单按周期与关联标识去重', () => {
  const cfg = { host: '198.51.100.31', priceCny: 120, billingCycle: 'yearly',
    providerAccounts: [{ category: 'airport', priceCny: 90, billingCycle: 'quarterly' }, { category: 'nat', priceCny: 5 }],
    natNodes: [{ nodeRole: 'vps', id: 'v', priceCny: 40 }, { id: 'n', priceCny: 5, billingIncludedInAccount: true }],
    exportPresets: [{ name: '前置', nodeKeys: ['v1::a'], frontNodeKeys: ['v::a'] }, { name: '落地', nodeKeys: ['v::b'] },
      { name: '双用', nodeKeys: ['v::a'], frontNodeKeys: ['v::b'] }, { name: 'APP路由', nodeKeys: [], appRoutes: [{ landingKeys: ['v::c'] }] },
      { name: '近似 ID', nodeKeys: ['vv::a'] }] };
  assert.deepEqual(nodePoolMod.findPresetsReferencingNode(cfg, 'v'), ['前置', '落地', '双用', 'APP路由']);
  assert.deepEqual(nodePoolMod.calcDeduplicatedMonthlyCost(cfg), {
    monthlyTotal: 85, yearlyTotal: 1020, airportCost: 30, vpsCost: 50, natCost: 5, dedupedCount: 1,
  });
  cfg.billingIncludedInAccount = true;
  assert.equal(nodePoolMod.calcDeduplicatedMonthlyCost(cfg).dedupedCount, 2);
  cfg.host = '';
  assert.equal(nodePoolMod.calcDeduplicatedMonthlyCost(cfg).monthlyTotal, 75);
  assert.equal(nodePoolMod.calcDeduplicatedMonthlyCost(cfg).dedupedCount, 1);
});

await checkAsync('Demo 新 SSH IPC 使用显式目标、拒绝非法输入，探测不改变配置', async () => {
  demoMod.resetDemoState();
  const run = demoMod.demoInvoke;
  const before = (await run('get_config')).config;
  assert.ok((await run('launch_ssh_wizard')).ok);
  assert.ok((await run('launch_ssh_wizard', { nodeId: 'nat_demo_jp' })).ok);
  const target = { host: '203.0.113.10', sshPort: 35174, user: 'admin' };
  assert.ok((await run('launch_ssh_wizard', target)).ok);
  const { data } = await run('probe_ssh_quick_fill', target);
  for (const field of ['os', 'arch', 'singboxVersion', 'servicePort', 'sni', 'singboxConfigPath', 'realityPublicKey']) assert.ok(data[field]);
  for (const cmd of ['probe_ssh_quick_fill', 'launch_ssh_wizard']) {
    await assert.rejects(run(cmd, { ...target, host: 'example.com&echo' }));
    await assert.rejects(run(cmd, { ...target, sshPort: 0 }));
  }
  assert.deepEqual((await run('get_config')).config, before);
});

await checkAsync('扩展 VPS 日志、连接、审计配置和账本按节点隔离，用户矩阵保留真实角色', async () => {
  demoMod.resetDemoState();
  const run = demoMod.demoInvoke;
  const nodeId = 'vps_demo_3xui';
  const initial = (await run('get_audit')).data;
  await run('configure_audit', { nodeId, enable: false, logLevel: 'error' });
  await run('close_vps_conn', { nodeId, id: '__ALL__' });
  await run('manage_node_ledger', { nodeId, action: 'install' });
  const extra = (await run('get_audit', { nodeId })).data;
  assert.equal(extra.enabled, false);
  assert.equal(extra.logLevel, 'error');
  assert.equal(extra.ledger.active, true);
  assert.ok(extra.configuredUsers.includes('Kenji'));
  const main = (await run('get_audit')).data;
  assert.equal(main.enabled, initial.enabled);
  assert.equal(main.connections.length, initial.connections.length);
  const cfg = (await run('get_config')).config;
  const machine = nodePoolMod.getManagedNode(cfg, nodeId);
  assert.ok((await run('get_logs', { nodeId, lines: 100 })).logs.includes(machine.host));
  assert.ok((await run('get_logs')).logs.includes(cfg.host));
  assert.ok((await run('run_service_action', { nodeId, action: 'status' })).output.includes(machine.name));
  const matrix = (await run('get_all_nodes_users')).nodes;
  assert.ok(matrix.some((n) => n.nodeId === nodeId && n.nodeRole === 'vps' && n.topologyRole === 'front'));
  assert.ok(matrix.some((n) => n.nodeRole === 'nat'));
  await assert.rejects(run('get_audit', { nodeId: 'unknown' }));
});

await checkAsync('Demo 主副互换、空位提升、解绑和导出引用保持机器身份', async () => {
  demoMod.resetDemoState();
  const run = demoMod.demoInvoke;
  const cfg = (await run('get_config')).config;
  const target = cfg.natNodes[1];
  const preset = { name: '路由', nodeKeys: [target.id + '::b'], frontNodeKeys: ['vps_main::a'] };
  await run('save_export_presets', { presets: [preset] });
  await assert.rejects(run('promote_node_to_primary', { nodeId: 'nat_demo_jp' }));
  const swap = await run('promote_node_to_primary', { nodeId: target.id });
  assert.equal(swap.config.host, target.publicIp);
  assert.equal(swap.config.billingCycle, target.billingCycle);
  assert.equal(swap.config.natNodes[1].id, swap.demotedNodeId);
  assert.equal(swap.config.natNodes[1].publicIp, cfg.host);
  assert.deepEqual(swap.config.exportPresets[0].frontNodeKeys, [swap.demotedNodeId + '::a']);
  assert.deepEqual(swap.config.exportPresets[0].nodeKeys, ['vps_main::b']);
  assert.ok((await run('get_all_nodes_users')).nodes[0].inbounds.some((i) => i.tag === 'hy2-sui-8443'));
  const cleared = (await run('unbind_primary_vps')).config;
  assert.equal(cleared.host, '');
  for (const field of ['keyPath', 'providerAccounts', 'natNodes', 'terminalSnippets', 'exportPresets', 'mihomoApiUrl']) {
    assert.deepEqual(cleared[field], swap.config[field]);
  }
  assert.ok(!(await run('get_all_nodes_users')).nodes.some((n) => n.nodeId === 'vps_main'));
  const promoted = await run('promote_node_to_primary', { nodeId: swap.demotedNodeId });
  assert.equal(promoted.demotedNodeId, null);
  assert.equal(promoted.config.host, cfg.host);
  assert.equal(promoted.config.natNodes.length, cfg.natNodes.length - 1);
  assert.deepEqual(promoted.config.exportPresets[0].nodeKeys, []);
  assert.deepEqual(promoted.config.exportPresets[0].frontNodeKeys, ['vps_main::a']);
  demoMod.resetDemoState();
});

await checkAsync('v1.5.0: 多机多厂家节点池、动态 NAT 出口发现、能力探测与 11 协议导出回归', async () => {
  // 1) 多机节点池归一化与角色/厂家过滤（兼容无 nodeRole 的旧版 natNodes）
  const pool = nodePoolMod.normalizeNodePool({
    name: 'Main-US',
    region: 'US',
    host: '198.51.100.10',
    providerName: 'CloudA',
    natNodes: [
      { id: 'vps_sg', name: 'SG-3xui', region: 'SG', nodeRole: 'vps', providerName: 'CloudB', publicIp: '198.51.100.20', sshPort: 22 },
      { id: 'nat_jp', name: 'JP-Legacy', region: 'JP', providerProfileId: 'nat_main', publicIp: '203.0.113.21', sshPort: 22222 },
    ],
  });
  assert.equal(pool.length, 3);
  assert.equal(nodePoolMod.filterNodePool(pool, { role: 'vps' }).length, 2);
  assert.equal(nodePoolMod.filterNodePool(pool, { role: 'nat' }).length, 1);
  assert.equal(nodePoolMod.filterNodePool(pool, { provider: 'CloudB' }).length, 1);
  assert.ok(nodePoolMod.listProviders({ name: 'Main-US', providerName: 'CloudA', natNodes: [{ id: 'a', providerName: 'CloudB' }] }).includes('CloudB'));

  // 2) 动态出口发现、国旗推断与命令注入防护
  assert.equal(nodePoolMod.isValidExitCode('uk_lon_01'), true);
  assert.equal(nodePoolMod.isValidExitCode('us;rm -rf /'), false);
  assert.equal(nodePoolMod.isValidExitCode('../etc'), false);
  assert.equal(nodePoolMod.inferExitFlag('uk', 'UK Residential'), '🇬🇧');
  const known = new Set(['us', 'jp']);
  const exits = nodePoolMod.normalizeDynamicExits(
    { kind: 'global', currentExitCode: 'jp', exits: [{ code: 'us', label: 'US' }, { code: 'uk', label: 'UK Home', multiplier: '1.5x' }] },
    [{ code: 'tw', label: 'TW HiNet', reachable: true, ms: 42 }],
    known,
  );
  assert.equal(exits.find((e) => e.code === 'uk')?.isNew, true, '新发现的 uk 出口必须标记 isNew');
  assert.equal(exits.find((e) => e.code === 'tw')?.isNew, true, '从延迟探针合并的 tw 出口必须标记 isNew');
  assert.equal(exits.find((e) => e.code === 'us')?.isNew, false, '已知 us 出口不应误标 isNew');

  // 3) 多引擎动态协议解析（s-ui / 3x-ui / sb-script）
  const suiProtos = nodePoolMod.resolveSupportedProtocols({ engineType: 's-ui' }, []);
  assert.ok(suiProtos.some((p) => p.id === 'anytls') && suiProtos.some((p) => p.id === 'wireguard'), 's-ui 应解锁 anytls 与 wireguard');
  const xuiProtos = nodePoolMod.resolveSupportedProtocols({ engineType: '3x-ui' }, []);
  assert.ok(xuiProtos.some((p) => p.id === 'hysteria2') && xuiProtos.some((p) => p.id === 'vmess'), '3x-ui 应解锁 hysteria2 与 vmess');

  // 4) 全协议分享链接与 Mihomo YAML 导出（vmess / trojan / hysteria2 / tuic / anytls / wireguard）
  const protoCases = [
    { type: 'vmess', prefix: 'vmess://', yamlType: 'vmess', user: { uuid: '11111111-4444-4aaa-8bbb-000000000011' } },
    { type: 'trojan', prefix: 'trojan://', yamlType: 'trojan', user: { password: 'demo_trojan_pass' } },
    { type: 'hysteria2', prefix: 'hysteria2://', yamlType: 'hysteria2', user: { password: 'demo_hy2_pass' } },
    { type: 'tuic', prefix: 'tuic://', yamlType: 'tuic', user: { uuid: '11111111-4444-4aaa-8bbb-000000000022', password: 'demo_tuic_pass' } },
    { type: 'anytls', prefix: 'anytls://', yamlType: 'anytls', user: { password: 'demo_anytls_pass' } },
    { type: 'wireguard', prefix: 'wireguard://', yamlType: 'wireguard', user: { password: 'demo_wg_key_placeholder' } },
  ];
  for (const tc of protoCases) {
    const inb = { tag: `${tc.type}-in`, type: tc.type, listenPort: 24443, sni: 'www.microsoft.com', usersDetail: [tc.user] };
    const link = formatMod.buildStandardNodeLink(inb, '198.51.100.30', '', 'DemoMulti', tc.user);
    assert.ok(link.startsWith(tc.prefix), `${tc.type} 链接应以 ${tc.prefix} 开头，实际: ${link}`);
    const yaml = formatMod.buildMihomoYaml(inb, '198.51.100.30', '', 'DemoMulti', tc.user, '前置代理');
    assert.match(yaml, new RegExp(`type:\\s*${tc.yamlType}`), `${tc.type} Mihomo YAML 应包含 type: ${tc.yamlType}`);
  }

  // 5) Demo Mock 能力探测与动态新出口发现 + 切换闭环
  demoMod.resetDemoState();
  const cap3x = await demoMod.demoInvoke('probe_node_capabilities', { nodeId: 'vps_demo_3xui' });
  assert.equal(cap3x.ok, true);
  assert.equal(cap3x.engineType, '3x-ui');
  assert.ok(cap3x.supportedProtocols.includes('hysteria2'));

  const capSui = await demoMod.demoInvoke('probe_node_capabilities', { nodeId: 'vps_demo_sui' });
  assert.equal(capSui.ok, true);
  assert.equal(capSui.engineType, 's-ui');
  assert.ok(capSui.supportedProtocols.includes('anytls'));

  const extDisc = await demoMod.demoInvoke('get_nat_exit_status', { nodeId: 'nat_demo_global', discoverNew: true });
  assert.equal(extDisc.ok, true);
  assert.ok(extDisc.exits.some((e) => e.code === 'uk'), '同步出口应动态发现宿主机新增的 uk 出口');
  const swUk = await demoMod.demoInvoke('switch_nat_exit_cmd', { nodeId: 'nat_demo_global', exitCode: 'uk' });
  assert.equal(swUk.ok, true);
  assert.equal(swUk.currentExitCode, 'uk');
});

console.log('\n=== [3/4] 离线 QR Code ISO/IEC 18004 全链路解码闭环验证 ===');
const qrMod = await import(pathToFileURL(path.join(SRC_DIR, 'utils', 'qrcode.js')).href);

// 独立 ISO/IEC 18004 解码校验器（不共享 qrcode.js 内部状态，从渲染后的 SVG path 反向重建矩阵并校验 BCH + RS 伴随式 + 还原原文）
const GF_EXP = new Uint8Array(512);
const GF_LOG = new Uint8Array(256);
(() => {
  let x = 1;
  for (let i = 0; i < 255; i += 1) {
    GF_EXP[i] = x;
    GF_LOG[x] = i;
    x <<= 1;
    if (x & 0x100) x ^= 0x11d;
  }
  for (let i = 255; i < 512; i += 1) GF_EXP[i] = GF_EXP[i - 255];
})();
const gfMul = (a, b) => (a === 0 || b === 0 ? 0 : GF_EXP[GF_LOG[a] + GF_LOG[b]]);

const ISO_VER_L = [
  null,
  [19, 7, 1, 19, 0, 0],
  [34, 10, 1, 34, 0, 0],
  [55, 15, 1, 55, 0, 0],
  [80, 20, 1, 80, 0, 0],
  [108, 26, 1, 108, 0, 0],
  [136, 18, 2, 68, 0, 0],
  [156, 20, 2, 78, 0, 0],
  [194, 24, 2, 97, 0, 0],
  [232, 30, 2, 116, 0, 0],
  [274, 18, 2, 68, 2, 69],
  [324, 20, 4, 81, 0, 0],
  [370, 24, 2, 92, 2, 93],
  [428, 26, 4, 107, 0, 0],
  [461, 30, 3, 115, 1, 116],
  [523, 22, 5, 87, 1, 88],
  [589, 24, 5, 98, 1, 99],
];
const ISO_ALIGN = [
  [], [], [6, 18], [6, 22], [6, 26], [6, 30], [6, 34],
  [6, 22, 38], [6, 24, 42], [6, 26, 46], [6, 28, 50], [6, 30, 54],
  [6, 32, 58], [6, 34, 62], [6, 26, 46, 66], [6, 26, 48, 70], [6, 26, 50, 74],
];

function decodeQrSvgStrict(svg) {
  const vbMatch = svg.match(/viewBox="0 0 (\d+) (\d+)"/);
  assert.ok(vbMatch && vbMatch[1] === vbMatch[2], '无效 viewBox');
  const vb = Number(vbMatch[1]);
  const margin = 4;
  const size = vb - margin * 2;
  const ver = (size - 17) / 4;
  assert.ok(Number.isInteger(ver) && ver >= 1 && ver <= 16, `异常版本 size=${size}`);

  const grid = Array.from({ length: size }, () => new Uint8Array(size));
  const pathMatch = svg.match(/<path d="([^"]+)"/);
  assert.ok(pathMatch, '缺少 path 数据');
  for (const seg of pathMatch[1].matchAll(/M(\d+),(\d+)h(\d+)v1h-\d+z/g)) {
    const x = Number(seg[1]) - margin;
    const y = Number(seg[2]) - margin;
    const w = Number(seg[3]);
    assert.ok(x >= 0 && y >= 0 && x + w <= size && y < size, '绘制越出静区边界');
    for (let dx = 0; dx < w; dx += 1) grid[y][x + dx] = 1;
  }

  // 校验 3 个定位符 + 暗模块 + 时序线
  assert.equal(grid[size - 8][8], 1, '暗模块必须为 1');
  for (let i = 8; i < size - 8; i += 1) {
    assert.equal(grid[6][i], i % 2 === 0 ? 1 : 0, `水平时序线错误 col=${i}`);
    assert.equal(grid[i][6], i % 2 === 0 ? 1 : 0, `垂直时序线错误 row=${i}`);
  }

  // 读取两份 Format Info 并验证一致 & BCH(15,5) 有效
  let f1 = 0;
  for (const [r, c] of [[8, 0], [8, 1], [8, 2], [8, 3], [8, 4], [8, 5], [8, 7], [8, 8], [7, 8], [5, 8], [4, 8], [3, 8], [2, 8], [1, 8], [0, 8]]) {
    f1 = (f1 << 1) | grid[r][c];
  }
  let f2 = 0;
  for (let i = 0; i < 7; i += 1) f2 = (f2 << 1) | grid[size - 1 - i][8];
  for (let i = 0; i < 8; i += 1) f2 = (f2 << 1) | grid[8][size - 8 + i];
  assert.equal(f1, f2, `两份格式信息不一致: ${f1.toString(2)} vs ${f2.toString(2)}`);

  const rawFmt = f1 ^ 0x5412;
  let rem = rawFmt;
  for (let i = 14; i >= 10; i -= 1) if ((rem >> i) & 1) rem ^= 0x537 << (i - 10);
  assert.equal(rem, 0, 'Format Info BCH 校验失败');
  const eccLevel = (rawFmt >> 13) & 3;
  const mask = (rawFmt >> 10) & 7;
  assert.equal(eccLevel, 0b01, '应为 ECC Level L');

  // 标记功能区
  const isFunc = Array.from({ length: size }, () => new Uint8Array(size));
  const markRect = (r0, c0, r1, c1) => {
    for (let r = Math.max(0, r0); r <= Math.min(size - 1, r1); r += 1) {
      for (let c = Math.max(0, c0); c <= Math.min(size - 1, c1); c += 1) isFunc[r][c] = 1;
    }
  };
  markRect(0, 0, 8, 8);
  markRect(0, size - 8, 8, size - 1);
  markRect(size - 8, 0, size - 1, 8);
  for (let i = 0; i < size; i += 1) { isFunc[6][i] = 1; isFunc[i][6] = 1; }
  for (const r of ISO_ALIGN[ver]) {
    for (const c of ISO_ALIGN[ver]) {
      if ((r === 6 && c === 6) || (r === 6 && c === size - 7) || (r === size - 7 && c === 6)) continue;
      markRect(r - 2, c - 2, r + 2, c + 2);
    }
  }
  if (ver >= 7) {
    markRect(size - 11, 0, size - 9, 5);
    markRect(0, size - 11, 5, size - 9);
  }

  const maskFn = (r, c) => {
    switch (mask) {
      case 0: return (r + c) % 2 === 0;
      case 1: return r % 2 === 0;
      case 2: return c % 3 === 0;
      case 3: return (r + c) % 3 === 0;
      case 4: return (Math.floor(r / 2) + Math.floor(c / 3)) % 2 === 0;
      case 5: return ((r * c) % 2) + ((r * c) % 3) === 0;
      case 6: return (((r * c) % 2) + ((r * c) % 3)) % 2 === 0;
      default: return (((r + c) % 2) + ((r * c) % 3)) % 2 === 0;
    }
  };

  // 提取全部比特并拼回码字
  const rawBits = [];
  for (let right = size - 1; right >= 1; right -= 2) {
    if (right === 6) right = 5;
    const upward = ((right + 1) & 2) === 0;
    for (let step = 0; step < size; step += 1) {
      const r = upward ? size - 1 - step : step;
      for (let dx = 0; dx < 2; dx += 1) {
        const c = right - dx;
        if (isFunc[r][c]) continue;
        rawBits.push(grid[r][c] ^ (maskFn(r, c) ? 1 : 0));
      }
    }
  }

  const [totalData, ecLen, g1Cnt, g1Len, g2Cnt, g2Len] = ISO_VER_L[ver];
  const totalBlocks = g1Cnt + g2Cnt;
  const totalCw = totalData + ecLen * totalBlocks;
  const cw = [];
  for (let i = 0; i < totalCw; i += 1) {
    let b = 0;
    for (let k = 0; k < 8; k += 1) b = (b << 1) | rawBits[i * 8 + k];
    cw.push(b);
  }

  // 反交织并校验每个 RS 块的所有伴随式 S_j = P(α^j) == 0
  const blocks = [];
  for (let i = 0; i < g1Cnt; i += 1) blocks.push(new Uint8Array(g1Len + ecLen));
  for (let i = 0; i < g2Cnt; i += 1) blocks.push(new Uint8Array(g2Len + ecLen));
  let ptr = 0;
  const maxD = Math.max(g1Len, g2Len);
  for (let i = 0; i < maxD; i += 1) {
    for (let b = 0; b < blocks.length; b += 1) {
      const dLen = b < g1Cnt ? g1Len : g2Len;
      if (i < dLen) blocks[b][i] = cw[ptr++];
    }
  }
  for (let i = 0; i < ecLen; i += 1) {
    for (let b = 0; b < blocks.length; b += 1) {
      const dLen = b < g1Cnt ? g1Len : g2Len;
      blocks[b][dLen + i] = cw[ptr++];
    }
  }

  const dataStream = [];
  for (let b = 0; b < blocks.length; b += 1) {
    const blk = blocks[b];
    for (let s = 0; s < ecLen; s += 1) {
      let syn = 0;
      const root = GF_EXP[s];
      for (let i = 0; i < blk.length; i += 1) syn = gfMul(syn, root) ^ blk[i];
      assert.equal(syn, 0, `V${ver} Block ${b} Reed-Solomon 伴随式 S_${s} != 0`);
    }
    const dLen = b < g1Cnt ? g1Len : g2Len;
    for (let i = 0; i < dLen; i += 1) dataStream.push(blk[i]);
  }

  // 解析 Byte Mode
  const bitAt = (idx) => (dataStream[idx >> 3] >> (7 - (idx & 7))) & 1;
  const readBits = (pos, n) => {
    let v = 0;
    for (let i = 0; i < n; i += 1) v = (v << 1) | bitAt(pos + i);
    return v;
  };
  let bp = 0;
  assert.equal(readBits(bp, 4), 0b0100, '应为 Byte 模式');
  bp += 4;
  const cBits = ver <= 9 ? 8 : 16;
  const byteLen = readBits(bp, cBits);
  bp += cBits;
  const bytes = new Uint8Array(byteLen);
  for (let i = 0; i < byteLen; i += 1) {
    bytes[i] = readBits(bp, 8);
    bp += 8;
  }
  return { ver, text: new TextDecoder().decode(bytes) };
}

const QR_SAMPLES = [
  { label: 'V1 短文本', text: 'NodeDeck v1.1.0' },
  { label: 'SOCKS5 含中文 UTF-8 节点名', text: 'socks://ZGVtbzpwYXNz@203.0.113.21:25000#%F0%9F%87%AF%F0%9F%87%B5%20Tokyo-NAT-%E6%B5%8B%E8%AF%95' },
  { label: 'VLESS + Reality 完整分享链接 (V8+)', text: 'vless://11111111-4444-4aaa-8bbb-000000000001@198.51.100.10:8443?encryption=none&flow=xtls-rprx-vision&security=reality&sni=www.microsoft.com&fp=chrome&pbk=DemoPublicKeyX25519Placeholder1234567890ABCD&sid=a1b2c3d4&type=tcp#Demo-US-VPS-Alice' },
  { label: 'V10+ 多组交织长链接 (300 字节)', text: `ss://${'A'.repeat(120)}@203.0.113.50:9444?plugin=${'x'.repeat(130)}#LongPayloadTest` },
  { label: 'V16 极限容量 (580 字节)', text: `https://example.com/node?payload=${'Z'.repeat(540)}` },
];

for (const sample of QR_SAMPLES) {
  check(`QR 编解码闭环: ${sample.label}`, () => {
    const svg = qrMod.renderQrSvg(sample.text, 240);
    const decoded = decodeQrSvgStrict(svg);
    assert.equal(decoded.text, sample.text, '解码文本与原始输入不一致');
  });
}

check('QR 超出 V16 上限 (>586 字节) 抛出可读中文提示', () => {
  assert.throws(() => qrMod.renderQrSvg('A'.repeat(600)), /超出离线二维码/);
});

check('仪表盘流量识别脚本精确匹配 A/B 配额、免疫图表小计与内存误抓，并识别只读流量标签', () => {
  const accRs = fs.readFileSync(path.join(ROOT, 'src-tauri', 'src', 'accounts.rs'), 'utf8');
  const m = accRs.match(/const DASHBOARD_TRAFFIC_SCRAPE_JS:\s*&str\s*=\s*r#"([\s\S]*?)"#;/);
  assert.ok(m, '未提取到 DASHBOARD_TRAFFIC_SCRAPE_JS');
  const scrapeJs = m[1];

  const runScrape = ({ bodyText, elements = [], tabs = [], href = 'https://panel.example.com/instances/1', title = 'Console' }) => {
    const sandbox = {
      location: { href },
      document: {
        title,
        body: { innerText: bodyText },
        querySelectorAll(sel) {
          if (sel.includes('role="tab"')) return tabs.map((t) => ({ innerText: t, textContent: t }));
          return elements.map((t) => ({ innerText: t, textContent: t }));
        },
      },
    };
    return JSON.parse(vm.runInNewContext(scrapeJs, sandbox));
  };

  // 1) NAT 流量页：存在「已使用 373.59 MB / 100.00 GB」与下方图表干扰项「总计 249.35 MB」
  const natTraffic = runScrape({
    bodyText: '本月流量 (11-01 ~ 12-01)\n正常\n已使用\n373.59 MB / 100.00 GB\n0.4%\n每月1号重置流量\n周期流量 (11-01 ~ 12-01)\n总计 249.35 MB',
    elements: ['已使用\n373.59 MB / 100.00 GB', '总计 249.35 MB'],
    tabs: ['信息', '网络', '流量', '日志', '配置'],
  });
  assert.equal(natTraffic.status, 'ok');
  assert.equal(natTraffic.usedText, '373.59 MB');
  assert.equal(natTraffic.totalText, '100.00 GB');
  assert.equal(natTraffic.percent, 0.4);
  assert.equal(natTraffic.cycleText, '11-01 ~ 12-01');

  // 2) NAT 信息页：含「内存 33 MB / 128 MB」「到期日期」「本月流量 385.43 MB（无总配额）」，必须拒抓并提示 hasTrafficTab=true
  const natInfo = runScrape({
    bodyText: '到期日期\n2026-12-22\n剩余时间\n25 天\n基本信息\n实例 ID 85\n资源占用\nCPU 15%\n内存 (含页面缓存)\n33 MB / 128 MB (26%)\n本月流量\n385.43 MB',
    elements: ['到期日期 2026-12-22', '剩余时间 25 天', '内存 (含页面缓存) 33 MB / 128 MB (26%)', '本月流量 385.43 MB'],
    tabs: ['信息', '网络', '流量', '日志', '配置'],
  });
  assert.equal(natInfo.status, 'not_found');
  assert.equal(natInfo.hasTrafficTab, true);

  // 3) 独立卡片布局（无 A/B 对）：已使用 + 剩余自动推导总额
  const splitCards = runScrape({
    bodyText: '实例概览\n已使用 44.3 GB\n剩余流量 2955.7 GB\n到期时间 2026-12-23',
    elements: ['已使用 44.3 GB', '剩余流量 2955.7 GB', '到期时间 2026-12-23'],
  });
  assert.equal(splitCards.status, 'ok');
  assert.equal(splitCards.usedText, '44.3 GB');
  assert.equal(splitCards.expiresAt, '2026-12-23');
  assert.ok(splitCards.totalBytes > 2.9 * 1024 ** 4, '应正确叠加推导 ~3000 GB 总额');

  // 4) 隐藏窗口 textContent 无换行兜底场景（即使同页其他区域出现 CPU/内存 词样也不误杀真实流量配对）
  const noNewlineTraffic = runScrape({
    bodyText: 'CPU 15% 内存 33 MB / 128 MB 其他内容'.padEnd(200, ' ') + '本月流量 (11-01 ~ 12-01) 正常 已使用 385.43 MB / 100.00 GB 0.4% 每月1号重置流量',
    elements: [],
    tabs: ['信息', '网络', '流量', '日志', '配置'],
  });
  assert.equal(noNewlineTraffic.status, 'ok');
  assert.equal(noNewlineTraffic.usedText, '385.43 MB');
  assert.equal(noNewlineTraffic.totalText, '100.00 GB');
  assert.equal(noNewlineTraffic.percent, 0.4);
});

check('自建直连前置 + 链式落地（防自环校验、v4.6 JS 平级前置不套娃、纯自建无订阅 YAML）', () => {
  const sampleFrontRelay = {
    nodeName: 'Relay-Demo-VPS',
    proto: 'vless',
    host: '192.0.2.88',
    port: 443,
    username: 'me',
    credential: '22222222-4444-4aaa-8bbb-000000000002',
    flow: 'xtls-rprx-vision',
    sni: 'www.apple.com',
    publicKey: 'DemoFrontPubKeyX25519Placeholder1234567890AB',
    shortId: '11223344',
  };

  // 1) 同节点同时当前置与落地必须阻断
  const loopDraft = clientExport.validateExportDraft([sampleFrontRelay], {
    format: 'bettbox_js',
    frontCtxs: [sampleFrontRelay],
  });
  assert.equal(loopDraft.ok, false);
  assert.ok(loopDraft.errors.some((e) => e.includes('死循环')));

  // 2) v4.6 Bettbox JS 沙箱实跑：前置平级、不入机场直出、首行 DIRECT 防回环
  const jsCode = clientExport.buildBettboxUniversalJs([sampleLandingKr], {
    frontCtxs: [sampleFrontRelay],
    defaultOutboundMode: 'airport',
    includeOpsChannel: true,
  });
  const ctx = {};
  vm.runInNewContext(`${jsCode}\nthis.__main = main;`, ctx);
  const out = ctx.__main({
    proxies: [
      { name: '香港 01', type: 'trojan', server: 'hk.example.com', port: 443 },
      { name: '美国 01', type: 'trojan', server: 'us.example.com', port: 443 },
    ],
  });
  const frontP = out.proxies.find((p) => p.server === '192.0.2.88');
  const landP = out.proxies.find((p) => p.server === '198.51.100.10');
  assert.ok(frontP && !frontP['dialer-proxy'], '直连前置节点绝不能有 dialer-proxy');
  assert.equal(landP?.['dialer-proxy'], '前置代理');
  const gMap = Object.fromEntries(out['proxy-groups'].map((g) => [g.name, g]));
  assert.equal(gMap['前置代理'].proxies[0], frontP.name);
  assert.ok(!gMap['🚀 机场直出'].proxies.includes(frontP.name), '机场直出不得包含自建前置中转');
  assert.equal(gMap['🎬 YouTube & 流媒体'].proxies[0], '🚀 机场直出');
  assert.equal(out.rules[0], 'IP-CIDR,192.0.2.88/32,DIRECT,no-resolve');

  // 3) 纯自建无订阅独立 YAML：零 proxy-providers、完整防泄露与双跳
  const standaloneDraft = clientExport.validateExportDraft([sampleLandingKr], {
    format: 'standalone_yaml',
    frontCtxs: [sampleFrontRelay],
  });
  assert.equal(standaloneDraft.ok, true);
  assert.equal(standaloneDraft.frontCount, 1);
  const standaloneYaml = clientExport.buildStandaloneYaml([sampleLandingKr], {
    frontCtxs: [sampleFrontRelay],
    includeOpsChannel: true,
  });
  assert.ok(!standaloneYaml.includes('proxy-providers:'), '纯自建模式不得包含 proxy-providers');
  assert.match(standaloneYaml, /name:\s*"前置-Relay-Demo-VPS\(直连\)"/);
  assert.match(standaloneYaml, /name:\s*"落地-KR-Demo-NAT\(链式\)"/);
  assert.match(standaloneYaml, /dialer-proxy:\s*"前置代理"/);
  assert.match(standaloneYaml, /IP-CIDR,192\.0\.2\.88\/32,DIRECT,no-resolve/);
});

check('独立 VPS 统一总览：动态端口标注（随机 SSH 端口与 443 主入站）与多 VPS Demo 概览路由', () => {
  const sshTag = formatMod.annotatePort('35174/tcp LIMIT Anywhere', { sshPort: 35174, servicePort: 443 });
  assert.equal(sshTag.port, '35174/tcp');
  assert.equal(sshTag.desc, 'SSH 管理 · 防爆限速');
  assert.equal(sshTag.tone, 'blue');

  const svcTag = formatMod.annotatePort('443/tcp ALLOW Anywhere', { sshPort: 35174, servicePort: 443 });
  assert.equal(svcTag.port, '443/tcp');
  assert.equal(svcTag.desc, '代理主力入站');
  assert.equal(svcTag.tone, 'green');

  const fallbackTag = formatMod.annotatePort('8443/tcp ALLOW Anywhere');
  assert.equal(fallbackTag.port, '8443/tcp');
  assert.equal(fallbackTag.tone, 'green');
});

const front = { ...sampleLandingKr, host: '192.0.2.80', nodeName: 'Relay' };
const usLanding = { ...sampleLandingKr, nodeName: 'US Landing', region: 'US' };
const routing = { frontCtxs: [front], mediaGoogleRegionMode: 'match_landing_airport',
  mrsMirrorId: 'fastly', excludeHighMult: true, includeCnFallbackDirect: true };
const yamlSection = (content, key) => (content.split('\n' + key + ':\n')[1] || '').split(/\n[a-z][a-z-]*:/)[0];
const standalone = (layout, items = [usLanding], opts = {}) =>
  clientExport.buildStandaloneYaml(items, { ...routing, standaloneLayout: layout, ...opts });

check('独立 YAML 三布局按实际主机分流、多前置故障转移与单落地降级', () => {
  const minimal = standalone('minimal');
  assert.equal((yamlSection(minimal, 'proxy-groups').match(/^  - name:/gm) || []).length, 2);
  assert.equal((yamlSection(minimal, 'rule-providers').match(/^  [a-z_]+:$/gm) || []).length, 11);
  assert.match(minimal, /MATCH,落地出口/);
  assert.match(minimal, /AND,\(\(NETWORK,UDP\),\(DST-PORT,443\)/);
  assert.match(minimal, /^sniffer:/m);
  assert.match(minimal, /https:\/\/1\.1\.1\.1\/dns-query/);
  assert.match(minimal, /https:\/\/223\.5\.5\.5\/dns-query/);
  assert.equal((yamlSection(standalone('standard'), 'proxy-groups').match(/^  - name:/gm) || []).length, 6);
  const dual = standalone('dual_landing', [usLanding, sampleLandingJp]);
  assert.match(dual, /name: "🌐 日常代理"\s+type: select\s+proxies:\s+- "落地-JP-Demo-NAT/);
  assert.match(dual, /name: "落地出口"\s+type: select\s+proxies:\s+- "落地-US Landing/);
  assert.match(standalone('dual_landing'), /降级/);
  assert.match(standalone('dual_landing', [usLanding, { ...usLanding, port: 443 }]), /降级/);
  const multi = standalone('minimal', [usLanding], {frontCtxs: [front, {...front, nodeName: 'Relay2', host: '192.0.2.81'}]});
  assert.match(multi, /name: "🛡️ 自建前置自动切换"\s+type: fallback/);
  assert.match(multi, /name: "前置代理"\s+type: select\s+proxies:\s+- "🛡️ 自建前置自动切换"/);
  for (const content of [minimal, dual, multi]) assert.equal(clientExport.lintGeneratedExport(content, 'standalone_yaml').ok, true);
});

function runRegionalOverride(options = {}) {
  const code = clientExport.buildBettboxUniversalJs([usLanding], { ...routing, ...options });
  return vm.runInNewContext(code + '\nmain;', {});
}
const airportNode = (name) => ({ name, type: 'trojan', server: 'airport.example.com', port: 443 });
const groupsByName = (config) => new Map(config['proxy-groups'].map((group) => [group.name, group]));

for (const [label, airports, expected] of [
  ['同区低倍率', ['美国 0.5x', '美国 2x', '美国 100x', '美国 x21', '日本 1x', '美国 工单'], ['美国 0.5x']],
  ['无同区', ['日本 1x'], ['🚀 机场直出']],
  ['同区仅高倍率', ['美国 3x', '日本 1x'], ['🚀 机场直出']],
]) {
  check('Bettbox VM 同区机场省流 · ' + label, () => {
    const config = runRegionalOverride()({ proxies: airports.map(airportNode) });
    const groups = groupsByName(config);
    const region = groups.get('🇺🇸 机场美国');
    assert.ok(region);
    for (const name of ['🎬 YouTube & 流媒体', '🔍 Google 服务']) assert.equal(groups.get(name).proxies[0], region.name);
    const regionalAuto = region.proxies.map((name) => groups.get(name)).filter((g) => g && ['fallback', 'url-test'].includes(g.type));
    assert.equal(regionalAuto.length, 2);
    const regionalSpeed = regionalAuto.find((g) => g.type === 'url-test');
    const regionalFallback = regionalAuto.find((g) => g.type === 'fallback');
    assert.deepEqual([...regionalSpeed.proxies], expected);
    assert.deepEqual([...regionalFallback.proxies], [regionalSpeed.name, '🚀 机场直出']);
    for (const group of regionalAuto) {
      assert.ok(group.proxies.every((name) => !/落地-|前置-/.test(name)));
    }
    if (label === '同区仅高倍率') assert.equal(region.proxies.at(-1), '美国 3x');
    assert.equal(groups.get('🤖 AI 服务').proxies[0], '落地出口');
  });
}

check('Bettbox VM 仅 proxy-providers 的组过滤为 Go RE2，并排除高倍率与公告', () => {
  const config = runRegionalOverride()({'proxy-providers': { demo: { type: 'file', path: 'demo.yaml' } }});
  const groups = groupsByName(config);
  const regional = groups.get('🇺🇸 机场美国');
  const auto = regional.proxies.map((name) => groups.get(name)).filter((g) => g && ['fallback', 'url-test'].includes(g.type));
  assert.equal(auto.length, 2);
  const pool = auto.find((group) => group.type === 'url-test');
  const fallback = auto.find((group) => group.type === 'fallback');
  assert.equal(regional.proxies[0], fallback.name);
  assert.deepEqual([...fallback.proxies], [pool.name, '🚀 机场直出']);
  assert.deepEqual([...pool.use], ['demo']);
  assert.equal(pool.tolerance, 80);
  assert.ok(!('empty-fallback' in pool), 'Mihomo 标准配置不得输出非标准 empty-fallback 字段');
  assert.match(pool.filter, /^\(\?i\)\(\?:/);
  assert.match(pool['exclude-filter'], /^\(\?i\)\(\?:/);
  assert.doesNotMatch(pool.filter + pool['exclude-filter'], /\(\?(?:[=!]|<[=!])/);
  const excludes = new RegExp(pool['exclude-filter'].replace(/^\(\?i\)/, ''), 'i');
  for (const name of ['美国 1.05x', '美国 x21', '美国 100x', '邀请']) assert.ok(excludes.test(name));
  for (const name of ['美国 1x', '美国 x64', '美国 x86']) assert.ok(!excludes.test(name));
});

check('Bettbox VM 连续覆写两次保持代理、策略组、规则与提供方幂等', () => {
  const run = runRegionalOverride();
  const result = run({proxies: ['美国 0.8x', '美国 2x', '日本 1x'].map(airportNode)});
  const snapshot = JSON.stringify(result);
  assert.equal(JSON.stringify(run(result)), snapshot);
});

const exportBuilders = [['standalone_yaml', clientExport.buildStandaloneYaml],
  ['all_platform_yaml', clientExport.buildAllPlatformYaml], ['bettbox_js', clientExport.buildBettboxUniversalJs]];

check('两种 YAML 的 DNS 与 Sniffer 全字段均与 Bettbox VM 成品一致', () => {
  for (const devicePreset of ['universal', 'vivo_win', 'harmony']) {
    const options = { ...routing, devicePreset };
    const js = clientExport.buildBettboxUniversalJs([usLanding], options);
    const config = vm.runInNewContext(js + '\nmain({});', {});
    for (const build of [clientExport.buildAllPlatformYaml, clientExport.buildStandaloneYaml]) {
      const content = build([usLanding], options);
      for (const section of ['dns', 'sniffer']) {
        const lines = yamlSection(content, section).trimEnd().split('\n');
        let index = 0;
        // 逐项消费网络段的块映射，只用 JSON.parse 验证生成器的标量和行内数组。
        const assertMapping = (mapping, indent = '  ') => {
          for (const [key, value] of Object.entries(mapping)) {
            const line = lines[index++];
            const label = /^[\w-]+$/.test(key) ? key : JSON.stringify(key);
            const prefix = indent + label + ':';
            assert.ok(line?.startsWith(prefix), section + ' 缺少或错位字段 ' + key);
            if (value && typeof value === 'object' && !Array.isArray(value)) {
              assert.equal(line, prefix);
              assertMapping(value, indent + '  ');
            } else {
              assert.deepEqual(JSON.parse(line.slice(prefix.length)), JSON.parse(JSON.stringify(value)), section + ' ' + key);
            }
          }
        };
        assertMapping(config[section]);
        assert.equal(index, lines.length, section + ' 不应有额外字段');
      }
    }
  }
});

check('三形态共享双层 IPv4、QUIC 与国内直连优先顺序、规则集镜像和关闭开关', () => {
  for (const [format, build] of exportBuilders) {
    for (const includeCnFallbackDirect of [true, false]) {
      const options = { ...routing, includeCnFallbackDirect, format };
      const content = build([usLanding], options);
      const config = format === 'bettbox_js' ? vm.runInNewContext(content + '\nmain({});', {}) : null;
      const rules = config ? config.rules.join('\n') : yamlSection(content, 'rules');
      if (config) {
        assert.equal(config.ipv6, false);
        assert.equal(config.dns.ipv6, false);
      } else {
        assert.match(content, /^ipv6: false$/m);
        assert.match(yamlSection(content, 'dns'), /^  ipv6: false$/m);
      }
      assert.ok(rules.includes(EXPORT_QUIC_BLOCK_RULE), format + ' QUIC 阻断');
      assert.doesNotMatch(content, /^tun:/m);
      const rulesets = config ? Object.values(config['rule-providers']).map((p) => p.url) :
        [...yamlSection(content, 'rule-providers').matchAll(/https:\/\/[^"\s,}]+/g)].map((m) => m[0]);
      assert.ok(rulesets.length >= 7 && rulesets.every((url) => url.startsWith('https://fastly.jsdelivr.net/')));
      for (const domain of ['accounts.google.com', 'oauth2.googleapis.com', 'apis.google.com', 'challenges.cloudflare.com']) {
        const pos = rules.indexOf(domain + ',落地出口');
        assert.ok(pos >= 0 && pos < rules.indexOf('RULE-SET,google_domain'), format + ' ' + domain);
      }
      for (const domain of ['gemini.google.com', 'cloudcode-pa.googleapis.com', 'daily-cloudcode-pa.googleapis.com', 'aiplatform.googleapis.com']) {
        assert.ok(rules.includes(domain + ','), format + ' ' + domain);
      }
      assert.ok(!rules.includes('auth0.com'));
      const proxyIndex = rules.indexOf('RULE-SET,proxy_domain,');
      assert.ok(proxyIndex >= 0, format + ' proxy_domain 规则');
      for (const domain of CORE_CN_FALLBACK_DOMAINS) {
        const cn = rules.indexOf('DOMAIN-SUFFIX,' + domain + ',DIRECT');
        assert.equal(cn >= 0, includeCnFallbackDirect, format + ' ' + domain);
        if (includeCnFallbackDirect) assert.ok(cn < proxyIndex, format + ' ' + domain + ' 必须先于 proxy_domain');
      }
      assert.equal(clientExport.lintGeneratedExport(content, format, options).ok, true);
      assert.equal(clientExport.validateExportDraft([usLanding], { ...options, generatedContent: content }).ok, true);
    }
  }
});

check('三形态默认开启全部国内兜底规则，Bettbox 覆写强制关闭输入配置的双层 IPv6', () => {
  for (const [format, build] of exportBuilders) {
    const content = build([usLanding], { frontCtxs: [front] });
    const config = format === 'bettbox_js'
      ? vm.runInNewContext(content + '\nmain({ipv6:true,dns:{ipv6:true}});', {}) : null;
    const rules = config ? config.rules.join('\n') : yamlSection(content, 'rules');
    for (const domain of CORE_CN_FALLBACK_DOMAINS) {
      const index = rules.indexOf('DOMAIN-SUFFIX,' + domain + ',DIRECT');
      assert.ok(index >= 0 && index < rules.indexOf('RULE-SET,proxy_domain,'), format + ' ' + domain);
    }
    if (config) {
      assert.equal(config.ipv6, false);
      assert.equal(config.dns.ipv6, false);
    }
    assert.equal(clientExport.lintGeneratedExport(content, format).ok, true);
  }
});

check('三形态护栏分别阻止双层 IPv6 的缺失或开启，以及国内兜底缺失或落后于 proxy_domain', () => {
  for (const [format, build] of exportBuilders) {
    const content = build([usLanding], { ...routing, format });
    const isJs = format === 'bettbox_js';
    const topIpv6 = isJs ? /config\.ipv6 = false;/ : /^ipv6: false$/m;
    const dnsIpv6 = isJs ? /("ipv6"\s*:\s*)false/ : /^(  ipv6:) false$/m;
    const mutations = [
      content.replace(topIpv6, isJs ? 'config.ipv6 = true;' : 'ipv6: true'),
      content.replace(topIpv6, ''),
      content.replace(dnsIpv6, '$1 true'),
      content.replace(dnsIpv6, isJs ? '"removed-ipv6": false' : '  removed-ipv6: false'),
    ];
    const domainRule = 'DOMAIN-SUFFIX,' + CORE_CN_FALLBACK_DOMAINS[0] + ',DIRECT';
    const lines = content.split('\n');
    const domainIndex = lines.findIndex((line) => line.includes(domainRule));
    assert.ok(domainIndex >= 0, format + ' 用于负例的国内域名规则');
    mutations.push(lines.filter((_, index) => index !== domainIndex).join('\n'));
    const reordered = [...lines];
    const [domainLine] = reordered.splice(domainIndex, 1);
    const proxyIndex = reordered.findIndex((line) => line.includes('RULE-SET,proxy_domain,'));
    assert.ok(proxyIndex >= 0, format + ' 用于负例的 proxy_domain');
    reordered.splice(proxyIndex + 1, 0, domainLine);
    mutations.push(reordered.join('\n'));
    mutations.push(lines.filter((line) => !line.includes('RULE-SET,proxy_domain,')).join('\n'));
    for (const bad of mutations) {
      assert.notEqual(bad, content, format + ' 负例必须实际修改产物');
      const lint = clientExport.lintGeneratedExport(bad, format, routing);
      assert.ok(!lint.ok && lint.errors.length > 0, format + ' 护栏必须阻止损坏产物');
      assert.equal(clientExport.validateExportDraft([usLanding], {
        ...routing, format, generatedContent: bad,
      }).ok, false, format + ' 草稿必须传播成品校验错误');
    }
    const disabled = build([usLanding], { ...routing, format, includeCnFallbackDirect: false });
    assert.equal(clientExport.lintGeneratedExport(disabled, format, { includeCnFallbackDirect: false }).ok, true);
    assert.equal(clientExport.lintGeneratedExport(disabled, format, { includeCnFallbackDirect: true }).ok, false);
  }
});

check('链式组合缺失 Vision 或全链同 SNI 仅告警，并覆盖单跳、非 VLESS 与混合 SNI 边界', () => {
  const landing = { ...usLanding, sni: 'landing.example.com' };
  const relay = { ...front, sni: 'front.example.com', flow: 'xtls-rprx-vision' };
  const validate = (landings, fronts) => clientExport.validateExportDraft(landings, {
    format: 'standalone_yaml', frontCtxs: fronts,
  });
  const hasVisionWarning = (draft) => draft.warnings.some((message) => /Vision|TLS-in-TLS/.test(message));
  const hasSniWarning = (draft) => draft.warnings.some((message) => /SNI/i.test(message));
  const missingVision = validate([landing], [{ ...relay, flow: '' }]);
  assert.equal(missingVision.ok, true);
  assert.equal(missingVision.errors.length, 0);
  assert.ok(hasVisionWarning(missingVision));
  assert.ok(!hasVisionWarning(validate([landing], [relay])));
  assert.ok(!hasVisionWarning(validate([{ ...landing, flow: '' }], [relay])));
  assert.ok(!hasVisionWarning(validate([landing], [{ ...relay, proto: 'trojan', flow: '' }])));
  assert.ok(!hasVisionWarning(validate([landing], [])));
  assert.ok(!hasVisionWarning(validate([], [{ ...relay, flow: '' }])));
  const sameSni = validate([landing], [{ ...relay, sni: landing.sni }]);
  assert.equal(sameSni.ok, true);
  assert.equal(sameSni.errors.length, 0);
  assert.ok(hasSniWarning(sameSni));
  assert.ok(!hasSniWarning(validate([landing], [relay])));
  assert.ok(!hasSniWarning(validate([landing, { ...sampleLandingKr, host: '203.0.113.44', sni: 'other.example.com' }],
    [{ ...relay, sni: landing.sni }])));
  assert.ok(!hasSniWarning(validate([landing], [])));
  assert.ok(!hasSniWarning(validate([], [relay])));
});

check('导出结构校验阻止 Tab、RE2 零宽断言和悬空目标或规则集引用', () => {
  const yaml = standalone('minimal');
  for (const bad of [yaml.replace('    type: select', '\ttype: select'),
    yaml.replace('    type: select', '    type: select\n    filter: "(?=US)"'),
    yaml.replace('MATCH,落地出口', 'MATCH,missing-group'),
    yaml.replace('RULE-SET,cn_domain,DIRECT', 'RULE-SET,missing_ruleset,DIRECT')]) {
    const lint = clientExport.lintGeneratedExport(bad, 'standalone_yaml');
    assert.ok(!lint.ok && lint.errors.length);
    assert.equal(clientExport.validateExportDraft([usLanding], { ...routing, format: 'standalone_yaml', generatedContent: bad }).ok, false);
  }
});

const { computeAuditRates, describeAuditConnection, loadAudit, mergeRecentConnections } = await import('../src/pages/audit.js');
const { getCredentialGaps } = await import('../src/pages/users.js');
await checkAsync('双机 Demo 观测 destIP、真实来源归属、国内绕流与三次握手结构', async () => {
  demoMod.resetDemoState();
  const config = (await demoMod.demoInvoke('get_config')).config;
  const run = (nodeId) => demoMod.demoInvoke('get_audit', {nodeId}).then((res) => res.data.connections);
  const [left, right] = await Promise.all([run('vps_main'), run('vps_demo_sui')]);
  const relay = left.find((row) => row.user === 'Alice' && row.destIP === '198.51.100.45');
  assert.notEqual(relay.host, relay.destIP);
  assert.match(describeAuditConnection(config, 'vps_main', relay).targetLabel, /转发至/);
  const domestic = right.find((row) => row.host === 'weixin.qq.com');
  const label = describeAuditConnection(config, 'vps_demo_sui', domestic);
  assert.ok(label.domesticLeak && label.sourceLabel.includes('来自 前置'));
  assert.equal(describeAuditConnection(config, 'vps_demo_sui', {...domestic, host: 'google.cn'}).domesticLeak, false);
  const probe = await demoMod.demoInvoke('probe_hop_latency', {fromNodeId: 'vps_main', targetHost: relay.destIP, targetPort: 8443});
  assert.ok(probe.ok && probe.samplesMs.length === 3 && probe.avgMs > 0 && probe.lossPct === 0);
});

check('最近 60 秒记忆隔离节点、限制容量、标记结束及过期淘汰', () => {
  const state = {};
  mergeRecentConnections(state, 'front', [{id:'one'}, {id:'two'}], 0);
  assert.equal(mergeRecentConnections(state, 'landing', [], 100).length, 0);
  const recent = mergeRecentConnections(state, 'front', [{id:'two'}], 100);
  assert.ok(recent.find((row) => row.id === 'one').ended);
  assert.equal(recent.find((row) => row.id === 'two').ended, false);
  assert.equal(mergeRecentConnections(state, 'front', [], 60_001).length, 1);
  assert.equal(mergeRecentConnections(state, 'front', Array.from({length: 225}, (_, i) => ({id: String(i)})), 100_000).length, 200);
});

await checkAsync('同机静默刷新在 SSH 等待和远端统计超时时均保留已渲染帧', async () => {
  const {config} = await demoMod.demoInvoke('get_config');
  const lastFrame = {enabled:true, connections:[{id:'last-frame'}]};
  const state = {activeNodeId:'vps_main', auditRenderedNodeId:'vps_main', auditData:lastFrame, localConfig:config};
  const nodes = new Map();
  function element(id) {
    if (!nodes.has(id)) {
      const classes = new Set();
      nodes.set(id, {classList:{add: (key) => classes.add(key), remove: (key) => classes.delete(key),
        contains: (key) => classes.has(key), toggle: (key, on) => on ? classes.add(key) : classes.delete(key)}});
    }
    return nodes.get(id);
  }
  const previous = ['document','window','localStorage'].map((key) => [key, Object.getOwnPropertyDescriptor(globalThis, key)]);
  try {
    let finishRead;
    const invoke = () => new Promise((resolve) => { finishRead = resolve; });
    Object.defineProperty(globalThis, 'window', {value:{__TAURI__:{core:{invoke}}}, configurable:true});
    Object.defineProperty(globalThis, 'localStorage', {value:{getItem:() => null}, configurable:true});
    Object.defineProperty(globalThis, 'document', {value:{getElementById:element}, configurable:true});
    const pending = loadAudit(state, {silent:true});
    assert.equal(state.auditData, lastFrame);
    assert.ok(!element('auditOnBox').classList.contains('hidden'));
    finishRead({data:{enabled:true, connections:[], apiError:'demo timeout'}});
    await pending;
    assert.equal(state.auditData, lastFrame);
    assert.ok(!element('auditOnBox').classList.contains('hidden'));
    assert.equal(element('toast').textContent, 'demo timeout');
  } finally {
    for (const [key, descriptor] of previous) {
      if (descriptor) Object.defineProperty(globalThis, key, descriptor);
      else delete globalThis[key];
    }
  }
});

check('多机凭证提醒识别单端成员，读取失败保留未知状态；TUIC 保留 UUID 和密码', () => {
  const node = (role, users) => ({nodeRole:'vps', topologyRole:role, ok:true,
    inbounds:[{usersDetail:users.map((name) => ({name}))}]});
  const frontNode = node('front', ['both', 'frontOnly']);
  const landing = node('landing', ['both', 'landingOnly']);
  const gaps = getCredentialGaps([frontNode, landing]);
  assert.equal(gaps.size, 2);
  assert.equal(gaps.get('frontOnly'), '缺落地凭证');
  assert.equal(gaps.get('landingOnly'), '缺前置凭证');
  assert.ok(!getCredentialGaps([frontNode, {...landing, ok:false}]).has('frontOnly'));
  assert.equal(getCredentialGaps([frontNode]).size, 0);
  // 纯 WireGuard 隧道监控机 (installed: false) 不应触发缺落地凭证误报
  assert.equal(getCredentialGaps([frontNode, { nodeRole: 'vps', topologyRole: 'landing', ok: true, installed: false, inbounds: [] }]).size, 0);
  const credentials = formatMod.getExportCredentials({type:'tuic'}, {uuid:sampleLandingKr.credential, password:'demo-only'});
  assert.deepEqual(credentials, {credential:sampleLandingKr.credential, password:'demo-only'});
});

const { isMonitorOnlyNode, resolveSupportedProtocols } = await import('../src/utils/node-pool.js');
const { ENGINE_CATALOG, TRAFFIC_BILLING_MODES } = await import('../src/constants/ui-constants.js');

check('单跳直连独立 YAML 仅生成真实落地组、(直连) 命名、无虚拟前置组且 standalone 零误报', () => {
  const singleHub = { ...usLanding, host: '198.51.100.77', nodeName: 'TunnelHub', topologyRole: 'standalone' };
  const minimalDirect = clientExport.buildStandaloneYaml([singleHub], { frontCtxs: [], standaloneLayout: 'minimal' });
  assert.equal((yamlSection(minimalDirect, 'proxy-groups').match(/^  - name:/gm) || []).length, 1);
  assert.doesNotMatch(minimalDirect, /前置代理/);
  assert.doesNotMatch(minimalDirect, /dialer-proxy/);
  assert.match(minimalDirect, /落地-TunnelHub\(直连\)/);
  assert.match(minimalDirect, /IP-CIDR,198\.51\.100\.77\/32,DIRECT,no-resolve/);
  assert.equal(clientExport.lintGeneratedExport(minimalDirect, 'standalone_yaml').ok, true);

  const stdDirect = clientExport.buildStandaloneYaml([singleHub], { frontCtxs: [], standaloneLayout: 'standard', includeOpsChannel: false });
  assert.equal((yamlSection(stdDirect, 'proxy-groups').match(/^  - name:/gm) || []).length, 5);
  assert.doesNotMatch(stdDirect, /前置代理/);
  assert.equal(clientExport.lintGeneratedExport(stdDirect, 'standalone_yaml').ok, true);

  const stdOpsDirect = clientExport.buildStandaloneYaml([singleHub], { frontCtxs: [], standaloneLayout: 'standard', includeOpsChannel: true });
  assert.equal((yamlSection(stdOpsDirect, 'proxy-groups').match(/^  - name:/gm) || []).length, 6);
  assert.doesNotMatch(stdOpsDirect, /前置代理/);
  assert.match(stdOpsDirect, /🔧 运维通道/);
  assert.equal(clientExport.lintGeneratedExport(stdOpsDirect, 'standalone_yaml').ok, true);

  const draftStandalone = clientExport.validateExportDraft([singleHub], {
    format: 'standalone_yaml', frontCtxs: [], standaloneLayout: 'minimal', generatedContent: minimalDirect,
  });
  assert.equal(draftStandalone.ok, true);
  assert.ok(!draftStandalone.warnings.some((w) => /无中转保护/.test(w)));
  const draftLandingDirect = clientExport.validateExportDraft([{ ...singleHub, topologyRole: 'landing' }], {
    format: 'standalone_yaml', frontCtxs: [],
  });
  assert.ok(draftLandingDirect.warnings.some((w) => /无中转保护/.test(w)));
});

await checkAsync('审计切机清空旧机控制栏、兼容纯 WG 隧道监控机且不误报前置直出公网', async () => {
  const { config } = await demoMod.demoInvoke('get_config');
  const wgExitId = 'vps_demo_wg_exit';
  const extCfg = {
    ...config,
    natNodes: [
      ...config.natNodes,
      {
        id: wgExitId,
        name: 'Demo WG Exit',
        nodeRole: 'vps',
        topologyRole: 'landing',
        publicIp: '198.51.100.88',
        sshPort: 22,
        engineProfile: { engineHint: 'monitor_only', configPath: '/etc/sing-box/config.json' },
      },
    ],
  };
  assert.equal(isMonitorOnlyNode({ engineProfile: { engineHint: 'monitor_only' } }), true);
  assert.equal(ENGINE_CATALOG.monitor_only.writeMode, 'read-only');
  assert.deepEqual(resolveSupportedProtocols({ primaryEngine: 'monitor_only' }, []), []);
  assert.ok(TRAFFIC_BILLING_MODES.unidirectional && TRAFFIC_BILLING_MODES.bidirectional);
  const wgPortTag = formatMod.annotatePort('20460/udp ALLOW Anywhere', { wgPort: 20460 });
  assert.equal(wgPortTag.desc, 'WireGuard 隧道');
  assert.equal(wgPortTag.tone, 'teal');

  const wgRoute = describeAuditConnection(
    extCfg,
    'vps_main',
    { host: 'example.com', destIP: '192.0.2.50', port: '443', sourceIP: '192.0.2.10' },
    { active: true, role: 'client_full_tunnel', interface: 'wg0', endpointHost: '198.51.100.88' },
  );
  assert.equal(wgRoute.directEgress, false);
  assert.match(wgRoute.targetLabel, /WG 全隧道/);

  const state = {
    activeNodeId: wgExitId,
    auditRenderedNodeId: 'vps_main',
    auditData: { enabled: true, connections: [{ id: 'stale' }] },
    localConfig: extCfg,
  };
  const nodes = new Map();
  function element(id) {
    if (!nodes.has(id)) {
      const classes = new Set();
      nodes.set(id, {
        innerHTML: '',
        textContent: '',
        classList: {
          add: (k) => classes.add(k),
          remove: (k) => classes.delete(k),
          contains: (k) => classes.has(k),
          toggle: (k, on) => (on ? classes.add(k) : classes.delete(k)),
        },
      });
    }
    return nodes.get(id);
  }
  element('auditControls').innerHTML = '<span>stale-controls-from-vps-main</span>';
  element('auditUserCards').innerHTML = '<div>stale-cards</div>';
  const previous = ['document', 'window', 'localStorage'].map((key) => [key, Object.getOwnPropertyDescriptor(globalThis, key)]);
  try {
    const invoke = async () => ({
      data: {
        installed: false,
        enabled: false,
        connections: [],
        wgTunnel: { active: true, role: 'server', interface: 'usvpswg0', listenPort: 20460, txBytes: 1024, rxBytes: 2048, handshakeAgeSec: 12 },
      },
    });
    Object.defineProperty(globalThis, 'window', { value: { __TAURI__: { core: { invoke } } }, configurable: true });
    Object.defineProperty(globalThis, 'localStorage', { value: { getItem: () => null }, configurable: true });
    Object.defineProperty(globalThis, 'document', { value: { getElementById: element }, configurable: true });
    await loadAudit(state);
    assert.ok(!element('auditControls').innerHTML.includes('stale-controls-from-vps-main'));
    assert.equal(element('auditUserCards').innerHTML, '');
    assert.ok(element('auditControls').innerHTML.includes('usvpswg0'));
    assert.ok(element('auditOnBox').classList.contains('hidden'));
    assert.ok(!element('auditOffBox').classList.contains('hidden'));
    assert.ok(element('enableAuditBtn').classList.contains('hidden'));
    assert.equal(element('toast').textContent, '');
  } finally {
    for (const [key, descriptor] of previous) {
      if (descriptor) Object.defineProperty(globalThis, key, descriptor);
      else delete globalThis[key];
    }
  }
});

const { findUnlinkedProviders, groupNodesByProvider, suggestProfileSlug } = await import('../src/utils/node-pool.js');
const { TOP_STATUS_DEFAULTS, PROFILE_ID_REGEX } = await import('../src/constants/ui-constants.js');
const { loadOverview } = await import('../src/pages/overview.js');

check('多机资产分组、未建账服务商发现与 ASCII 沙箱标识推导回归', () => {
  assert.equal(suggestProfileSlug('cloud_1', []), 'cloud_1');
  assert.equal(suggestProfileSlug('cloud_1', ['cloud_1']), 'cloud_1_1');
  assert.equal(suggestProfileSlug('中文厂家', []), 'provider');
  assert.equal(suggestProfileSlug('中文厂家', ['provider']), 'provider_1');
  assert.ok(PROFILE_ID_REGEX.test(suggestProfileSlug('中文 / Test @ #1', [])));

  const sampleCfg = {
    host: '192.0.2.10',
    name: 'Demo Primary Exit',
    providerName: 'AlphaCloud',
    providerProfileId: 'alpha_1',
    priceCny: 70,
    billingCycle: 'monthly',
    portalUrl: 'https://alpha.example.com/instances/4762',
    providerAccounts: [
      {
        id: 'acc_beta',
        profileId: 'beta_1',
        name: 'BetaCloud 主号',
        category: 'vps',
        priceCny: 30,
        billingCycle: 'monthly',
        portalUrl: 'https://beta.example.com/',
      },
    ],
    natNodes: [
      {
        id: 'vps_alpha_2',
        name: 'Demo Alpha Relay',
        nodeRole: 'vps',
        publicIp: '198.51.100.11',
        providerName: 'AlphaCloud',
        providerProfileId: 'alpha_1',
        priceCny: 128,
        billingCycle: 'monthly',
      },
      {
        id: 'vps_beta_1',
        name: 'Demo Beta Included',
        nodeRole: 'vps',
        publicIp: '198.51.100.12',
        providerName: 'BetaCloud',
        providerProfileId: 'beta_1',
        priceCny: 99,
        billingCycle: 'monthly',
        billingIncludedInAccount: true,
      },
      {
        id: 'nat_gamma_1',
        name: 'Demo Gamma NAT',
        nodeRole: 'nat',
        publicIp: '203.0.113.13',
        providerName: '中文未关联厂家',
        providerProfileId: '',
        priceCny: 20,
        billingCycle: 'monthly',
      },
    ],
  };

  const unlinked = findUnlinkedProviders(sampleCfg);
  assert.equal(unlinked.length, 2);
  const alphaUnlinked = unlinked.find((u) => u.profileId === 'alpha_1');
  assert.ok(alphaUnlinked);
  assert.equal(alphaUnlinked.nodes.length, 2);
  assert.equal(alphaUnlinked.monthlySubtotal, 198);
  assert.equal(alphaUnlinked.portalUrl, 'https://alpha.example.com/');

  const gammaUnlinked = unlinked.find((u) => u.providerName === '中文未关联厂家');
  assert.ok(gammaUnlinked && PROFILE_ID_REGEX.test(gammaUnlinked.profileId));

  const groups = groupNodesByProvider([
    { id: 'vps_main', isPrimary: true, nodeRole: 'vps', providerName: 'AlphaCloud', providerProfileId: 'alpha_1', priceCny: 70, billingCycle: 'monthly', billingIncludedInAccount: false, portalUrl: 'https://alpha.example.com/a' },
    { id: 'vps_alpha_2', isPrimary: false, nodeRole: 'vps', providerName: 'AlphaCloud', providerProfileId: 'alpha_1', priceCny: 128, billingCycle: 'monthly', billingIncludedInAccount: false },
    { id: 'vps_beta_1', isPrimary: false, nodeRole: 'vps', providerName: 'BetaCloud', providerProfileId: 'beta_1', priceCny: 99, billingCycle: 'monthly', billingIncludedInAccount: true },
  ], sampleCfg.providerAccounts);

  assert.equal(groups.length, 2);
  assert.equal(groups[0].profileId, 'alpha_1', '含主 VPS 的分组应排在首位');
  assert.equal(groups[0].nodes.length, 2);
  assert.equal(groups[0].monthlySubtotal, 198);
  assert.equal(groups[0].account, null);

  assert.equal(groups[1].profileId, 'beta_1');
  assert.equal(groups[1].account?.id, 'acc_beta');
  assert.equal(groups[1].dedupedCount, 1);
  assert.equal(groups[1].monthlySubtotal, 30, '已勾选费用含在账号账单的机器不重复累加');
});

await checkAsync('资产页统一编辑、快速删号入口与切机顶栏同步防错回归', async () => {
  for (const id of [
    'unlinkedProvidersBar', 'assetsMachineSearch', 'assetsMachineViewSeg',
    'natPrimarySlotHint', 'natInlineAccountWrap', 'natInlineAccName',
    'natInlineAccProfileId', 'natSetAsPrimaryWrap', 'natSetAsPrimary',
  ]) {
    assert.equal(htmlText.split('id="' + id + '"').length - 1, 1, `HTML 必须包含唯一 #${id}`);
  }

  const appSrc = fs.readFileSync(path.join(SRC_DIR, 'app.js'), 'utf8');
  assert.match(appSrc, /function resetTopStatusStrip\(/);
  assert.match(appSrc, /navInbBadge/);
  assert.match(appSrc, /onNodesChanged:\s*\([^)]*\)\s*=>\s*\{[\s\S]{0,650}resetTopStatusStrip\(/);
  assert.match(appSrc, /onNodesChanged:\s*\([^)]*\)\s*=>\s*\{[\s\S]{0,950}appState\.tab === 'assets'[\s\S]{0,120}void loadActiveOverview\(true\)/);

  const assetsSrc = fs.readFileSync(path.join(SRC_DIR, 'pages', 'assets.js'), 'utf8');
  assert.match(assetsSrc, /data-action="acc-delete"/);
  assert.match(assetsSrc, /data-action="create-unlinked-account"/);
  assert.match(assetsSrc, /data-action="grp-create-account"/);
  assert.doesNotMatch(assetsSrc, /if\s*\(\s*nat\.isPrimary\s*\)\s*switchTab\(\s*['"]settings['"]\s*\)/);

  // 验证 overview.js 出错分支不再将顶栏残留为「状态同步中...」或旧机状态
  const nodes = new Map();
  function element(id) {
    if (!nodes.has(id)) {
      const classes = new Set();
      nodes.set(id, {
        textContent: '',
        innerHTML: '',
        className: '',
        style: {},
        classList: {
          add: (k) => classes.add(k),
          remove: (k) => classes.delete(k),
          contains: (k) => classes.has(k),
          toggle: (k, on) => (on ? classes.add(k) : classes.delete(k)),
        },
      });
    }
    return nodes.get(id);
  }
  element('sbText').textContent = 'sing-box 正常 · 3 成员 · WG usvpswg0';
  element('latChip').textContent = '往返 110ms';
  element('upChip').textContent = '已运行 12 天';
  const previous = ['document', 'window', 'localStorage'].map((key) => [key, Object.getOwnPropertyDescriptor(globalThis, key)]);
  try {
    const invoke = async () => { throw new Error('demo ssh connect refused'); };
    Object.defineProperty(globalThis, 'window', { value: { __TAURI__: { core: { invoke } } }, configurable: true });
    Object.defineProperty(globalThis, 'localStorage', { value: { getItem: () => null }, configurable: true });
    Object.defineProperty(globalThis, 'document', { value: { getElementById: element }, configurable: true });
    const st = {
      activeNodeId: 'vps_main',
      navSeq: 1,
      localConfig: { host: '192.0.2.99', name: 'Broken Primary', sshPort: 22 },
      vpsHistories: {},
    };
    await loadOverview(st, true);
    assert.equal(element('sbText').textContent, TOP_STATUS_DEFAULTS.errorSb);
    assert.equal(element('latChip').textContent, TOP_STATUS_DEFAULTS.latPlaceholder);
    assert.equal(element('upChip').textContent, TOP_STATUS_DEFAULTS.upPlaceholder);
    assert.equal(element('syncChip').textContent, TOP_STATUS_DEFAULTS.syncFailed);
  } finally {
    for (const [key, descriptor] of previous) {
      if (descriptor) Object.defineProperty(globalThis, key, descriptor);
      else delete globalThis[key];
    }
  }
});

check('双直连家宽 + 机场混合分流、链式应急、组内直选机场与 Telegram/WhatsApp 应用分流回归', () => {
  const relayA = { ...usLanding, host: '198.51.100.41', port: 443, nodeName: 'CN2家宽入口', topologyRole: 'standalone', sni: 'swdist.example.com' };
  const relayB = { ...usLanding, host: '198.51.100.42', port: 443, nodeName: '备用家宽入口', topologyRole: 'standalone', sni: 'www.example.com' };
  const tgRoute = clientExport.createAppRouteFromPreset('telegram', [relayA, relayB]);
  const waRoute = clientExport.createAppRouteFromPreset('whatsapp', [relayA, relayB]);
  assert.equal(tgRoute.targetMode, 'exit');
  assert.equal(waRoute.targetMode, 'exit');

  const hybridOpts = {
    format: 'all_platform_yaml',
    frontSubUrl: 'https://example.com/sub?token=demo_hybrid',
    landingAccessMode: 'direct_with_chain_backup',
    allowGroupAirportSelect: true,
    exitFallbackMode: 'none',
    mediaGoogleRegionMode: 'media_only_airport',
    defaultOutboundMode: 'airport',
    includeOpsChannel: false,
    appRoutes: [tgRoute, waRoute],
  };

  const yaml = clientExport.buildAllPlatformYaml([relayA, relayB], hybridOpts);
  assert.equal(clientExport.lintGeneratedExport(yaml, 'all_platform_yaml', hybridOpts).ok, true);
  assert.equal(clientExport.validateExportDraft([relayA, relayB], { ...hybridOpts, generatedContent: yaml }).ok, true);
  // 1) 直连双家宽无 dialer-proxy，应急副本带 dialer-proxy，且首行 DIRECT 防回环
  assert.match(yaml, /name:\s*"落地-CN2家宽入口\(直连\)"/);
  assert.match(yaml, /name:\s*"落地-备用家宽入口\(直连\)"/);
  assert.match(yaml, /name:\s*"落地-CN2家宽入口\(经机场应急\)"[\s\S]*?dialer-proxy:\s*"前置代理"/);
  assert.match(yaml, /IP-CIDR,198\.51\.100\.41\/32,DIRECT,no-resolve/);
  assert.match(yaml, /IP-CIDR,198\.51\.100\.42\/32,DIRECT,no-resolve/);
  // 2) 自动故障转移组存在且位于落地出口首位
  assert.match(yaml, /name:\s*"🛡️ 家宽自动切换"\s+type:\s*fallback/);
  assert.match(yaml, /name:\s*"落地出口"\s+type:\s*select\s+proxies:\s+- "🛡️ 家宽自动切换"/);
  // 3) media_only_airport：Google 锁家宽，YouTube 优先同区机场；各组直挂 front_airport
  assert.match(yaml, /name:\s*"🔍 Google 服务"\s+type:\s*select\s+proxies:\s+- "落地出口"/);
  assert.match(yaml, /name:\s*"🎬 YouTube & 流媒体"\s+type:\s*select\s+proxies:\s+- "🇺🇸 机场美国"/);
  assert.match(yaml, /name:\s*"🐟 漏网之鱼"[\s\S]*?use:\s*\n\s+- front_airport/);
  // 4) Telegram 域名+IP段 与 WhatsApp 均路由至落地出口，无重复 RULE-SET 且自动裁剪死组 💬 Telegram & 社交
  assert.match(yaml, /RULE-SET,telegram_domain,落地出口/);
  assert.match(yaml, /RULE-SET,telegram_ip,落地出口,no-resolve/);
  assert.match(yaml, /RULE-SET,app_whatsapp,落地出口/);
  assert.equal((yaml.match(/^  telegram_domain:$/gm) || []).length, 1);
  assert.equal((yaml.match(/RULE-SET,telegram_domain,/g) || []).length, 1);
  assert.doesNotMatch(yaml, /name:\s*"💬 Telegram & 社交"/, 'Telegram 已被 APP 分流接管时应自动省略死组');

  // 5) Bettbox JS VM 沙箱实跑并校验两次覆写幂等性
  const jsOpts = { ...hybridOpts, format: 'bettbox_js' };
  const js = clientExport.buildBettboxUniversalJs([relayA, relayB], jsOpts);
  assert.equal(clientExport.lintGeneratedExport(js, 'bettbox_js', jsOpts).ok, true);
  const fn = vm.runInNewContext(js + '\nmain;', {});
  const out = fn({ proxies: ['香港 01', '美国 0.5x', '新加坡 01'].map(airportNode) });
  const pDirect = out.proxies.find((p) => p.name === '落地-CN2家宽入口(直连)');
  const pBackup = out.proxies.find((p) => p.name === '落地-CN2家宽入口(经机场应急)');
  assert.ok(pDirect && !pDirect['dialer-proxy'], '直连家宽不得带 dialer-proxy');
  assert.equal(pBackup?.['dialer-proxy'], '前置代理');
  const gMap = groupsByName(out);
  assert.equal(gMap.get('落地出口').proxies[0], '🛡️ 家宽自动切换');
  assert.equal(gMap.get('前置代理').proxies[0], '🛡️ 前置稳定');
  assert.equal(gMap.get('🚀 机场直出').proxies[0], '🛡️ 前置稳定');
  assert.equal(gMap.get('🔍 Google 服务').proxies[0], '落地出口');
  assert.equal(gMap.get('🎬 YouTube & 流媒体').proxies[0], '🇺🇸 机场美国');
  assert.equal(gMap.has('💬 Telegram & 社交'), false, 'JS 覆写同样应自动省略无可达规则的社交死组');
  assert.ok(gMap.get('🐟 漏网之鱼').proxies.includes('香港 01'), '分流组内应可直接点选机场节点');
  assert.equal(JSON.stringify(fn(out)), JSON.stringify(out), '混合直连覆写两次必须幂等');
});

check('规则遮蔽/死组防线、APAC 词边界、gecko/空格正则、JS proxy-providers、13 域防送中与单节点链接修复回归', async () => {
  const uiConst = await import(pathToFileURL(path.join(SRC_DIR, 'constants', 'ui-constants.js')).href);
  const relayA = { ...usLanding, key: 'r1::in::me', host: '198.51.100.41', port: 443, nodeName: 'RelayA', topologyRole: 'standalone', sni: 'a.example.com' };
  const relayB = { ...usLanding, key: 'r2::in::me', host: '198.51.100.42', port: 443, nodeName: 'RelayB', topologyRole: 'standalone', sni: 'b.example.com' };

  // 1) APAC 词边界不误伤 Moscow / Ukraine / Network / Mobile；gecko 默认放行，未知 obfs 才判坏，1\s*💎 兼容空格
  const apacRe = new RegExp(uiConst.EXPORT_APAC_FILTER_RE2.replace(/^\(\?i\)/, ''), 'i');
  for (const okName of ['🇭🇰 HK 01', 'JP Tokyo', 'TW-Hinet', 'SG 01', 'KR Seoul', 'MO 01', '香港专线']) {
    assert.ok(apacRe.test(okName), `亚太正则应匹配: ${okName}`);
  }
  for (const badName of ['🇷🇺 Moscow 1x', '🇺🇦 Ukraine 1x', '🇺🇸 Network 1x', '🇬🇧 Mobile 1x']) {
    assert.ok(!apacRe.test(badName), `亚太正则不得误匹配非亚太节点: ${badName}`);
  }
  const geckoRe = new RegExp(uiConst.EXPORT_CUSTOM_EXCLUDE_PRESETS.gecko, 'i');
  for (const hit of ['Yue · 🇭🇰 Hong Kong Residential 1 💎', '🇯🇵 日本家宽1💎', 'Yue · 🇺🇸 USA 1']) {
    assert.ok(geckoRe.test(hit), `gecko 快捷排除应命中: ${hit}`);
  }
  for (const keep of ['Yue · 🇭🇰 Hong Kong Residential 2 💎', 'Yue · 🇺🇸 USA 11', 'Yue · 🇭🇰 Hong Kong 2']) {
    assert.ok(!geckoRe.test(keep), `gecko 快捷排除应放行: ${keep}`);
  }

  // 2) Bettbox JS：放行 gecko、拦截未知 obfs、proxy-providers 模式带 (?i) 与亚太 filter 及 customExclude
  const jsCode = clientExport.buildBettboxUniversalJs([relayA], {
    landingAccessMode: 'direct',
    excludeHighMult: true,
    customExclude: '特殊排除',
  });
  const jsMain = vm.runInNewContext(jsCode + '\nmain;', {});
  const jsFlat = jsMain({
    proxies: [
      { name: '🇭🇰 Hong Kong 1 💎', type: 'hysteria2', obfs: 'gecko', server: 'hk1.example.com', port: 443 },
      { name: '🇯🇵 Japan 2 💎', type: 'vless', server: 'jp1.example.com', port: 443 },
      { name: '🇸🇬 BadObfs', type: 'hysteria2', obfs: 'unknown_obfs', server: 'sg1.example.com', port: 443 },
      { name: '🇷🇺 Moscow 1x', type: 'vless', server: 'ru1.example.com', port: 443 },
      { name: '🇺🇦 Ukraine 1x', type: 'vless', server: 'ua1.example.com', port: 443 },
    ],
  });
  const speedList = groupsByName(jsFlat).get('⚡ 前置测速').proxies;
  assert.ok(speedList.includes('🇭🇰 Hong Kong 1 💎'), 'Mihomo v1.19.27+ 原生支持 gecko，不应误判损坏');
  assert.ok(speedList.includes('🇯🇵 Japan 2 💎'));
  assert.ok(!speedList.includes('🇸🇬 BadObfs'), '未知非法 obfs 应继续剔出自动测速池');
  assert.ok(!speedList.includes('🇷🇺 Moscow 1x') && !speedList.includes('🇺🇦 Ukraine 1x'));
  assert.ok(groupsByName(jsFlat).has('💬 Telegram & 社交'), '未配置 Telegram APP 分流时应保留社交组');

  const jsPpOnly = jsMain({ 'proxy-providers': { sub1: { type: 'http', url: 'https://example.com' } } });
  const ppSpeed = groupsByName(jsPpOnly).get('⚡ 前置测速');
  assert.match(ppSpeed.filter, /^\(\?i\)\(\?:/, 'proxy-providers 模式必须保留亚太地区过滤');
  assert.match(ppSpeed['exclude-filter'], /^\(\?i\)\(\?:/, 'proxy-providers 模式必须带 (?i)');
  assert.ok(ppSpeed['exclude-filter'].includes('特殊排除'), 'proxy-providers 模式必须保留 customExclude');

  // 3) 纯自建 APP 规则优先于 SERVICE_RULES，且 minimal 保留 APP 规则集，(含运维) 纳入直连落地 IP
  const claudeRoute = { ...clientExport.createAppRouteFromPreset('claude', [relayA, relayB]), landingKeys: [relayB.key] };
  const tgRoute = clientExport.createAppRouteFromPreset('telegram', [relayA, relayB]);
  const standStd = clientExport.buildStandaloneYaml([relayA, relayB], {
    standaloneLayout: 'standard',
    includeOpsChannel: true,
    appRoutes: [claudeRoute, tgRoute],
  });
  assert.equal(clientExport.lintGeneratedExport(standStd, 'standalone_yaml').ok, true);
  assert.match(standStd, /DOMAIN-SUFFIX,claude\.ai,🧠 Claude/, '纯自建中 Claude APP 分流必须优先于内置 AI 服务');
  assert.doesNotMatch(standStd, /DOMAIN-SUFFIX,claude\.ai,🤖 AI 服务/, '重复的 claude.ai 内置规则应被去重');
  assert.equal((standStd.match(/RULE-SET,telegram_domain,/g) || []).length, 1);
  assert.match(standStd, /IP-CIDR,198\.51\.100\.41\/32,🔧 运维通道,no-resolve/, '含运维模式下直连落地 IP 应纳入运维通道');

  const standMin = clientExport.buildStandaloneYaml([relayA], { standaloneLayout: 'minimal', appRoutes: [tgRoute] });
  assert.equal(clientExport.lintGeneratedExport(standMin, 'standalone_yaml').ok, true);
  assert.match(standMin, /telegram_ip:/, 'minimal 布局含 Telegram APP 规则时必须挂载 telegram_ip 规则集');
  assert.match(standMin, /RULE-SET,telegram_ip,落地出口,no-resolve/);

  // 4) 三形态 13 域防送中 + 4 份 AI 规则集对齐（含 all_platform_yaml 与 remote_agent.py）
  const hybridAll = clientExport.buildAllPlatformYaml([relayA, relayB], {
    frontSubUrl: 'https://example.com/sub',
    landingAccessMode: 'direct_with_chain_backup',
    includeOpsChannel: true,
  });
  assert.equal(clientExport.lintGeneratedExport(hybridAll, 'all_platform_yaml').ok, true);
  for (const dom of ['gls.android.com', 'supl.google.com', 'gllto.glpals.com', 'location.services.mozilla.com', 'gs-loc.apple.com', 'gs-loc-cn.apple.com']) {
    assert.ok(hybridAll.includes(`DOMAIN-SUFFIX,${dom},REJECT`), `all_platform_yaml 缺少防送中域: ${dom}`);
    assert.ok(standStd.includes(`DOMAIN-SUFFIX,${dom},REJECT`), `standalone_yaml 缺少防送中域: ${dom}`);
    assert.ok(jsCode.includes(`DOMAIN-SUFFIX,${dom},REJECT`), `bettbox_js 缺少防送中域: ${dom}`);
  }
  for (const [aiKey] of uiConst.EXPORT_AI_RULE_PROVIDERS) {
    assert.ok(hybridAll.includes(`  ${aiKey}:`), `all_platform_yaml 缺少 AI 规则集: ${aiKey}`);
    assert.ok(hybridAll.includes(`RULE-SET,${aiKey},🤖 AI 服务`), `all_platform_yaml 缺少 AI 路由: ${aiKey}`);
  }
  const remotePyText = fs.readFileSync(path.join(ROOT, 'src-tauri', 'assets', 'remote_agent.py'), 'utf8');
  assert.ok(remotePyText.includes('gs-loc.apple.com') && remotePyText.includes('supl.google.com'));

  // 5) lintGeneratedExport 拦截死策略组与重复遮蔽规则
  const withDeadGroup = hybridAll.replace(
    '  - name: "🐟 漏网之鱼"',
    '  - name: "👻 死组"\n    type: select\n    proxies:\n      - DIRECT\n\n  - name: "🐟 漏网之鱼"',
  );
  assert.equal(clientExport.lintGeneratedExport(withDeadGroup, 'all_platform_yaml').ok, false);
  const withDupRule = hybridAll.replace(
    '  - "MATCH,🐟 漏网之鱼"',
    '  - "RULE-SET,google_domain,🐟 漏网之鱼"\n  - "MATCH,🐟 漏网之鱼"',
  );
  assert.equal(clientExport.lintGeneratedExport(withDupRule, 'all_platform_yaml').ok, false);

  // 6) 单节点链接与单节点 YAML 修复（空 flow、http:// 标准编码、wireguard ip/address、按拓扑角色决定 dialer）
  const vlessNoFlow = formatMod.buildStandardNodeLink(
    { tag: 'v-noflow', type: 'vless', listenPort: 443, sni: 'example.com', reality: false },
    '198.51.100.1', '', 'PlainVless', { name: 'u1', uuid: '11111111-4444-4aaa-8bbb-000000000099', flow: '' },
  );
  assert.ok(!vlessNoFlow.includes('flow='), '显式空 flow 不得伪造 xtls-rprx-vision');
  assert.ok(vlessNoFlow.includes('security=tls') && !vlessNoFlow.includes('security=reality'));
  const httpLink = formatMod.buildStandardNodeLink(
    { tag: 'h1', type: 'http', listenPort: 8080 }, '198.51.100.1', '', 'HttpNode', { username: 'a b', password: 'p@1' },
  );
  assert.equal(httpLink, 'http://a%20b:p%401@198.51.100.1:8080#HttpNode-a%20b');
  const wgLink = formatMod.buildStandardNodeLink(
    { tag: 'wg1', type: 'wireguard', listenPort: 51820 }, '198.51.100.1', 'PUB', 'WgNode', { username: 'p1', password: 'PRIV' },
  );
  assert.ok(wgLink.includes('address=10.0.0.2%2F32'), 'wireguard 分享链接应携带本端 address');
  const wgYaml = formatMod.buildMihomoYaml(
    { tag: 'wg1', type: 'wireguard', listenPort: 51820 }, '198.51.100.1', 'PUB', 'WgNode', { username: 'p1', password: 'PRIV' }, '',
  );
  assert.match(wgYaml, /ip:\s*"10\.0\.0\.2"/);
  assert.equal(formatMod.resolveSingleNodeDialer({ topologyRole: 'standalone', nodeRole: 'vps' }, '前置代理'), '');
  assert.equal(formatMod.resolveSingleNodeDialer({ topologyRole: 'front', nodeRole: 'vps' }, '前置代理'), '');
  assert.equal(formatMod.resolveSingleNodeDialer({ topologyRole: 'landing', nodeRole: 'vps' }, '前置代理'), '前置代理');
  assert.equal(formatMod.resolveSingleNodeDialer({ topologyRole: '', nodeRole: 'nat' }, '前置代理'), '前置代理');
  const directSingleYaml = formatMod.buildMihomoYaml(
    { tag: 'v1', type: 'vless', listenPort: 443, sni: 'swdist.apple.com', shortId: 'abcd' },
    '198.51.100.41', 'PK', 'DirectRelay', { name: 'me', uuid: '11111111-4444-4aaa-8bbb-000000000088', flow: 'xtls-rprx-vision' }, '',
  );
  assert.ok(!directSingleYaml.includes('dialer-proxy:'), '直连单节点 YAML 不应附带 dialer-proxy');
  assert.match(directSingleYaml, /ip-version:\s*ipv4-prefer/);
});

await checkAsync('家宽机总览渲染 WireGuard 多 Peer 卡片、NAT Conntrack 与 vnstat 月单向统计', async () => {
  const nodes = new Map();
  function element(id) {
    if (!nodes.has(id)) {
      const classes = new Set();
      nodes.set(id, {
        textContent: '',
        innerHTML: '',
        className: '',
        style: {},
        disabled: false,
        clientWidth: 520,
        setAttribute: () => {},
        classList: {
          add: (k) => classes.add(k),
          remove: (k) => classes.delete(k),
          contains: (k) => classes.has(k),
          toggle: (k, on) => (on ? classes.add(k) : classes.delete(k)),
        },
        querySelectorAll: () => [],
      });
    }
    return nodes.get(id);
  }
  const previous = ['document', 'window', 'localStorage'].map((key) => [key, Object.getOwnPropertyDescriptor(globalThis, key)]);
  try {
    const invoke = async (cmd) => {
      if (cmd === 'get_overview') {
        return {
          data: {
            serverName: 'Demo Residential GW',
            host: '192.0.2.77',
            sshPort: 22,
            servicePort: 20460,
            os: 'Debian GNU/Linux 12',
            kernel: '6.1.0',
            uptimeSec: 864000,
            sshLatencyMs: 95,
            monthlyQuotaGB: 2000,
            trafficBillingMode: 'unidirectional',
            portBandwidthMbps: 80,
            cpu: { percent: 3.2, cores: 2, load: [0.05, 0.04, 0.02] },
            memory: { total: 2147483648, used: 314572800, percent: 14.6 },
            disk: { total: 21474836480, used: 4294967296, free: 17179869184, percent: 20.0 },
            network: {
              iface: 'eth0',
              rxBytes: 1073741824,
              txBytes: 2147483648,
              rxBps: 1200000,
              txBps: 1400000,
              tcpRetrans: { totalPct: 0.12, deltaPct: 0.0 },
              conntrack: { count: 240, max: 65536, percent: 0.4 },
              monthlyBilled: { rxBytes: 107374182400, txBytes: 161061273600, year: 2026, month: 12, source: 'vnstat' },
            },
            singbox: { installed: false, active: false, status: 'not_installed', version: 'none', memoryBytes: 0, config: {} },
            wgTunnel: {
              active: true,
              role: 'server',
              interface: 'usvpswg0',
              listenPort: 20460,
              txBytes: 3221225472,
              rxBytes: 2147483648,
              peerCount: 2,
              interfaces: [{
                name: 'usvpswg0',
                listenPort: 20460,
                peers: [
                  { publicKeyPrefix: 'AAA11111', endpoint: '198.51.100.41:48316', endpointHost: '198.51.100.41', allowedIps: ['10.8.0.2/32'], handshakeAgeSec: 25, rxBytes: 1500000000, txBytes: 2500000000 },
                  { publicKeyPrefix: 'BBB22222', endpoint: '198.51.100.42:59546', endpointHost: '198.51.100.42', allowedIps: ['10.8.0.3/32'], handshakeAgeSec: 320, rxBytes: 647483648, txBytes: 721225472 },
                ],
              }],
            },
            memberLive: null,
            security: { checkedAt: '12:00:00', failedSsh24h: 0, fail2banTotal: 2, fail2banCurrent: 0, fail2banActive: true, sshPasswordAuth: 'no', ufwRules: ['20460/udp ALLOW 198.51.100.41'], recentLogins: [] },
          },
        };
      }
      return { ok: true, data: {} };
    };
    Object.defineProperty(globalThis, 'window', { value: { __TAURI__: { core: { invoke } } }, configurable: true });
    Object.defineProperty(globalThis, 'localStorage', { value: { getItem: () => null }, configurable: true });
    Object.defineProperty(globalThis, 'document', { value: { getElementById: element }, configurable: true });
    const st = {
      activeNodeId: 'vps_main',
      navSeq: 2,
      localConfig: {
        host: '192.0.2.77',
        name: 'Demo Residential GW',
        sshPort: 22,
        engineProfile: { engineHint: 'monitor_only' },
        natNodes: [
          { id: 'relay_a', name: 'Demo CN2 Relay', nodeRole: 'vps', publicIp: '198.51.100.41', sshPort: 22 },
          { id: 'relay_b', name: 'Demo Alt Relay', nodeRole: 'vps', publicIp: '198.51.100.42', sshPort: 22 },
        ],
      },
      vpsHistories: {},
      nodeCapCache: {},
    };
    await loadOverview(st, true);
    assert.match(element('overviewMemberTitle').textContent, /WireGuard/);
    assert.match(element('overviewMemberStrip').innerHTML, /Demo CN2 Relay/);
    assert.match(element('overviewMemberStrip').innerHTML, /Demo Alt Relay/);
    assert.match(element('overviewMemberStrip').innerHTML, /⚠️/);
    assert.match(element('conntrackPill').textContent, /240 \/ 65536/);
    assert.match(element('trafficCardLabel').textContent, /vnstat/);
    assert.equal(element('trafficVal').textContent, '150.0');
    await new Promise((resolve) => setTimeout(resolve, 10));
  } finally {
    for (const [key, descriptor] of previous) {
      if (descriptor) Object.defineProperty(globalThis, key, descriptor);
      else delete globalThis[key];
    }
  }
});

await checkAsync('网卡丢包/泛洪/TCP状态/WG速率监控、成员实时速率、minimal 运维+AI+Fake-IP 规则及 Reality 字段无损保留回归', async () => {
  const uiConst = await import(pathToFileURL(path.join(SRC_DIR, 'constants', 'ui-constants.js')).href);

  // 1) format.fmtRate 与 audit.computeAuditRates 增量速率校验（连接关闭/重启不产生负数）
  assert.equal(formatMod.fmtRate(0), '0 B/s');
  assert.equal(formatMod.fmtRate(2048), '2.00 KB/s');
  const rateState = {};
  const r0 = computeAuditRates(rateState, 'n1', {
    uploadTotal: 1000, downloadTotal: 2000,
    connections: [{ id: 'c1', user: 'Alice', upload: 100, download: 500 }],
  }, 1000);
  assert.equal(r0.hasSample, false);
  const r1 = computeAuditRates(rateState, 'n1', {
    uploadTotal: 11000, downloadTotal: 22000,
    connections: [
      { id: 'c1', user: 'Alice', upload: 1100, download: 2500 },
      { id: 'c2', user: 'Bob', upload: 500, download: 1500 },
    ],
  }, 11000);
  assert.equal(r1.hasSample, true);
  assert.equal(r1.totalUpBps, 1000);
  assert.equal(r1.totalDownBps, 2000);
  assert.equal(r1.users.Alice.upBps, 100);
  assert.equal(r1.users.Alice.downBps, 200);
  assert.equal(r1.users.Bob.upBps, 50);
  assert.equal(r1.users.Bob.downBps, 150);
  const rReboot = computeAuditRates(rateState, 'n1', {
    uploadTotal: 200, downloadTotal: 300, connections: [],
  }, 21000);
  assert.equal(rReboot.totalUpBps, 0);
  assert.equal(rReboot.totalDownBps, 0);

  // 2) minimal 极简双线：保留 4 套 AI .mrs、国内/粉笔 Fake-IP 黑名单、120s/3000ms fallback，且按需支持运维通道而不外泄
  const rA = { ...usLanding, key: 'rA::v::me', host: '198.51.100.51', port: 443, nodeName: 'CN2Relay', topologyRole: 'standalone', sni: 'learn.example.com' };
  const rB = { ...usLanding, key: 'rB::v::me', host: '198.51.100.52', port: 443, nodeName: 'AltRelay', topologyRole: 'standalone', sni: 'www.example.com' };
  const minNoOps = clientExport.buildStandaloneYaml([rA, rB], {
    frontCtxs: [], standaloneLayout: 'minimal', includeOpsChannel: false, extraManagedIps: ['192.0.2.99'],
  });
  assert.equal(clientExport.lintGeneratedExport(minNoOps, 'standalone_yaml').ok, true);
  assert.equal((yamlSection(minNoOps, 'proxy-groups').match(/^  - name:/gm) || []).length, 2);
  assert.ok(!minNoOps.includes('192.0.2.99') && !minNoOps.includes('🔧 运维通道'));
  assert.match(minNoOps, /interval:\s*120/);
  assert.match(minNoOps, /timeout:\s*3000/);
  assert.match(minNoOps, /fake-ip-filter-mode:\s*"blacklist"/);
  assert.ok(minNoOps.includes('"rule-set:cn_domain"') && minNoOps.includes('"+.fenbi.com"'));
  assert.ok(minNoOps.includes('"+.fenbi.com": ["https://223.5.5.5/dns-query"'));
  for (const [aiKey] of uiConst.EXPORT_AI_RULE_PROVIDERS) {
    assert.ok(minNoOps.includes(`  ${aiKey}:`), `minimal 模式缺少 AI 规则集: ${aiKey}`);
    assert.ok(minNoOps.includes(`RULE-SET,${aiKey},落地出口`), `minimal 模式缺少 AI 路由: ${aiKey}`);
  }
  const minWithOps = clientExport.buildStandaloneYaml([rA, rB], {
    frontCtxs: [], standaloneLayout: 'minimal', includeOpsChannel: true, includeAllManagedIps: true, extraManagedIps: ['192.0.2.99'],
  });
  assert.equal(clientExport.lintGeneratedExport(minWithOps, 'standalone_yaml').ok, true);
  assert.equal((yamlSection(minWithOps, 'proxy-groups').match(/^  - name:/gm) || []).length, 3);
  assert.match(minWithOps, /IP-CIDR,192\.0\.2\.99\/32,🔧 运维通道,no-resolve/);
  const brokenFakeIp = minNoOps.replace('fake-ip-filter-mode: "blacklist"', 'fake-ip-filter-mode: "whitelist"');
  assert.equal(clientExport.lintGeneratedExport(brokenFakeIp, 'standalone_yaml').ok, false);

  // 3) overview.js 渲染网卡丢包、TCP 连接态、WG 实时速率与疑似泛洪预警胶囊
  for (const id of ['nicDropsPill', 'tcpStatesPill', 'wgRatePill', 'floodWarnPill']) {
    assert.equal(htmlText.split('id="' + id + '"').length - 1, 1, `HTML 必须包含唯一 #${id}`);
  }
  const nodes = new Map();
  function element(id) {
    if (!nodes.has(id)) {
      const classes = new Set();
      nodes.set(id, {
        textContent: '', innerHTML: '', className: '', title: '', style: {}, disabled: false, clientWidth: 520,
        setAttribute: () => {}, querySelectorAll: () => [],
        classList: {
          add: (k) => classes.add(k), remove: (k) => classes.delete(k),
          contains: (k) => classes.has(k), toggle: (k, on) => (on ? classes.add(k) : classes.delete(k)),
        },
      });
    }
    return nodes.get(id);
  }
  const previous = ['document', 'window', 'localStorage'].map((key) => [key, Object.getOwnPropertyDescriptor(globalThis, key)]);
  try {
    const invoke = async (cmd) => (cmd === 'get_overview' ? {
      data: {
        serverName: 'Demo Flood Relay', host: '198.51.100.51', sshPort: 22, servicePort: 443,
        os: 'Debian 12', kernel: '6.1', uptimeSec: 3600, sshLatencyMs: 80, monthlyQuotaGB: 800,
        trafficBillingMode: 'bidirectional', portBandwidthMbps: 500,
        cpu: { percent: 8.5, cores: 1, load: [0.1, 0.1, 0.1] },
        memory: { total: 1073741824, used: 200000000, percent: 18.6 },
        disk: { total: 10737418240, used: 2000000000, free: 8737418240, percent: 18.6 },
        network: {
          iface: 'eth0', rxBytes: 3000000000, txBytes: 900000000, rxBps: 900000, txBps: 100000,
          tcpRetrans: { totalPct: 0.4, deltaPct: 0.1 },
          nicDrops: { rxPackets: 100000, txPackets: 50000, rxDrops: 14529, txDrops: 0, rxErrs: 0, txErrs: 0, rxDropDelta: 65, txDropDelta: 0, rxErrDelta: 0, txErrDelta: 0, rxDropPct: 1.5, txDropPct: 0 },
          udpStats: { inDatagrams: 5000, noPorts: 2, inErrors: 0, rcvbufErrors: 0 },
          tcpStates: { established: 24, synRecv: 35, timeWait: 12, total: 80 },
          conntrack: { count: 120, max: 65536, percent: 0.2 },
          monthlyBilled: null,
        },
        singbox: { installed: true, active: true, status: 'active', version: 'sing-box version 1.14.7', memoryBytes: 30000000, config: { listenPort: 443, sni: 'learn.example.com', userCount: 3, antiChinaEnabled: true, clashApiEnabled: true } },
        wgTunnel: { active: true, role: 'client_full_tunnel', interface: 'usvpswg0', endpoint: '192.0.2.77:20460', rxBytes: 200000000, txBytes: 500000000, rxBps: 40000, txBps: 50000, handshakeAgeSec: 18, peerCount: 1, interfaces: [] },
        memberLive: null,
        security: { checkedAt: '12:00:00', failedSsh24h: 0, fail2banTotal: 0, fail2banCurrent: 0, fail2banActive: true, sshPasswordAuth: 'no', ufwRules: ['443/tcp ALLOW'], recentLogins: [] },
      },
    } : { ok: true, data: {} });
    Object.defineProperty(globalThis, 'window', { value: { __TAURI__: { core: { invoke } } }, configurable: true });
    Object.defineProperty(globalThis, 'localStorage', { value: { getItem: () => null }, configurable: true });
    Object.defineProperty(globalThis, 'document', { value: { getElementById: element }, configurable: true });
    await loadOverview({ activeNodeId: 'vps_main', navSeq: 3, localConfig: { host: '198.51.100.51', name: 'Demo Flood Relay', sshPort: 22 }, vpsHistories: {}, nodeCapCache: {} }, true);
    assert.match(element('nicDropsPill').textContent, /14529.*窗口 \+65.*1\.50%/);
    assert.match(element('nicDropsPill').className, /red/);
    assert.match(element('tcpStatesPill').textContent, /TCP 活跃 24 · 半开 35 · TW 12/);
    assert.match(element('tcpStatesPill').className, /orange/);
    assert.match(element('wgRatePill').textContent, /WG usvpswg0/);
    assert.match(element('floodWarnPill').textContent, /泛洪/);
    assert.ok(!element('floodWarnPill').classList.contains('hidden'));
    await new Promise((resolve) => setTimeout(resolve, 10));
  } finally {
    for (const [key, descriptor] of previous) {
      if (descriptor) Object.defineProperty(globalThis, key, descriptor);
      else delete globalThis[key];
    }
  }

  // 4) 静态断言 remote_agent.py 已含无损 Reality 字段保留与物理主网卡识别加固
  const remotePy = fs.readFileSync(path.join(ROOT, 'src-tauri', 'assets', 'remote_agent.py'), 'utf8');
  assert.ok(remotePy.includes('handshakeBindInterface') && remotePy.includes('maxTimeDifference'));
  assert.ok(remotePy.includes('ref_handshake') && remotePy.includes('VIRTUAL_IFACE_PREFIXES'));
  assert.ok(remotePy.includes('get_tcp_states') && remotePy.includes('get_udp_stats'));
});

console.log('\n=== [4/4] 开源仓库隐私防泄漏扫描 ===');
check('privacy-check.mjs 零告警通过', () => {
  const res = spawnSync(process.execPath, [path.join(ROOT, 'scripts', 'privacy-check.mjs')], {
    encoding: 'utf8',
  });
  assert.equal(res.status, 0, res.stderr || res.stdout);
});

console.log(`\n${'='.repeat(48)}`);
if (failures.length > 0) {
  console.error(`❌ VERIFY-ALL FAILED: ${failures.length} 项失败 / ${passCount} 项通过`);
  process.exit(1);
}
console.log(`✅ VERIFY-ALL PASSED: ${passCount}/${passCount} 项全绿通过！`);
