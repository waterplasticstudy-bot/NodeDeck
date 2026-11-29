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

console.log('\n=== [2/4] 导出引擎、倍率过滤与 Demo Mock 回归 ===');
const clientExport = await import(pathToFileURL(path.join(SRC_DIR, 'utils', 'client-export.js')).href);
const formatMod = await import(pathToFileURL(path.join(SRC_DIR, 'utils', 'format.js')).href);
const demoMod = await import(pathToFileURL(path.join(SRC_DIR, 'utils', 'demo-mock.js')).href);
const trafficView = await import(pathToFileURL(path.join(SRC_DIR, 'utils', 'traffic-view.js')).href);

const OFFICIAL_SNAP = {
  usedBytes: Math.round(78.66 * (1024 ** 3)),
  totalBytes: 3000 * (1024 ** 3),
  usedText: '78.66 GB',
  totalText: '3000 GB',
  percent: 2.6,
  cycleText: '2026-11-01 → 2026-12-01',
  syncedAt: String(Math.floor(new Date(2026, 10, 29, 7, 0, 0).getTime() / 1000)),
  source: 'dashboard',
};

check('官方 78.66GB 加上短开机网卡仍显示官方用量，不是 0.0', () => {
  const now = new Date(2026, 10, 29, 12, 0, 0).getTime();
  const anchor = OFFICIAL_SNAP.usedBytes;
  const card = trafficView.buildVpsTrafficCard({
    snapshot: { ...OFFICIAL_SNAP, cycleAnchorBytes: anchor, cycleAnchorSource: 'vnstat' },
    billingCycle: 'monthly',
    monthlyQuotaGB: 3000,
    machineCycleBytes: anchor,
    machineCycleSource: 'vnstat',
    rxBytes: Math.round(0.01 * (1024 ** 3)),
    txBytes: Math.round(0.01 * (1024 ** 3)),
    uptimeSec: 3 * 60,
    nowMs: now,
    accountId: 'vps',
    portalReady: true,
  });
  assert.equal(card.pending, false);
  assert.equal(card.label, '本月双向总计 · 3TB配额');
  assert.equal(card.valueText, '78.66');
  assert.notEqual(card.valueText, '0.0');
  assert.equal(card.percentText, '已用 2.6%');
  assert.equal(card.meta, `仪表盘识别 · ${formatMod.fmtSyncedTime(OFFICIAL_SNAP.syncedAt)}`);
  assert.match(card.sub, /折算单向约 39\.3 GB/);
  const elapsed = (now - new Date(2026, 10, 1).getTime()) / 1000;
  const daily = (78.66 / 2) / (elapsed / 86400);
  assert.match(card.sub, new RegExp(`日均 ${daily.toFixed(1)}`));
  assert.equal(card.action, null);
  assert.equal(card.ringColor, 'var(--green)');
});

check('计费周期刚开始时不使用 0.1 天保底硬估日均', () => {
  const card = trafficView.buildVpsTrafficCard({
    snapshot: { ...OFFICIAL_SNAP, cycleAnchorBytes: OFFICIAL_SNAP.usedBytes, cycleAnchorSource: 'vnstat' },
    billingCycle: 'monthly',
    monthlyQuotaGB: 3000,
    machineCycleBytes: OFFICIAL_SNAP.usedBytes,
    machineCycleSource: 'vnstat',
    nowMs: new Date(2026, 10, 1, 0, 3, 0).getTime(),
  });
  assert.match(card.sub, /折算单向约 39\.3 GB/);
  assert.doesNotMatch(card.sub, /日均/);
  assert.equal(card.dailyGb, null);
});

check('没有官方快照时显示本机周期累计和待同步，不用开机网卡冒充月度 0%', () => {
  const card = trafficView.buildVpsTrafficCard({
    snapshot: null,
    monthlyQuotaGB: 3000,
    machineCycleBytes: 0,
    machineCycleSource: 'ledger',
    rxBytes: 5 * (1024 ** 3),
    txBytes: 5 * (1024 ** 3),
    uptimeSec: 180,
    accountId: 'vps',
    portalReady: true,
    nowMs: new Date(2026, 10, 29, 12, 0, 0).getTime(),
  });
  assert.equal(card.pending, true);
  assert.equal(card.valueText, '0.0');
  assert.notEqual(card.valueText, '10.0');
  assert.equal(card.percentText, '待同步');
  assert.notEqual(card.percentText, '已用 0.0%');
  assert.equal(card.pillTone, 'gray');
  assert.equal(card.action, 'sync');
  assert.equal(card.ringColor, 'transparent');
});

check('重启不把本机周期累计清零', () => {
  const prev = {
    rxBytes: 8_000_000_000,
    txBytes: 2_000_000_000,
    uptimeSec: 400_000,
    cycleTotalBytes: 50 * (1024 ** 3),
    month: '2026-11',
  };
  const rebooted = trafficView.applyCycleSample(prev, {
    rxBytes: 20_000_000,
    txBytes: 5_000_000,
    uptimeSec: 180,
    month: '2026-11',
  });
  assert.equal(rebooted.cycleTotalBytes, prev.cycleTotalBytes);
  const grown = trafficView.applyCycleSample(prev, {
    rxBytes: prev.rxBytes + 600,
    txBytes: prev.txBytes,
    uptimeSec: prev.uptimeSec + 30,
    month: '2026-11',
  });
  assert.equal(grown.cycleTotalBytes, prev.cycleTotalBytes + 600);
  const fresh = trafficView.applyCycleSample(null, {
    rxBytes: 9_000_000_000,
    txBytes: 1,
    uptimeSec: 180,
    month: '2026-11',
  });
  assert.equal(fresh.cycleTotalBytes, 0);
  const card = trafficView.buildVpsTrafficCard({
    snapshot: null,
    monthlyQuotaGB: 3000,
    machineCycleBytes: rebooted.cycleTotalBytes,
    machineCycleSource: 'ledger',
    rxBytes: 20_000_000,
    txBytes: 5_000_000,
    accountId: 'vps',
    portalReady: true,
  });
  assert.equal(card.valueText, '50.0');
  assert.equal(card.percentText, '待同步');
});

check('新的官方同步会重锚，不再叠加上一次的增量或开机流量', () => {
  const gb = 1024 ** 3;
  const officialBefore = Math.round(78.66 * gb);
  const anchorBefore = 100 * gb;
  const machineNow = 110 * gb;
  const before = trafficView.shownBillingBytes({
    hasOfficial: true,
    officialUsedBytes: officialBefore,
    machineCycleBytes: machineNow,
    anchorBytes: anchorBefore,
    anchorSource: 'ledger',
    machineSource: 'ledger',
  });
  assert.equal(before, officialBefore + (machineNow - anchorBefore));
  const synced = trafficView.anchorOfficialSnapshot({
    usedBytes: Math.round(90 * gb),
    totalBytes: 3000 * gb,
    usedText: '90.00 GB',
    totalText: '3000 GB',
    source: 'dashboard',
  }, machineNow, 'ledger');
  const after = trafficView.shownBillingBytes({
    hasOfficial: true,
    officialUsedBytes: synced.usedBytes,
    machineCycleBytes: machineNow,
    anchorBytes: synced.cycleAnchorBytes,
    anchorSource: synced.cycleAnchorSource,
    machineSource: 'ledger',
  });
  assert.equal(after, synced.usedBytes);
  assert.notEqual(after, synced.usedBytes + machineNow);
  assert.notEqual(after, synced.usedBytes + (machineNow - anchorBefore));
  const mismatched = trafficView.shownBillingBytes({
    hasOfficial: true,
    officialUsedBytes: synced.usedBytes,
    machineCycleBytes: 5 * gb,
    anchorBytes: machineNow,
    anchorSource: 'vnstat',
    machineSource: 'ledger',
  });
  assert.equal(mismatched, synced.usedBytes);
});

check('未手选时 VPS 快照优先于机场，两台 VPS 快照则不猜测', () => {
  const airport = {
    id: 'air',
    category: 'airport',
    portalUrl: 'https://portal.example.com',
    billingCycle: 'monthly',
    trafficSnapshot: { totalBytes: 100, usedBytes: 10, percent: 10, source: 'subscription' },
  };
  const vps = {
    id: 'vps',
    category: 'vps',
    portalUrl: 'https://panel.example.com',
    billingCycle: 'monthly',
    trafficSnapshot: OFFICIAL_SNAP,
  };
  const picked = trafficView.officialTrafficFields({
    officialTrafficAccountId: '',
    providerAccounts: [airport, vps],
  });
  assert.equal(picked.officialTrafficAccountId, 'vps');
  assert.equal(picked.trafficSnapshot.usedText, '78.66 GB');
  assert.equal(picked.officialTrafficAmbiguous, false);

  const bareVps = { ...vps, trafficSnapshot: null };
  const notAirport = trafficView.officialTrafficFields({
    providerAccounts: [airport, bareVps],
  });
  assert.equal(notAirport.officialTrafficAccountId, 'vps');
  assert.equal(notAirport.trafficSnapshot, null);
  assert.equal(notAirport.officialTrafficPortalReady, true);

  const ambiguous = trafficView.resolveOfficialTrafficLink({
    providerAccounts: [vps, { ...vps, id: 'vps2' }],
  });
  assert.equal(ambiguous.status, 'ambiguous');
  assert.equal(ambiguous.account, null);
});

await checkAsync('演示模式总览是计费周期单面，78.66GB 不跟开机网卡走', async () => {
  demoMod.resetDemoState();
  const overview = await demoMod.demoInvoke('get_overview');
  const data = overview.data;
  assert.equal(data.trafficSnapshot.usedText, '78.66 GB');
  assert.equal(data.trafficSnapshot.cycleAnchorBytes, data.machineCycleBytes);
  assert.equal(data.officialTrafficAccountId, 'acc_demo_vps');
  const bootBytes = data.network.rxBytes + data.network.txBytes;
  assert.notEqual(bootBytes, data.machineCycleBytes);
  const card = trafficView.buildVpsTrafficCard({
    snapshot: data.trafficSnapshot,
    billingCycle: data.officialTrafficBillingCycle,
    monthlyQuotaGB: data.monthlyQuotaGB,
    machineCycleBytes: data.machineCycleBytes,
    machineCycleSource: data.machineCycleSource,
    rxBytes: data.network.rxBytes,
    txBytes: data.network.txBytes,
    uptimeSec: data.uptimeSec,
    nowMs: Date.now(),
  });
  assert.equal(card.valueText, '78.66');
  assert.equal(card.percentText, '已用 2.6%');
  assert.equal(card.pending, false);
});

check('远端周期账本与 vnstat 月解析：重启不清零、首样本不回填、跨月归零', () => {
  const agentPath = JSON.stringify(path.join(ROOT, 'src-tauri', 'assets', 'remote_agent.py'));
  const script = `
import importlib.util
spec = importlib.util.spec_from_file_location("remote_agent", ${agentPath})
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)
prev = {"rxBytes": 5000, "txBytes": 5000, "uptimeSec": 100000, "cycleTotalBytes": 50, "month": "2026-11"}
reboot = mod.apply_cycle_sample(prev, 10, 10, 180, "2026-11")
assert reboot["cycleTotalBytes"] == 50, reboot
grown = mod.apply_cycle_sample(prev, 5600, 5000, 100050, "2026-11")
assert grown["cycleTotalBytes"] == 650, grown
fresh = mod.apply_cycle_sample(None, 999999, 1, 180, "2026-11")
assert fresh["cycleTotalBytes"] == 0, fresh
rolled = mod.apply_cycle_sample(prev, 6000, 5000, 100100, "2026-12")
assert rolled["cycleTotalBytes"] == 0, rolled
payload = {"jsonversion": "2", "interfaces": [{"name": "eth0", "traffic": {"month": [{"date": {"year": 2026, "month": 11}, "rx": 70, "tx": 8}]}}]}
assert mod.parse_vnstat_month_total(payload, "eth0", 2026, 11) == 78
assert mod.parse_vnstat_month_total(payload, "eth0", 2026, 12) == 0
old = {"jsonversion": "1", "interfaces": [{"name": "eth0", "traffic": {"month": [{"id": 202611, "rx": 2, "tx": 2}]}}]}
assert mod.parse_vnstat_month_total(old, "eth0", 2026, 11) == 4 * 1024
print("ok")
`;
  const res = spawnSync('python3', ['-c', script], {
    encoding: 'utf8',
    env: { ...process.env, PYTHONDONTWRITEBYTECODE: '1' },
  });
  assert.equal(res.status, 0, `${res.stderr || ''}\n${res.stdout || ''}`);
});

check('NAT 流量条仍是官方快照优先，订阅来源文案保持原样', () => {
  const official = trafficView.resolveNatTrafficView(
    {
      monthlyQuotaGB: 100,
      trafficSnapshot: {
        totalBytes: 1000,
        usedBytes: 100,
        usedText: '1 GB',
        totalText: '10 GB',
        percent: 10,
        source: 'subscription',
        syncedAt: '0',
        cycleText: '',
      },
    },
    null,
    { data: { network: { rxBytes: 5, txBytes: 5 } } },
  );
  assert.equal(official.hasOfficial, true);
  assert.equal(official.sourceLabel, '仪表盘识别');
  assert.equal(official.usedText, '1 GB');

  const host = trafficView.resolveNatTrafficView(
    { trafficSnapshot: { totalBytes: 1000, percent: 10, source: 'dashboard' } },
    {
      kind: 'global',
      totalBytes: 50,
      usedBytes: 10,
      billedText: '10 B',
      totalText: '50 B',
      percent: 20,
      remainText: '40 B',
      cycle: '2026-11',
    },
    null,
  );
  assert.equal(host.sourceLabel, '宿主机原生计费');
  assert.equal(host.usedText, '10 B');

  const nic = trafficView.resolveNatTrafficView(
    { monthlyQuotaGB: 100, trafficSnapshot: null },
    null,
    { data: { network: { rxBytes: 1024 ** 3, txBytes: 0 } } },
  );
  assert.equal(nic.hasOfficial, false);
  assert.equal(nic.sourceLabel, '容器网卡累计');

  const pending = trafficView.resolveNatTrafficView(
    { monthlyQuotaGB: 100, trafficSnapshot: null },
    { kind: 'none' },
    { data: { network: { rxBytes: 0, txBytes: 0 } } },
  );
  assert.equal(pending.sourceLabel, '待同步');
  assert.equal(pending.usedText, '--');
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
