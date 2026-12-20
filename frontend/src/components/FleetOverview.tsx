import { memo, useEffect, useState } from "react"
import { ArrowRight, Clock3, Database, Radar, RefreshCw, Rocket, Server, ShieldAlert } from "lucide-react"
import { GlassButton, GlassCard, GlassDrawer, GlassEmptyState, GlassModal, GlassPill, GlassSegmentedBar, GlassProbeHeatStrip, GlassSegmented, GlassNoticeBanner, type Tone } from "./glass"
import { LocalCachePanel } from "./LocalCachePanel"
import { FleetLive, StorageBadge } from "./MonitorStatus"
import { uiConfig } from "../config/uiConfig"
import { useAction, useApp } from "../context/AppContext"
import { useNodeFrame, useTelemetryCache } from "../context/nodeFrameStore"
import { useFreshMemberNodes } from "../hooks/useMemberAudit"
import { api } from "../services/api"
import type { HopLatency, ManagedNode } from "../types/ipc"
import { formatBytes, formatRelativeAge, formatRtt, formatTime, formatUptime, errorMessage, metrics, rttTone } from "../utils/format"
import { summarizeNodeRisk } from "../utils/sharing"
import { isProbeNode } from "../utils/probePresentation"
import { totalTraffic } from "../utils/overviewTraffic"
import { isWireguardGateway, wireguardSummary } from "../utils/fleetPresentation"
import "./FleetOverview.css"
const percentText = (value: number) => Number(value.toFixed(1)) + "%"

function HopProbeModal({ onClose }: { onClose: () => void }) {
  const { nodes, node } = useApp()
  const { busy, run } = useAction()
  const [fromId, setFromId] = useState(
    node && (node.isPrimary || node.nodeRole === "vps")
      ? node.id
      : (nodes.find((candidate) => candidate.isPrimary || candidate.nodeRole === "vps")?.id ?? nodes[0]?.id ?? ""),
  )
  const [toId, setToId] = useState(nodes.find((candidate) => candidate.id !== fromId)?.id ?? "")
  const [hop, setHop] = useState<HopLatency>()

  async function probe() {
    setHop(undefined)
    await run("hop", async () => {
      const result = await api.probeTcpHop({ fromNodeId: fromId, toNodeId: toId })
      setHop(result)
      if (!result.ok) throw new Error(result.error || "TCP 链路探测失败")
      return result
    })
  }

  return (
    <GlassModal title="双机 TCP 链路探测" onClose={onClose}>
      <div className="stack">
        <p className="muted">从源节点向目标节点服务端口发起三次 TCP 握手测速，评估前置到落地的中转延迟与丢包。</p>
        <div className="form-grid">
          <label>
            发起节点
            <select value={fromId} onChange={(e) => setFromId(e.target.value)} disabled={!!busy}>
              {nodes.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name} ({item.host || "未设主机"})
                </option>
              ))}
            </select>
          </label>
          <label>
            目标节点
            <select value={toId} onChange={(e) => setToId(e.target.value)} disabled={!!busy}>
              {nodes.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name} ({item.host || "未设主机"})
                </option>
              ))}
            </select>
          </label>
        </div>
        <div className="row between">
          <span className="muted">
            {fromId === toId ? "请选择两台不同节点进行链路探测" : "探测仅发起轻量化 TCP 握手，不产生额外流量"}
          </span>
          <GlassButton
            variant="primary"
            loading={busy === "hop"}
            disabled={!fromId || !toId || fromId === toId || !!busy}
            onClick={() => void probe()}
          >
            <Radar size={15} />
            开始探测
          </GlassButton>
        </div>
        {hop && (
          <div className="subcard stack hop-result">
            <div className="row between">
              <span className="mono">
                {hop.host}:{hop.port}
              </span>
              <div className="row">
                <GlassPill tone={rttTone(hop.avgMs)}>平均 {formatRtt(hop.avgMs)}</GlassPill>
                <GlassPill tone={hop.lossPct > 0 ? "warn" : "good"}>丢包 {hop.lossPct}%</GlassPill>
              </div>
            </div>
            {hop.samplesMs.length > 0 && (
              <div className="hop-samples">
                {hop.samplesMs.map((ms, idx) => (
                  <span key={idx} className="mono">
                    #{idx + 1} {ms == null ? "超时" : `${Math.round(ms)} ms`}
                  </span>
                ))}
              </div>
            )}
            {hop.error && <p className="fleet-err">{hop.error}</p>}
          </div>
        )}
      </div>
    </GlassModal>
  )
}

function ResourceBar({ name, value, text }: { name: string; value?: number; text?: string }) {
  const tone = value != null && value >= 100 ? "danger"
    : value != null && value >= uiConfig.thresholds.resourceWarnPct ? "warn" : "good"
  return <div className="fleet-resource">
    <div className="row between"><span>{name}</span><b>{text ?? (value == null ? "—" : percentText(value))}</b></div>
    <GlassSegmentedBar label={name} value={value} tone={tone} />
  </div>
}

const FleetRow = memo(function FleetRow({ item, busy, fresh }: { item: ManagedNode; busy: boolean; fresh: boolean }) {
  const { config, pool, frameStore, selectNode, openAudit, setOverviewMode, automatic, monitoring } = useApp()
  const frame = useNodeFrame(frameStore, item.id)
  const cached = frame.cached
  const ov = cached?.overview
  const active = ov?.singbox?.active ?? ov?.service?.status === "active"
  const m = ov ? metrics(ov) : undefined
  const traffic = ov ? totalTraffic(ov, item) : undefined
  const sharing = fresh ? cached?.sharing ?? ov?.sharingSummary : null
  const risk = summarizeNodeRisk(sharing)
  const pill = frame.pill ?? cached?.probeSummary ?? null
  const probeEnabled = isProbeNode(config.probePolicy, item.id)
  const hasErr = Boolean(cached?.lastError)
  const gateway = !hasErr && isWireguardGateway(item, ov)
  const wg = wireguardSummary(ov)
  const direct = frame.localLinkLatency
  const lastDirect = cached?.directHistory?.at(-1)
  const labels = uiConfig.fleet.labels
  const [checking, setChecking] = useState(false)
  const nodeMeta = pool.nodes.find((node) => node.id === item.id)
  const statusTone: Tone = hasErr ? "danger" : !ov ? "neutral" : gateway || active ? "good" : "warn"
  const statusText = hasErr
    ? frame.failures >= uiConfig.monitoring.retrySec.length ? labels.reconnecting : labels.failed
    : !ov ? labels.unchecked : gateway ? labels.gateway : active ? labels.online : labels.inactive
  const membersText = gateway ? labels.gatewayMembers : sharing ? risk.label
    : ov?.light && !hasErr ? labels.lightMembers : labels.unknownMembers
  const cores = ov?.cpu?.cores || item.assetDetails?.cpuCores
  const loadValue = ov?.cpu?.load?.[0] ?? Number.parseFloat(ov?.system?.loadAvg || ov?.load || "")
  const loadPercent = Number.isFinite(loadValue) && cores ? loadValue / cores * 100 : undefined
  async function scanOne() {
    setChecking(true)
    try { await Promise.all([frameStore.poll(item.id, false, true), frameStore.link(item.id, true)]) }
    finally { setChecking(false) }
  }
  return <GlassCard className="fleet-node" data-risk={risk.tone === "danger" ? "high" : undefined}>
    <div className="fleet-node-head">
      <button type="button" className="fleet-node-name" onClick={() => {
        selectNode(item.id)
        setOverviewMode("detail")
      }}>
        <span className="fleet-flag" aria-hidden="true">{nodeMeta?.flag}</span>
        <strong title={item.name}>{item.name}</strong>
      </button>
      <div className="row fleet-node-tags">
        {item.region && <span>{item.region}</span>}
        <GlassPill>{item.isPrimary ? labels.primary : item.nodeRole.toUpperCase()}</GlassPill>
        <span>{ov?.os || ov?.system?.os || item.assetDetails?.os || "—"}</span>
      </div>
      <span className="fleet-node-address">{item.assetDetails?.ipv4 || item.host || "—"}</span>
      {cached?.lastError && <p className="fleet-err">{cached.lastError}</p>}
    </div>
    <div className="fleet-node-health">
      <GlassPill tone={statusTone} pulse={!hasErr && Boolean(gateway || active)} dot>{statusText}</GlassPill>
      <span className="muted fleet-age"><Clock3 size={12} />
        {cached?.updatedAtMs ? formatRelativeAge(cached.updatedAtMs) : labels.pending}
      </span>
      <button type="button" className="fleet-risk-btn" onClick={() =>
        openAudit(risk.firstUser ? { inspect: risk.firstUser, section: "members", tab: "ips" }
          : { section: "members" }, item.id)}>
        <GlassPill tone={gateway ? "good" : sharing ? risk.tone : "neutral"}>{membersText}</GlassPill>
      </button>
      <StorageBadge health={frame.storageHealth} manage={() => openAudit({ section: "maintenance" }, item.id)} />
    </div>
    <div className="fleet-node-resources">
      <ResourceBar name={labels.cpu} value={m?.cpu} />
      <ResourceBar name={labels.memory} value={m?.mem} />
      <ResourceBar name={labels.disk} value={m?.disk} />
      <ResourceBar name={labels.load} value={loadPercent} text={Number.isFinite(loadValue) ? loadValue.toFixed(2) : "—"} />
    </div>
    <div className="fleet-node-network">
      <FleetLive samples={cached?.samples ?? []} overview={ov} paused={!automatic || hasErr}
        sparkline={monitoring.fleetSparklineEnabled} />
      <div className="fleet-resource">
        <div className="row between"><span>{traffic?.percent == null ? traffic?.title : labels.remaining}</span>
          <b>{traffic?.percent == null ? "—" : percentText(Math.max(0, 100 - traffic.percent))}</b></div>
        <GlassSegmentedBar label={labels.remaining}
          value={traffic?.percent == null ? undefined : Math.max(0, 100 - traffic.percent)}
          tone={(traffic?.percent ?? 0) >= uiConfig.thresholds.trafficWarnPct ? "warn" : "good"} />
        <small className="muted">{traffic?.caption ?? labels.pending}</small>
        {traffic?.monthlyRx != null && traffic.monthlyTx != null && (
          <small className="muted">↓ {formatBytes(traffic.monthlyRx)} · ↑ {formatBytes(traffic.monthlyTx)}</small>
        )}
      </div>
    </div>
    <div className="fleet-node-probes">
      {gateway ? <div className="fleet-peer-summary">
        <strong>{labels.peerSummary}</strong>
        <span>{wg.name || labels.noPeers} · {labels.peers} {wg.ages.filter((age) => typeof age === "number" && age < uiConfig.fleet.handshakeFreshSec).length} / {wg.ages.length}</span>
        {wg.ageSec != null && <span>{labels.handshake} {wg.ageSec} {labels.secondsAgo}</span>}
      </div> : probeEnabled ? <button type="button" className="fleet-heat-action" onClick={() => {
        selectNode(item.id)
        setOverviewMode("probe")
      }}>
        {(["ct", "cu", "cm"] as const).map((carrier) => {
          const sample = pill?.carriers[carrier]
          return <GlassProbeHeatStrip key={carrier} label={carrier.toUpperCase()} rttMs={sample?.rttAvg}
            lossPct={sample?.lossPct} slots={sample?.heatSlots ?? []} />
        })}
      </button> : <span className="muted">{labels.noProbe}</span>}
    </div>
    <div className="fleet-node-links">
      <GlassPill title={direct?.directNote ?? (lastDirect ? formatTime(lastDirect.atMs) : undefined)}>
        {labels.direct} {direct?.directNote ? labels.directUnverified : direct?.directBypassVerified
          ? formatRtt(direct.tcpHandshakeMs) : lastDirect ? labels.cached + " " + formatRtt(lastDirect.ms) : labels.pending}
      </GlassPill>
      <GlassPill>{labels.tunnel} {formatRtt(wg.rttMs)}</GlassPill>
    </div>
    <div className="fleet-node-footer">
      <span>{labels.uptime} {formatUptime(ov?.uptimeSec ?? ov?.system?.uptimeSec)}</span>
      <span>{labels.expiry} {nodeMeta?.expiry.text || labels.noExpiry}</span>
      <span>{labels.monthlyCost} ¥{nodeMeta?.monthlyCost?.toFixed(2) ?? "—"}</span>
      <GlassButton variant="ghost" loading={checking} disabled={!item.host || busy || checking} onClick={() => void scanOne()}>
        <RefreshCw size={14} />{labels.check}
      </GlassButton>
    </div>
  </GlassCard>
})

export function FleetOverview({
  onOpenDeploy,
  onRefreshFleetProbes,
}: {
  onOpenDeploy: (nodeIds?: string[]) => void
  onRefreshFleetProbes: () => Promise<void>
}) {
  const { config, nodes, frameStore, navigate, monitoring, setMonitoring, automatic, idleInterval, activeInterval, updatePreferences } = useApp()
  const [eventsOpen, setEventsOpen] = useState(false)
  const fleetView = config.uiFleetView === "list" ? "list" : "cards"
  const [cacheOpen, setCacheOpen] = useState(false)
  const running = automatic && monitoring.backgroundEnabled
  const monitored = nodes.filter((item) => item.host).length
  const telemetryCache = useTelemetryCache(frameStore)
  const freshNodes = useFreshMemberNodes(telemetryCache)
  const { busy, run } = useAction()
  const [showHopModal, setShowHopModal] = useState(false)
  const targets = nodes.filter((item) => item.host).map((item) => item.id)
  const targetsKey = JSON.stringify(targets)
  useEffect(() => {
    if (!automatic) return
    let stopped = false
    let timer: number
    async function refreshLinks() {
      await frameStore.links(targets, () => stopped)
      if (!stopped) timer = window.setTimeout(refreshLinks, uiConfig.monitoring.probeSyncMs)
    }
    timer = window.setTimeout(refreshLinks, uiConfig.monitoring.switchDebounceMs)
    return () => { stopped = true; window.clearTimeout(timer) }
  }, [frameStore, automatic, targetsKey])
  async function scanAll() {
    await run("scan-all", async () => {
      await Promise.all([frameStore.scan(nodes.map((item) => item.id)), onRefreshFleetProbes()])
      await frameStore.links(targets)
      await frameStore.reload()
    }, "全部节点检测与三网摘要已更新")
  }

  const rows = nodes.map((item) => {
    const cached = telemetryCache.nodes[item.id]
    const ov = cached?.overview
    const risk = summarizeNodeRisk(freshNodes.has(item.id) ? cached?.sharing ?? ov?.sharingSummary : null)
    const pill = frameStore.get(item.id).pill ?? cached?.probeSummary
    return { item, cached, ov, risk, pill }
  })
  const onlineNodes = rows.filter((r) => r.ov && !r.cached?.lastError).length
  const riskNodes = rows.filter((r) => r.risk.tone === "danger").length
  const storageAlertNodes = rows.filter(
    (r) =>
      r.cached?.storageHealth &&
      ["low_disk_guard", "stale", "near_limit"].includes(r.cached.storageHealth.guardStatus),
  ).length
  const upgradableIds = rows
    .filter((r) => Boolean(r.item.host) && isProbeNode(config.probePolicy, r.item.id) && (r.pill?.caps.status !== "ready" || r.pill.caps.updateAvailable))
    .map((r) => r.item.id)

  return (
    <div className="stack fleet-view" style={{ "--spark-hover": uiConfig.monitoring.sparklineHoverMs + "ms" } as React.CSSProperties}>
      <GlassCard className="toolbar between fleet-summary">
        <div className="row fleet-pills">
          <GlassPill tone="accent">共 {nodes.length} 台托管节点</GlassPill>
          <GlassPill tone={onlineNodes ? "good" : "neutral"} dot>
            {onlineNodes} 台已有快照
          </GlassPill>
          {riskNodes > 0 && (
            <GlassPill tone="danger" dot>
              <ShieldAlert size={12} />
              {riskNodes} 台存在疑似共用
            </GlassPill>
          )}
          {storageAlertNodes > 0 && (
            <GlassPill tone="warn" dot>
              {storageAlertNodes} 台存储需关注
            </GlassPill>
          )}
          <button type="button" className="fleet-cache-meta" onClick={() => {
            setCacheOpen(true)
            void frameStore.reload().catch(() => undefined)
          }}>
            <GlassPill><Database size={13} /> 本机缓存 {formatBytes(telemetryCache.cacheBytes)}</GlassPill>
          </button>
          <button type="button" className="monitor-switch" role="switch" aria-checked={monitoring.backgroundEnabled}
            disabled={busy !== null}
            title={automatic ? "当前节点每 " + activeInterval + " 秒完整采集，其他节点每 " + idleInterval + " 秒轻量采集。关闭后仅在全部节点页轻采。" : "手动模式或窗口隐藏时暂停轮询"}
            onClick={() => void run("monitor", () => setMonitoring({ backgroundEnabled: !monitoring.backgroundEnabled }))}>
            <GlassPill tone={running ? "good" : "neutral"} pulse={running} dot={!running}>
              {running ? "多节点监测中 · 每 " + idleInterval + " 秒 · " + monitored + " 台" : "多节点监测已暂停"}
            </GlassPill>
          </button>
        </div>
        <div className="row fleet-actions">
          <GlassSegmented value={fleetView} aria-label={uiConfig.fleet.labels.view}
            onChange={(view) => updatePreferences({ uiFleetView: view })}
            options={[{ value: "cards", label: uiConfig.fleet.labels.cards }, { value: "list", label: uiConfig.fleet.labels.list }]} />
          <GlassButton variant="ghost" onClick={() => setEventsOpen(true)}>{uiConfig.fleet.labels.events}</GlassButton>
          {nodes.some((n) => Boolean(n.host) && isProbeNode(config.probePolicy, n.id)) && (
            <GlassButton
              variant={upgradableIds.length > 0 ? "pill" : "ghost"}
              disabled={!!busy}
              onClick={() => onOpenDeploy(upgradableIds.length ? upgradableIds : undefined)}
            >
              <Rocket size={14} />
              {upgradableIds.length > 0 ? `升级 v3 探针守护 (${upgradableIds.length})` : "v3 探针守护管理"}
            </GlassButton>
          )}
          {nodes.length >= 2 && (
            <GlassButton variant="ghost" onClick={() => setShowHopModal(true)}>
              <ArrowRight size={14} />
              链路探测
            </GlassButton>
          )}
          <GlassButton variant="primary" loading={busy === "scan-all"} disabled={!!busy} onClick={() => void scanAll()}>
            <RefreshCw size={15} />
            立刻全部检测
          </GlassButton>
        </div>
      </GlassCard>

      {rows.length ? (
        <div className={"fleet-nodes fleet-nodes-" + fleetView}>
          {nodes.map((item) => <FleetRow key={item.id} item={item} busy={Boolean(busy)} fresh={freshNodes.has(item.id)} />)}
        </div>
      ) : (
        <GlassEmptyState
          icon={Server}
          title="尚未添加托管节点"
          description="前往资产管理添加机器，即可在此一屏巡检所有节点状态与三网质量。"
        >
          <GlassButton variant="primary" onClick={() => navigate("assets")}>
            管理机器
          </GlassButton>
        </GlassEmptyState>
      )}
      <GlassDrawer open={cacheOpen} title="本机缓存" mode="modal" onClose={() => setCacheOpen(false)}>
        <LocalCachePanel />
      </GlassDrawer>
      <HealthEventsDrawer open={eventsOpen} onClose={() => setEventsOpen(false)} />
      {showHopModal && <HopProbeModal onClose={() => setShowHopModal(false)} />}
    </div>
  )
}

function HealthEventsDrawer({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { nodes } = useApp()
  const [events, setEvents] = useState<Awaited<ReturnType<typeof api.getHealthEvents>>>([])
  const [error, setError] = useState("")
  const [loading, setLoading] = useState(false)
  const [reload, setReload] = useState(0)
  const labels = uiConfig.fleet.labels
  useEffect(() => {
    if (!open) return
    let current = true
    setLoading(true)
    setError("")
    void api.getHealthEvents().then((result) => {
      if (current) setEvents(result)
    }).catch((reason) => {
      if (current) setError(errorMessage(reason))
    }).finally(() => { if (current) setLoading(false) })
    return () => { current = false }
  }, [open, reload])
  async function clear() {
    setLoading(true)
    setError("")
    try {
      await api.clearHealthEvents()
      setEvents([])
    } catch (reason) {
      setError(errorMessage(reason))
    } finally { setLoading(false) }
  }
  return <GlassDrawer open={open} title={labels.eventTitle} mode="modal" onClose={onClose}>
    <div className="stack">
      <GlassButton disabled={loading || !events.length} onClick={() => void clear()}>{labels.clearEvents}</GlassButton>
      {error && <GlassNoticeBanner message={error} onRetry={() => setReload((value) => value + 1)} />}
      {loading && <span role="status">{labels.loadingEvents}</span>}
      {!loading && !events.length && !error && <GlassEmptyState title={labels.noEvents} />}
      <ol className="fleet-events">
        {events.map((event) => <li key={event.nodeId + ":" + event.atMs + ":" + event.kind}>
          <GlassPill tone={event.kind === "offline" ? "danger" : event.kind === "recovered" ? "good" : "warn"}>
            {nodes.find((node) => node.id === event.nodeId)?.name || event.nodeId}
          </GlassPill>
          <time dateTime={new Date(event.atMs).toISOString()}>{formatTime(event.atMs)}</time>
          <p>{uiConfig.fleet.eventKinds[event.kind]}</p>
        </li>)}
      </ol>
    </div>
  </GlassDrawer>
}
