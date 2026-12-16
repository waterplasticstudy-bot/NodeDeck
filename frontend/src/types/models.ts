/** Rust IPC wire models. Domain calculations remain in Rust. */
export type JsonValue = null | boolean | number | string | JsonValue[] | { [key: string]: JsonValue };

export interface CoreError {
  code: string;
  error: string;
  raw?: string | null;
}

export interface AppRouteRuleConfig {
  id: string;
  presetId: string;
  name: string;
  icon: string;
  domains: string[];
  keywords: string[];
  processes: string[];
  targetMode: string;
  landingKeys: string[];
  fallbackRegions: string[];
  blockedRegions: string[];
}

export interface ExportPresetConfig {
  id: string;
  name: string;
  format: string;
  devicePreset: string;
  nodeKeys: string[];
  frontNodeKeys: string[];
  frontSubUrl: string;
  excludeHighMult: boolean;
  preferApac: boolean;
  customExclude: string;
  includeOps: boolean;
  filename: string;
  exitFallbackMode: string;
  exitFallbackRegions: string[];
  frontRegionMode: string;
  frontRegions: string[];
  defaultOutboundMode: string;
  includeAllManagedIps: boolean;
  testUrl: string;
  customExitDomains: string;
  customDirectDomains: string;
  customRejectDomains: string;
  appRoutes: AppRouteRuleConfig[];
  standaloneLayout: string;
  mediaGoogleRegionMode: string;
  mrsMirrorId: string;
  includeCnFallbackDirect?: boolean | null;
  landingAccessMode: string;
  allowGroupAirportSelect: boolean;
  [key: string]: unknown;
}

export interface TerminalSnippet {
  id: string;
  title: string;
  command: string;
  scope: string;
}

export interface TrafficSnapshot {
  usedBytes: number;
  totalBytes: number;
  usedText: string;
  totalText: string;
  percent: number;
  cycleText: string;
  expiresAt: string;
  syncedAt: string;
  source: string;
}

export interface EngineProfileConfig {
  engineHint: string;
  panelUrl: string;
  panelToken: string;
  configPath: string;
}

export interface ExitAdapterConfig {
  adapterType: string;
  apiBaseUrl: string;
  statusCmd: string;
  switchCmd: string;
  latencyCmd: string;
}

export interface NatNodeConfig {
  id: string;
  name: string;
  nodeRole: string;
  providerName: string;
  groupName: string;
  region: string;
  plan: string;
  providerProfileId: string;
  billingIncludedInAccount: boolean;
  topologyRole: string;
  portalUrl: string;
  publicIp: string;
  servicePort: number;
  monthlyQuotaGB: number;
  trafficBillingMode: string;
  portBandwidthMbps: number;
  billingCycle: string;
  priceCny: number;
  expiresAt: string;
  autoRenew: boolean;
  shareLink: string;
  sshPort: number;
  sshUser: string;
  sshKeyPath: string;
  singboxConfigPath: string;
  realityPublicKey: string;
  engineProfile: EngineProfileConfig;
  exitAdapter: ExitAdapterConfig;
  trafficSnapshot?: TrafficSnapshot | null;
  notes: string;
  [key: string]: unknown;
}

export interface ProviderAccountConfig {
  id: string;
  profileId: string;
  name: string;
  category: string;
  accentColor: string;
  accountLabel: string;
  portalUrl: string;
  renewUrl: string;
  subscriptionUrl: string;
  planName: string;
  billingCycle: string;
  priceCny: number;
  expiresAt: string;
  autoRenew: boolean;
  trafficSnapshot?: TrafficSnapshot | null;
  notes: string;
  [key: string]: unknown;
}

export interface TrustedCidrEntry {
  network: string;
  note: string;
}

export interface MemberPolicy {
  nodeId: string;
  name: string;
  trustMultiExit: boolean;
  trustedCidrs: TrustedCidrEntry[];
  updatedAt: number;
}

export interface AppConfig {
  name: string;
  providerName: string;
  groupName: string;
  topologyRole: string;
  providerProfileId: string;
  billingIncludedInAccount: boolean;
  priceCny: number;
  expiresAt: string;
  autoRenew: boolean;
  portalUrl: string;
  plan: string;
  notes: string;
  servicePort: number;
  billingCycle: string;
  primaryNodeMetadata?: NatNodeConfig | null;
  region: string;
  host: string;
  sshPort: number;
  user: string;
  keyPath: string;
  realityPublicKey: string;
  engineProfile: EngineProfileConfig;
  monthlyQuotaGB: number;
  trafficBillingMode: string;
  portBandwidthMbps: number;
  clashApiPort: number;
  mihomoApiUrl: string;
  mihomoSecret: string;
  dialerProxy: string;
  minimizeToTray: boolean;
  natNodes: NatNodeConfig[];
  providerAccounts: ProviderAccountConfig[];
  exportPresets: ExportPresetConfig[];
  memberQuotasGb: Record<string, number>;
  memberQuotaUnlimited?: Record<string, boolean>;
  memberPolicyVersion?: number;
  memberPolicies?: MemberPolicy[];
  terminalSnippets: TerminalSnippet[];
  uiTheme: string;
  uiAccent: string;
  uiCompact: boolean;
  uiMemberView?: 'list' | 'cards' | string;
  pollIntervalSec: number;
  termFontSize: number;
  termRightClickPaste: boolean;
  [key: string]: unknown;
}

export interface ManagedNode {
  id: string;
  isPrimary: boolean;
  nodeRole: string;
  topologyRole: string;
  name: string;
  region: string;
  providerName: string;
  groupName: string;
  host: string;
  sshPort: number;
  servicePort: number;
  sshUser: string;
  sshKeyPath: string;
  realityPublicKey: string;
  monthlyQuotaGb: number;
  trafficBillingMode: string;
  portBandwidthMbps: number;
  priceCny: number;
  billingCycle: string;
  billingIncludedInAccount: boolean;
  providerProfileId: string;
  expiresAt: string;
  autoRenew: boolean;
  plan: string;
  portalUrl: string;
  notes: string;
  engineProfile: EngineProfileConfig;
  exitAdapter: ExitAdapterConfig;
}

export interface CostSummary {
  airportCost: number;
  vpsCost: number;
  natCost: number;
  monthlyTotal: number;
  yearlyTotal: number;
  dedupedCount: number;
}

export interface QuickImportParsed {
  matched: boolean;
  kind: string;
  summary: string;
  publicIp?: string | null;
  servicePort?: number | null;
  sshPort?: number | null;
  sshUser?: string | null;
  name?: string | null;
  realityPublicKey?: string | null;
  shareLink?: string | null;
}

export interface ExpiryMeta {
  days?: number | null;
  text: string;
  tone: string;
  urgent: boolean;
}

export interface NodeLinkInput {
  proto: string;
  host: string;
  port: number;
  nodeName: string;
  tag: string;
  username: string;
  uuid: string;
  password: string;
  flow?: string | null;
  sni: string;
  publicKey: string;
  shortId: string;
  method: string;
  transport: string;
  wsPath: string;
  wsHost: string;
  tlsEnabled?: boolean | null;
  reality?: boolean | null;
  clientAddress: string;
  mtu: number;
}

export interface ExportNodeCtx {
  nodeId: string;
  nodeName: string;
  landingName: string;
  proto: string;
  host: string;
  port: number;
  username: string;
  credential: string;
  password: string;
  flow: string;
  sni: string;
  publicKey: string;
  shortId: string;
  method: string;
  transport: string;
  wsPath: string;
  wsHost: string;
  clientIp: string;
  dialerProxy: string;
  directLanding: boolean;
}

export interface ExportOptions {
  format: 'all_platform_yaml' | 'standalone_yaml' | 'bettbox_js';
  standaloneLayout: string;
  landingAccessMode: string;
  allowGroupAirportSelect: boolean;
  mediaGoogleRegionMode: string;
  mrsMirrorId: string;
  includeCnFallbackDirect: boolean;
  frontSubUrl: string;
  frontCtxs: ExportNodeCtx[];
  excludeHighMult: boolean;
  preferApac: boolean;
  customExclude: string;
  includeOpsChannel: boolean;
  includeAllManagedIps: boolean;
  extraManagedIps: string[];
  defaultOutboundMode: string;
  testUrl: string;
  customExitDomains: string;
  customDirectDomains: string;
  customRejectDomains: string;
  appRoutes: AppRouteRuleConfig[];
  devicePreset: string;
}

export interface ExportValidation {
  ok: boolean;
  errors: string[];
  warnings: string[];
  nodeCount: number;
}

export interface ScenarioTemplate {
  id: string;
  label: string;
  format: 'all_platform_yaml' | 'standalone_yaml' | 'bettbox_js';
  standaloneLayout: string;
  landingAccessMode: string;
  defaultOutboundMode: string;
  allowGroupAirportSelect: boolean;
}

export interface AuditConnRow {
  id: string;
  user: string;
  host: string;
  sourceIp: string;
  destIp: string;
  port: number;
  network: string;
  upload: number;
  download: number;
  inboundTag: string;
  start?: string;
  lastSeenMs: number;
  ended: boolean;
}

export interface UserRate {
  upBps: number;
  downBps: number;
}

export type AuditRateState = 'warming' | 'ok' | 'idle' | 'reset' | 'gap';

export interface AuditRates {
  hasSample: boolean;
  rateState?: AuditRateState;
  totalUpBps: number;
  totalDownBps: number;
  users: Record<string, UserRate>;
}

export interface QrMatrix {
  width: number;
  modules: boolean[];
}

export interface ProtocolSpec {
  id: string;
  label: string;
  shortLabel: string;
  desc: string;
  defaultTag: string;
  defaultPort: number;
  defaultSni: string;
  needsTls: boolean;
  transport: string;
  wizardCategory: string;
}

export interface SshTarget {
  nodeId: string;
  host: string;
  sshPort: number;
  user: string;
  keyPath: string;
}

export interface PtySessionInfo {
  sessionId: string;
  nodeId: string;
  nodeName: string;
  host: string;
  port: number;
}

export interface TunnelInfo {
  nodeId: string;
  nodeName: string;
  localPort: number;
  remotePort: number;
}

export interface PreflightReport {
  os: string;
  distro: string;
  arch: string;
  init: string;
  singboxPath: string;
  singboxVersion: string;
  supportsAnytls: boolean;
  wgInstalled: boolean;
  wireguardKernel: boolean;
  sshPorts: number[];
  listeners: string[];
  ufwStatus: string;
  configPath: string;
  configExists: boolean;
}

export interface InstallSingboxRequest {
  upgrade: boolean;
}

export interface InstallReport {
  skipped: boolean;
  version: string;
  message: string;
  configPath: string;
}

export interface PortResult {
  port: number;
  reachable: boolean;
  latencyMs?: number | null;
}

export interface DnsVerifyReport {
  ips: string[];
  matches: boolean;
  cloudflare: boolean;
  warning: string;
  ports: PortResult[];
}

export interface InboundMutateInput {
  op: 'add' | 'edit' | 'delete' | 'upsert_user' | 'delete_user';
  origTag?: string | null;
  tag?: string | null;
  proto?: string | null;
  port?: number | null;
  sni?: string | null;
  method?: string | null;
  username?: string | null;
  password?: string | null;
  origName?: string | null;
  skipUfw?: boolean | null;
  certMode?: string | null;
  domain?: string | null;
  email?: string | null;
  provider?: string | null;
  certificatePath?: string | null;
  keyPath?: string | null;
  certificatePem?: string | null;
  keyPem?: string | null;
  wsPath?: string | null;
  wsHost?: string | null;
  setup?: boolean;
  publicKey?: string | null;
}

/** Raw sing-box rule extensions stay JSON until Rust describes them. */
export interface SingboxRule {
  action?: string;
  outbound?: string;
  protocol?: string | string[];
  network?: string | string[];
  port?: number | number[];
  domain_suffix?: string | string[];
  ip_is_private?: boolean;
  strategy?: string;
  auth_user?: string | string[];
  [key: string]: JsonValue | undefined;
}

export interface InboundUser {
  name: string;
  username?: string;
  uuid?: string;
  password?: string | null;
  userPassword?: string;
  flow?: string;
  enabled?: boolean;
}

export interface SingboxInbound {
  index?: number;
  tag: string;
  type: string;
  listenPort: number | null;
  sni?: string;
  shortId?: string;
  transport?: string;
  wsPath?: string;
  wsHost?: string;
  handshakeBindInterface?: string;
  handshakeInet4Bind?: string;
  maxTimeDifference?: string;
  method?: string;
  password?: string;
  userCount?: number;
  users?: string[];
  usersDetail: InboundUser[];
  isPrimary?: boolean;
  reality?: boolean;
}

export interface SingboxConfig {
  installed: boolean;
  version: string;
  configPath: string;
  host?: string;
  antichina: boolean | null;
  inbounds: SingboxInbound[];
  outbounds?: JsonValue[];
  rules: SingboxRule[];
  dns?: JsonValue;
  log?: JsonValue;
  backups: string[];
  rawJson?: string;
  wgTunnel?: JsonValue;
}

export interface NodeUsersResult {
  nodeId: string;
  nodeName: string;
  nodeRole: string;
  host: string;
  isPrimary: boolean;
  ok: boolean;
  error: string | null;
  inbounds: SingboxInbound[];
}

export interface Overview {
  hostname?: string;
  serverName?: string;
  monthlyQuotaGB?: number;
  trafficBillingMode?: string;
  portBandwidthMbps?: number;
  sshLatencyMs?: number;
  cpuPercent?: number;
  load?: string;
  nodeId?: string;
  os?: string;
  kernel?: string;
  uptimeSec?: number;
  installed?: boolean;
  cpu?: { percent: number; cores: number; load: number[] };
  memory?: { total: number; used: number; percent: number; swapTotal?: number; swapUsed?: number };
  disk?: { total: number; used: number; free: number; percent: number };
  network: {
    iface?: string;
    rxBytes: number;
    txBytes: number;
    rxBps?: number;
    txBps?: number;
    timestamp?: number;
    rxDropDelta?: number;
    txDropDelta?: number;
    rxDropPct?: number;
    tcpRetrans?: JsonValue;
    nicDrops?: JsonValue;
    udpStats?: JsonValue;
    tcpStates?: Record<string, number>;
    conntrack?: JsonValue;
    monthlyBilled?: JsonValue;
    wireguard?: JsonValue;
  };
  singbox?: {
    installed?: boolean;
    configExists?: boolean;
    configPath?: string;
    active: boolean;
    status?: string;
    version: string;
    pid: string;
    memoryBytes: number;
    startedAt?: string;
    config?: JsonValue;
  };
  security?: JsonValue;
  wgTunnel?: JsonValue;
  memberLive?: JsonValue;
  sharingSummary?: NodeSharingSummary;
  storageHealth?: StorageHealth;
  rttMs?: number;
  service?: { status: string; version: string; antichina: boolean };
  system?: {
    os: string;
    uptimeSec: number;
    cpuPct: number;
    memUsedMB: number;
    memTotalMB: number;
    diskPct: number;
    loadAvg: string;
  };
}

export interface IpCheckResult {
  ip: string;
  country: string;
  countryCode: string;
  region: string;
  city: string;
  org: string;
  isp: string;
  timezone: string;
  postal: string;
  loc: string;
  hosting: boolean | null;
  proxy: boolean | null;
  mobile: boolean | null;
}

export interface NatExit {
  code: string;
  label: string;
  multiplier?: string;
  usageText?: string;
  latencyMs?: number;
  active?: boolean;
}

export interface NatExits {
  ok?: boolean;
  kind?: string;
  current?: string;
  currentExit?: string;
  currentExitCode?: string;
  multiplier?: string;
  plan?: string;
  cycle?: string;
  expiresAt?: string;
  billedText?: string;
  totalText?: string;
  remainText?: string;
  usedBytes?: number;
  totalBytes?: number;
  percent?: number;
  quotaStatus?: string;
  billing?: string;
  breakdown?: NatExit[];
  exits: NatExit[];
}

export interface NatLatencyResult {
  ok: boolean;
  items: { label: string; code: string; reachable: boolean; ms: number | null; rawText: string }[];
}

export interface OperationResult {
  ok: boolean;
  message?: string;
  antichina?: boolean;
  enabled?: boolean;
  mode?: string;
  [key: string]: JsonValue | undefined;
}

export interface FlaggedConnection extends AuditConnRow {
  suspiciousLocation: boolean;
  domesticLeak: boolean;
}

export interface AuditLedger {
  version?: number;
  installed?: boolean;
  active?: boolean;
  enabled?: boolean;
  day?: string;
  month?: string;
  updatedAt?: number;
  users?: Record<string, {
    upload?: number;
    download?: number;
    todayUp?: number;
    todayDown?: number;
    monthUp?: number;
    monthDown?: number;
    totalUp?: number;
    totalDown?: number;
    peakConcurrentSubnets24h?: number;
    lastConcurrentAt?: number;
    lastConcurrentIps?: string[];
    recentIps?: MemberIpEntry[];
  }>;
  concurrentEvents?: { ts: number; user: string; ips: string[]; subnets?: string[] }[];
  [key: string]: unknown;
}

export interface MemberIpEntry {
  ip: string;
  subnet: string;
  poolPrefix?: string;
  isIpv6: boolean;
  firstSeen: number;
  lastSeen: number;
  hits: number;
  active: boolean;
  excludedReason?: string | null;
}

export type SharingRiskLevel =
  | 'high'
  | 'observing'
  | 'recent_shared'
  | 'same_pool'
  | 'dual_stack'
  | 'roaming'
  | 'trusted'
  | 'relay_only'
  | 'normal'
  | 'offline';

export interface MemberSharingAssessment {
  user: string;
  riskLevel: SharingRiskLevel;
  riskLabel: string;
  activeIps: string[];
  activeSubnets: string[];
  activePoolPrefixes?: string[];
  activeV4Subnets: number;
  activeV6Subnets: number;
  activeV4Pools?: number;
  activeV6Pools?: number;
  distinctIps24h: number;
  distinctSubnets24h: number;
  peakConcurrentSubnets24h: number;
  lastConcurrentAt: number;
  lastConcurrentIps: string[];
  recentIps: MemberIpEntry[];
  trustMultiExit?: boolean;
  trustedCidrs?: string[];
  excludedRelayIps?: string[];
  reasonCodes?: string[];
}

export interface NodeSharingSummary {
  onlineMembers: number;
  highRiskMembers: number;
  observingMembers?: number;
  samePoolMembers?: number;
  recentSharedMembers: number;
  roamingMembers: number;
  flaggedUsers: string[];
}

export type StorageGuardStatus = 'ok' | 'near_limit' | 'low_disk_guard' | 'stale' | 'inactive' | 'legacy_v1';

export interface StorageHealthProblem {
  code: string;
  severity: 'warn' | 'danger' | string;
  message: string;
}

export interface StorageHealth {
  schemaVersion: number;
  ledgerInstalled: boolean;
  ledgerActive: boolean;
  updatedAt: number;
  staleSec: number;
  usedBytes: number;
  metricsBytes: number;
  ledgerBytes: number;
  maxBytes: number;
  retentionDays: number;
  sampleCount: number;
  oldestTs: number;
  newestTs: number;
  diskFreeBytes: number;
  diskTotalBytes: number;
  diskUsedPct: number;
  guardStatus: StorageGuardStatus;
  guardMessage: string;
  problems?: StorageHealthProblem[];
  lastPruneAt: number;
}

export interface MemberDisconnectResult {
  ok: boolean;
  matched: number;
  closed: number;
  alreadyGone: number;
  failed: number;
  message: string;
}

export interface TelemetrySample {
  time: number;
  cpu?: number;
  mem?: number;
  disk?: number;
  rx?: number;
  tx?: number;
}

export interface CachedNodeTelemetry {
  nodeId: string;
  updatedAtMs: number;
  auditUpdatedAtMs?: number | null;
  lastError?: string | null;
  lastErrorAtMs?: number | null;
  overview?: Overview | null;
  sharing?: NodeSharingSummary | null;
  storageHealth?: StorageHealth | null;
  samples: TelemetrySample[];
}

export interface TelemetryCacheSnapshot {
  version: number;
  updatedAtMs: number;
  cacheBytes: number;
  nodes: Record<string, CachedNodeTelemetry>;
}

export interface NodeOverviewScanResult {
  nodeId: string;
  nodeName: string;
  nodeRole: string;
  host: string;
  isPrimary: boolean;
  ok: boolean;
  error: string | null;
  checkedAtMs: number;
  overview: Overview | null;
  sharing: NodeSharingSummary | null;
  storageHealth: StorageHealth | null;
}

export interface NodeHistoryResult {
  nodeId: string;
  hours: number;
  source: 'remote' | 'local' | 'merged' | string;
  samples: TelemetrySample[];
  storageHealth: StorageHealth | null;
  localCacheBytes: number;
}

export interface AuditSnapshot {
  installed?: boolean;
  enabled?: boolean;
  controller?: string;
  logLevel?: string;
  configuredUsers?: string[];
  uploadTotal: number;
  downloadTotal: number;
  totalActiveConnections?: number;
  truncated?: boolean;
  connections: FlaggedConnection[];
  recent: FlaggedConnection[];
  rates: AuditRates;
  ledger?: AuditLedger;
  memberSharing?: Record<string, MemberSharingAssessment>;
  sharingSummary?: NodeSharingSummary;
  storageHealth?: StorageHealth;
  userSummary?: Record<string, {
    activeConnections: number;
    upload: number;
    download: number;
    sourceIPs: string[];
    suspiciousHosts: string[];
  }>;
  recentLogSummary?: JsonValue;
  wgTunnel?: JsonValue;
}

export interface MihomoProxy {
  name: string;
  type: string;
  delay: number | null;
}

export interface MihomoGroup {
  name: string;
  type: string;
  now: string;
  nodes: MihomoProxy[];
}

export interface MihomoConnection {
  id: string;
  host: string;
  port?: string;
  network?: string;
  process: string;
  rule: string;
  rulePayload?: string;
  chains: string[];
  upload: number;
  download: number;
  start?: string;
}

export interface MihomoStatus {
  ok?: boolean;
  connected: boolean;
  apiUrl?: string;
  error?: string;
  hasSecret?: boolean;
  version?: string;
  mode?: string;
  allowLan?: boolean;
  tunEnabled?: boolean;
  mixedPort?: number;
  uploadTotal?: number;
  downloadTotal?: number;
  memoryBytes?: number;
  totalConnections?: number;
  chainSummary?: {
    mode: string;
    chainDetected: boolean;
    primaryName: string;
    primaryNow: string;
    secondaryName: string;
    secondaryNow: string;
    fallbackName: string;
    fallback: string;
  };
  groups: MihomoGroup[];
  connections: MihomoConnection[];
}

export interface MihomoDelayResult {
  ok: boolean;
  name: string;
  delay: number | null;
}

export interface MihomoGroupDelayResult {
  ok: boolean;
  group: string;
  testedCount: number;
  delays: Record<string, number>;
}

export interface ConnectivityProbe {
  id: string;
  name: string;
  url: string;
  ok: boolean;
  status: number;
  ms: number;
  error?: string;
}

export interface LogsResult {
  logs: string;
  source?: string;
  installed?: boolean;
}

export interface BrowserLaunchResult {
  ok: boolean;
  mode: string;
  browser?: string;
  profileDir: string;
}

export interface TcpPingResult {
  ok: boolean;
  reachable: boolean;
  host: string;
  port: number;
  ms: number;
  error?: string;
}

export interface SshQuickFillResult {
  os?: string;
  arch?: string;
  singboxVersion?: string;
  singboxConfigPath?: string;
  sni?: string;
  realityPublicKey?: string;
  servicePort?: number;
  sshPort?: number;
}

export interface SshWizardResult {
  ok: boolean;
  keyPath: string;
  pubKey: string;
}

export type PtyEvent =
  | { type: 'data'; sessionId: string; bytes: number[] }
  | { type: 'exit'; sessionId: string };

export interface RemotePanelSnapshot {
  ok: boolean;
  nodeId: string;
  nodeName: string;
  localPort: number;
  remotePort: number;
  version: JsonValue;
  connections: JsonValue;
  rules: JsonValue;
}
