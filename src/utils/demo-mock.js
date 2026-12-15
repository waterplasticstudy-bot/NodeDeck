/**
 * NodeDeck 零隐私交互式演示模式 (Demo Mode) 内存模拟引擎
 * 全部使用 RFC 5737 国际文档保留 IP（198.51.100.x / 203.0.113.x）与虚构示例数据，绝不读取本机 config.json
 */

import {
  DEFAULT_TEST_URL, DEFAULT_VPS_SINGBOX_CONFIG, ENGINE_CATALOG, MAIN_VPS_NODE_ID,
  PROTOCOL_REGISTRY, PROTOCOL_TLS_REQUIREMENTS, SETUP_WIZARD_DEFAULTS,
} from '../constants/ui-constants.js';
import { randomHex, randomSs2022Key, randomUuidV4 } from './format.js';
import { getManagedNode, isPrimaryBound, isUnifiedVpsNode, isValidExitCode, parseQuickImportText } from './node-pool.js';

function futureDate(offsetDays) {
  const d = new Date(Date.now() + offsetDays * 86400000);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

function nowUnixStr() {
  return String(Math.floor(Date.now() / 1000));
}

function createInitialDemoState() {
  const synced = nowUnixStr();
  return {
    config: {
      name: 'Demo US VPS · 洛杉矶',
      providerName: 'CloudVPS',
      groupName: '美洲主力',
      topologyRole: 'front',
      region: 'US',
      host: '198.51.100.10',
      sshPort: 22,
      user: 'root',
      keyPath: '%USERPROFILE%\\.ssh\\id_ed25519',
      realityPublicKey: 'DemoPublicKeyX25519Placeholder1234567890ABCD',
      engineProfile: { engineHint: 'auto', panelUrl: '', panelToken: '', configPath: '/etc/sing-box/config.json' },
      monthlyQuotaGB: 2000,
      clashApiPort: 19090,
      mihomoApiUrl: 'http://127.0.0.1:9090',
      mihomoSecret: '',
      dialerProxy: 'Proxy',
      closeToTray: true,
      exportPresets: [],
      memberQuotasGb: { 'vps_main::Alice': 500, 'nat_demo_global::Alice': 100 },
      terminalSnippets: [
        { id: 'snip_sb', title: 'sing-box 脚本面板 (sb)', command: 'sb', scope: 'all' },
        { id: 'snip_mem', title: '内存与负载', command: 'free -m && uptime', scope: 'all' },
      ],
      natNodes: [
        {
          id: 'vps_demo_3xui',
          name: 'Demo JP VPS · 东京 3x-ui',
          nodeRole: 'vps',
          providerName: 'TokyoCloud',
          topologyRole: 'front',
          groupName: '亚太自建',
          region: 'JP',
          plan: 'Debian 12 · 2C2G (3x-ui / Xray)',
          providerProfileId: 'tokyocloud_1',
          portalUrl: 'https://tokyo.example.com/instances/201',
          publicIp: '198.51.100.32',
          servicePort: 443,
          monthlyQuotaGB: 1500,
          billingCycle: 'monthly',
          priceCny: 36,
          expiresAt: futureDate(42),
          autoRenew: true,
          shareLink: '',
          sshPort: 22,
          sshUser: 'root',
          sshKeyPath: '',
          singboxConfigPath: '/usr/local/x-ui/bin/config.json',
          realityPublicKey: 'DemoTokyo3xuiPublicKeyPlaceholder9876543210',
          engineProfile: {
            engineHint: '3x-ui',
            panelUrl: 'https://198.51.100.32:2053',
            panelToken: '',
            configPath: '/usr/local/x-ui/bin/config.json',
          },
          exitAdapter: { adapterType: 'none', apiBaseUrl: '', statusCmd: '', switchCmd: '', latencyCmd: '' },
          trafficSnapshot: {
            usedBytes: 128849018880,
            totalBytes: 1610612736000,
            usedText: '120.00 GB',
            totalText: '1500 GB',
            percent: 8.0,
            cycleText: '每月 1 号重置',
            expiresAt: futureDate(42),
            syncedAt: synced,
            source: 'dashboard',
          },
          notes: 'Debian 12 + systemd · 已安装 3x-ui 面板（Xray-core），动态同步 7 种协议',
        },
        {
          id: 'vps_demo_sui',
          name: 'Demo SG VPS · 新加坡 s-ui',
          nodeRole: 'vps',
          providerName: 'LionHost',
          topologyRole: 'landing',
          groupName: '亚太自建',
          region: 'SG',
          plan: 'Debian 12 · 1C1G (s-ui / sing-box)',
          providerProfileId: 'lionhost_1',
          portalUrl: 'https://sg.example.com/instances/301',
          publicIp: '198.51.100.45',
          servicePort: 8443,
          monthlyQuotaGB: 1000,
          billingCycle: 'quarterly',
          priceCny: 75,
          expiresAt: futureDate(66),
          autoRenew: false,
          shareLink: '',
          sshPort: 22,
          sshUser: 'root',
          sshKeyPath: '',
          singboxConfigPath: '/usr/local/s-ui/db/config.json',
          realityPublicKey: 'DemoSgSuiPublicKeyPlaceholderABCDEF01234567',
          engineProfile: {
            engineHint: 's-ui',
            panelUrl: 'https://198.51.100.45:2095',
            panelToken: '',
            configPath: '/usr/local/s-ui/db/config.json',
          },
          exitAdapter: { adapterType: 'none', apiBaseUrl: '', statusCmd: '', switchCmd: '', latencyCmd: '' },
          trafficSnapshot: null,
          notes: 'Debian 12 + systemd · 已安装 s-ui 面板（sing-box），支持 Hysteria2 / TUIC / AnyTLS 等 10 种协议',
        },
        {
          id: 'nat_demo_global',
          name: 'Demo Global NAT',
          nodeRole: 'nat',
          providerName: 'RelayCloud',
          groupName: '全球家宽',
          region: 'HK',
          plan: '全球家宽多出口 (LXC NAT)',
          providerProfileId: 'relay_main',
          portalUrl: 'https://panel.example.com/instances/101',
          publicIp: '203.0.113.50',
          servicePort: 25000,
          monthlyQuotaGB: 300,
          billingCycle: 'monthly',
          priceCny: 18,
          expiresAt: futureDate(18),
          autoRenew: true,
          shareLink: '',
          sshPort: 25022,
          sshUser: 'root',
          sshKeyPath: '',
          singboxConfigPath: '/usr/local/etc/sing-box/config.json',
          realityPublicKey: '',
          engineProfile: { engineHint: 'sing-box', panelUrl: '', panelToken: '', configPath: '/usr/local/etc/sing-box/config.json' },
          exitAdapter: { adapterType: 'auto_host_api', apiBaseUrl: '', statusCmd: '', switchCmd: '', latencyCmd: '' },
          trafficSnapshot: {
            usedBytes: 41467904000,
            totalBytes: 322122547200,
            usedText: '38.62 GB',
            totalText: '300.00 GB',
            percent: 12.9,
            cycleText: '2026-11-01 → 2026-12-01',
            expiresAt: futureDate(18),
            syncedAt: synced,
            source: 'host-billing',
          },
          notes: 'Alpine 3.21 · 支持宿主机动态发现任意新增出口（点击“同步出口列表”体验实时发现 UK/TW）',
        },
        {
          id: 'nat_demo_jp',
          topologyRole: 'landing',
          billingIncludedInAccount: true,
          name: 'Demo Tokyo NAT',
          nodeRole: 'nat',
          providerName: 'RelayCloud',
          groupName: '东京家宽',
          region: 'JP',
          plan: '东京 SoftBank 家宽 mini (LXC NAT)',
          providerProfileId: 'relay_alt',
          portalUrl: 'https://panel.example.com/instances/102',
          publicIp: '203.0.113.21',
          servicePort: 25000,
          monthlyQuotaGB: 100,
          billingCycle: 'monthly',
          priceCny: 9.9,
          expiresAt: futureDate(24),
          autoRenew: true,
          shareLink: '',
          sshPort: 25022,
          sshUser: 'root',
          sshKeyPath: '',
          singboxConfigPath: '/usr/local/etc/sing-box/config.json',
          realityPublicKey: '',
          engineProfile: { engineHint: 'sing-box', panelUrl: '', panelToken: '', configPath: '/usr/local/etc/sing-box/config.json' },
          exitAdapter: { adapterType: 'auto_host_api', apiBaseUrl: '', statusCmd: '', switchCmd: '', latencyCmd: '' },
          trafficSnapshot: {
            usedBytes: 13314398617,
            totalBytes: 107374182400,
            usedText: '12.40 GB',
            totalText: '100.00 GB',
            percent: 12.4,
            cycleText: '仪表盘识别 · 每月 1 号重置',
            expiresAt: futureDate(24),
            syncedAt: synced,
            source: 'dashboard',
          },
          notes: 'Alpine 3.21 · 东京原生低延迟落地机',
        },
        {
          id: 'nat_demo_custom',
          name: 'Demo EU Custom NAT',
          nodeRole: 'nat',
          providerName: 'EuroNAT',
          groupName: '欧洲多厂家',
          region: 'DE',
          plan: '法兰克福多出口 NAT (自定义适配器)',
          providerProfileId: 'euronat_1',
          portalUrl: 'https://eu-nat.example.com/nodes/88',
          publicIp: '203.0.113.88',
          servicePort: 31000,
          monthlyQuotaGB: 500,
          billingCycle: 'monthly',
          priceCny: 15,
          expiresAt: futureDate(31),
          autoRenew: false,
          shareLink: '',
          sshPort: 31022,
          sshUser: 'root',
          sshKeyPath: '',
          singboxConfigPath: '/usr/local/etc/sing-box/config.json',
          realityPublicKey: '',
          engineProfile: { engineHint: 'sing-box', panelUrl: '', panelToken: '', configPath: '/usr/local/etc/sing-box/config.json' },
          exitAdapter: {
            adapterType: 'custom_http_json',
            apiBaseUrl: 'http://10.20.0.1:8080/api',
            statusCmd: '',
            switchCmd: '',
            latencyCmd: '',
          },
          trafficSnapshot: {
            usedBytes: 64424509440,
            totalBytes: 536870912000,
            usedText: '60.00 GB',
            totalText: '500.00 GB',
            percent: 12.0,
            cycleText: '自定义 HTTP JSON 出口适配',
            expiresAt: futureDate(31),
            syncedAt: synced,
            source: 'host-billing',
          },
          notes: '演示第三方 NAT 厂家自定义出口 API（DE / NL / FR / Direct 动态切换）',
        },
      ],
      providerAccounts: [
        {
          id: 'acc_demo_1',
          profileId: 'cloudnet_main',
          name: 'CloudNet Pro',
          category: 'airport',
          accentColor: 'blue',
          accountLabel: 'demo-user@example.com',
          portalUrl: 'https://cloudnet.example.com/dashboard',
          renewUrl: 'https://cloudnet.example.com/plans',
          subscriptionUrl: '',
          planName: 'Pro · 2000GB 高速专线',
          billingCycle: 'monthly',
          priceCny: 29.9,
          expiresAt: futureDate(185),
          autoRenew: false,
          trafficSnapshot: {
            usedBytes: 148240797696,
            totalBytes: 2147483648000,
            usedText: '138.06 GB',
            totalText: '2000 GB',
            percent: 6.9,
            cycleText: '下次重置 7 天后',
            expiresAt: futureDate(185),
            syncedAt: synced,
            source: 'dashboard',
          },
          notes: '免订阅链接，直接从独立窗口仪表盘识别流量',
        },
        {
          id: 'acc_demo_4',
          profileId: 'swift_sub',
          name: 'SwiftRoute 轻量包',
          category: 'airport',
          accentColor: 'teal',
          accountLabel: 'demo-sub-card',
          portalUrl: 'https://swift.example.com/#/dashboard',
          renewUrl: 'https://swift.example.com/#/shop',
          subscriptionUrl: 'https://swift.example.com/api/v1/client/subscribe?token=demo_token_only',
          planName: '100GB 按月流量包',
          billingCycle: 'monthly',
          priceCny: 12.0,
          expiresAt: futureDate(16),
          autoRenew: false,
          trafficSnapshot: {
            usedBytes: 45634027520,
            totalBytes: 107374182400,
            usedText: '42.50 GB',
            totalText: '100.00 GB',
            percent: 42.5,
            cycleText: '按需单次拉取（绝不后台轮询）',
            expiresAt: futureDate(16),
            syncedAt: synced,
            source: 'subscription',
          },
          notes: '同时演示「🪞 识别流量」与可选「↻ 订阅查流」双模切换',
        },
        {
          id: 'acc_demo_3',
          profileId: 'relay_alt',
          name: 'RelayCloud 备用副号',
          category: 'nat',
          accentColor: 'orange',
          accountLabel: 'alt-sandbox',
          portalUrl: 'https://panel.example.com/dashboard',
          renewUrl: 'https://panel.example.com/shop',
          subscriptionUrl: '',
          planName: '独立备用测试实例',
          billingCycle: 'monthly',
          priceCny: 9.9,
          expiresAt: futureDate(5),
          autoRenew: false,
          trafficSnapshot: null,
          notes: '临期 5 天预警示例（同站物理隔离不串号）',
        },
      ],
    },
    antiChinaEnabled: true,
    clashApiEnabled: true,
    auditLogLevel: 'warn',
    extraVpsRuntime: {
      vps_demo_sui: {
        clashApiEnabled: true, antiChinaEnabled: false, auditLogLevel: 'info',
        vpsConnections: [
          { id: 'sg1', user: 'Alice', sourceIP: '198.51.100.10', destIP: '192.0.2.61', host: 'gemini.google.com', port: '443', network: 'tcp', upload: 1048576, download: 9437184, suspicious: false },
          { id: 'sg2', user: 'Alice', sourceIP: '198.51.100.10', destIP: '192.0.2.62', host: 'weixin.qq.com', port: '443', network: 'tcp', upload: 32768, download: 65536, suspicious: false },
          { id: 'sg3', user: 'Alice', sourceIP: '203.0.113.105', destIP: '192.0.2.63', host: 'video.example.com', port: '443', network: 'tcp', upload: 65536, download: 1048576, suspicious: false },
        ],
      },
    },
    natAuditEnabled: { nat_demo_global: true, nat_demo_jp: false },
    ledgerActive: { vps_main: true, nat_demo_global: true, nat_demo_jp: false },
    ledgerUsers: {
      vps_main: {
        Alice: { todayUp: 314572800, todayDown: 2684354560, monthUp: 4294967296, monthDown: 38654705664, totalUp: 8589934592, totalDown: 77309411328 },
        Bob: { todayUp: 125829120, todayDown: 943718400, monthUp: 1610612736, monthDown: 12884901888, totalUp: 3221225472, totalDown: 25769803776 },
        Charlie: { todayUp: 52428800, todayDown: 419430400, monthUp: 644245094, monthDown: 4831838208, totalUp: 1073741824, totalDown: 8589934592 },
      },
      nat_demo_global: {
        Alice: { todayUp: 104857600, todayDown: 838860800, monthUp: 1073741824, monthDown: 9663676416, totalUp: 2147483648, totalDown: 18253611008 },
      },
    },
    vpsUsers: [
      { name: 'Alice', uuid: '11111111-4444-4aaa-8bbb-000000000001', flow: 'xtls-rprx-vision' },
      { name: 'Bob', uuid: '22222222-4444-4aaa-8bbb-000000000002', flow: 'xtls-rprx-vision' },
      { name: 'Charlie', uuid: '33333333-4444-4aaa-8bbb-000000000003', flow: 'xtls-rprx-vision' },
    ],
    vpsDisabledUsers: [
      { name: 'Guest_01', uuid: '99999999-4444-4aaa-8bbb-000000000099', flow: 'xtls-rprx-vision', disabledAt: '2026-11-20 14:22' },
    ],
    vpsExtraInbounds: [
      {
        tag: 'ss2022-backup',
        type: 'shadowsocks',
        listenPort: 9444,
        isPrimary: false,
        method: '2022-blake3-aes-128-gcm',
        password: 'RGVtb1NzMjAyMktleVBsYWNlaG9sZGVyMTI=',
        userCount: 1,
        users: ['ss2022-backup'],
        usersDetail: [{ name: 'ss2022-backup', password: 'RGVtb1NzMjAyMktleVBsYWNlaG9sZGVyMTI=' }],
      },
    ],
    natInbounds: {
      vps_demo_3xui: [
        {
          tag: 'vless-3xui-443',
          type: 'vless',
          listenPort: 443,
          isPrimary: true,
          sni: 'www.microsoft.com',
          shortId: 'b2c3d4e5',
          userCount: 2,
          users: ['Alice', 'Kenji'],
          usersDetail: [
            { name: 'Alice', uuid: '44444444-4444-4aaa-8bbb-000000000001', flow: 'xtls-rprx-vision' },
            { name: 'Kenji', uuid: '55555555-4444-4aaa-8bbb-000000000002', flow: 'xtls-rprx-vision' },
          ],
        },
        {
          tag: 'trojan-3xui-8443',
          type: 'trojan',
          listenPort: 8443,
          isPrimary: false,
          sni: 'cdn.example.com',
          password: 'demo_trojan_pass_tokyo',
          userCount: 1,
          users: ['Bob'],
          usersDetail: [{ name: 'Bob', username: 'Bob', password: 'demo_trojan_pass_tokyo' }],
        },
        {
          tag: 'vmess-ws-2053',
          type: 'vmess',
          listenPort: 2053,
          isPrimary: false,
          sni: 'ws.example.com',
          userCount: 1,
          users: ['Charlie'],
          usersDetail: [{ name: 'Charlie', uuid: '66666666-4444-4aaa-8bbb-000000000003' }],
        },
      ],
      vps_demo_sui: [
        {
          tag: 'hy2-sui-8443',
          type: 'hysteria2',
          listenPort: 8443,
          isPrimary: true,
          sni: 'sg.example.com',
          password: 'demo_hy2_pass_sg01',
          userCount: 2,
          users: ['Alice', 'SG_Team'],
          usersDetail: [
            { name: 'Alice', username: 'Alice', password: 'demo_hy2_pass_sg01' },
            { name: 'SG_Team', username: 'SG_Team', password: 'demo_hy2_pass_sg02' },
          ],
        },
        {
          tag: 'tuic-sui-9443',
          type: 'tuic',
          listenPort: 9443,
          isPrimary: false,
          sni: 'sg.example.com',
          userCount: 1,
          users: ['Alice'],
          usersDetail: [
            { name: 'Alice', uuid: '77777777-4444-4aaa-8bbb-000000000007', password: 'demo_tuic_pass_sg' },
          ],
        },
        {
          tag: 'anytls-sui-10443',
          type: 'anytls',
          listenPort: 10443,
          isPrimary: false,
          sni: 'sg.example.com',
          password: 'demo_anytls_pass_sg',
          userCount: 1,
          users: ['Bob'],
          usersDetail: [{ name: 'Bob', username: 'Bob', password: 'demo_anytls_pass_sg' }],
        },
      ],
      nat_demo_global: [
        {
          tag: 'socks-in-25000',
          type: 'socks',
          listenPort: 25000,
          isPrimary: true,
          userCount: 2,
          users: ['Alice', 'Team_Global'],
          usersDetail: [
            { username: 'Alice', name: 'Alice', password: 'demo_global_pass_a1b2c3d4' },
            { username: 'Team_Global', name: 'Team_Global', password: 'demo_global_pass_e5f6g7h8' },
          ],
        },
      ],
      nat_demo_jp: [
        {
          tag: 'socks-in-25000',
          type: 'socks',
          listenPort: 25000,
          isPrimary: true,
          userCount: 1,
          users: ['Bob'],
          usersDetail: [
            { username: 'Bob', name: 'Bob', password: 'demo_tokyo_pass_99887766' },
          ],
        },
      ],
      nat_demo_custom: [
        {
          tag: 'hy2-eu-31000',
          type: 'hysteria2',
          listenPort: 31000,
          isPrimary: true,
          sni: 'eu.example.com',
          password: 'demo_eu_hy2_pass',
          userCount: 1,
          users: ['Alice'],
          usersDetail: [{ username: 'Alice', name: 'Alice', password: 'demo_eu_hy2_pass' }],
        },
      ],
    },
    natDiscoveredNewExits: false,
    natExits: {
      nat_demo_global: {
        ok: true,
        kind: 'global',
        currentExitCode: 'jp',
        currentExit: 'Japan SoftBank 家宽',
        multiplier: '1.5x',
        plan: '全球家宽',
        cycle: '2026-11-01 00:00 → 2026-12-01 00:00',
        expiresAt: futureDate(18),
        billedText: '38.62 GB',
        totalText: '300.00 GB',
        remainText: '261.38 GB',
        usedBytes: 41467904000,
        totalBytes: 322122547200,
        percent: 12.9,
        quotaStatus: '正常',
        exits: [
          { code: 'us', label: 'America AT&T 家宽', multiplier: '1×' },
          { code: 'jp', label: 'Japan SoftBank 家宽', multiplier: '1.5×' },
          { code: 'hkt', label: 'Hong Kong HKT 家宽', multiplier: '2×' },
          { code: 'hgc', label: 'Hong Kong HGC 家宽', multiplier: '2×' },
          { code: 'sgv', label: 'Singapore ViewQwest 家宽', multiplier: '2×' },
          { code: 'au', label: 'Australia 家宽', multiplier: '3×' },
          { code: 'kr', label: 'Korea 家宽', multiplier: '2×' },
          { code: 'my', label: 'Malaysia 家宽', multiplier: '2×' },
          { code: 'mo', label: 'Macau CTM 家宽', multiplier: '2×' },
          { code: 'mos', label: 'Macau CTM 特价', multiplier: '1.5×' },
          { code: 'direct', label: '默认直连', multiplier: '1×' },
        ],
        breakdown: [
          { code: 'us', label: 'America AT&T', usageText: '34.20 GB', multiplier: '1' },
          { code: 'jp', label: 'Japan SoftBank', usageText: '2.80 GB', multiplier: '1.5' },
          { code: 'au', label: 'Australia', usageText: '71.91 MB', multiplier: '3' },
          { code: 'mo', label: 'Macau CTM', usageText: '2.57 MB', multiplier: '2' },
        ],
      },
      nat_demo_jp: {
        ok: true,
        kind: 'jp',
        currentExitCode: 'jp',
        currentExit: 'Japan SoftBank 家宽',
        multiplier: '原生计费',
        plan: '日本家宽',
        cycle: '',
        expiresAt: futureDate(24),
        billedText: '',
        totalText: '',
        remainText: '',
        usedBytes: 0,
        totalBytes: 0,
        percent: 0,
        quotaStatus: '正常',
        exits: [
          { code: 'jp', label: 'Japan SoftBank 家宽', multiplier: '原生计费' },
          { code: 'direct', label: '默认直连', multiplier: '原生计费' },
        ],
        breakdown: [],
      },
      nat_demo_custom: {
        ok: true,
        kind: 'custom',
        currentExitCode: 'de',
        currentExit: 'Germany Frankfurt 家宽',
        multiplier: '1×',
        plan: '欧洲多厂家自定义出口',
        cycle: '自定义 HTTP JSON 接口',
        expiresAt: futureDate(31),
        billedText: '60.00 GB',
        totalText: '500.00 GB',
        remainText: '440.00 GB',
        usedBytes: 64424509440,
        totalBytes: 536870912000,
        percent: 12.0,
        quotaStatus: '正常',
        exits: [
          { code: 'de', label: 'Germany Frankfurt 家宽', multiplier: '1×' },
          { code: 'nl', label: 'Netherlands Amsterdam 家宽', multiplier: '1.2×' },
          { code: 'fr', label: 'France Paris 家宽', multiplier: '1.5×' },
          { code: 'direct', label: '默认直连', multiplier: '1×' },
        ],
        breakdown: [
          { code: 'de', label: 'Germany Frankfurt 家宽', usageText: '48.20 GB', multiplier: '1' },
          { code: 'nl', label: 'Netherlands Amsterdam 家宽', usageText: '11.80 GB', multiplier: '1.2' },
        ],
      },
    },
    natLatencies: {
      nat_demo_global: [
        { code: 'us', label: 'America AT&T 家宽', reachable: true, ms: 148.2 },
        { code: 'jp', label: 'Japan SoftBank 家宽', reachable: true, ms: 61.4 },
        { code: 'hkt', label: 'Hong Kong HKT 家宽', reachable: true, ms: 2.3 },
        { code: 'hgc', label: 'Hong Kong HGC 家宽', reachable: true, ms: 3.6 },
        { code: 'sgv', label: 'Singapore ViewQwest 家宽', reachable: true, ms: 34.8 },
        { code: 'au', label: 'Australia 家宽', reachable: true, ms: 156.5 },
        { code: 'kr', label: 'Korea 家宽', reachable: true, ms: 71.2 },
        { code: 'my', label: 'Malaysia 家宽', reachable: true, ms: 44.1 },
        { code: 'mo', label: 'Macau CTM 家宽', reachable: true, ms: 1.8 },
        { code: 'mos', label: 'Macau CTM 特价', reachable: false, ms: null },
      ],
      nat_demo_custom: [
        { code: 'de', label: 'Germany Frankfurt 家宽', reachable: true, ms: 4.2 },
        { code: 'nl', label: 'Netherlands Amsterdam 家宽', reachable: true, ms: 11.8 },
        { code: 'fr', label: 'France Paris 家宽', reachable: true, ms: 16.4 },
      ],
    },
    mihomo: {
      mode: 'rule',
      groups: [
        {
          name: 'Proxy',
          type: 'Selector',
          now: '🇯🇵 Tokyo Transit 01',
          nodes: [
            { name: '🇯🇵 Tokyo Transit 01', type: 'Trojan', delay: 48 },
            { name: '🇭🇰 HongKong IPLC 02', type: 'Shadowsocks', delay: 32 },
            { name: '🇸🇬 Singapore Direct 03', type: 'VLESS', delay: 68 },
            { name: '🇺🇸 LosAngeles CN2 04', type: 'VLESS', delay: 142 },
            { name: '🇪🇺 Europe Standby 05', type: 'Trojan', delay: null },
          ],
        },
        {
          name: 'AI Services',
          type: 'Selector',
          now: 'Demo US VPS · 洛杉矶',
          nodes: [
            { name: 'Demo US VPS · 洛杉矶', type: 'VLESS', delay: 162 },
            { name: 'Demo Tokyo NAT-Bob', type: 'Socks5', delay: 78 },
            { name: 'Demo Global NAT-Alice', type: 'Socks5', delay: 94 },
          ],
        },
        {
          name: 'Fallback',
          type: 'Selector',
          now: 'Proxy',
          nodes: [
            { name: 'Proxy', type: 'Selector', delay: null },
            { name: 'DIRECT', type: 'Direct', delay: null },
          ],
        },
      ],
      connections: [
        { id: 'mc1', process: 'Antigravity.exe', host: 'generativelanguage.googleapis.com', port: '443', network: 'tcp', rule: 'DOMAIN-SUFFIX', rulePayload: 'googleapis.com', chains: ['🇯🇵 Tokyo Transit 01', 'Demo US VPS · 洛杉矶', 'AI Services'], upload: 1843200, download: 24117248 },
        { id: 'mc2', process: 'chrome.exe', host: 'chatgpt.com', port: '443', network: 'tcp', rule: 'DOMAIN-SUFFIX', rulePayload: 'chatgpt.com', chains: ['🇯🇵 Tokyo Transit 01', 'Demo Tokyo NAT-Bob', 'AI Services'], upload: 524288, download: 8912896 },
        { id: 'mc3', process: 'Code.exe', host: 'api.anthropic.com', port: '443', network: 'tcp', rule: 'DOMAIN-SUFFIX', rulePayload: 'anthropic.com', chains: ['🇭🇰 HongKong IPLC 02', 'Demo Global NAT-Alice', 'AI Services'], upload: 912340, download: 6192384 },
        { id: 'mc4', process: 'git.exe', host: 'github.com', port: '443', network: 'tcp', rule: 'DOMAIN-SUFFIX', rulePayload: 'github.com', chains: ['🇯🇵 Tokyo Transit 01', 'Proxy'], upload: 312000, download: 4120000 },
        { id: 'mc5', process: 'msedge.exe', host: 'www.bilibili.com', port: '443', network: 'tcp', rule: 'GEOIP', rulePayload: 'CN', chains: ['DIRECT'], upload: 128000, download: 19200000 },
      ],
    },
    vpsConnections: [
      { id: 'vc1', user: 'Alice', sourceIP: '198.51.100.81', destIP: '198.51.100.45', host: 'www.microsoft.com', port: '8443', network: 'tcp', upload: 3145728, download: 48234496, suspicious: false },
      { id: 'vc2', user: 'Alice', sourceIP: '198.51.100.82', destIP: '192.0.2.60', host: 'api.anthropic.com', port: '443', network: 'tcp', upload: 1468006, download: 19922944, suspicious: false },
      { id: 'vc3', user: 'Bob', sourceIP: '203.0.113.105', destIP: '198.51.100.45', host: 'www.microsoft.com', port: '8443', network: 'tcp', upload: 2097152, download: 29360128, suspicious: false },
      { id: 'vc4', user: 'Charlie', sourceIP: '192.0.2.44', destIP: '192.0.2.64', host: 'github.com', port: '443', network: 'tcp', upload: 622592, download: 11534336, suspicious: false },
    ],
    sessions: {
      cloudnet_main: true,
      relay_main: true,
      relay_alt: true,
      swift_sub: false,
    },
    tick: 0,
  };
}

let state = createInitialDemoState();

export function resetDemoState() {
  state = createInitialDemoState();
}

export function getDemoSeedHistories() {
  const times = [];
  const now = Date.now();
  for (let i = 9; i >= 1; i -= 1) {
    times.push(new Date(now - i * 10000).toTimeString().slice(0, 8));
  }
  return {
    times,
    cpuHist: [11.2, 13.4, 12.1, 15.8, 14.0, 12.6, 11.9, 13.5, 12.8],
    memHist: [33.4, 33.8, 34.1, 34.0, 34.5, 34.2, 34.1, 34.4, 34.3],
    rxHist: [18.4, 24.1, 21.5, 36.2, 28.9, 22.4, 19.8, 31.5, 26.2],
    txHist: [16.2, 21.8, 19.4, 33.1, 26.0, 20.1, 17.5, 28.4, 23.8],
    natPingHist: {
      nat_demo_global: {
        times: [...times],
        values: [21, 23, 19, 25, 22, 20, 24, 21, 22],
        last: { ok: true, reachable: true, ms: 22 },
      },
      nat_demo_jp: {
        times: [...times],
        values: [14, 16, 13, 15, 14, 17, 15, 13, 14],
        last: { ok: true, reachable: true, ms: 14 },
      },
    },
    natExitLatency: {
      nat_demo_global: state.natLatencies.nat_demo_global,
    },
  };
}

function buildVpsInbounds() {
  const primary = {
    tag: 'vless-reality-in',
    type: 'vless',
    listenPort: 8443,
    isPrimary: true,
    sni: 'www.microsoft.com',
    shortId: 'a1b2c3d4',
    handshakeBindInterface: 'eth0',
    maxTimeDifference: '1m',
    ...state.primaryInbound,
    userCount: state.vpsUsers.length,
    users: state.vpsUsers.map((u) => u.name),
    usersDetail: state.vpsUsers.map((u) => ({ name: u.name, uuid: u.uuid, flow: u.flow })),
  };
  return state.primaryInbound === null ? state.vpsExtraInbounds : [primary, ...state.vpsExtraInbounds];
}

function demoVps(nodeId) {
  if (!isUnifiedVpsNode(state.config, nodeId)) throw new Error('当前节点未配置独立 VPS SSH');
  if (nodeId === MAIN_VPS_NODE_ID) return state;
  return state.extraVpsRuntime[nodeId] ??= {
    clashApiEnabled: true, antiChinaEnabled: false, auditLogLevel: 'warn', vpsConnections: [],
  };
}

function buildVpsAuditPayload(nodeId = MAIN_VPS_NODE_ID) {
  const runtime = demoVps(nodeId);
  const users = nodeId === MAIN_VPS_NODE_ID ? state.vpsUsers.map((u) => u.name)
    : [...new Set((state.natInbounds[nodeId] || []).flatMap((i) => i.users || []))];
  const userSummary = {};
  for (const user of users) {
    userSummary[user] = { activeConnections: 0, upload: 0, download: 0, sourceIPs: [], suspiciousHosts: [] };
  }
  for (const c of runtime.vpsConnections) {
    if (!userSummary[c.user]) {
      userSummary[c.user] = { activeConnections: 0, upload: 0, download: 0, sourceIPs: [], suspiciousHosts: [] };
    }
    const row = userSummary[c.user];
    row.activeConnections += 1;
    row.upload += c.upload;
    row.download += c.download;
    if (!row.sourceIPs.includes(c.sourceIP)) row.sourceIPs.push(c.sourceIP);
    if (c.suspicious && !row.suspiciousHosts.includes(c.host)) row.suspiciousHosts.push(c.host);
  }
  const uploadTotal = runtime.vpsConnections.reduce((acc, c) => acc + c.upload, 0);
  const downloadTotal = runtime.vpsConnections.reduce((acc, c) => acc + c.download, 0);
  return {
    installed: true,
    enabled: runtime.clashApiEnabled,
    wgTunnel: null,
    controller: `127.0.0.1:${state.config.clashApiPort}`,
    logLevel: runtime.auditLogLevel,
    uploadTotal,
    downloadTotal,
    configuredUsers: users,
    userSummary,
    connections: structuredClone(runtime.vpsConnections),
    ledger: {
      installed: Boolean(state.ledgerActive[nodeId]),
      active: Boolean(state.ledgerActive[nodeId]),
      day: new Date().toISOString().slice(0, 10),
      month: new Date().toISOString().slice(0, 7),
      updatedAt: Math.floor(Date.now() / 1000),
      users: structuredClone(state.ledgerUsers[nodeId] || {}),
    },
    recentLogSummary: runtime.recentLogSummary ?? (nodeId === MAIN_VPS_NODE_ID ? {
      Alice: { count: 42, sourceIPs: ['198.51.100.81', '198.51.100.82'], suspiciousHosts: [] },
      Bob: { count: 29, sourceIPs: ['203.0.113.105'], suspiciousHosts: [] },
      Charlie: { count: 14, sourceIPs: ['192.0.2.44'], suspiciousHosts: [] },
    } : {}),
  };
}

function buildVlessDemoLink(u) {
  const c = state.config;
  const q = new URLSearchParams({
    encryption: 'none',
    flow: u.flow || 'xtls-rprx-vision',
    security: 'reality',
    sni: 'www.microsoft.com',
    fp: 'chrome',
    pbk: c.realityPublicKey,
    sid: 'a1b2c3d4',
    type: 'tcp',
  });
  return `vless://${u.uuid}@${c.host}:8443?${q.toString()}#${encodeURIComponent(`${c.name}-${u.name}`)}`;
}

// 与持久配置相同，只有机器所属字段随主位切换。应用偏好与账号留在配置根部。
const machineDefaults = {
  name: '', providerName: '', groupName: '', region: '', plan: '', notes: '',
  topologyRole: '', providerProfileId: '', billingIncludedInAccount: false,
  priceCny: 0, billingCycle: 'monthly', expiresAt: '', autoRenew: false, portalUrl: '',
  servicePort: 0, monthlyQuotaGB: 0, trafficBillingMode: '', portBandwidthMbps: 0, realityPublicKey: '', engineProfile: {},
};

function demoMachineFields(record) {
  return Object.fromEntries(Object.entries(machineDefaults).map(([key, fallback]) => [key, record[key] ?? fallback]));
}

function remapDemoReferences(config, from, demoted) {
  const replace = (key) => {
    const cut = key.indexOf('::');
    const id = key.slice(0, cut);
    if (cut < 0) return key;
    if (id === from) return MAIN_VPS_NODE_ID + key.slice(cut);
    if (id === MAIN_VPS_NODE_ID) return demoted ? demoted + key.slice(cut) : null;
    return key;
  };
  for (const preset of config.exportPresets || []) {
    for (const field of ['nodeKeys', 'frontNodeKeys']) {
      if (preset[field]) preset[field] = preset[field].map(replace).filter(Boolean);
    }
    for (const route of preset.appRoutes || []) {
      if (route.landingKeys) route.landingKeys = route.landingKeys.map(replace).filter(Boolean);
    }
  }
  config.memberQuotasGb = Object.fromEntries(Object.entries(config.memberQuotasGb || {})
    .map(([key, value]) => [replace(key), value]).filter(([key]) => key !== null));
}

function promoteDemoNode(id) {
  const cfg = state.config;
  const index = cfg.natNodes.findIndex((n) => n.id === id && n.nodeRole === 'vps');
  if (index < 0) throw new Error('请选择已托管的扩展独立 VPS');
  const target = cfg.natNodes[index];
  if (!target.publicIp?.trim()) throw new Error('请先填写目标 VPS 主机地址');
  const bound = isPrimaryBound(cfg);
  let timestamp = Date.now();
  while (cfg.natNodes.some((n) => n.id === 'vps_' + timestamp)) timestamp++;
  const demotedNodeId = bound ? 'vps_' + timestamp : null;
  const runtimeKeys = ['antiChinaEnabled', 'clashApiEnabled', 'auditLogLevel', 'vpsConnections', 'vpsDisabledUsers', 'recentLogSummary'];
  const nextRuntime = state.extraVpsRuntime[id] || {};
  if (bound) {
    cfg.natNodes[index] = {
      ...cfg.primaryNodeMetadata, ...demoMachineFields(cfg),
      id: demotedNodeId, nodeRole: 'vps', publicIp: cfg.host, sshPort: cfg.sshPort,
      sshUser: cfg.user, sshKeyPath: cfg.keyPath,
      singboxConfigPath: cfg.engineProfile?.configPath || DEFAULT_VPS_SINGBOX_CONFIG,
      exitAdapter: { adapterType: 'none' },
    };
    state.natInbounds[demotedNodeId] = buildVpsInbounds();
    state.extraVpsRuntime[demotedNodeId] = Object.fromEntries(runtimeKeys.map((key) => [key, state[key]]));
  } else {
    cfg.natNodes.splice(index, 1);
  }
  Object.assign(cfg, demoMachineFields(target), {
    host: target.publicIp, sshPort: target.sshPort, user: target.sshUser || 'root',
    keyPath: target.sshKeyPath || cfg.keyPath, primaryNodeMetadata: structuredClone(target),
  });
  const inbounds = state.natInbounds[id] || [];
  state.primaryInbound = inbounds.find((i) => i.type === 'vless') || null;
  state.vpsUsers = state.primaryInbound?.usersDetail || [];
  state.vpsExtraInbounds = inbounds.filter((i) => i !== state.primaryInbound);
  Object.assign(state, { antiChinaEnabled: false, clashApiEnabled: true, auditLogLevel: 'warn',
    vpsConnections: [], vpsDisabledUsers: [], recentLogSummary: {} }, nextRuntime);
  delete state.extraVpsRuntime[id];
  delete state.natInbounds[id];
  for (const map of [state.ledgerActive, state.ledgerUsers]) {
    if (bound) map[demotedNodeId] = map[MAIN_VPS_NODE_ID];
    map[MAIN_VPS_NODE_ID] = map[id];
    delete map[id];
  }
  remapDemoReferences(cfg, id, demotedNodeId);
  return { ok: true, config: structuredClone(cfg), demotedNodeId };
}

function demoSshEndpoint(args) {
  const node = getManagedNode(state.config, args.nodeId ?? MAIN_VPS_NODE_ID);
  const host = args.host ?? node?.host ?? '';
  const user = args.user ?? node?.sshUser ?? 'root';
  const port = args.sshPort ?? node?.sshPort ?? 22;
  const address = host.includes(':') && !host.startsWith('[') ? '[' + host + ']' : host;
  if (!/^[a-zA-Z0-9._-]{1,32}$/.test(user) || !Number.isInteger(port) ||
      !parseQuickImportText(user + '@' + address + ':' + port).matched) throw new Error('无效的 SSH 主机、用户或端口');
  return host;
}

export async function demoInvoke(cmd, args = {}) {
  state.tick += 1;
  const nodeId = args.nodeId ?? MAIN_VPS_NODE_ID;
  const jitter = (base, amp) => Number((base + Math.sin(state.tick * 0.9) * amp).toFixed(1));

  switch (cmd) {
    case 'get_config':
      return {
        ok: true,
        config: structuredClone(state.config),
        keyExists: true,
        resolvedKeyPath: 'C:\\Users\\Demo\\.ssh\\id_ed25519',
        panelDir: 'D:\\NodeDeck (Demo Mode)',
      };

    case 'save_config_cmd': {
      const inp = args.input || {};
      state.config = { ...state.config, ...inp };
      return { ok: true, config: structuredClone(state.config) };
    }

    case 'save_nat_nodes':
      state.config.natNodes = structuredClone(args.nodes || []);
      return { ok: true, natNodes: structuredClone(state.config.natNodes) };

    case 'save_provider_accounts':
      state.config.providerAccounts = structuredClone(args.accounts || []);
      return { ok: true, providerAccounts: structuredClone(state.config.providerAccounts) };

    case 'launch_ssh_wizard':
      demoSshEndpoint(args);
      return { ok: true, message: '[演示模式] 已模拟启动 SSH 免密配置向导' };

    case 'preflight_setup_node': {
      const runtime = demoVps(nodeId);
      const node = getManagedNode(state.config, nodeId);
      const existing = nodeId === MAIN_VPS_NODE_ID ? buildVpsInbounds() : state.natInbounds[nodeId] || [];
      const version = runtime.setupVersion || (existing.length ? '1.11.4' : '');
      return {
        os: 'Linux', distro: nodeId === MAIN_VPS_NODE_ID ? 'ubuntu' : 'debian',
        arch: 'amd64', init: 'systemd', singboxPath: version ? '/usr/local/bin/sing-box' : '',
        singboxVersion: version, supportsAnytls: Boolean(runtime.setupVersion),
        wgInstalled: true, wireguardKernel: true, sshPorts: [node.sshPort],
        listeners: existing.filter((item) => SETUP_WIZARD_DEFAULTS.challengePorts.includes(item.listenPort))
          .map((item) => `sing-box · ${item.listenPort} · ${item.tag}`),
        ufwStatus: 'active', configPath: DEFAULT_VPS_SINGBOX_CONFIG, configExists: Boolean(version),
      };
    }

    case 'install_singbox_node': {
      const runtime = demoVps(nodeId);
      const skipped = Boolean(runtime.setupVersion && !args.req?.upgrade);
      runtime.setupVersion = SETUP_WIZARD_DEFAULTS.minAnytlsVersion;
      return { skipped, version: runtime.setupVersion, configPath: DEFAULT_VPS_SINGBOX_CONFIG,
        message: skipped ? '版本满足要求，已跳过安装' : '[演示模式] 已校验配置并启动服务' };
    }

    case 'verify_domain_dns': {
      const { domain, expectedIp, requireGrayCloud, checkPorts = [] } = args;
      if (!/^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,63}$/i.test(domain)
          || !expectedIp || checkPorts.some((p) => !Number.isInteger(p) || p < 1 || p > 65535)) {
        throw new Error('域名、IP 或端口无效');
      }
      const cloudflare = domain.toLowerCase() === 'cdn.example.com';
      const matches = !cloudflare && domain.toLowerCase() !== 'pending.example.com';
      return {
        ips: matches ? [expectedIp] : cloudflare ? ['203.0.113.84'] : [], matches, cloudflare,
        warning: requireGrayCloud && cloudflare ? '疑似 Cloudflare 橙云代理，请切换到仅 DNS（灰云）。' : '',
        ports: [...new Set(checkPorts)].sort((a, b) => a - b).map((port) => ({
          port, reachable: port !== 80, latencyMs: port === 80 ? null : 22,
        })),
      };
    }

    case 'probe_ssh_quick_fill': {
      const host = demoSshEndpoint(args);
      const node = state.config.natNodes.find((n) => n.publicIp === host);
      return { ok: true, data: {
        os: 'Debian GNU/Linux 12', arch: 'x86_64', singboxVersion: '1.11.4',
        servicePort: node?.servicePort || 8443, sni: 'cdn.example.com',
        singboxConfigPath: node?.engineProfile?.configPath || DEFAULT_VPS_SINGBOX_CONFIG,
        realityPublicKey: node?.realityPublicKey || 'DemoPublicKeyPlaceholder',
      } };
    }

    case 'unbind_primary_vps':
      Object.assign(state.config, { ...machineDefaults, monthlyQuotaGB: state.config.monthlyQuotaGB,
        region: state.config.region, engineProfile: state.config.engineProfile, host: '', primaryNodeMetadata: null });
      state.vpsConnections = [];
      state.vpsExtraInbounds = [];
      state.vpsUsers = [];
      state.vpsDisabledUsers = [];
      state.primaryInbound = null;
      state.recentLogSummary = {};
      delete state.ledgerActive[MAIN_VPS_NODE_ID];
      delete state.ledgerUsers[MAIN_VPS_NODE_ID];
      return { ok: true, config: structuredClone(state.config) };

    case 'promote_node_to_primary':
      return promoteDemoNode(args.nodeId);

    case 'get_overview': {
      const targetId = args.nodeId || 'vps_main';
      const extraVps = targetId !== 'vps_main'
        ? (state.config.natNodes || []).find((n) => n.id === targetId)
        : null;
      const runtime = demoVps(targetId);
      const audit = buildVpsAuditPayload(targetId);
      const targetHost = extraVps?.publicIp || state.config.host;
      const targetName = extraVps?.name || state.config.name;
      const targetSshPort = extraVps?.sshPort || state.config.sshPort || 22;
      const targetSvcPort = (extraVps || state.config).servicePort || 8443;
      const targetQuota = extraVps?.monthlyQuotaGB || state.config.monthlyQuotaGB;
      return {
        ok: true,
        data: {
          nodeId: targetId,
          serverName: targetName,
          host: targetHost,
          sshPort: targetSshPort,
          servicePort: targetSvcPort,
          os: extraVps ? 'Debian GNU/Linux 13 (trixie)' : 'Ubuntu 24.04.2 LTS',
          kernel: extraVps ? '6.12.41-cloud-amd64' : '6.8.0-49-generic',
          uptimeSec: 18 * 86400 + 6 * 3600 + 24 * 60,
          sshLatencyMs: Math.round(jitter(146, 8)),
          monthlyQuotaGB: targetQuota,
          trafficBillingMode: (extraVps || state.config).trafficBillingMode || 'bidirectional',
          portBandwidthMbps: Number((extraVps || state.config).portBandwidthMbps) || 0,
          wgTunnel: null,
          cpu: { cores: 2, percent: jitter(13.2, 2.4), load: ['0.18', '0.22', '0.19'] },
          memory: { total: 2147483648, used: 736000000, percent: jitter(34.3, 0.8) },
          disk: { total: 42949672960, used: 11274289152, free: 31675383808, percent: 26.3 },
          network: {
            iface: 'eth0',
            rxBytes: 230000000000,
            txBytes: 229900000000,
            rxBps: Math.round(jitter(3100000, 900000)),
            txBps: Math.round(jitter(2800000, 800000)),
            tcpRetrans: extraVps ? { totalPct: 0.92, deltaPct: 1.24 } : { totalPct: 0.18, deltaPct: 0.06 },
            nicDrops: extraVps
              ? { rxPackets: 842000, txPackets: 790000, rxDrops: 128, txDrops: 0, rxErrs: 0, txErrs: 0, rxDropDelta: 6, txDropDelta: 0, rxErrDelta: 0, txErrDelta: 0, rxDropPct: 0.25, txDropPct: 0 }
              : { rxPackets: 1250000, txPackets: 1180000, rxDrops: 0, txDrops: 0, rxErrs: 0, txErrs: 0, rxDropDelta: 0, txDropDelta: 0, rxErrDelta: 0, txErrDelta: 0, rxDropPct: 0, txDropPct: 0 },
            udpStats: { inDatagrams: 42000, noPorts: 12, inErrors: 0, rcvbufErrors: 0 },
            tcpStates: { established: 28, synRecv: 1, timeWait: 11, total: 48 },
          },
          singbox: {
            installed: true,
            active: true,
            status: 'active',
            version: 'sing-box version 1.14.7',
            memoryBytes: 48234496,
            config: {
              listenPort: targetSvcPort,
              sni: 'www.microsoft.com',
              userCount: audit.configuredUsers.length,
              antiChinaEnabled: runtime.antiChinaEnabled,
              clashApiEnabled: audit.enabled,
            },
          },
          memberLive: audit.enabled
            ? {
                totalConnections: audit.connections.length,
                uploadTotal: audit.uploadTotal,
                downloadTotal: audit.downloadTotal,
                members: audit.userSummary,
              }
            : null,
          security: {
            checkedAt: new Date().toTimeString().slice(0, 8),
            fail2banActive: true,
            sshPasswordAuth: extraVps ? 'yes' : 'no',
            fail2banCurrent: 5,
            fail2banTotal: 142,
            failedSsh24h: 38,
            ufwRules: [`${targetSshPort}/tcp LIMIT Anywhere`, `${targetSvcPort}/tcp ALLOW Anywhere`],
            recentLogins: [
              'root     pts/0        198.51.100.200   Thu Nov 26 08:15   still logged in',
              'root     pts/0        198.51.100.200   Wed Nov 25 21:04 - 22:18  (01:14)',
            ],
          },
        },
      };
    }

    case 'get_users':
      return {
        ok: true,
        listenPort: 8443,
        sni: 'www.microsoft.com',
        shortId: 'a1b2c3d4',
        publicKeySet: true,
        antiChinaEnabled: state.antiChinaEnabled,
        activeUsers: state.vpsUsers.map((u) => ({ ...u, vlessLink: buildVlessDemoLink(u) })),
        disabledUsers: state.vpsDisabledUsers.map((u) => ({ ...u, vlessLink: buildVlessDemoLink(u) })),
      };

    case 'add_user': {
      const uid = args.uuid || randomUuidV4();
      state.vpsUsers.push({ name: args.name, uuid: uid, flow: 'xtls-rprx-vision' });
      return { ok: true, message: `[演示模式] 已新增成员「${args.name}」` };
    }

    case 'edit_vps_user': {
      const target = state.vpsUsers.find((u) => u.uuid === args.uuid);
      if (target) {
        target.name = args.name;
        if (args.newUuid) target.uuid = args.newUuid;
      }
      return { ok: true, message: `[演示模式] 已更新成员「${args.name}」` };
    }

    case 'toggle_user': {
      if (args.enable) {
        const idx = state.vpsDisabledUsers.findIndex((u) => u.uuid === args.uuid);
        if (idx >= 0) {
          const [u] = state.vpsDisabledUsers.splice(idx, 1);
          state.vpsUsers.push({ name: u.name, uuid: u.uuid, flow: u.flow });
        }
      } else {
        const idx = state.vpsUsers.findIndex((u) => u.uuid === args.uuid);
        if (idx >= 0) {
          const [u] = state.vpsUsers.splice(idx, 1);
          state.vpsDisabledUsers.push({ ...u, disabledAt: new Date().toISOString().slice(0, 16).replace('T', ' ') });
        }
      }
      return { ok: true, message: `[演示模式] 已${args.enable ? '恢复' : '暂停'}该成员` };
    }

    case 'delete_user':
      state.vpsUsers = state.vpsUsers.filter((u) => u.uuid !== args.uuid);
      state.vpsDisabledUsers = state.vpsDisabledUsers.filter((u) => u.uuid !== args.uuid);
      return { ok: true, message: '[演示模式] 已移除该成员' };

    case 'toggle_antichina':
      demoVps(nodeId).antiChinaEnabled = Boolean(args.enable);
      return { ok: true, message: `[演示模式] 防定位泄露拦截已${args.enable ? '开启' : '关闭'}` };

    case 'get_audit':
      return { ok: true, data: buildVpsAuditPayload(nodeId) };

    case 'probe_hop_latency': {
      const from = getManagedNode(state.config, args.fromNodeId);
      const to = (state.config.natNodes || []).map((node) => getManagedNode(state.config, node.id))
        .concat(getManagedNode(state.config, MAIN_VPS_NODE_ID)).find((node) => node?.id !== from?.id &&
          node?.nodeRole === 'vps' && node.host === args.targetHost && (node.servicePort || 8443) === args.targetPort);
      if (!from || !isUnifiedVpsNode(state.config, from.id) || !to || from.host === to.host) {
        throw new Error('仅可诊断另一台受管独立 VPS 的已配置服务端口');
      }
      return { ok: true, host: args.targetHost, port: args.targetPort, samplesMs: [0.4, 0.5, 0.6], avgMs: 0.5, lossPct: 0, error: '' };
    }

    case 'configure_audit':
      demoVps(nodeId).clashApiEnabled = Boolean(args.enable);
      if (args.logLevel) demoVps(nodeId).auditLogLevel = args.logLevel;
      return { ok: true, message: `[演示模式] 本地统计接口已${args.enable ? '开启' : '关闭'}` };

    case 'close_vps_conn': {
      const runtime = demoVps(nodeId);
      runtime.vpsConnections = args.id === '__ALL__' ? [] : runtime.vpsConnections.filter((c) => c.id !== args.id);
      return { ok: true };
    }

    case 'get_logs':
      demoVps(nodeId);
      return {
        ok: true,
        source: 'sing-box',
        installed: true,
        logs: [
          `INFO[0000] sing-box started (${getManagedNode(state.config, nodeId).host}, Demo Mode)`,
          'INFO[0012] [Alice] inbound/vless[vless-reality-in]: accepted tcp -> generativelanguage.googleapis.com:443',
          'INFO[0028] [Bob] inbound/vless[vless-reality-in]: accepted tcp -> chatgpt.com:443',
          'INFO[0045] [Charlie] inbound/vless[vless-reality-in]: accepted tcp -> github.com:443',
          'WARN[0102] route/reject: blocked locationhistory-pa.googleapis.com:443 (anti-location-leak)',
        ].slice(-Math.max(1, Number(args.lines) || 100)).join('\n'),
      };

    case 'run_service_action':
      demoVps(nodeId);
      return { ok: true, output: `[演示模式] ${getManagedNode(state.config, nodeId).name} · sing-box ${args.action} 执行成功 (0 errors)` };

    case 'check_vps_ip': {
      const targetId = args.nodeId || 'vps_main';
      const extraVps = targetId !== 'vps_main'
        ? (state.config.natNodes || []).find((n) => n.id === targetId)
        : null;
      return {
        ok: true,
        data: {
          ip: extraVps?.publicIp || state.config.host,
          country: 'United States',
          countryCode: 'US',
          region: 'California',
          city: 'Los Angeles',
          postal: '90001',
          org: 'AS64512 Example Residential ISP LLC',
          isp: 'Example Dual-ISP Broadband',
          timezone: 'America/Los_Angeles',
          loc: '34.0522,-118.2437',
          hosting: false,
          proxy: false,
        },
      };
    }

    case 'get_singbox_config': {
      const targetId = args.nodeId || MAIN_VPS_NODE_ID;
      const isMain = targetId === MAIN_VPS_NODE_ID;
      const extraVps = isMain ? null : state.config.natNodes.find((n) => n.id === targetId);
      const inbounds = isMain ? buildVpsInbounds() : structuredClone(state.natInbounds[targetId] || []);
      const host = extraVps?.publicIp || state.config.host;
      const publicKey = extraVps ? (extraVps.realityPublicKey || '') : state.config.realityPublicKey;
      const userNames = isMain ? state.vpsUsers.map((u) => u.name) : [...new Set(inbounds.flatMap((i) => i.users || []))];
      return {
        ok: true,
        data: {
          installed: Boolean(demoVps(targetId).setupVersion || inbounds.length),
          wgTunnel: null,
          host,
          publicKey,
          inbounds,
          dns: { servers: [{ tag: 'cf', type: 'https', server: '1.1.1.1' }], strategy: 'ipv4_only' },
          log: { level: state.auditLogLevel },
          rules: [
            { action: 'sniff' },
            { protocol: 'quic', action: 'reject' },
            ...(isMain && state.antiChinaEnabled ? [{ domain_suffix: ['locationhistory-pa.googleapis.com', 'geomobileservices-pa.googleapis.com'], action: 'reject' }] : []),
            ...(userNames.length ? [{ auth_user: userNames, outbound: 'direct' }] : []),
          ],
          backups: ['config.json.bak.20261126_051000', 'config.json.bak.20261124_220512'],
          rawJson: JSON.stringify({ log: { level: state.auditLogLevel }, inbounds: inbounds.map((i) => ({ tag: i.tag, type: i.type, listen_port: i.listenPort })) }, null, 2),
        },
      };
    }

    case 'restore_singbox_backup':
    case 'restore_nat_alpine_backup':
      return { ok: true, message: `[演示模式] 已回滚至历史备份 ${args.backup}` };

    case 'mutate_node_inbound': {
      const { nodeId, payload } = args;
      if (nodeId !== 'vps_main' && !state.natInbounds[nodeId]) {
        state.natInbounds[nodeId] = [];
      }
      const list = nodeId === 'vps_main' ? state.vpsExtraInbounds : state.natInbounds[nodeId];
      const machine = nodeId === MAIN_VPS_NODE_ID ? state.config : state.config.natNodes.find((node) => node.id === nodeId);
      let publicKey;
      if (payload.op === 'sync_setup' && payload.setup) {
        const existing = list.find((item) => item.tag === payload.tag && item.type === payload.proto && item.listenPort === payload.port);
        if (!existing) throw new Error('未找到对应的远端入站，请重新体检');
        machine.servicePort = existing.listenPort;
        if (payload.proto === 'vless' && payload.publicKey) machine.realityPublicKey = payload.publicKey;
      } else if (payload.op === 'add') {
        const proto = String(payload.proto || 'socks').toLowerCase();
        const meta = PROTOCOL_REGISTRY[proto] || PROTOCOL_REGISTRY.socks;
        const all = nodeId === MAIN_VPS_NODE_ID ? buildVpsInbounds() : list;
        if (all.some((item) => item.tag === payload.tag || item.listenPort === payload.port)) {
          throw new Error('入站标识或监听端口已占用，请更换后重试');
        }
        const tls = PROTOCOL_TLS_REQUIREMENTS[proto]?.category;
        if (tls && tls !== 'no_domain') {
          if (!payload.domain || !['acme_native', 'existing_files', 'origin_pem'].includes(payload.certMode)) {
            throw new Error('请选择证书模式并填写服务域名');
          }
          if ((payload.certMode === 'acme_native' && !payload.email)
            || (payload.certMode === 'existing_files' && (!payload.certificatePath || !payload.keyPath))
            || (payload.certMode === 'origin_pem' && (!payload.certificatePem || !payload.keyPem))) {
            throw new Error('所选证书模式的参数不完整');
          }
        }
        const pass = payload.password || (
          meta.credType === 'uuid'
            ? randomUuidV4()
            : meta.credType === 'ss2022'
              ? randomSs2022Key()
              : randomHex(16)
        );
        const uname = payload.username || 'user';
        const detail = meta.credType === 'uuid'
          ? { name: uname, uuid: proto === 'tuic' ? randomUuidV4() : pass, flow: proto === 'vless' ? 'xtls-rprx-vision' : '', password: proto === 'tuic' ? pass : '' }
          : { username: uname, name: proto === 'shadowsocks' ? payload.tag : uname, password: pass };
        if (proto === 'vless') {
          machine.realityPublicKey ||= 'DemoPublicKeyPlaceholder' + randomHex(10);
          publicKey = machine.realityPublicKey;
        }
        if (payload.setup) machine.servicePort = payload.port;
        list.push({
          tag: payload.tag,
          type: proto,
          listenPort: payload.port || meta.defaultPort || 25000,
          isPrimary: false,
          sni: payload.domain || payload.sni || 'example.com',
          ...(proto === 'vless' ? { shortId: randomHex(8), reality: true } : {}),
          ...(payload.certMode ? { tls: true, certMode: payload.certMode } : {}),
          ...(proto === 'vmess' ? { transport: 'ws', wsPath: payload.wsPath || SETUP_WIZARD_DEFAULTS.wsPath, wsHost: payload.wsHost || payload.domain } : {}),
          method: payload.method || '2022-blake3-aes-128-gcm',
          password: pass,
          userCount: 1,
          users: [proto === 'shadowsocks' ? payload.tag : uname],
          usersDetail: [detail],
        });
      } else if (payload.op === 'upsert_user') {
        const all = nodeId === 'vps_main' ? buildVpsInbounds() : list;
        const target = all.find((i) => i.tag === payload.tag);
        if (target) {
          const meta = PROTOCOL_REGISTRY[target.type] || PROTOCOL_REGISTRY.socks;
          const pass = payload.password || (meta.credType === 'uuid' ? randomUuidV4() : randomHex(16));
          if (nodeId === 'vps_main' && target.isPrimary) {
            const u = state.vpsUsers.find((x) => x.name === payload.origName);
            if (u) {
              u.name = payload.username;
              if (payload.password) u.uuid = payload.password;
            } else {
              state.vpsUsers.push({ name: payload.username, uuid: pass, flow: 'xtls-rprx-vision' });
            }
          } else {
            const idx = target.usersDetail.findIndex((x) => (x.username || x.name) === (payload.origName || payload.username));
            const item = meta.credType === 'uuid'
              ? { name: payload.username, uuid: pass, flow: target.type === 'vless' ? 'xtls-rprx-vision' : '' }
              : { username: payload.username, name: payload.username, password: pass };
            if (idx >= 0) target.usersDetail[idx] = item;
            else target.usersDetail.push(item);
            target.users = target.usersDetail.map((x) => x.username || x.name);
            target.userCount = target.users.length;
          }
        }
      } else if (payload.op === 'delete_user') {
        if (nodeId === 'vps_main' && payload.tag === 'vless-reality-in') {
          state.vpsUsers = state.vpsUsers.filter((u) => u.name !== payload.username);
        } else {
          const target = list.find((i) => i.tag === payload.tag);
          if (target) {
            target.usersDetail = target.usersDetail.filter((x) => (x.username || x.name) !== payload.username);
            target.users = target.usersDetail.map((x) => x.username || x.name);
            target.userCount = target.users.length;
          }
        }
      } else if (payload.op === 'delete') {
        const idx = list.findIndex((i) => i.tag === payload.tag);
        if (idx >= 0) list.splice(idx, 1);
      }
      return { ok: true, publicKey, message: `[演示模式] 已完成节点变更 (${payload.op})` };
    }

    case 'probe_node_capabilities': {
      const nid = args.nodeId || 'vps_main';
      if (nid === 'vps_main') {
        const eng = ENGINE_CATALOG['sb-script'];
        return {
          ok: true,
          sshLatencyMs: Math.round(jitter(142, 6)),
          os: 'Ubuntu 24.04.2 LTS',
          osId: 'ubuntu',
          osVersion: '24.04',
          kernel: '6.8.0-49-generic',
          arch: 'x86_64',
          initSystem: 'systemd',
          firewall: 'ufw',
          primaryEngine: 'sb-script',
          engineType: 'sb-script',
          engineLabel: eng.name,
          engineVersion: 'sing-box 1.11.4',
          writeMode: eng.writeMode,
          detectedEngines: [
            { id: 'sb-script', version: 'sing-box 1.11.4' },
            { id: 'sing-box', version: 'sing-box 1.11.4' },
          ],
          supportedProtocols: [...eng.defaultProtocols],
          configPath: '/etc/sing-box/config.json',
          hostExitApiReachable: false,
          probedAt: Math.floor(Date.now() / 1000),
        };
      }
      const nat = state.config.natNodes.find((n) => n.id === nid);
      const hint = nat?.engineProfile?.engineHint || 'auto';
      let engineType = hint !== 'auto' ? hint : 'sing-box';
      if (nid === 'vps_demo_3xui') engineType = '3x-ui';
      if (nid === 'vps_demo_sui') engineType = 's-ui';
      const eng = ENGINE_CATALOG[engineType] || ENGINE_CATALOG['sing-box'];
      const isVps = nat?.nodeRole === 'vps';
      const is3xui = engineType === '3x-ui' || engineType === 'xray-raw';
      return {
        ok: true,
        sshLatencyMs: Math.round(jitter(isVps ? 68 : 42, 5)),
        os: isVps ? 'Debian GNU/Linux 12 (bookworm)' : 'Alpine Linux v3.21',
        osId: isVps ? 'debian' : 'alpine',
        osVersion: isVps ? '12' : '3.21',
        kernel: isVps ? '6.1.0-28-amd64' : '6.6.60-0-lts',
        arch: 'x86_64',
        initSystem: isVps ? 'systemd' : 'openrc',
        firewall: isVps ? 'ufw' : 'nftables',
        primaryEngine: engineType,
        engineType,
        engineLabel: eng.name,
        engineVersion: is3xui ? 'Xray 25.1.30 / 3x-ui 2.4.9' : engineType === 's-ui' ? 's-ui 1.3.4 / sing-box 1.11.4' : 'sing-box 1.11.4',
        writeMode: eng.writeMode,
        detectedEngines: [{ id: engineType, version: is3xui ? '2.4.9' : '1.11.4' }],
        supportedProtocols: [...eng.defaultProtocols],
        configPath: nat?.singboxConfigPath || '/usr/local/etc/sing-box/config.json',
        hostExitApiReachable: !isVps && (nat?.exitAdapter?.adapterType || 'auto_host_api') !== 'none',
        probedAt: Math.floor(Date.now() / 1000),
      };
    }

    case 'get_all_nodes_users':
      return {
        ok: true,
        nodes: [
          ...(isPrimaryBound(state.config) ? [{
            nodeId: 'vps_main',
            nodeKind: 'vps',
            nodeRole: 'vps',
            topologyRole: state.config.topologyRole || '',
            name: state.config.name,
            providerName: state.config.providerName || 'CloudVPS',
            region: state.config.region || 'US',
            host: state.config.host,
            publicKey: state.config.realityPublicKey,
            ok: true,
            installed: true,
            inbounds: buildVpsInbounds(),
          }] : []),
          ...state.config.natNodes.map((n) => ({
            nodeId: n.id,
            nodeKind: n.nodeRole === 'vps' ? 'vps' : 'nat',
            nodeRole: n.nodeRole === 'vps' ? 'vps' : 'nat',
            topologyRole: n.topologyRole || '',
            name: n.name,
            providerName: n.providerName || '',
            region: n.region,
            host: n.publicIp,
            publicKey: n.realityPublicKey || '',
            ok: true,
            installed: true,
            inbounds: structuredClone(state.natInbounds[n.id] || []),
          })),
        ],
      };

    case 'get_nat_alpine_overview': {
      const nat = state.config.natNodes.find((n) => n.id === args.nodeId);
      const isVps = nat?.nodeRole === 'vps';
      const hint = nat?.engineProfile?.engineHint || 'sing-box';
      return {
        ok: true,
        os: isVps ? 'Debian GNU/Linux 12 (bookworm)' : 'Alpine Linux v3.21',
        uptimeSec: (isVps ? 24 : 6) * 86400 + 11 * 3600,
        sshLatencyMs: args.nodeId === 'nat_demo_jp' ? 42 : isVps ? 66 : 58,
        cpuPercent: jitter(isVps ? 9.6 : 2.4, 0.9),
        memory: isVps
          ? { total: 2147483648, used: 492830720, percent: 22.9 }
          : { total: 134217728, used: 29779558, percent: 22.2 },
        disk: { percent: isVps ? 28.1 : 38.4 },
        network: { rxBytes: isVps ? 68719476736 : 8589934592, txBytes: isVps ? 64424509440 : 8589934592 },
        singbox: {
          active: true,
          version: hint === '3x-ui' ? 'Xray 25.1.30 (3x-ui)' : hint === 's-ui' ? 'sing-box 1.11.4 (s-ui)' : 'sing-box version 1.11.4',
          memoryBytes: isVps ? 52428800 : 34603008,
        },
      };
    }

    case 'get_nat_alpine_config': {
      const nat = state.config.natNodes.find((n) => n.id === args.nodeId);
      const inbounds = structuredClone(state.natInbounds[args.nodeId] || []);
      return {
        ok: true,
        host: nat?.publicIp || '203.0.113.50',
        publicKey: nat?.realityPublicKey || '',
        inbounds,
        dns: { servers: [{ tag: 'local', type: 'local' }], strategy: 'ipv4_only' },
        log: { level: 'warn' },
        rules: [{ action: 'sniff' }],
        backups: ['config.json.bak.20261125_190000'],
        rawJson: JSON.stringify({ inbounds }, null, 2),
      };
    }

    case 'get_nat_alpine_logs':
      return {
        ok: true,
        logs: 'INFO[0000] alpine sing-box started (Demo Mode)\nINFO[0015] inbound/socks[socks-in-25000]: accepted connection from 203.0.113.88 -> chatgpt.com:443',
      };

    case 'run_nat_alpine_action':
      return { ok: true, output: `[演示模式] Alpine NAT ${args.action} 完成` };

    case 'get_nat_alpine_audit': {
      const enabled = Boolean(state.natAuditEnabled[args.nodeId]);
      return {
        ok: true,
        data: {
          enabled,
          controller: '127.0.0.1:19091',
          logLevel: 'warn',
          uploadTotal: 429496729,
          downloadTotal: 3221225472,
          configuredUsers: (state.natInbounds[args.nodeId]?.[0]?.users) || ['Alice'],
          userSummary: {
            Alice: { activeConnections: 2, upload: 819200, download: 14680064, sourceIPs: ['203.0.113.88'], suspiciousHosts: [] },
          },
          connections: enabled
            ? [{ id: 'nc1', user: 'Alice', sourceIP: '203.0.113.88', host: 'chatgpt.com', port: '443', network: 'tcp', upload: 819200, download: 14680064, suspicious: false }]
            : [],
          ledger: {
            installed: Boolean(state.ledgerActive[args.nodeId]),
            active: Boolean(state.ledgerActive[args.nodeId]),
            day: new Date().toISOString().slice(0, 10),
            month: new Date().toISOString().slice(0, 7),
            updatedAt: Math.floor(Date.now() / 1000),
            users: structuredClone(state.ledgerUsers[args.nodeId] || {}),
          },
        },
      };
    }

    case 'configure_nat_alpine_audit':
      state.natAuditEnabled[args.nodeId] = Boolean(args.enable);
      return { ok: true, message: `[演示模式] NAT 本地监控已${args.enable ? '开启' : '关闭'}` };

    case 'close_nat_alpine_conn':
      return { ok: true };

    case 'manage_node_ledger': {
      const nid = args.nodeId || 'vps_main';
      if (args.action === 'install') {
        state.ledgerActive[nid] = true;
        return { ok: true, message: '[演示模式] 已开启持久化流量账本' };
      }
      if (args.action === 'disable') {
        state.ledgerActive[nid] = false;
        return { ok: true, message: '[演示模式] 已停用持久化流量账本' };
      }
      if (args.action === 'reset_user') {
        const map = state.ledgerUsers[nid] || {};
        if (args.username === '__ALL__') {
          Object.keys(map).forEach((k) => {
            map[k] = { todayUp: 0, todayDown: 0, monthUp: 0, monthDown: 0, totalUp: 0, totalDown: 0 };
          });
        } else if (map[args.username]) {
          map[args.username] = { todayUp: 0, todayDown: 0, monthUp: 0, monthDown: 0, totalUp: 0, totalDown: 0 };
        }
        return { ok: true, message: `[演示模式] 已清零「${args.username}」流量计数` };
      }
      return { ok: true };
    }

    case 'save_member_quota': {
      const key = `${args.nodeId}::${args.username}`;
      if (!state.config.memberQuotasGb) state.config.memberQuotasGb = {};
      if (Number(args.quotaGb) > 0) state.config.memberQuotasGb[key] = Number(args.quotaGb);
      else delete state.config.memberQuotasGb[key];
      return { ok: true, memberQuotasGb: structuredClone(state.config.memberQuotasGb) };
    }

    case 'open_remote_singbox_panel':
      return { ok: true, localPort: 19999, remotePort: 19090, message: '[演示模式] 已模拟建立加密 SSH 回环隧道 (127.0.0.1:19999)' };

    case 'poll_remote_singbox_panel':
      return {
        ok: true,
        nodeId: args.nodeId || 'vps_main',
        nodeName: state.config.name,
        localPort: 19999,
        remotePort: 19090,
        secret: 'demo-secret',
        version: 'sing-box 1.14.4 (Demo)',
        memory: 28311552,
        uploadTotal: 1288490188,
        downloadTotal: 9663676416,
        connections: [],
        rules: [{ type: 'AuthUser', payload: 'Alice', proxy: 'direct' }],
      };

    case 'close_remote_singbox_panel':
    case 'close_remote_singbox_panel_conn':
      return { ok: true };

    case 'get_nat_exit_status': {
      const nat = state.config.natNodes.find((n) => n.id === args.nodeId);
      if (nat?.nodeRole === 'vps' || nat?.exitAdapter?.adapterType === 'none') {
        return { ok: true, kind: 'none', exits: [] };
      }
      // 模拟用户在“全球家宽 NAT”点击「同步出口列表」时，宿主机实时发现新增的英国/台湾家宽出口
      if (args.nodeId === 'nat_demo_global' && args.discoverNew && !state.natDiscoveredNewExits) {
        state.natDiscoveredNewExits = true;
        const g = state.natExits.nat_demo_global;
        if (g && Array.isArray(g.exits)) {
          g.exits.splice(g.exits.length - 1, 0,
            { code: 'uk', label: 'United Kingdom 家宽', multiplier: '2.5×' },
            { code: 'tw', label: 'Taiwan HiNet 家宽', multiplier: '2×' },
          );
          state.natLatencies.nat_demo_global.push(
            { code: 'uk', label: 'United Kingdom 家宽', reachable: true, ms: 184.5 },
            { code: 'tw', label: 'Taiwan HiNet 家宽', reachable: true, ms: 19.6 },
          );
        }
      }
      if (!state.natExits[args.nodeId] && nat?.exitAdapter?.adapterType === 'custom_http_json') {
        state.natExits[args.nodeId] = {
          ok: true,
          kind: 'custom',
          currentExitCode: 'de',
          currentExit: 'Germany Frankfurt 家宽',
          multiplier: '1×',
          plan: '自定义厂家出口',
          cycle: nat.exitAdapter.apiBaseUrl || '自定义 HTTP API',
          exits: [
            { code: 'de', label: 'Germany Frankfurt 家宽', multiplier: '1×' },
            { code: 'nl', label: 'Netherlands Amsterdam 家宽', multiplier: '1.2×' },
            { code: 'direct', label: '默认直连', multiplier: '1×' },
          ],
          breakdown: [],
        };
      }
      return structuredClone(state.natExits[args.nodeId] || { ok: true, kind: 'none', exits: [] });
    }

    case 'get_nat_exit_latency':
      return { ok: true, items: structuredClone(state.natLatencies[args.nodeId] || []) };

    case 'switch_nat_exit_cmd': {
      const code = String(args.exitCode || '').trim();
      if (!isValidExitCode(code)) {
        throw new Error(`出口代号格式非法: ${code}`);
      }
      const cur = state.natExits[args.nodeId];
      if (cur) {
        const meta = (cur.exits || []).find((e) => e.code === code);
        cur.currentExitCode = code;
        cur.currentExit = meta ? meta.label : (code === 'direct' ? '默认直连' : `${code.toUpperCase()} 出口`);
        cur.multiplier = meta?.multiplier || '1×';
      }
      return structuredClone(cur || { ok: true, kind: 'none', exits: [] });
    }

    case 'run_nat_exit_diag':
      return {
        ok: true,
        elapsedMs: 1420,
        rawText: [
          '========== Japan SoftBank 家宽 (1.5x) ==========',
          '落地 IP：203.0.113.188 (RFC 5737 Demo)',
          '位置：Japan / Tokyo / Chiyoda',
          'ASN：AS17676 SoftBank Corp. (Demo)',
          '属性：移动网络=否 / 代理=否 / 机房=否',
          '常用网站：',
          '  Google: 正常 (204)    YouTube: 正常 (204)',
          '  ChatGPT: 正常 (200)   Claude: 正常 (200)',
          '  Gemini: 正常 (200)    GitHub: 正常 (200)',
        ].join('\n'),
      };

    case 'open_account_window':
      state.sessions[args.profileId] = true;
      return { ok: true, message: `[演示模式] 已模拟打开隔离沙箱窗口 (${args.profileId})` };

    case 'clear_account_session':
      state.sessions[args.profileId] = false;
      return { ok: true };

    case 'get_account_sessions_status':
      return { ok: true, sessions: structuredClone(state.sessions) };

    case 'sync_dashboard_traffic': {
      const snap = {
        usedBytes: 148240797696,
        totalBytes: 2147483648000,
        usedText: '138.06 GB',
        totalText: '2000 GB',
        percent: 6.9,
        cycleText: '演示仪表盘识别同步成功',
        expiresAt: futureDate(180),
        syncedAt: nowUnixStr(),
        source: 'dashboard',
      };
      return { ok: true, needsWindowReady: false, snapshot: snap, config: structuredClone(state.config) };
    }

    case 'sync_subscription_traffic': {
      const snap = {
        usedBytes: 45634027520,
        totalBytes: 107374182400,
        usedText: '42.50 GB',
        totalText: '100.00 GB',
        percent: 42.5,
        cycleText: '演示按需单次拉取成功',
        expiresAt: futureDate(16),
        syncedAt: nowUnixStr(),
        source: 'subscription',
      };
      return { ok: true, viaProxy: false, snapshot: snap, config: structuredClone(state.config) };
    }

    case 'tcp_ping_host':
      return { ok: true, reachable: true, ms: args.host === '203.0.113.21' ? 14 : 22 };

    case 'get_mihomo_status': {
      const g0 = state.mihomo.groups[0];
      const g1 = state.mihomo.groups[1];
      const g2 = state.mihomo.groups[2];
      return {
        ok: true,
        connected: true,
        apiUrl: state.config.mihomoApiUrl,
        hasSecret: false,
        version: 'Meta v1.19.2 (Demo)',
        mode: state.mihomo.mode,
        allowLan: false,
        tunEnabled: true,
        mixedPort: 7890,
        uploadTotal: 348966092,
        downloadTotal: 4529848320,
        memoryBytes: 62914560,
        totalConnections: state.mihomo.connections.length,
        chainSummary: {
          mode: state.mihomo.mode,
          primaryName: g0.name,
          primaryNow: g0.now,
          secondaryName: g1.name,
          secondaryNow: g1.now,
          fallback: g2.now,
        },
        groups: structuredClone(state.mihomo.groups),
        connections: structuredClone(state.mihomo.connections),
      };
    }

    case 'probe_connectivity':
      return {
        ok: true,
        results: [
          { id: 'gemini', name: 'Google / Gemini', ok: true, status: 204, ms: 192 },
          { id: 'claude', name: 'Anthropic / Claude', ok: true, status: 200, ms: 268 },
          { id: 'openai', name: 'OpenAI / ChatGPT', ok: true, status: 200, ms: 234 },
          { id: 'cf', name: 'Cloudflare Edge', ok: true, status: 204, ms: 118 },
        ],
      };

    case 'set_mihomo_mode':
      state.mihomo.mode = args.mode || 'rule';
      return { ok: true, mode: state.mihomo.mode };

    case 'select_mihomo_node': {
      const grp = state.mihomo.groups.find((g) => g.name === args.group);
      if (grp) grp.now = args.name;
      return { ok: true, group: args.group, name: args.name };
    }

    case 'test_mihomo_delay': {
      const testUrl = String(args.testUrl || DEFAULT_TEST_URL);
      const timeoutMs = Math.max(1000, Number(args.timeoutMs) || 5000);
      const base = testUrl.includes('cloudflare') ? 54 : 64;
      const delay = Math.min(timeoutMs, Math.max(18, Math.round(jitter(base, 15))));
      state.mihomo.groups.forEach((grp) => {
        const hit = grp.nodes.find((n) => n.name === args.name);
        if (hit) hit.delay = delay;
      });
      return { ok: true, name: args.name, delay, testUrl, timeoutMs };
    }

    case 'test_mihomo_group_delay': {
      const testUrl = String(args.testUrl || DEFAULT_TEST_URL);
      const timeoutMs = Math.max(1000, Number(args.timeoutMs) || 5000);
      const grp = state.mihomo.groups.find((g) => g.name === args.group);
      const delays = {};
      if (grp) {
        grp.nodes.forEach((n, idx) => {
          const val = Math.min(timeoutMs, Math.max(18, Math.round(jitter(36 + idx * 24, 12))));
          n.delay = val;
          delays[n.name] = val;
        });
      }
      return { ok: true, group: args.group, testedCount: Object.keys(delays).length, delays, testUrl, timeoutMs };
    }

    case 'get_mihomo_rules':
      return {
        ok: true,
        totalRules: 8,
        rules: [
          { index: 1, type: 'IP-CIDR', payload: '198.51.100.10/32', proxy: 'DIRECT' },
          { index: 2, type: 'IP-CIDR', payload: '203.0.113.0/24', proxy: 'DIRECT' },
          { index: 3, type: 'DOMAIN-SUFFIX', payload: 'ads.example.net', proxy: 'REJECT' },
          { index: 4, type: 'DOMAIN-SUFFIX', payload: 'googleapis.com', proxy: 'AI Services' },
          { index: 5, type: 'DOMAIN-SUFFIX', payload: 'anthropic.com', proxy: 'AI Services' },
          { index: 6, type: 'DOMAIN-SUFFIX', payload: 'github.com', proxy: 'Proxy' },
          { index: 7, type: 'GEOIP', payload: 'CN', proxy: 'DIRECT' },
          { index: 8, type: 'MATCH', payload: '', proxy: 'Fallback' },
        ],
        providers: [
          { name: 'ai_domains', behavior: 'domain', format: 'mrs', ruleCount: 148, updatedAt: '2026-11-27T04:00:00Z' },
          { name: 'cn_cidr', behavior: 'ipcidr', format: 'mrs', ruleCount: 4620, updatedAt: '2026-11-27T04:00:00Z' },
          { name: 'reject_ads', behavior: 'domain', format: 'mrs', ruleCount: 32910, updatedAt: '2026-11-27T04:00:00Z' },
        ],
      };

    case 'save_export_presets':
      state.config.exportPresets = structuredClone(args.presets || []);
      return { ok: true, exportPresets: structuredClone(state.config.exportPresets) };

    case 'save_terminal_snippets':
      state.config.terminalSnippets = structuredClone(args.snippets || []);
      return { ok: true, terminalSnippets: structuredClone(state.config.terminalSnippets) };

    case 'pty_open':
      return {
        ok: true,
        sessionId: `pty_demo_${Date.now().toString(36)}`,
        nodeId: args.nodeId || 'vps_main',
        nodeName: state.config.name,
        host: state.config.host,
        port: state.config.sshPort || 22,
      };

    case 'pty_write':
    case 'pty_resize':
    case 'pty_close':
      return { ok: true };

    case 'close_mihomo_conn':
      state.mihomo.connections = args.id === '__ALL__'
        ? []
        : state.mihomo.connections.filter((c) => c.id !== args.id);
      return { ok: true };

    case 'save_export_file': {
      const safe = String(args.filename || 'nodedeck-config.yaml');
      return {
        ok: true,
        fileName: safe,
        filePath: `D:\\NodeDeck-App\\exports\\${safe}`,
        dirPath: 'D:\\NodeDeck-App\\exports',
        size: String(args.content || '').length,
      };
    }

    case 'open_export_folder':
    case 'set_window_theme':
    case 'open_external_url':
      return { ok: true };

    default:
      return { ok: true };
  }
}
