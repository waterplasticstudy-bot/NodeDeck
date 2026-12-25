import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react"
import {
  Activity,
  ArrowRight,
  ArrowUpRight,
  Cable,
  Check,
  Cpu,
  Database,
  Gauge,
  Globe2,
  HardDrive,
  LayoutGrid,
  MemoryStick,
  Network,
  Radar,
  RefreshCw,
  Rocket,
  Router,
  Server,
  ShieldCheck,
  Signal,
  SlidersHorizontal,
  Users,
  Waypoints,
  WandSparkles,
  Zap,
} from "lucide-react"
import {
  GlassButton,
  GlassCard,
  GlassEmptyState,
  GlassNoticeBanner,
  GlassPill,
  GlassProbeChart,
  GlassRingCard,
  GlassSegmented,
  GlassTelemetryChart,
  GlassTriCarrierPill,
  gapReasonLabel,
  type Tone,
} from "../components/glass"
import { ProbePanel } from "../components/ProbePanel"
import { WireGuardPanel } from "../components/WireGuardPanel"
import { RelayHealthPanel } from "../components/RelayHealthPanel"
import { LinkPill } from "../components/MonitorStatus"
import { MemberList, MemberSummary } from "../components/members"
import { AgentDeployModal, FloatingDeployPill, GlassProbeTargetDrawer } from "../components/ProbeOverlays"
import { uiConfig } from "../config/uiConfig"
import { useAction, useApp, useOverview, useResource } from "../context/AppContext"
import { useNodeFrame, useProbeSummary } from "../context/nodeFrameStore"
import { isFreshAt, latestProbeSummary } from "../context/viewCache"
import { api } from "../services/api"
import type {
  Carrier,
  DeployJob,
  IpCheckResult,
  JsonValue,
  ManagedNode,
  NatExits,
  NatLatencyResult,
  Overview,
  WindowId,
} from "../types/ipc"
import {
  errorMessage,
  formatBytes,
  formatRate,
  formatRelativeAge,
  formatRtt,
  formatTime,
  metrics,
  rttTone,
} from "../utils/format"
import { useMemberAudit } from "../hooks/useMemberAudit"
import { isProbeNode } from "../utils/probePresentation"
import { totalTraffic } from "../utils/overviewTraffic"
import { FleetOverview } from "../components/FleetOverview"
import "./overview.css"

type OverviewMode = "detail" | "probe" | "fleet" | "mesh"

const WINDOW_LABELS: Record<WindowId, string> = {
  "15m": "实时",
  "1h": "1小时",
  "6h": "6小时",
  "1d": "1天",
  "7d": "7天",
}

function record(value: JsonValue | undefined): Record<string, JsonValue> {
  return value && typeof value === "object" && !Array.isArray(value) ? value : {}
}
const numeric = (value: JsonValue | undefined) => (typeof value === "number" ? value : undefined)
const label = (value: JsonValue | undefined) =>
  typeof value === "string" || typeof value === "number" ? String(value) : "—"
const percentText = (value: number) => Number(value.toFixed(1)) + "%"
const enabledText = (value: JsonValue | undefined) => (value == null ? "未知" : value ? "已开启" : "未开启")


function health(value?: number, traffic = false): { status: string; tone: Tone } {
  if (value == null) return { status: "暂无数据", tone: "neutral" }
  if (value > 100 && traffic) return { status: "已超额", tone: "warn" }
  if (value >= 100) return { status: "已达上限", tone: "danger" }
  const threshold = traffic ? uiConfig.thresholds.trafficWarnPct : uiConfig.thresholds.resourceWarnPct
  if (value >= threshold) return { status: traffic ? "接近配额" : "偏高", tone: "warn" }
  return { status: "正常", tone: "good" }
}

function ringColor(tone: Tone) {
  if (tone === "danger") return "var(--danger)"
  if (tone === "warn") return "var(--warn)"
  return "var(--accent)"
}

function Indicators({ data, node, exits }: { data: Overview; node: ManagedNode; exits?: NatExits }) {
  const { cpu, mem, memTotal, memUsed, disk } = metrics(data)
  const traffic = totalTraffic(data, node, exits)
  const load = data.cpu?.load?.join(" · ") || data.system?.loadAvg || data.load
  const cpuHealth = health(cpu)
  const memHealth = health(mem)
  const diskHealth = health(disk)
  const trafficHealth = health(traffic.percent, true)
  return (
    <div className="overview-rings">
      <GlassRingCard
        title="CPU 占用"
        percent={cpu}
        color={ringColor(cpuHealth.tone)}
        icon={Cpu}
        {...cpuHealth}
        caption={load ? "负载 " + load : data.os || data.system?.os || "处理器"}
      />
      <GlassRingCard
        title="内存占用"
        percent={mem}
        color={ringColor(memHealth.tone)}
        icon={MemoryStick}
        {...memHealth}
        caption={formatBytes(memUsed) + " / " + formatBytes(memTotal)}
      />
      <GlassRingCard
        title="磁盘占用"
        percent={disk}
        color={ringColor(diskHealth.tone)}
        icon={HardDrive}
        {...diskHealth}
        caption={
          data.disk
            ? formatBytes(data.disk.used) + " / " + formatBytes(data.disk.total)
            : data.system?.os.split(" (")[0] || "文件系统"
        }
      />
      <GlassRingCard
        title={traffic.title}
        percent={traffic.percent}
        caption={traffic.detailHint ? `${traffic.caption} · ${traffic.detailHint}` : traffic.caption}
        color={ringColor(trafficHealth.tone)}
        icon={Gauge}
        {...trafficHealth}
      />
    </div>
  )
}

function MembersPreview({ node }: { node: ManagedNode }) {
  const { openAudit } = useApp()
  const audit = useMemberAudit(node.host ? node.id : "", false, true)
  const { members, summary, history } = audit

  return (
    <GlassCard className="stack">
      <div className="toolbar between">
        <div className="row member-summary">
          <h2 className="row"><Users size={18} />成员在线</h2>
          {audit.data && <MemberSummary summary={summary}
            onAlert={(m) => openAudit({ inspect: m.name, tab: "ips" })} />}
          <span className="member-sub">{audit.status}</span>
        </div>
        <GlassButton variant="ghost" onClick={() => openAudit({ section: "members" })}>
          流量审计 <ArrowUpRight size={15} />
        </GlassButton>
      </div>
      {node.topologyRole === "landing" && (
        <p className="muted overview-hint">
          当前为落地节点：经已纳管前置中转进入的出口已自动排除，核查终端共用建议查看入口节点。
        </p>
      )}
      {audit.error && <GlassNoticeBanner message={audit.error} onRetry={audit.reload} />}
      {members.length > 0 ? (
        <MemberList key={node.id} members={members} mode="compact" history={history.members}
          onSelect={(m) => openAudit({ inspect: m.name, tab: m.risk.isRedAnchor ? "ips" : "overview" })} />
      ) : (
        !audit.error && (
          <GlassEmptyState title={audit.loading ? "正在读取成员" : audit.data?.enabled === false
            ? "连接审计未开启" : "暂无成员活动"} icon={Users} />
        )
      )}
    </GlassCard>
  )
}


function Exits({ node, resource }: { node: ManagedNode; resource: ReturnType<typeof useResource<NatExits>> }) {
  const { data, error, loading, reload, setData } = resource
  const [tests, setTests] = useState<NatLatencyResult>()
  const { run, busy } = useAction()
  async function testAll() {
    const result = await api.testNatExitLatency({ nodeId: node.id })
    setTests(result)
    return result
  }
  return (
    <GlassCard className="stack">
      <div className="toolbar between">
        <h2 className="row">
          <Waypoints size={18} />
          NAT 多出口
        </h2>
        <GlassButton
          variant="pill"
          disabled={!data?.exits.length || !!busy}
          loading={busy === "test"}
          onClick={() => void run("test", testAll, "全出口测速完成")}
        >
          <Zap size={15} />
          全出口测速
        </GlassButton>
      </div>
      {error && <GlassNoticeBanner message={error} onRetry={reload} />}
      {data?.plan && (
        <p className="muted">{[data.plan, data.cycle, data.remainText].filter(Boolean).join(" · ")}</p>
      )}
      <div className="exit-grid">
        {data?.exits.map((exit) => {
          const selected =
            exit.code === (data.currentExitCode ?? data.current) || exit.active || exit.label === data.currentExit
          const test = tests?.items.find((item) => item.code === exit.code)
          const ms = test ? test.ms : exit.latencyMs
          return (
            <GlassButton
              key={exit.code}
              className="exit-choice"
              aria-pressed={!!selected}
              disabled={!!selected || !!busy || loading}
              loading={busy === exit.code}
              onClick={() => {
                void run(
                  exit.code,
                  async () => {
                    const result = await api.switchNatExit({ nodeId: node.id, code: exit.code })
                    if (result.ok === false) throw new Error("出口未切换，请刷新后重试")
                    setData(result)
                  },
                  "出口已切换",
                )
              }}
            >
              {selected ? <Check size={15} /> : <Router size={15} />}
              <span className="truncate" title={exit.label}>
                {exit.label}
              </span>
              <GlassPill tone={test && !test.reachable ? "danger" : rttTone(ms)}>
                {test && !test.reachable ? "超时" : formatRtt(ms)}
              </GlassPill>
            </GlassButton>
          )
        })}
      </div>
      {!error && !data?.exits.length && (
        <p className="muted">{loading ? "正在发现可用出口…" : "当前节点未返回可切换出口"}</p>
      )}
    </GlassCard>
  )
}

function Fact({ name, children }: { name: string; children: ReactNode }) {
  return (
    <div className="fact">
      <dt>{name}</dt>
      <dd>{children}</dd>
    </div>
  )
}

function Telemetry({ data }: { data: Overview }) {
  const { network } = data
  const wg = record(data.wgTunnel ?? network.wireguard)
  const peer = record(Array.isArray(wg.peers) ? wg.peers[0] : undefined)
  const sec = record(data.security)
  const handshake = numeric(wg.handshakeAgeSec ?? peer.latestHandshakeSec)
  const retransmit = numeric(record(network.tcpRetrans).deltaPct)
  const rules = Array.isArray(sec.ufwRules) ? sec.ufwRules.filter((item) => typeof item === "string") : []
  return (
    <div className="overview-pair">
      <GlassCard className="stack">
        <h2 className="row">
          <Network size={18} />
          网络与隧道<GlassPill>{network.iface || "网卡"}</GlassPill>
        </h2>
        <dl className="facts">
          <Fact name="接收 / 发送">
            {formatBytes(network.rxBytes)} / {formatBytes(network.txBytes)}
          </Fact>
          <Fact name="TCP 已建立">{network.tcpStates?.ESTABLISHED ?? network.tcpStates?.established ?? "—"}</Fact>
          <Fact name="丢包 / 重传">
            {network.rxDropPct == null ? "—" : percentText(network.rxDropPct)} /{" "}
            {retransmit == null ? "—" : percentText(retransmit)}
          </Fact>
        </dl>
        <h3 className="row">
          <Cable size={17} />
          WireGuard{" "}
          <GlassPill tone={wg.interface ? "accent" : "neutral"}>
            {wg.interface ? label(wg.interface) : "无隧道数据"}
          </GlassPill>
        </h3>
        {wg.interface && (
          <dl className="facts">
            <Fact name="对端">{label(wg.endpoint || peer.endpoint)}</Fact>
            <Fact name="上次握手">{handshake == null ? "—" : handshake + " 秒前"}</Fact>
            <Fact name="接收 / 发送">
              {formatBytes(numeric(wg.rxBytes ?? peer.rxBytes))} /{" "}
              {formatBytes(numeric(wg.txBytes ?? peer.txBytes))}
            </Fact>
            {wg.rxBps != null && (
              <Fact name="下行 / 上行">
                {formatRate(numeric(wg.rxBps))} / {formatRate(numeric(wg.txBps))}
              </Fact>
            )}
          </dl>
        )}
      </GlassCard>
      <GlassCard className="stack">
        <h2 className="row">
          <ShieldCheck size={18} />
          安全与防火墙
        </h2>
        <dl className="facts">
          <Fact name="防火墙 UFW">{enabledText(sec.ufwActive)}</Fact>
          <Fact name="防入侵 Fail2ban">{enabledText(sec.fail2banActive)}</Fact>
          <Fact name="当前封禁">{label(sec.fail2banCurrent ?? sec.bannedCount)}</Fact>
          <Fact name="24 小时 SSH 失败">{label(sec.failedSsh24h)}</Fact>
          <Fact name="SSH 密码登录">
            {sec.sshPasswordAuth === "no"
              ? "已禁用"
              : sec.sshPasswordAuth === "yes"
                ? "已允许"
                : label(sec.sshPasswordAuth)}
          </Fact>
        </dl>
        <h3 className="row">
          <Signal size={16} />
          防火墙规则
        </h3>
        <div className="toolbar firewall-rules">
          {rules.length ? (
            rules.map((rule, i) => <GlassPill key={i}>{rule}</GlassPill>)
          ) : (
            <p className="muted">未采集到规则</p>
          )}
        </div>
      </GlassCard>
    </div>
  )
}

function WaitingChart({ automatic }: { automatic: boolean }) {
  return (
    <GlassCard className="waiting-chart">
      <span role="status">{automatic ? "本机缓存已清空 · 等待下一采集周期（≤10 秒）" : "本机缓存已清空 · 等待手动刷新"}</span>
    </GlassCard>
  )
}

function IpReport({ result }: { result: IpCheckResult }) {
  const fields = [
    ["托管网络", result.hosting],
    ["代理网络", result.proxy],
    ["移动网络", result.mobile],
  ] as const
  return (
    <GlassCard className="stack">
      <div className="toolbar between">
        <h2 className="row">
          <Globe2 size={18} />
          出口 IP 体检
        </h2>
        <code>{result.ip}</code>
      </div>
      <div className="toolbar between">
        <span>
          {[result.country, result.region, result.city, result.org || result.isp, result.timezone]
            .filter(Boolean)
            .join(" · ")}
        </span>
        <div className="toolbar">
          {fields.map(([name, value]) => (
            <GlassPill key={name} tone={value ? "accent" : "neutral"}>
              {name} · {value == null ? "未知" : value ? "是" : "否"}
            </GlassPill>
          ))}
        </div>
      </div>
    </GlassCard>
  )
}

export default function OverviewView() {
  const {
    config,
    node,
    nodes,
    frameStore,
    overviewMode: mode,
    setOverviewMode: setMode,
    automatic,
    windowVisible,
    monitoredIds,
    activeInterval,
    reloadTelemetryCache,
    reloadConfig,
    toast,
    navigate,
    openAudit,
    constants,
    openEditor,
  } = useApp()
  const probeEnabled = Boolean(node && isProbeNode(config.probePolicy, node.id))
  const probeNodes = nodes.filter((item) => isProbeNode(config.probePolicy, item.id))
  const { data, error, loading, reload } = useOverview()
  const frame = useNodeFrame(frameStore, node?.id)
  const { telemetryTick } = frame
  const [clock, setClock] = useState(Date.now)
  useEffect(() => {
    if (!automatic || mode === "fleet" || mode === "mesh") return
    const timer = window.setInterval(() => setClock(Date.now()), activeInterval * 1000)
    return () => window.clearInterval(timer)
  }, [automatic, activeInterval, mode])
  const staleAgeSec = Math.max(0, Math.floor((clock - (frame.cached?.updatedAtMs || clock)) / 1000))
  const interrupted = automatic && staleAgeSec > activeInterval * uiConfig.monitoring.interruptedPeriods
  const staleBadge = automatic && staleAgeSec > activeInterval * uiConfig.monitoring.stalePeriods && (
    <GlassPill tone="warn" role="status">
      {interrupted ? "同步中断 · 重试中" : "数据滞后 " + staleAgeSec + " 秒"}
    </GlassPill>
  )
  const { busy, run } = useAction()
  const [windowId, setWindowId] = useState<WindowId>("15m")
  const [ip, setIp] = useState<{ nodeId: string; result: IpCheckResult }>()
  const stitchedFrame = frame.telemetry[windowId]?.frame
  const probeFrame = probeEnabled ? frame.probe[windowId]?.frame : undefined
  const syncingHistory = frame.syncing?.includes("telemetry" + windowId)
  const syncingProbe = frame.syncing?.includes("probe" + windowId)
  const [probeFocus, setProbeFocus] = useState<Carrier | null>(null)

  const [targetDrawerOpen, setTargetDrawerOpen] = useState(false)
  const [deployOpen, setDeployOpen] = useState(false)
  const [deployMinimized, setDeployMinimized] = useState(false)
  const [deployInitialIds, setDeployInitialIds] = useState<string[] | undefined>(undefined)
  const [deployJob, setDeployJob] = useState<DeployJob | null>(null)

  const plotWidthRef = useRef<number>(480)
  const probePlotWidthRef = useRef<number>(720)
  const probeFollowupTimersRef = useRef<number[]>([])

  const showExits = node?.nodeRole === "nat" && node.exitAdapter?.adapterType !== "none"
  const exits = useResource(() => api.fetchNatExits({ nodeId: node!.id }), [node?.id], {
    enabled: showExits && mode === "detail",
    minIntervalMs: constants.natMinPollMs,
  })

  const container = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const element = container.current
    if (!element) return
    const observer = new ResizeObserver(([entry]) => {
      if (!entry) return
      element.toggleAttribute("data-four", entry.contentRect.width >= uiConfig.breakpoints.kpiRowMinPx)
      element.toggleAttribute("data-pair", entry.contentRect.width >= uiConfig.breakpoints.chartRowMinPx)
    })
    observer.observe(element)
    return () => observer.disconnect()
  }, [])

  useEffect(() => {
    setIp(undefined)
    setProbeFocus(null)
    setTargetDrawerOpen(false)
    probeFollowupTimersRef.current.forEach((id) => window.clearTimeout(id))
  }, [node?.id, probeEnabled])

  const probeBinding = node && config.monitoring?.bindingIds?.[node.id]
  const probeRevision = config.probePolicy.revision
  const probesRunning = config.probePolicy.enabled
  const probeIds = [node?.host ? node.id : "", ...monitoredIds]
    .filter((id) => Boolean(id) && isProbeNode(config.probePolicy, id))
  const probeIdsKey = JSON.stringify(probeIds)
  const refreshFleetProbes = useCallback(async (syncNow = true) => {
    if (windowVisible && probeIds.length) await frameStore.fleet(probeIds, syncNow ? "sync" : "cacheOnly")
  }, [frameStore, probeIdsKey, windowVisible])

  useEffect(() => {
    if (!windowVisible || mode === "probe" || mode === "mesh") return
    if (mode === "detail" && (!probeEnabled || !node?.host || frame.awaitingFirstSample)) return
    const autoSync = automatic && probesRunning
    const refresh = (entering: boolean) => {
      if (mode === "fleet") return void refreshFleetProbes(autoSync)
      if (!node) return
      const entry = frameStore.get(node.id)
      const latest = latestProbeSummary(entry.pill, entry.cached?.probeSummary, node.id, probeBinding, probeRevision)
      if (entering && autoSync && latest && !latest.stale && isFreshAt(latest.asOfMs, uiConfig.monitoring.probeSyncMs)) return
      void frameStore.fleet([node.id], autoSync ? "sync" : "cacheOnly")
    }
    const timer = window.setTimeout(() => refresh(true), uiConfig.monitoring.switchDebounceMs)
    const interval = autoSync ? window.setInterval(() => refresh(false), uiConfig.monitoring.probeSyncMs) : undefined
    return () => { window.clearTimeout(timer); window.clearInterval(interval) }
  }, [refreshFleetProbes, automatic, mode, windowVisible, frameStore, node?.id, node?.host, probeEnabled,
    probesRunning, probeBinding, probeRevision, frame.awaitingFirstSample])

  const syncStitchedHistory = useCallback((id: string, win: WindowId, request: "cacheOnly" | "sync") =>
    frameStore.history(id, win, "telemetry", request, plotWidthRef.current), [frameStore])
  const syncProbeHistory = useCallback((id: string, win: WindowId, request: "cacheOnly" | "sync") =>
    isProbeNode(config.probePolicy, id)
      ? frameStore.history(id, win, "probe", request, probePlotWidthRef.current)
      : Promise.resolve(), [frameStore, config.probePolicy])

  useEffect(() => {
    if (!node?.host || !windowVisible || mode === "fleet" || mode === "mesh" || frame.awaitingFirstSample) return
    if (mode === "probe" && !probeEnabled) return
    const id = node.id
    const kind = mode === "probe" ? "probe" : "telemetry"
    const refresh = mode === "probe" ? syncProbeHistory : syncStitchedHistory
    const warm = frameStore.get(id)[kind][windowId]
    if (!warm) void refresh(id, windowId, "cacheOnly")
    const timer = window.setTimeout(() => {
      const latest = frameStore.get(id)[kind][windowId]
      const interval = kind === "probe" ? uiConfig.monitoring.probeSyncMs : uiConfig.monitoring.remoteSyncMs
      const justSynced = latest && latest.syncedAt > (warm?.syncedAt ?? 0)
      const recent = latest && isFreshAt(latest.syncedAt, interval)
      if (!justSynced && !recent && (automatic || !warm)) void refresh(id, windowId, "sync")
    }, uiConfig.monitoring.switchDebounceMs)
    return () => window.clearTimeout(timer)
  }, [node?.id, node?.host, mode, windowId, frame.awaitingFirstSample, automatic, windowVisible, frameStore,
      syncStitchedHistory, syncProbeHistory, probeEnabled])

  useEffect(() => {
    if (!node?.host || mode === "fleet" || mode === "mesh" || !windowVisible || frame.awaitingFirstSample) return
    const id = node.id
    if (mode === "detail" && !telemetryTick && !frame.localLinkLatency) return
    const timer = window.setTimeout(() => void frameStore.link(id, mode === "probe" ? true : undefined), uiConfig.monitoring.switchDebounceMs)
    const interval = automatic ? window.setInterval(() => void frameStore.link(id, mode === "probe" ? true : undefined), uiConfig.monitoring.remoteSyncMs) : undefined
    return () => { window.clearTimeout(timer); window.clearInterval(interval) }
  }, [node?.id, node?.host, mode, frameStore, automatic, windowVisible, frame.awaitingFirstSample, Boolean(telemetryTick)])

  const lastHistoryTick = useRef({ id: "", tick: 0 })
  useEffect(() => {
    if (!telemetryTick || !node?.host || !windowVisible || mode === "fleet" || mode === "mesh" || frame.awaitingFirstSample) return
    const id = node.id
    if (lastHistoryTick.current.id === id && lastHistoryTick.current.tick === telemetryTick) return
    lastHistoryTick.current = { id, tick: telemetryTick }
    const current = frameStore.get(id)
    if (mode === "detail") {
      const age = Date.now() - (current.telemetry[windowId]?.syncedAt ?? 0)
      if (!current.syncing?.includes("telemetry" + windowId)) void syncStitchedHistory(id, windowId, automatic && age >= uiConfig.monitoring.remoteSyncMs ? "sync" : "cacheOnly")
    } else if (probeEnabled && automatic && !current.syncing?.includes("probe" + windowId) && Date.now() - (current.probe[windowId]?.syncedAt ?? 0) >= uiConfig.monitoring.probeSyncMs) {
      void syncProbeHistory(id, windowId, "sync")
    }
  }, [telemetryTick, node?.id, windowId, mode, windowVisible, automatic, frameStore, syncProbeHistory, syncStitchedHistory, probeEnabled])

  const scheduleProbeFollowup = useCallback(
    (targetNodeId: string, win: WindowId) => {
      probeFollowupTimersRef.current.forEach((id) => window.clearTimeout(id))
      if (!isProbeNode(config.probePolicy, targetNodeId)) return
      probeFollowupTimersRef.current = uiConfig.probeUi.followupMs.map((delay) =>
        window.setTimeout(() => {
          void syncProbeHistory(targetNodeId, win, "sync")
        }, delay),
      )
    },
    [syncProbeHistory, config.probePolicy],
  )

  useEffect(
    () => () => {
      probeFollowupTimersRef.current.forEach((id) => window.clearTimeout(id))
    },
    [],
  )

  const handleTelemetryPlotWidth = useCallback((width: number) => {
    const changed = Math.abs(width - plotWidthRef.current) >= 24
    plotWidthRef.current = width
    if (changed && node) void frameStore.history(node.id, windowId, "telemetry", "reproject", width)
  }, [node?.id, windowId, frameStore])
  const handleProbePlotWidth = useCallback((width: number) => {
    const changed = Math.abs(width - probePlotWidthRef.current) >= 24
    probePlotWidthRef.current = width
    if (changed && node && probeEnabled) void frameStore.history(node.id, windowId, "probe", "reproject", width)
  }, [node?.id, windowId, frameStore, probeEnabled])

  const openDeployModal = useCallback((ids?: string[]) => {
    const eligibleIds = nodes.filter((item) => item.host && isProbeNode(config.probePolicy, item.id)).map((item) => item.id)
    const selectedIds = ids ? ids.filter((id) => eligibleIds.includes(id)) : eligibleIds
    if (!selectedIds.length) return
    setDeployInitialIds(selectedIds)
    setDeployMinimized(false)
    setDeployOpen(true)
  }, [nodes, config.probePolicy])

  const windowOptions = useMemo(
    () =>
      (constants.telemetryWindows?.length ? constants.telemetryWindows : (["15m", "1h", "6h", "1d", "7d"] as WindowId[])).map(
        (w) => ({
          value: w,
          label: WINDOW_LABELS[w] ?? w,
        }),
      ),
    [constants.telemetryWindows],
  )

  const latestPill = useProbeSummary(frame, node?.id ?? "", probeBinding, probeRevision)
  const nodePill = probeEnabled ? latestPill : undefined
  const cachedCaps = frame.cached?.agentCaps
  const nodeCaps = nodePill?.caps ?? (cachedCaps && cachedCaps.nodeId === node?.id &&
    (!probeBinding || cachedCaps.bindingId === probeBinding) && cachedCaps.desiredRevision === probeRevision ? cachedCaps : null)
  const nodeNeedsV3 = probeEnabled && Boolean(node?.host) && nodeCaps != null && nodeCaps.status !== "ready"

  const liveMetrics = useMemo(() => (data ? metrics(data) : null), [data])

  const resourceSeries = useMemo(
    () =>
      (stitchedFrame?.series ?? [])
        .filter((s) => s.id === "cpu" || s.id === "mem")
        .map((s) => {
          if (windowId !== "15m" || !liveMetrics) return s
          const latest = s.id === "cpu" ? liveMetrics.cpu : liveMetrics.mem
          return latest != null ? { ...s, current: latest } : s
        }),
    [stitchedFrame, windowId, liveMetrics],
  )
  const networkSeries = useMemo(
    () =>
      (stitchedFrame?.series ?? [])
        .filter((s) => s.id === "rx" || s.id === "tx")
        .map((s) => {
          if (windowId !== "15m" || !liveMetrics) return s
          const latest = s.id === "rx" ? liveMetrics.rx : liveMetrics.tx
          return latest != null ? { ...s, current: latest } : s
        }),
    [stitchedFrame, windowId, liveMetrics],
  )

  const chartSourceBadge = useMemo(() => {
    if (!stitchedFrame && syncingHistory) return <GlassPill tone="neutral">同步 VPS 历史…</GlassPill>
    if (!stitchedFrame) return null
    const { source, stale, coveragePct, gaps, windowMs, bucketMs } = stitchedFrame
    const label = source === "demo" ? "v3 演示连续采集"
      : source === "local" ? "仅本机缓存" : stale ? "远端未更新 · 展示缓存" : "VPS 硬盘无缝缝合"
    const missing = coveragePct == null ? 0 : Math.round((1 - coveragePct / 100) * windowMs / bucketMs)
    const badge = <GlassPill tone={stale || source === "local" ? "warn" : "good"}>
      {label}{coveragePct != null && " · 覆盖 " + Math.round(coveragePct) + "%"}{missing > 0 && " · 缺 " + missing + " 槽"}
    </GlassPill>
    if (!gaps.length) return badge
    return (
      <details className="coverage-gaps">
        <summary>{badge}</summary>
        <ul>{gaps.map((gap, index) => (
          <li key={index}>{formatTime(gap.from)} – {formatTime(gap.to)} · {gapReasonLabel(gap.reason)}</li>
        ))}</ul>
      </details>
    )
  }, [syncingHistory, stitchedFrame])

  const storageHealth =
    frame.storageHealth ?? data?.storageHealth

  // 三网探针状态判定（就绪 / 全部不可达 / 预热中 / 未部署）
  const probeHasSamples = useMemo(() => {
    if (!probeFrame) return false
    return (
      probeFrame.carriers.ct.sample != null ||
      probeFrame.carriers.cu.sample != null ||
      probeFrame.carriers.cm.sample != null ||
      probeFrame.buckets.some((b) => b.ct || b.cu || b.cm)
    )
  }, [probeFrame])

  const probeAllUnreachable = useMemo(() => {
    if (!probeFrame || !probeHasSamples) return false
    const samples = [probeFrame.carriers.ct.sample, probeFrame.carriers.cu.sample, probeFrame.carriers.cm.sample].filter(
      Boolean,
    )
    if (!samples.length) return false
    return samples.every((s) => s!.rttAvg == null && ["timeout", "refused", "unreachable", "dnsError"].includes(s!.state))
  }, [probeFrame, probeHasSamples])

  if (!node?.host && mode !== "fleet" && mode !== "mesh")
    return (
      <div ref={container} className="stack overview">
        <div className="toolbar between">
          <GlassSegmented<OverviewMode>
            aria-label="总览视图"
            value={mode}
            onChange={setMode}
            options={[
              { value: "detail", label: "单节点详情" },
              { value: "probe", label: "三网探针" },
              { value: "fleet", label: "全部节点一览" },
              { value: "mesh", label: uiConfig.mesh.title },
            ]}
          />
        </div>
        <GlassCard>
          <GlassEmptyState
            icon={Server}
            title="请选择已配置主机的节点"
            description="先添加托管机器，或从导航栏进入演示模式。"
          >
            <GlassButton variant="primary" onClick={() => navigate("assets")}>
              <Server size={16} />
              管理机器
            </GlassButton>
          </GlassEmptyState>
        </GlassCard>
      </div>
    )

  return (
    <div ref={container} className="stack overview">
      <div className="toolbar between overview-mode-bar">
        <GlassSegmented<OverviewMode>
          aria-label="总览视图"
          value={mode}
          onChange={setMode}
          options={[
            {
              value: "detail",
              label: (
                <>
                  <Activity size={14} />
                  单节点详情
                </>
              ),
            },
            {
              value: "probe",
              label: (
                <>
                  <Radar size={14} />
                  三网探针
                </>
              ),
            },
            {
              value: "fleet",
              label: (
                <>
                  <LayoutGrid size={14} />
                  全部节点一览
                </>
              ),
            },
            { value: "mesh", label: <><Network size={14} />{uiConfig.mesh.title}</> },
          ]}
        />

        {mode === "detail" && node && (
          <div className="toolbar quick-actions">
            <LinkPill link={frame.localLinkLatency} name={node.name} />
            <GlassButton
              variant="primary"
              loading={busy === "ip"}
              onClick={() =>
                void run(
                  "ip",
                  async () => {
                    setIp({ nodeId: node.id, result: await api.runIpcheck({ nodeId: node.id }) })
                  },
                  "已更新出口 IP 体检结果",
                )
              }
            >
              <Radar size={16} />
              出口 IP 体检
            </GlassButton>
            <GlassButton onClick={() => navigate("singbox")}>
              <Server size={15} />
              管理引擎
            </GlassButton>
            <GlassButton onClick={() => openEditor("wizard")}>
              <WandSparkles size={15} />
              从零搭建连接
            </GlassButton>
          </div>
        )}

        {mode === "probe" && node && probeEnabled && (
          <div className="toolbar quick-actions">
            <GlassButton
              variant={nodeNeedsV3 ? "primary" : "ghost"}
              onClick={() => openDeployModal([node.id])}
            >
              <Rocket size={15} />
              {nodeNeedsV3 ? "部署 v3 探针守护" : "更新 / 管理 v3"}
            </GlassButton>
            <GlassButton onClick={() => setTargetDrawerOpen(true)}>
              <SlidersHorizontal size={15} />
              目标设置与测速
            </GlassButton>
            <GlassButton
              variant="ghost"
              loading={syncingProbe}
              onClick={() => void syncProbeHistory(node.id, windowId, "sync")}
            >
              <RefreshCw size={14} />
              刷新探针
            </GlassButton>
          </div>
        )}
      </div>

      <RelayHealthPanel />
      {mode === "mesh" ? <WireGuardPanel /> : mode === "fleet" ? (
        <FleetOverview
          onOpenDeploy={openDeployModal}
          onRefreshFleetProbes={() => refreshFleetProbes(true)}
        />
      ) : mode === "probe" && node && !probeEnabled ? (
        <GlassCard>
          <GlassEmptyState
            icon={Radar}
            title="此节点不参与三网探测"
            description="请切换到线路机查看回程。主机流量与系统指标可在单节点详情查看。"
          >
            <GlassButton onClick={() => setMode("detail")}>查看单节点详情</GlassButton>
          </GlassEmptyState>
        </GlassCard>
      ) : mode === "probe" && node ? (
        <ProbePanel node={node} windowId={windowId} onWindowChange={setWindowId}>
          <div className={interrupted ? "stack probe-tab stale-chart" : "stack probe-tab"}>
            {nodeCaps?.status === "ready" && nodeCaps.updateAvailable && (
              <GlassNoticeBanner
                tone="warn"
                message="检测到该节点仍运行旧版 v3 守护（可能导致周期重启与抖动无法计算），建议一键原地升级"
                actionLabel="一键升级"
                onRetry={() => openDeployModal([node.id])}
              />
            )}
            <div className="toolbar between history-toolbar">
              <div className="row">
                <GlassSegmented<WindowId>
                  aria-label="三网探针时间窗"
                  value={windowId}
                  onChange={setWindowId}
                  options={windowOptions}
                />
                {staleBadge}
                {syncingProbe && !probeFrame ? (
                  <GlassPill tone="neutral">读取三网历史…</GlassPill>
                ) : probeFrame ? (
                  <GlassPill tone={probeFrame.stale ? "warn" : "good"}>
                    {probeFrame.source === "demo"
                      ? "v3 演示三网数据"
                      : probeFrame.stale
                        ? "展示本机缓存"
                        : `三网探针 · 覆盖 ${Math.round(probeFrame.coveragePct ?? 0)}%`}
                  </GlassPill>
                ) : null}
              </div>
              <LinkPill link={frame.localLinkLatency} name={node.name} />
              {nodeCaps && (
                <span className="muted probe-caps-meta">
                  守护状态：{nodeCaps.status === "ready" ? "v3 运行中" : nodeCaps.status === "legacy" ? "v2 兼容（待升 v3）" : "未安装 v3"}
                  {nodeCaps.supervisor && nodeCaps.supervisor !== "none" ? ` · ${nodeCaps.supervisor}` : ""}
                </span>
              )}
            </div>

            {storageHealth && (
              <GlassCard className="toolbar between probe-storage-strip">
                <span className="row probe-storage-items">
                  <Database size={14} /> v3 探针存储 {formatBytes(storageHealth.v3ProbeBytes)}
                  <span>保留 {storageHealth.retentionDays} 天</span>
                  <span>最近写入 {storageHealth.v3ProbeLastWriteSec
                    ? formatRelativeAge(storageHealth.v3ProbeLastWriteSec * 1000)
                    : storageHealth.lastWriteAgeSec != null ? storageHealth.lastWriteAgeSec + " 秒前" : "—"}</span>
                  {probeFrame?.storage && <span>本月探针流量 {formatBytes(probeFrame.storage.budget.usedBytes)} / {formatBytes(probeFrame.storage.budget.limitBytes)}</span>}
                </span>
                <GlassButton variant="ghost" onClick={() => openAudit({ section: "maintenance" }, node.id)}>
                  管理 <ArrowRight size={14} />
                </GlassButton>
              </GlassCard>
            )}
            {probeAllUnreachable && (
              <GlassNoticeBanner
                tone="warn"
                message="当前三网探针目标全部不可达（可能为目标端禁 Ping、防火墙拦截或端口未开放），建议切换目标并运行 3 秒对比测速。"
                actionLabel="目标设置与测速"
                onRetry={() => setTargetDrawerOpen(true)}
              />
            )}

            {frame.awaitingFirstSample ? <WaitingChart automatic={automatic} /> : !probeHasSamples && nodeNeedsV3 ? (
              <GlassCard>
                <GlassEmptyState
                  icon={Radar}
                  title={nodeCaps?.status === "legacy" ? "升级 v3 独立守护以启用三网质量探针" : "尚未部署 v3 遥测与三网探针守护"}
                  description="v3 守护独立于 sing-box 与成员账本运行，30 秒无缝采集 CPU/内存/吞吐/内核 TCP 重传，并自动控制月探针流量 < 20 MB、VPS 硬盘占用 ≤ 4 MiB。"
                >
                  <div className="row">
                    <GlassButton variant="primary" onClick={() => openDeployModal([node.id])}>
                      <Rocket size={15} />
                      一键经 SSH 原子部署 v3 守护
                    </GlassButton>
                    <GlassButton onClick={() => setTargetDrawerOpen(true)}>
                      <SlidersHorizontal size={15} />
                      预先编辑三网目标
                    </GlassButton>
                  </div>
                </GlassEmptyState>
              </GlassCard>
            ) : probeFrame && (probeHasSamples || nodeCaps?.status === "ready") ? (
              <>
                <GlassProbeChart
                  key={node.id + config.probePolicy.revision}
                  frame={probeFrame}
                  focus={probeFocus}
                  onFocusChange={setProbeFocus}
                  onOpenTargets={() => setTargetDrawerOpen(true)}
                  onPlotWidthChange={handleProbePlotWidth}
                />
              </>
            ) : (
              <GlassCard>
                <GlassEmptyState
                  icon={Radar}
                  title={syncingProbe ? "正在读取三网质量探针数据…" : "v3 探针已就绪，等待首轮采样（≤ 60s）"}
                  description="你可以直接打开目标抽屉运行 3 秒即时对比测速，或稍后刷新。"
                >
                  <GlassButton variant="primary" onClick={() => setTargetDrawerOpen(true)}>
                    <SlidersHorizontal size={15} />
                    打开目标设置与 3 秒测速
                  </GlassButton>
                </GlassEmptyState>
              </GlassCard>
            )}
          </div>
        </ProbePanel>
      ) : (
        node && (
          <>
            {error && (
              <GlassNoticeBanner
                message={(data ? "上次采样未更新 · 当前展示本机缓存 · " : "") + error}
                onRetry={reload}
              />
            )}
            {storageHealth && storageHealth.guardStatus !== "ok" && (
              <GlassNoticeBanner
                tone={
                  storageHealth.guardStatus === "low_disk_guard" || storageHealth.guardStatus === "stale"
                    ? "danger"
                    : "warn"
                }
                message={`VPS 存储监测：${storageHealth.guardMessage}`}
                actionLabel="前往治理"
                onRetry={() => openAudit({ section: "maintenance" })}
              />
            )}
            {ip?.nodeId === node.id && <IpReport result={ip.result} />}
            {frame.awaitingFirstSample ? (
              <div className="overview-pair">
                <WaitingChart automatic={automatic} />
                <WaitingChart automatic={automatic} />
              </div>
            ) : data ? (
              <>
                <Indicators data={data} node={node} exits={exits.data} />
                <div className="toolbar between history-toolbar">
                  <div className="row">
                    <GlassSegmented<WindowId>
                      aria-label="历史时间窗"
                      value={windowId}
                      onChange={setWindowId}
                      options={windowOptions}
                    />
                    {chartSourceBadge}
                    {staleBadge}
                  </div>
                  <div className="row history-toolbar-right">
                    {probeEnabled && <GlassTriCarrierPill pill={nodePill} compact onClick={() => setMode("probe")} />}
                    {nodeNeedsV3 && (
                      <GlassButton variant="ghost" onClick={() => openDeployModal([node.id])}>
                        <Rocket size={14} />
                        升级 v3 守护
                      </GlassButton>
                    )}
                    <GlassButton
                      variant="ghost"
                      loading={syncingHistory}
                      onClick={() => void syncStitchedHistory(node.id, windowId, "sync")}
                    >
                      <RefreshCw size={14} />
                      刷新历史
                    </GlassButton>
                  </div>
                </div>
                <div className={interrupted ? "overview-pair stale-chart" : "overview-pair"}>
                  <GlassTelemetryChart
                    title="系统资源"
                    icon={Activity}
                    mode="area"
                    series={resourceSeries}
                    startMs={stitchedFrame?.startMs ?? Date.now() - 15 * 60_000}
                    endMs={stitchedFrame?.endMs ?? Date.now()}
                    bucketMs={stitchedFrame?.bucketMs ?? 30_000}
                    gaps={stitchedFrame?.gaps ?? []}
                    sources={stitchedFrame?.sources}
                    maximum={100}
                    valueFormat={percentText}
                    ariaLabel="系统资源趋势图：CPU 与内存占用百分比"
                    onPlotWidthChange={handleTelemetryPlotWidth}
                  />
                  <GlassTelemetryChart
                    title="网络吞吐"
                    icon={Signal}
                    mode="mirror"
                    defaultShowPeak
                    series={networkSeries}
                    startMs={stitchedFrame?.startMs ?? Date.now() - 15 * 60_000}
                    endMs={stitchedFrame?.endMs ?? Date.now()}
                    bucketMs={stitchedFrame?.bucketMs ?? 30_000}
                    gaps={stitchedFrame?.gaps ?? []}
                    sources={stitchedFrame?.sources}
                    summary={stitchedFrame?.summary}
                    valueFormat={formatRate}
                    ariaLabel="网络吞吐双向镜面趋势图：下行向上，上行向下"
                    onPlotWidthChange={handleTelemetryPlotWidth}
                  />
                </div>
                <MembersPreview node={node} />
              </>
            ) : (
              (loading || !error) && (
                <GlassCard className="waiting-chart">
                  <span role="status">正在读取节点指标…</span>
                </GlassCard>
              )
            )}
            {showExits && <Exits node={node} resource={exits} />}
            {data && <Telemetry data={data} />}
          </>
        )
      )}

      {node && probeEnabled && (
        <GlassProbeTargetDrawer
          key={node.id}
          open={targetDrawerOpen}
          node={node}
          onClose={() => setTargetDrawerOpen(false)}
          onSaved={() => {
            void reloadConfig().catch((error) => toast(errorMessage(error), "warn"))
            void syncProbeHistory(node.id, windowId, "sync")
            scheduleProbeFollowup(node.id, windowId)
          }}
          onOpenDeploy={() => openDeployModal([node.id])}
        />
      )}

      <AgentDeployModal
        open={deployOpen && !deployMinimized}
        nodes={probeNodes}
        initialNodeIds={deployInitialIds}
        activeJob={deployJob}
        onJobChange={setDeployJob}
        onMinimize={() => setDeployMinimized(true)}
        onClose={() => {
          setDeployOpen(false)
          setDeployMinimized(false)
        }}
        onCompletedRefresh={() => {
          void reloadTelemetryCache()
          if (mode === "fleet") void refreshFleetProbes(true)
          else if (node?.id) {
            void syncStitchedHistory(node.id, windowId, "sync")
            void syncProbeHistory(node.id, windowId, "sync")
            scheduleProbeFollowup(node.id, windowId)
          }
        }}
      />

      {deployMinimized && deployJob && (
        <FloatingDeployPill
          job={deployJob}
          onExpand={() => {
            setDeployMinimized(false)
            setDeployOpen(true)
          }}
        />
      )}
    </div>
  )
}
