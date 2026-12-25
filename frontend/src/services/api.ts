import { invoke, isTauri } from "@tauri-apps/api/core"
import { listen } from "@tauri-apps/api/event"
import { getCurrentWindow } from "@tauri-apps/api/window"
import type { AgentDeployEvent, Args, CommandName, PtyEvent, ResultOf } from "../types/ipc"

export interface Transport {
  call<K extends CommandName>(command: K, ...args: Args<K>): Promise<ResultOf<K>>
  onPtyEvent(listener: (event: PtyEvent) => void): Promise<() => void>
  onWindowVisibility(eventName: string, listener: (visible: boolean) => void): Promise<() => void>
  onAgentDeployEvent(eventName: string, listener: (event: AgentDeployEvent) => void): Promise<() => void>
}

const tauriTransport: Transport = {
  call: <K extends CommandName>(command: K, ...args: Args<K>) =>
    invoke<ResultOf<K>>(command, args[0] ?? {}),
  onPtyEvent: listener => listen<PtyEvent>("pty-event", event => listener(event.payload)),
  onWindowVisibility: (eventName, listener) =>
    listen<{ visible?: boolean }>(eventName, event => listener(Boolean(event.payload?.visible))),
  onAgentDeployEvent: (eventName, listener) =>
    listen<AgentDeployEvent>(eventName, event => listener(event.payload)),
}

export function createApi(transport: Transport) {
  const bind = <K extends CommandName>(command: K) =>
    (...args: Args<K>) => transport.call(command, ...args)
  return {
    getAppMeta: bind("get_app_meta"),
    setDemoMode: bind("set_demo_mode"),
    domainGetConstants: bind("domain_get_constants"),
    domainNormalizePool: bind("domain_normalize_pool"),
    domainParseQuickImport: bind("domain_parse_quick_import"),
    domainParseTrafficText: bind("domain_parse_traffic_text"),
    domainDescribeRules: bind("domain_describe_rules"),
    domainBuildShareLinkAndQr: bind("domain_build_share_link_and_qr"),
    domainBuildExportPreview: bind("domain_build_export_preview"),
    domainRenderExportItem: bind("domain_render_export_item"),
    loadConfig: bind("load_config"),
    saveConfig: bind("save_config"),
    saveMemberQuota: bind("save_member_quota"),
    saveMemberPolicy: bind("save_member_policy"),
    promotePrimaryNode: bind("promote_primary_node"),
    unbindPrimaryNode: bind("unbind_primary_node"),
    fetchAudit: bind("fetch_audit"),
    mihomoSetMode: bind("mihomo_set_mode"),
    fetchSubscriptionSnapshot: bind("fetch_subscription_snapshot"),
    fetchOverview: bind("fetch_overview"),
    setMonitoringConfig: bind("set_monitoring_config"),
    runBidirectionalRouteTrace: bind("run_bidirectional_route_trace"),
    runFleetPacketLossTest: bind("run_fleet_packet_loss_test"),
    inspectWireguardMesh: bind("inspect_wireguard_mesh"),
    inspectRelayHealth: bind("inspect_relay_health"),
    getHealthEvents: bind("get_health_events"),
    clearHealthEvents: bind("clear_health_events"),
    getLocalLinkLatency: bind("get_local_link_latency"),
    pruneRemoteHistory: bind("prune_remote_history"),
    syncNodeCycleTraffic: bind("sync_node_cycle_traffic"),
    loadTelemetryCache: bind("load_telemetry_cache"),
    clearTelemetryCache: bind("clear_telemetry_cache"),
    scanAllNodesOverview: bind("scan_all_nodes_overview"),
    fetchNodeHistory: bind("fetch_node_history"),
    fetchStitchedHistory: bind("fetch_stitched_history"),
    fetchProbeHistory: bind("fetch_probe_history"),
    fetchFleetProbeSummary: bind("fetch_fleet_probe_summary"),
    getProbeTargets: bind("get_probe_targets"),
    saveProbeTargets: bind("save_probe_targets"),
    runProbeNow: bind("run_probe_now"),
    runProbeTrialFleet: bind("run_probe_trial_fleet"),
    cancelProbeTrial: bind("cancel_probe_trial"),
    planAgentDeploy: bind("plan_agent_deploy"),
    deployAgentsV3: bind("deploy_agents_v3"),
    getAgentDeployJob: bind("get_agent_deploy_job"),
    cancelAgentDeploy: bind("cancel_agent_deploy"),
    retryAgentDeploy: bind("retry_agent_deploy"),
    setTelemetrySubscription: bind("set_telemetry_subscription"),
    runIpcheck: bind("run_ipcheck"),
    fetchNatExits: bind("fetch_nat_exits"),
    switchNatExit: bind("switch_nat_exit"),
    testNatExitLatency: bind("test_nat_exit_latency"),
    fetchSingboxConfig: bind("fetch_singbox_config"),
    mutateInbound: bind("mutate_inbound"),
    serviceAction: bind("service_action"),
    toggleAntichina: bind("toggle_antichina"),
    inspectServerTuning: bind("inspect_server_tuning"),
    applyServerTuning: bind("apply_server_tuning"),
    scanAllNodesUsers: bind("scan_all_nodes_users"),
    mutateUser: bind("mutate_user"),
    configureAudit: bind("configure_audit"),
    manageLedger: bind("manage_ledger"),
    killAuditConnection: bind("kill_audit_connection"),
    killMemberConnections: bind("kill_member_connections"),
    probeTcpHop: bind("probe_tcp_hop"),
    fetchMihomoStatus: bind("fetch_mihomo_status"),
    mihomoSwitchProxy: bind("mihomo_switch_proxy"),
    mihomoTestDelay: bind("mihomo_test_delay"),
    mihomoTestGroupDelay: bind("mihomo_test_group_delay"),
    mihomoCloseConnection: bind("mihomo_close_connection"),
    mihomoRunProbes: bind("mihomo_run_probes"),
    fetchLogs: bind("fetch_logs"),
    openIsolatedBrowser: bind("open_isolated_browser"),
    clearIsolatedSession: bind("clear_isolated_session"),
    tcpPingNode: bind("tcp_ping_node"),
    probeSshQuickFill: bind("probe_ssh_quick_fill"),
    launchSshKeyWizard: bind("launch_ssh_key_wizard"),
    saveExportFile: bind("save_export_file"),
    saveExportPresets: bind("save_export_presets"),
    saveExportBatch: bind("save_export_batch"),
    openExportsDir: bind("open_exports_dir"),
    preflightMachine: bind("preflight_machine"),
    verifyDomainDns: bind("verify_domain_dns"),
    installSingboxOfficial: bind("install_singbox_official"),
    startRemotePanel: bind("start_remote_panel"),
    pollRemotePanel: bind("poll_remote_panel"),
    stopRemotePanel: bind("stop_remote_panel"),
    saveExportAs: bind("save_export_as"),
    ptySpawn: bind("pty_spawn"),
    ptyWrite: bind("pty_write"),
    ptyResize: bind("pty_resize"),
    ptyKill: bind("pty_kill"),
    onPtyEvent: (listener: (event: PtyEvent) => void) => transport.onPtyEvent(listener),
    onWindowVisibility: (eventName: string, listener: (visible: boolean) => void) =>
      transport.onWindowVisibility(eventName, listener),
    onAgentDeployEvent: (eventName: string, listener: (event: AgentDeployEvent) => void) =>
      transport.onAgentDeployEvent(eventName, listener),
  }
}

export const isDesktop = isTauri()
export const api = createApi(tauriTransport)

// Native window operations are independent of the business transport.
export const windowControls = {
  minimize: () => getCurrentWindow().minimize(),
  toggleMaximize: () => getCurrentWindow().toggleMaximize(),
  close: () => getCurrentWindow().close(),
  startDragging: () => getCurrentWindow().startDragging(),
  isMaximized: () => getCurrentWindow().isMaximized(),
  setTitle: (title: string) => getCurrentWindow().setTitle(title),
  hide: () => getCurrentWindow().hide(),
  show: () => getCurrentWindow().show(),
  unminimize: () => getCurrentWindow().unminimize(),
  setFocus: () => getCurrentWindow().setFocus(),
}
