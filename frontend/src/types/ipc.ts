import type * as M from "./models"

export type * from "./models"

export interface AppMeta {
  version: string
  demoMode: boolean
  demoLocked: boolean
  dataDir: string
  platform: string
}

export interface DomainConstants {
  mainVpsNodeId: string
  protocols: M.ProtocolSpec[]
  antiLocationDomains: string[]
  aiRuleProviders: [string, string][]
  mrsMirrors: [string, string, string][]
  terminalSnippets: [string, string, string][]
  exportTemplates: M.ScenarioTemplate[]
  defaultConfig: M.AppConfig
  defaultExportOptions: M.ExportOptions
  auditRecentTtlMs: number
  auditRecentLimit: number
  natMinPollMs: number
  ptyScrollbackLines: number
  ptyFrameBytes: number
  mihomoDelayMs: number
  mihomoDelayUrl: string
  telemetryGapBreakMs: number
  remoteHistoryAllowedDays: number[]
  remoteHistoryAllowedHours: number[]
  remoteLedgerSchemaVersion: number
  memberSharingSubnetThreshold: number
  memberSharingCarrierPrefixV4: number
  memberSharingSustainMinSecs: number
  windowVisibilityEvent: string
  remoteTelemetrySchemaVersion: number
  remoteV3MaxBytes: number
  probeMonthlyBudgetBytes: number
  probeDefaultBaselineRttMs: number
  probeDeployMaxConcurrency: number
  probeTrialDeadlineMs: number
  telemetryWindows: M.WindowId[]
  agentDeployEvent: string
  probeTrialEvent: string
  telemetryReadyEvent: string
}

export interface NodePool {
  relayGroups: M.RelayGroup[]
  nodes: (M.ManagedNode & { expiry: M.ExpiryMeta; monthlyCost: number; flag: string })[]
  cost: M.CostSummary
}

export interface RuleDescription { title: string; detail: string; tone: string }
export type ShareInput = Pick<M.NodeLinkInput, "proto" | "host" | "port"> & Partial<M.NodeLinkInput>
export interface ShareLink { link: string; qr: M.QrMatrix }
export type ExportNodeInput = Pick<M.ExportNodeCtx, "proto" | "host" | "port"> & Partial<M.ExportNodeCtx>
export type ExportInput = Pick<M.ExportOptions, "format"> & Partial<M.ExportOptions>
export interface ExportBatchItem { filename: string; nodes: M.ExportNodeCtx[]; options: M.ExportOptions }
export interface ExportPreview {
  content: string
  sizeBytes: number
  validation: M.ExportValidation
  lint: M.ExportValidation | null
}

export type MihomoMode = "rule" | "global" | "direct"
export type MemberAction = "add" | "edit" | "pause" | "resume" | "delete"
export type ServiceAction = "restart" | "reload" | "check" | "ports"
export type LedgerAction =
  | "install"
  | "disable"
  | "restart"
  | "reset_user"
  | "reset_member_month"
  | "prune_metrics"
  | "prune_probes"
  | "clear_ip_history"
  | "purge_history"
  | "set_policy"
export interface Subscription { snapshot: M.TrafficSnapshot; usedProxy: boolean }
export interface HopLatency {
  ok: boolean
  host: string
  port: number
  samplesMs: (number | null)[]
  avgMs: number | null
  lossPct: number
  error: string
}

export interface CycleTrafficSyncInput {
  nodeId: string
  resetDay: number
  tzOffsetMin?: number | null
  rxBytes?: number | null
  txBytes?: number | null
}

export interface CycleTrafficSyncResult {
  ok: boolean
  applied: boolean
  cycleStart: string
  resetDay: number
  rxBytes: number
  txBytes: number
  calibratedAt?: number | null
  message: string
}

interface Command<Args, Result> { args: Args; result: Result }

/** Wire names match the registered Tauri commands. Arguments use camelCase. */
export interface IpcCommands {
  get_app_meta: Command<void, AppMeta>
  set_demo_mode: Command<{ enabled: boolean }, AppMeta>
  domain_get_constants: Command<void, DomainConstants>
  domain_normalize_pool: Command<{ config: M.AppConfig }, NodePool>
  domain_parse_quick_import: Command<{ text: string }, M.QuickImportParsed>
  domain_parse_traffic_text: Command<{ text: string }, M.TrafficSnapshot | null>
  domain_describe_rules: Command<{ rules: M.SingboxRule[] }, RuleDescription[]>
  domain_build_share_link_and_qr: Command<{ input: ShareInput }, ShareLink>
  domain_build_export_preview: Command<{ nodes: ExportNodeInput[]; options: ExportInput }, ExportPreview>
  domain_render_export_item: Command<{ item: ExportBatchItem }, string>
  load_config: Command<void, M.AppConfig>
  save_config: Command<{ config: M.AppConfig }, M.AppConfig>
  save_member_quota: Command<{ nodeId: string; member: string; quotaGb?: number | null; unlimited: boolean }, M.AppConfig>
  save_member_policy: Command<{ nodeId: string; member: string; trustMultiExit: boolean; trustedCidrs: M.TrustedCidrEntry[] }, M.AppConfig>
  promote_primary_node: Command<{ nodeId: string }, M.AppConfig>
  unbind_primary_node: Command<void, M.AppConfig>
  fetch_audit: Command<{ nodeId: string }, M.AuditSnapshot>
  mihomo_set_mode: Command<{ mode: MihomoMode }, M.OperationResult>
  fetch_subscription_snapshot: Command<{ subUrl: string; useProxy: boolean }, Subscription>
  fetch_overview: Command<{ nodeId: string; light?: boolean; force?: boolean }, M.Overview>
  set_monitoring_config: Command<{ monitoring: M.MonitoringConfig }, M.AppConfig>
  run_bidirectional_route_trace: Command<{ nodeId: string; carrier: M.Carrier; skipLocalOutbound?: boolean }, M.BidirectionalRouteTrace>
  run_fleet_packet_loss_test: Command<{ carrier: M.Carrier; count: number }, M.FleetPacketLossReport>
  inspect_wireguard_mesh: Command<{ testNodeId?: string }, M.MeshNode[]>
  inspect_relay_health: Command<{ nodeId: string; landingId: string }, M.RelayHealth>
  get_health_events: Command<void, M.HealthEvent[]>
  clear_health_events: Command<void, void>
  get_local_link_latency: Command<{ nodeId: string; includeTcp?: boolean; forceRefresh?: boolean }, M.LocalLinkLatency>
  prune_remote_history: Command<{ nodeId: string; scope: "metrics" | "probes" | "all" }, M.PruneRemoteResult>
  sync_node_cycle_traffic: Command<{ request: CycleTrafficSyncInput }, CycleTrafficSyncResult>
  load_telemetry_cache: Command<void, M.TelemetryCacheSnapshot>
  clear_telemetry_cache: Command<{ nodeId?: string | null }, M.TelemetryCacheSnapshot>
  scan_all_nodes_overview: Command<void, M.NodeOverviewScanResult[]>
  fetch_node_history: Command<{ nodeId: string; hours: number }, M.NodeHistoryResult>
  fetch_stitched_history: Command<{ query: M.TelemetryQuery }, M.TelemetryFrame>
  fetch_probe_history: Command<{ query: M.TelemetryQuery }, M.ProbeFrame>
  fetch_fleet_probe_summary: Command<{ nodeIds: string[]; mode: "cacheOnly" | "sync" }, M.FleetPill[]>
  get_probe_targets: Command<{ nodeId: string; refresh: boolean }, M.TargetSnapshot>
  save_probe_targets: Command<{ request: M.SaveTargetsInput }, M.SaveTargetsResult>
  run_probe_now: Command<{ request: M.TrialInput }, M.TrialResult>
  run_probe_trial_fleet: Command<{ request: M.TrialInput }, M.TrialResult[]>
  cancel_probe_trial: Command<{ clientRequestId: string }, { accepted: boolean }>
  plan_agent_deploy: Command<{ nodeIds: string[]; telemetryOnly: boolean }, M.DeployPlan>
  deploy_agents_v3: Command<{ request: M.DeployInput }, M.DeployJob>
  get_agent_deploy_job: Command<{ jobId: string }, M.DeployJob>
  cancel_agent_deploy: Command<{ jobId: string }, M.DeployJob>
  retry_agent_deploy: Command<{ jobId: string; nodeIds: string[]; clientRequestId: string }, M.DeployJob>
  set_telemetry_subscription: Command<{ nodeId: string | null; page: "detail" | "probe" | "fleet" | "mesh" | "other"; generation: number }, { generation: number }>
  run_ipcheck: Command<{ nodeId: string }, M.IpCheckResult>
  fetch_nat_exits: Command<{ nodeId: string }, M.NatExits>
  switch_nat_exit: Command<{ nodeId: string; code: string }, M.NatExits>
  test_nat_exit_latency: Command<{ nodeId: string }, M.NatLatencyResult>
  fetch_singbox_config: Command<{ nodeId: string; includeRaw?: boolean }, M.SingboxConfig>
  mutate_inbound: Command<{ nodeId: string; request: M.InboundMutateInput }, M.OperationResult>
  service_action: Command<{ nodeId: string; action: ServiceAction }, M.OperationResult>
  toggle_antichina: Command<{ nodeId: string; enable: boolean }, M.OperationResult & { antichina: boolean }>
  inspect_server_tuning: Command<{ nodeId: string; role?: string | null }, M.ServerTuningInspection>
  apply_server_tuning: Command<{ nodeId: string; request: M.ServerTuningApplyRequest }, M.ServerTuningApplyResult>
  scan_all_nodes_users: Command<void, M.NodeUsersResult[]>
  mutate_user: Command<{ nodeId: string; op: MemberAction; name: string; uuid?: string | null; flow?: string | null; newName?: string | null }, M.OperationResult>
  configure_audit: Command<{ nodeId: string; enable: boolean }, M.OperationResult>
  manage_ledger: Command<{ nodeId: string; action: LedgerAction; username?: string | null; scope?: string | null; retentionDays?: number | null }, M.OperationResult>
  kill_audit_connection: Command<{ nodeId: string; connId: string }, M.OperationResult>
  kill_member_connections: Command<{ nodeId: string; member: string; connIds?: string[] | null }, M.MemberDisconnectResult>
  probe_tcp_hop: Command<{ fromNodeId: string; toNodeId: string }, HopLatency>
  fetch_mihomo_status: Command<void, M.MihomoStatus>
  mihomo_switch_proxy: Command<{ group: string; node: string }, M.OperationResult>
  mihomo_test_delay: Command<{ node: string; testUrl?: string | null; timeoutMs?: number | null }, M.MihomoDelayResult>
  mihomo_test_group_delay: Command<{ group: string; testUrl?: string | null; timeoutMs?: number | null }, M.MihomoGroupDelayResult>
  mihomo_close_connection: Command<{ connId: string }, M.OperationResult>
  mihomo_run_probes: Command<void, { ok: boolean; results: M.ConnectivityProbe[] }>
  fetch_logs: Command<{ nodeId: string; lines: number }, M.LogsResult>
  open_isolated_browser: Command<{ profileId: string; url: string }, M.BrowserLaunchResult>
  clear_isolated_session: Command<{ profileId: string }, M.OperationResult>
  tcp_ping_node: Command<{ host: string; port: number }, M.TcpPingResult>
  probe_ssh_quick_fill: Command<{ target: M.SshTarget }, M.SshQuickFillResult>
  launch_ssh_key_wizard: Command<{ target: M.SshTarget }, M.SshWizardResult>
  save_export_presets: Command<{ presets: M.ExportPresetConfig[] }, M.AppConfig>
  save_export_batch: Command<{ items: ExportBatchItem[] }, { filename: string; path?: string; error?: string }[]>
  save_export_file: Command<{ filename: string; content: string }, string>
  open_exports_dir: Command<void, void>
  preflight_machine: Command<{ nodeId: string }, M.PreflightReport>
  verify_domain_dns: Command<{ domain: string; expectedIp: string; requireGrayCloud: boolean; checkPorts: number[] }, M.DnsVerifyReport>
  install_singbox_official: Command<{ nodeId: string; request: M.InstallSingboxRequest }, M.InstallReport>
  start_remote_panel: Command<{ nodeId: string }, M.TunnelInfo>
  poll_remote_panel: Command<{ nodeId: string; includeRules: boolean }, M.RemotePanelSnapshot>
  stop_remote_panel: Command<{ nodeId: string }, void>
  save_export_as: Command<{ filename: string; content: string }, string | null>
  pty_spawn: Command<{ nodeId: string; cols: number; rows: number }, M.PtySessionInfo>
  pty_write: Command<{ sessionId: string; data: string }, void>
  pty_resize: Command<{ sessionId: string; cols: number; rows: number }, void>
  pty_kill: Command<{ sessionId: string }, void>
}

export type CommandName = keyof IpcCommands
export type Args<K extends CommandName> = IpcCommands[K]["args"] extends void
  ? []
  : [args: IpcCommands[K]["args"]]
export type ResultOf<K extends CommandName> = IpcCommands[K]["result"]
