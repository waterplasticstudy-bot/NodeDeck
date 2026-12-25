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

export interface AssetDetails {
  cpuCores?: number;
  memoryMB?: number;
  diskGB?: number;
  ipv4?: string;
  ipv6?: string;
  os?: string;
  connection?: string;
  billingLabel?: string;
  usedGB?: number;
  remainingGB?: number;
  capturedAt?: string;
  resetDate?: string;
  serviceProtocol?: string;
  serviceName?: string;
  quotaLabel?: string;
  quotaUnit?: "GB";
  hostname?: string;
  trafficNote?: string;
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
  assetDetails?: AssetDetails | null;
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
  trafficResetDay?: number | null;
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
  assetDetails?: AssetDetails | null;
  probePolicy: ProbePolicy;
  monitoring: MonitoringConfig;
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
  trafficResetDay?: number | null;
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
  uiFleetView?: 'cards' | 'list';
  uiFleetOrder?: string[];
  uiFleetCardScale?: 'compact' | 'comfortable' | 'wide';
  uiFleetCardSpans?: Record<string, 'normal' | 'wide'>;
  uiMemberView?: 'list' | 'cards' | string;
  pollIntervalSec: number;
  termFontSize: number;
  termRightClickPaste: boolean;
  [key: string]: unknown;
}

export interface RelayGroup {
  landingId: string
  frontIds: string[]
}

export type RelayStatus =
  | "ok" | "listening" | "serviceDown" | "listenerMissing" | "routeMismatch"
  | "dnsMismatch" | "exitMismatch" | "probeFailed" | "domainFailed"
  | "unverified" | "unreachable" | "timeout"
export interface RelayHealth {
  status: RelayStatus
  checkedAt: number
}

export interface ManagedNode {
  assetDetails?: AssetDetails | null;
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
  trafficResetDay?: number | null;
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
  publicIpv6?: string;
  dialerProxy: string;
  directLanding: boolean;
}

export interface ExportOptions {
  format: 'all_platform_yaml' | 'standalone_yaml' | 'bettbox_js';
  standaloneLayout: string;
  landingAccessMode: string;
  allowGroupAirportSelect: boolean;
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
  routeMediaToBackup?: boolean;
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
  installed?: boolean;
  nodeId: string;
  nodeName: string;
  nodeRole: string;
  host: string;
  isPrimary: boolean;
  ok: boolean;
  error: string | null;
  inbounds: SingboxInbound[];
}

export interface RouteHop {
  hop: number;
  ip: string | null;
  rttMs: number | null;
  label: string | null;
}

export interface RouteLeg {
  target: string;
  hops: RouteHop[];
  summary: string;
  tunDetected: boolean | null;
  note: string | null;
}

export interface BidirectionalRouteTrace {
  nodeId: string;
  carrier: Carrier;
  endpoint: string;
  outbound: RouteLeg;
  outboundReused: boolean;
  inbound: RouteLeg;
}

export interface HealthEvent {
  nodeId: string;
  atMs: number;
  kind: "loss" | "retrans" | "offline" | "recovered" | "handshake" | "memberRisk";
}

export interface MeshPeer {
  publicKeyPrefix: string;
  endpoint: string;
  allowedIps: string[];
  latestHandshake: number;
  handshakeAgeSec: number | null;
  rxBytes: number;
  txBytes: number;
  linkedNodeId: string | null;
}

export interface MeshInterface {
  name: string;
  publicKeyPrefix: string;
  mtu: number | null;
  peers: MeshPeer[];
  mssIn: boolean | null;
  mssOut: boolean | null;
}

export interface MeshBinding { interface: string | null; detour: boolean }

export interface MeshNode {
  nodeId: string;
  note: string | null;
  interfaces: MeshInterface[];
  defaultInterface: string | null;
  mtuProbing: number | null;
  bindings: { outbound: MeshBinding[]; dns: MeshBinding[]; reality: MeshBinding[] } | null;
  dfResult: "passed" | "failed" | "unavailable" | null;
  checks: { kind: "handshake" | "mtu" | "mss" | "outbound" | "dns" | "reality"; status: "good" | "warn" | "bad" }[];
}

export interface LocalLinkLatency {
  sshSamples: number;
  tcpSamples: number;
  nodeId: string;
  directBypassVerified: boolean;
  directNote: string | null;
  sshRttMs: number | null;
  tcpHandshakeMs: number | null;
  measuredAtSec: number | null;
}

export interface PruneRemoteResult {
  applied: boolean;
  bytesFreed?: number | null;
  reason?: string | null;
  storageHealth?: StorageHealth | null;
}

export interface Overview {
  auditSnapshot?: AuditSnapshot | null;
  wgRttMs?: number | null;
  iface?: string;
  agentEpoch?: string;
  monotonicSec?: number;
  serverTimeSec?: number;
  cpuSource?: string;
  rpcMs?: number;
  requestEpoch?: number;
  generation?: number;
  light?: boolean;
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
    monotonicSec?: number;
    serverTimeSec?: number;
    agentEpoch?: string;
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
  hasActiveConnections?: boolean;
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
  guard?: 'v3_healthy' | 'v3_zombie' | 'v2_only' | 'none';
  totalBytes?: number;
  v3Active?: boolean;
  v3MetricsBytes?: number;
  v3ProbeBytes?: number;
  v3ProbeCount?: number;
  v3ProbeLastWriteSec?: number | null;
  v2LedgerBytes?: number;
  v2MetricsBytes?: number;
  lastWriteAgeSec?: number | null;
  daemonAck?: boolean | null;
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
  slotPoints?: TelemetrySample[];
  seq?: number;
  source?: string;
  bucketStart?: number;
  monotonicSec?: number;
  agentEpoch?: string;
  iface?: string;
  time: number;
  cpu?: number;
  mem?: number;
  disk?: number;
  rx?: number;
  tx?: number;
}

export interface CachedNodeTelemetry {
  directHistory?: { atMs: number; ms: number }[];
  nodeId: string;
  updatedAtMs: number;
  auditUpdatedAtMs?: number | null;
  memberSampledAtMs?: number | null;
  lastError?: string | null;
  lastErrorAtMs?: number | null;
  overview?: Overview | null;
  sharing?: NodeSharingSummary | null;
  storageHealth?: StorageHealth | null;
  probeSummary?: FleetPill | null;
  agentCaps?: AgentCaps | null;
  samples: TelemetrySample[];
}

export interface TelemetryCacheSnapshot {
  generation: number;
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
  apiError?: string | null;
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

// ---------- v3 遥测缝合、三网质量探针、3 秒对比测速与嵌入式批量部署契约 ----------

export type Carrier = 'ct' | 'cu' | 'cm';
export type Tri<T> = Record<Carrier, T>;
export type WindowId = '15m' | '1h' | '6h' | '1d' | '7d';
export type ProbeProto = 'tcping' | 'icmp';
export type ProbeCadenceMode = 'budget20m' | 'highFreq60s';
export type DataSource = 'local' | 'remote' | 'merged' | 'demo';
export type MetricId = 'cpu' | 'mem' | 'disk' | 'rx' | 'tx';
export type GapReason =
  | 'unknown'
  | 'daemonOffline'
  | 'reboot'
  | 'collectionFailed'
  | 'clockJump'
  | 'retention'
  | 'budgetPaused'
  | 'diskGuard'
  | 'corruptRecord'
  | 'dnsError'
  | 'unsupported'
  | 'notInstalled'
  | 'readFailed';

export interface GapSpan {
  from: number;
  to: number;
  reason?: GapReason;
  tracks: string[];
  evidence: 'confirmed' | 'inferred' | 'unavailable';
}

export interface SourceSpan {
  from: number;
  to: number;
  tracks: string[];
  source: DataSource;
  resolutionMs: number;
  coarse: boolean;
  epoch: string;
}

export interface TelemetryQuery {
  nodeId: string;
  window: WindowId;
  plotWidthPx: number;
  mode: 'cacheOnly' | 'sync' | 'reproject';
  requestId: string;
  frameId?: string;
}

export interface StorageStreamRange {
  stream: string;
  oldestMs: number | null;
  newestMs: number | null;
  effectiveCoverageMs: number;
  evictedBeforeMs: number | null;
  reason: string | null;
}

export interface StorageBudget {
  usedBytes: number;
  reservedBytes: number;
  limitBytes: number;
  metering: string;
  resetAtMs: number | null;
}

export interface StorageV3 {
  requestedDays: number;
  usedBytes: number;
  maxBytes: number;
  ledgerBytes: number;
  metricsBytes: number;
  probeBytes: number;
  reservedBytes: number;
  otherBytes: number;
  allocatedBytes: number;
  diskFreeBytes: number;
  diskUsedPct: number | null;
  guard: string;
  ranges: StorageStreamRange[];
  budget: StorageBudget;
  problems: { code: string; severity: string; message: string }[];
}

export interface FrameMeta {
  schemaVersion: number;
  nodeId: string;
  requestId: string;
  frameId: string;
  bindingId: string;
  window: WindowId;
  asOfMs: number;
  startMs: number;
  endMs: number;
  windowMs: number;
  bucketMs: number;
  source: DataSource;
  sources: SourceSpan[];
  gaps: GapSpan[];
  stale: boolean;
  partial: boolean;
  coveragePct: number | null;
  lastSyncAtMs: number | null;
  clockUncertaintyMs: number | null;
  warnings: string[];
  storage: StorageV3 | null;
}

export interface TelemetryPoint {
  t: number;
  v: number;
  vMax?: number;
  vMin?: number;
  peakAtMs?: number;
  n: number;
  coveredMs: number;
  coarse: boolean;
  partial: boolean;
}

export interface TelemetrySeries {
  id: MetricId;
  label: string;
  colorVar: string;
  role?: 'primary' | 'secondary' | string;
  points: TelemetryPoint[];
  drawIndices: number[];
  peakIndices: number[];
  unit: 'pct' | 'Bps' | string;
  current: number | null;
  mean: number | null;
  p95: number | null;
}

export interface TelemetryFrame extends FrameMeta {
  series: TelemetrySeries[];
  summary: {
    avgDown?: number;
    avgUp?: number;
    p95Down?: number;
    p95Up?: number;
  };
}

export type ProbeState =
  | 'ok'
  | 'partial'
  | 'timeout'
  | 'refused'
  | 'unreachable'
  | 'dnsError'
  | 'denied'
  | 'unsupported'
  | 'budgetPaused'
  | 'skipped'
  | 'disabled'
  | 'warming'
  | 'stale'
  | 'parseError'
  | 'localError'
  | 'cancelled';

export interface CarrierSample {
  rttAvg: number | null;
  rttMin: number | null;
  rttP95: number | null;
  rttMax: number | null;
  jitterMs: number | null;
  lossPct: number | null;
  sent: number;
  recv: number;
  timed: number;
  lost: number;
  attempted: number;
  refused: number;
  unreachable: number;
  unknownAttempts: number;
  pairCount: number;
  pairSource?: "carrier_seq" | "time_fallback" | null;
  connectFailPct: number | null;
  state: ProbeState;
  targetVersion: string;
  endpointEpoch: string;
  effectiveProto: ProbeProto;
  family: string;
  intervalMs: number;
  lastAtMs: number | null;
  lastSuccessAtMs: number | null;
  lossPeakPct: number | null;
  lossEvents: number;
  deltaPrevMs: number | null;
  precisionMs: number | null;
  lowN: boolean;
  flags: string[];
}

export interface KernelRatio {
  num: string;
  den: string;
  pct: number | null;
  peakPct: number | null;
  peakAtMs: number | null;
  count: number;
  coveredMs: number;
}

export interface ProbeBucket {
  t: number;
  ct?: CarrierSample;
  cu?: CarrierSample;
  cm?: CarrierSample;
  tcpRetransPct: number | null;
  nicDropPct: number | null;
  rxDropPct: number | null;
  txDropPct: number | null;
  tcpRetransPeakPct: number | null;
  nicDropPeakPct: number | null;
  kernel: {
    tcp: KernelRatio | null;
    rx: KernelRatio | null;
    tx: KernelRatio | null;
    nic: KernelRatio | null;
  };
  parts?: { carrier: Carrier; from: number; to: number; sample: CarrierSample }[];
  partial: boolean;
}

export interface ProbeEvent {
  from: number;
  to: number;
  track: string;
  kind: string;
  pct: number | null;
  num: string;
  den: string;
  count: number;
  severity: 'info' | 'warn' | 'danger' | string;
  breakLine: boolean;
  version: string;
}

export interface CarrierSummary {
  sample: CarrierSample | null;
  score: number | null;
  grade: 'A' | 'B' | 'C' | string | null;
  provisional: boolean;
  reason: string | null;
  coveragePct: number | null;
}

export interface ProbeThresholds {
  lossOnLine: number;
  lossAlarm: number;
  lossBreak: number;
  retransWarn: number;
  retransDanger: number;
}

export interface ProbeHeatSlot {
  t: number;
  rttMs: number | null;
  lossPct: number | null;
  sent: number;
  recv: number;
}

export interface ProbeProtocolFrame {
  gaps: GapSpan[];
  buckets: ProbeBucket[];
  events: ProbeEvent[];
  carriers: Tri<CarrierSummary>;
  drawIndices: Tri<number[]>;
  heatSlots: Tri<ProbeHeatSlot[]>;
}

export interface ProbeFrame extends FrameMeta {
  protocols: Partial<Record<ProbeProto, ProbeProtocolFrame>>;
  heatSlots: Tri<ProbeHeatSlot[]>;
  buckets: ProbeBucket[];
  events: ProbeEvent[];
  scores: Tri<number | null>;
  carriers: Tri<CarrierSummary>;
  drawIndices: Tri<number[]>;
  tcpP95Pct: number | null;
  tcpCurrentPct: number | null;
  thresholds: ProbeThresholds;
}

export interface ProbeTarget {
  host: string;
  proto: ProbeProto;
  port?: number;
  timeoutMs: number;
}

export interface CatalogTarget {
  id: string;
  carrier: Carrier;
  name: string;
  region: string;
  provenance: string;
  verifiedAtMs: number | null;
  target: ProbeTarget;
  fallback: ProbeTarget | null;
}

export type ProbeSlot = { mode: 'inherit' } | { mode: 'off' } | { mode: 'use'; id: string };

export interface ApprovedEndpoint {
  host: string;
  proto: ProbeProto;
  port?: number;
}

export interface ProbePolicy {
  dualProtocol?: boolean;
  comparisonTargets?: Tri<ProbeTarget | null>;
  version: number;
  revision: string;
  enabled: boolean;
  preset: string;
  primary: Carrier | null;
  cadenceMode: ProbeCadenceMode;
  baselineRttMs: number;
  catalog: CatalogTarget[];
  defaults: Tri<string | null>;
  overrides: Record<string, Tri<ProbeSlot>>;
  approvedEndpoints: ApprovedEndpoint[];
  egressInterfaces?: Record<string, string>;
  probeNodeIds?: string[];
}

export interface MonitoringConfig {
  version: number;
  liveWindow: string;
  backgroundEnabled: boolean;
  backgroundNodeIds: string[];
  bindingIds: Record<string, string>;
  activeIntervalSec: number;
  idleIntervalSec: number;
  maxMonitoredNodes: number;
  fleetSparklineEnabled: boolean;
  tcpHandshakeProbe: boolean;
}

export interface Failure {
  code: string;
  error: string;
  retryable: boolean;
  retryAfterMs: number | null;
}

export interface AgentCaps {
  physicalInterfaces?: string[];
  updateAvailable: boolean;
  nodeId: string;
  bindingId: string;
  installationId: string | null;
  status: 'unknown' | 'absent' | 'legacy' | 'ready' | 'degraded' | 'liveOnly' | 'offline' | string;
  agentSchema: number | null;
  historySchema: number | null;
  ledgerFormat: number | null;
  transport: string;
  supervisor: string;
  methods: ProbeProto[];
  features: string[];
  limitations: string[];
  lastHeartbeatAtMs: number | null;
  effectiveIntervalMs: Tri<number | null>;
  nextDueAtMs: Tri<number | null>;
  desiredRevision: string;
  appliedRevision: string | null;
}

export interface TargetSnapshot {
  estimatedMonthlyBytes: number;
  nodeId: string;
  policy: ProbePolicy;
  effective: Tri<ProbeTarget | null>;
  applied: Tri<ProbeTarget | null> | null;
  caps: AgentCaps;
  syncError: string | null;
}

export interface SaveTargetsInput {
  nodeId: string;
  expectedRevision: string;
  clientRequestId: string;
  scope: 'global' | 'node';
  policy: ProbePolicy;
  applyNodeIds: string[];
}

export interface SaveTargetRow {
  nodeId: string;
  state: string;
  operationId: string;
  appliedRevision: string | null;
  nextDueAtMs: Tri<number | null>;
  error: Failure | null;
}

export interface SaveTargetsResult {
  savedRevision: string;
  snapshot: TargetSnapshot;
  rows: SaveTargetRow[];
}

export interface FleetCarrierPill {
  heatSlots?: ProbeHeatSlot[];
  state: ProbeState;
  rttAvg: number | null;
  jitterMs: number | null;
  lossPct: number | null;
  sent: number;
  recv: number;
  lastAtMs: number | null;
  lastSuccessAtMs: number | null;
  score: number | null;
  stale: boolean;
  spark5m: { t: number; v: number | null }[];
}

export interface FleetPill {
  nodeId: string;
  bindingId: string;
  asOfMs: number;
  stale: boolean;
  carriers: Tri<FleetCarrierPill>;
  maxLossPct: number | null;
  worstCarrier: Carrier | null;
  tcpRetransPct: number | null;
  tcpRetransPeakPct: number | null;
  nicDropPct: number | null;
  caps: AgentCaps;
  error: Failure | null;
}

export interface TrialInput {
  nodeId: string;
  bindingId: string;
  expectedRevision: string;
  clientRequestId: string;
  candidates: Tri<ProbeTarget | null>;
}

export interface TrialRow {
  carrier: Carrier;
  candidate: CarrierSample;
  baseline: CarrierSample | null;
  baselineFromMs: number;
  baselineToMs: number;
  baselineCoveragePct: number | null;
  differentTarget: boolean;
  comparable: boolean;
  reason: string | null;
  deltaRttMs: number | null;
  deltaJitterMs: number | null;
  deltaLossPp: number | null;
  completed: number;
  pending: number;
  partial: boolean;
  recommendation: 'candidateBetter' | 'keepCurrent' | 'insufficient' | 'inconclusive' | string;
}

export interface TrialResult {
  error?: string;
  trialId: string;
  nodeId: string;
  clientRequestId: string;
  startedAtMs: number;
  deadlineMs: number;
  rounds: number;
  rows: TrialRow[];
  partial: boolean;
}

export interface DeployPlanRow {
  nodeId: string;
  bindingId: string;
  caps: AgentCaps;
  eligible: boolean;
  action: 'install' | 'upgrade' | 'repair' | 'skip' | 'blocked' | string;
  requiredBytes: number;
  impact: string[];
  error: Failure | null;
}

export interface DeployPlan {
  planId: string;
  planHash: string;
  expiresAtMs: number;
  concurrency: number;
  assetSha256: string;
  rows: DeployPlanRow[];
}

export interface DeployInput {
  planId: string;
  planHash: string;
  clientRequestId: string;
  nodeIds: string[];
  expectedRevision: string;
  telemetryOnly: boolean;
}

export interface DeployRow {
  nodeId: string;
  operationId: string;
  phase: string;
  retryable: boolean;
  previousVersion: number | null;
  runningVersion: number | null;
  startedAtMs: number | null;
  endedAtMs: number | null;
  firstSampleAtMs: number | null;
  error: Failure | null;
  warnings: string[];
}

export interface DeployJob {
  jobId: string;
  revision: number;
  concurrency: number;
  startedAtMs: number;
  endedAtMs: number | null;
  total: number;
  completed: number;
  succeeded: number;
  failed: number;
  cancelled: number;
  rows: DeployRow[];
}

export interface AgentDeployEvent {
  jobId: string;
  revision: number;
  row: DeployRow;
  completed: number;
  total: number;
}
export interface PacketLossBucket {
  sizeBytes: number
  sent: number
  received: number
  lossPct: number
  avgMs: number | null
  p95Ms: number | null
  jitterMs: number | null
  mtuBlocked: boolean
  error: string | null
}

export interface PacketLossLeg {
  target: string
  interface: string | null
  bypassVerified: boolean | null
  buckets: PacketLossBucket[]
  note: string | null
}

export interface NodePacketLossRow {
  nodeId: string
  nodeName: string
  endpoint: string
  outbound: PacketLossLeg | null
  inbound: PacketLossLeg | null
  wireguard: PacketLossLeg | null
  error: string | null
}

export interface FleetPacketLossReport {
  carrier: Carrier
  count: number
  testedAtMs: number
  rows: NodePacketLossRow[]
  bestNodeId: string | null
  diagnostics: string[]
}

export interface ServerTuningItem {
  id: string
  label: string
  status: "ok" | "drifted" | "missing" | "na" | string
  detail: string
}

export interface ServerTuningInspection {
  supported: boolean
  unsupportedReason: string
  role: "front" | "landing" | "standalone" | string
  iface: string
  memTotalMib: number
  memTier: string
  singboxVersion: string
  hasGlobalIpv6: boolean
  ipv6MacLeak: boolean
  networkdVersion: number
  canApplyIpv6PrivacyToken: boolean
  canDisableLinkLocalIpv6: boolean
  items: ServerTuningItem[]
  latestBackupDir: string
}

export interface ServerTuningApplyRequest {
  role?: string | null
  enableIpv6PrivacyToken?: boolean
  disableLinkLocalIpv6?: boolean
}

export interface ServerTuningApplyResult {
  ok: boolean
  backupDir: string
  restoreScript: string
  applied: string[]
  notes: string[]
  inspection: ServerTuningInspection
}
