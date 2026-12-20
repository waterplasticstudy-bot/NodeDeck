import { memo, useEffect, useState, type DragEvent } from "react"
import {
  ArrowDown, ArrowLeft, ArrowRight, ArrowUp, ArrowUpDown, CalendarDays, Clock3, Columns2, Cpu, Database,
  GripVertical, HardDrive, LayoutGrid, MemoryStick, Radar, RefreshCw, RotateCcw, Rocket, Server,
  ShieldAlert, Zap, type LucideIcon,
} from "lucide-react"
import {
  GlassButton, GlassCard, GlassCarrierMetricCard, GlassDrawer, GlassEmptyState, GlassModal, GlassNoticeBanner,
  GlassPill, GlassProbeHeatStrip, GlassSegmented, GlassSegmentedBar, GlassThinBar, type Tone,
} from "./glass"
import { LocalCachePanel } from "./LocalCachePanel"
import { FleetLive, StorageBadge, fleetRateSummary, storageSummary } from "./MonitorStatus"
import { uiConfig } from "../config/uiConfig"
import { useAction, useApp } from "../context/AppContext"
import { useNodeFrame, useTelemetryCache } from "../context/nodeFrameStore"
import { useFreshMemberNodes } from "../hooks/useMemberAudit"
import { api } from "../services/api"
import type { ExpiryMeta, HopLatency, ManagedNode, Overview, StorageHealth, TelemetrySample } from "../types/ipc"
import { formatBytes, formatRate, formatRelativeAge, formatRtt, formatTime, formatUptime, errorMessage, metrics, rttTone } from "../utils/format"
import { summarizeNodeRisk } from "../utils/sharing"
import { isProbeNode } from "../utils/probePresentation"
import { totalTraffic } from "../utils/overviewTraffic"
import {
  collectFleetGroups, detectDistro, formatBandwidth, formatUptimeCompact, isWireguardGateway,
  latestFleetRates, moveFleetId, orderFleetNodes, reorderFleetIds, summarizeFleetTotals, wireguardSummary,
} from "../utils/fleetPresentation"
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

const distroIcons = {
  debian: <path d="M15 22C6 22 2 15 3.5 8.8 4.7 3.8 9.1 1 14 2c5 1 8 5.8 6.4 10.2-1.3 3.7-5.6 5.5-9 3.7-2.9-1.6-3.5-5.5-.9-7.3 1.9-1.3 4.7-.6 4.9 1.8-1.1-1.6-3.4-1.5-4 .1-1.2 3.1 3.9 4.9 6 1.4 2.1-3.5-1-7.9-5.4-7.4C6.8 5 5 10.1 6.2 14.8A10 10 0 0 0 15 22Z" />,
  ubuntu: <>
    <circle cx="3.5" cy="12" r="2.4" /><circle cx="16.3" cy="4.6" r="2.4" /><circle cx="16.3" cy="19.4" r="2.4" />
    <path d="M5.8 8.8a7 7 0 0 1 6.7-3.7M5.8 15.2a7 7 0 0 0 6.7 3.7M18 8.4a7 7 0 0 1 0 7.2"
      fill="none" stroke="currentColor" strokeWidth="3.2" />
  </>,
  alpine: <path fillRule="evenodd" d="m12 1 10 5.5v11L12 23 2 17.5v-11ZM3 16h3l4-6 2 3 2-2.5 4 5.5h3l-7-9-2 2.5L10 7Z" />,
  linux: <path fillRule="evenodd" d="M12 1c-3.6 0-5 3-5 7 0 3-4 6-4 10l2-1-2 4 6 1 1-1h4l1 1 6-1-2-4 2 1c0-4-4-7-4-10 0-4-1.4-7-5-7ZM9 7a1.2 1.7 0 1 0 2.4 0A1.2 1.7 0 1 0 9 7Zm3.6 0A1.2 1.7 0 1 0 15 7a1.2 1.7 0 1 0-2.4 0ZM9 10l3-1.6 3 1.6-3 1.6Zm0 1.5-2 5.8c1 3.6 9 3.6 10 0l-2-5.8-3 1.6Z" />,
}

function DistroBadge({ os }: { os?: string }) {
  const distro = detectDistro(os)
  return <svg className="fleet-distro" data-distro={distro} viewBox="0 0 24 24" fill="currentColor" role="img">
    <title>{os || uiConfig.fleet.distroNames[distro]}</title>
    {distroIcons[distro]}
  </svg>
}

function CardResource({ icon: Icon, name, value, displayValue, caption, hint, warnAt = uiConfig.thresholds.resourceWarnPct }: {
  icon: LucideIcon; name: string; value?: number; displayValue?: string; caption: string; hint?: string; warnAt?: number
}) {
  const known = value != null && Number.isFinite(value)
  const tone = !known ? "neutral" : value >= uiConfig.thresholds.resourceDangerPct ? "danger"
    : value >= warnAt ? "warn" : "good"
  const tooltip = hint ? `${caption} · ${hint}` : caption
  return <div className="fleet-card-resource">
    <div><Icon aria-hidden="true" />{name}<b data-tone={tone}>{displayValue ?? (known ? percentText(value) : uiConfig.fleet.labels.missing)}</b></div>
    <GlassThinBar label={name} value={value} tone={tone} />
    <small title={tooltip}>{caption}</small>
  </div>
}

function TransferTile({ upLabel, downLabel, up, down, title }: {
  upLabel: string; downLabel: string; up: string; down: string; title?: string
}) {
  return <div className="fleet-tile" title={title}>
    <div><ArrowUp aria-hidden="true" />{upLabel}<b>{up}</b></div>
    <div><ArrowDown aria-hidden="true" />{downLabel}<b>{down}</b></div>
  </div>
}

function FleetTiles({ item, ov, samples, traffic, expiry }: {
  item: ManagedNode; ov?: Overview | null; samples: TelemetrySample[]
  traffic?: ReturnType<typeof totalTraffic>; expiry?: ExpiryMeta
}) {
  const labels = uiConfig.fleet.labels
  const { rates, hint } = fleetRateSummary(samples, ov)
  const monthly = traffic?.monthlyTx != null && traffic.monthlyRx != null
  const bandwidth = item.portBandwidthMbps > 0 ? formatBandwidth(item.portBandwidthMbps) : item.region || labels.noBandwidth
  const expiryTone = expiry?.urgent ? (expiry.tone === "red" ? "danger" : "warn") : undefined
  return <div className="fleet-tiles">
    <TransferTile title={hint} upLabel={labels.upload} downLabel={labels.download}
      up={formatRate(rates.tx, true)} down={formatRate(rates.rx, true)} />
    <TransferTile upLabel={monthly ? labels.monthlyTx : labels.totalTx} downLabel={monthly ? labels.monthlyRx : labels.totalRx}
      up={formatBytes(traffic?.monthlyTx ?? ov?.network.txBytes)} down={formatBytes(traffic?.monthlyRx ?? ov?.network.rxBytes)} />
    <div className="fleet-tile fleet-contract">
      <div data-tone={expiryTone} title={labels.expiry}><CalendarDays aria-hidden="true" />{expiry?.text || labels.noExpiry}</div>
      <div title={item.portBandwidthMbps > 0 ? labels.bandwidth : labels.region}><Zap aria-hidden="true" />{bandwidth}</div>
    </div>
  </div>
}

function GatewayCards({ item, wg, health }: {
  item: ManagedNode; wg: ReturnType<typeof wireguardSummary>; health?: StorageHealth | null
}) {
  const labels = uiConfig.fleet.labels
  const active = wg.ages.filter((age) => typeof age === "number" && age < uiConfig.fleet.handshakeFreshSec).length
  const exit = [item.region, item.assetDetails?.ipv4 || item.host].filter(Boolean).join(" · ")
  return <div className="fleet-card-pair fleet-gateway">
    <div>
      <strong>{labels.tunnelPeers}</strong>
      <span><em>{labels.tunnel}</em><b>{wg.name || labels.missing}</b></span>
      <span><em>{labels.peers}</em><b>{active} / {wg.ages.length}</b></span>
      <span><em>{labels.handshake}</em><b>{wg.ageSec == null ? labels.missing : wg.ageSec + " " + labels.secondsAgo}</b></span>
    </div>
    <div>
      <strong>{labels.gatewayStatus}</strong>
      <span><em>{labels.gatewayMembers}</em></span>
      <span><em>{labels.gatewayExit}</em><b>{exit || labels.missing}</b></span>
      <span><em>{labels.history}</em><b>{storageSummary(health).label}</b></span>
    </div>
  </div>
}

interface LayoutHandlers {
  editing: boolean
  span: "normal" | "wide"
  canMovePrev: boolean
  canMoveNext: boolean
  dragging: boolean
  dropTarget: boolean
  onMove: (delta: -1 | 1) => void
  onToggleSpan: () => void
  onDragStart: (event: DragEvent<HTMLDivElement>) => void
  onDragOver: (event: DragEvent<HTMLDivElement>) => void
  onDrop: (event: DragEvent<HTMLDivElement>) => void
  onDragEnd: () => void
}

const FleetRow = memo(function FleetRow({ item, busy, fresh, viewMode, layout }: {
  item: ManagedNode; busy: boolean; fresh: boolean; viewMode: "cards" | "list"; layout: LayoutHandlers
}) {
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
  const gateway = (viewMode === "cards" || !hasErr) && isWireguardGateway(item, ov)
  const wg = wireguardSummary(ov)
  const direct = frame.localLinkLatency
  const lastDirect = cached?.directHistory?.at(-1)
  const labels = uiConfig.fleet.labels
  const [checking, setChecking] = useState(false)
  const nodeMeta = pool.nodes.find((node) => node.id === item.id)
  function nodeStatus(): [Tone, string] {
    if (hasErr) {
      const retrying = frame.failures >= uiConfig.monitoring.retrySec.length
      return ["danger", retrying ? labels.reconnecting : labels.failed]
    }
    if (!ov) return ["neutral", labels.unchecked]
    if (viewMode === "cards") {
      const service = ov.singbox?.status ?? ov.service?.status
      if (service === "offline") return ["danger", uiConfig.fleet.eventKinds.offline]
      if (service === "failed" || service === "error") return ["danger", labels.serviceError]
      if (gateway && !wg.present) return ["warn", labels.gatewayOffline]
    }
    if (gateway) return ["good", labels.gateway]
    return active ? ["good", labels.online] : ["warn", labels.inactive]
  }
  const [statusTone, statusText] = nodeStatus()
  const membersText = gateway ? labels.gatewayMembers : sharing ? risk.label
    : ov?.light && !hasErr ? labels.lightMembers : labels.unknownMembers
  const cores = ov?.cpu?.cores || item.assetDetails?.cpuCores
  const loadValue = ov?.cpu?.load?.[0] ?? Number.parseFloat(ov?.system?.loadAvg || ov?.load || "")
  function openNode(mode: "detail" | "probe") {
    selectNode(item.id)
    setOverviewMode(mode)
  }
  async function scanOne() {
    setChecking(true)
    try { await Promise.all([frameStore.poll(item.id, false, true), frameStore.link(item.id, true)]) }
    finally { setChecking(false) }
  }
  const memberButton = <button type="button" className="fleet-risk-btn" onClick={() =>
    openAudit(risk.firstUser ? { inspect: risk.firstUser, section: "members", tab: "ips" }
      : { section: "members" }, item.id)}>
    <GlassPill tone={gateway ? "good" : sharing ? risk.tone : "neutral"}>{membersText}</GlassPill>
  </button>
  const storageButton = <StorageBadge health={frame.storageHealth} manage={() => openAudit({ section: "maintenance" }, item.id)} />
  const links = <>
    <GlassPill title={direct?.directNote ?? (lastDirect ? formatTime(lastDirect.atMs) : undefined)}>
      {labels.direct} {direct?.directNote ? labels.directUnverified : direct?.directBypassVerified
        ? formatRtt(direct.tcpHandshakeMs) : lastDirect ? labels.cached + " " + formatRtt(lastDirect.ms) : labels.pending}
    </GlassPill>
    <GlassPill>{labels.tunnel} {formatRtt(wg.rttMs)}</GlassPill>
  </>
  const checkButton = <GlassButton variant="ghost" loading={checking} disabled={!item.host || busy || checking} onClick={() => void scanOne()}>
    <RefreshCw size={14} />{labels.check}
  </GlassButton>
  const layoutBar = layout.editing ? (
    <div className="fleet-layout-controls row between">
      <span className="row fleet-drag-handle" title={labels.dragHint}>
        <GripVertical size={14} aria-hidden="true" />
        <span>{item.name}</span>
      </span>
      <div className="row">
        <GlassButton variant="ghost" disabled={!layout.canMovePrev} aria-label={labels.movePrev} title={labels.movePrev} onClick={() => layout.onMove(-1)}>
          <ArrowLeft size={13} />{labels.movePrev}
        </GlassButton>
        <GlassButton variant="ghost" disabled={!layout.canMoveNext} aria-label={labels.moveNext} title={labels.moveNext} onClick={() => layout.onMove(1)}>
          {labels.moveNext}<ArrowRight size={13} />
        </GlassButton>
        {viewMode === "cards" && (
          <GlassButton
            variant={layout.span === "wide" ? "pill" : "ghost"}
            aria-pressed={layout.span === "wide"}
            onClick={layout.onToggleSpan}
          >
            <Columns2 size={13} />
            {layout.span === "wide" ? labels.spanWide : labels.spanNormal}
          </GlassButton>
        )}
      </div>
    </div>
  ) : null
  const dragProps = layout.editing
    ? {
        draggable: true,
        onDragStart: layout.onDragStart,
        onDragOver: layout.onDragOver,
        onDrop: layout.onDrop,
        onDragEnd: layout.onDragEnd,
        "data-editing": "true",
        "data-dragging": layout.dragging ? "true" : undefined,
        "data-drop-target": layout.dropTarget ? "true" : undefined,
      }
    : {}
  if (viewMode === "cards") {
    const os = ov?.os || ov?.system?.os || item.assetDetails?.os
    const mappedRole = uiConfig.fleet.topologyRole(item.topologyRole)
    const role = gateway && (!item.topologyRole || item.topologyRole === "standalone")
      ? (item.groupName || labels.gateway)
      : mappedRole || item.groupName
        || (gateway ? labels.gateway : item.isPrimary ? labels.primary : item.nodeRole.toUpperCase())
    const cpuCaption = [
      cores ? cores + " " + labels.vcpuUnit : "",
      Number.isFinite(loadValue) ? labels.load + " " + loadValue.toFixed(2) : "",
    ].filter(Boolean).join(" · ")
    const diskCaption = ov?.disk?.used != null && ov.disk.total != null
      ? formatBytes(ov.disk.used) + " / " + formatBytes(ov.disk.total)
      : os ? uiConfig.fleet.distroNames[detectDistro(os)] : labels.missing
    const statusHint = cached?.updatedAtMs ? statusText + " · " + formatRelativeAge(cached.updatedAtMs) : statusText
    return <GlassCard
      className="fleet-node fleet-wall-card"
      data-risk={risk.tone === "danger" ? "high" : undefined}
      data-span={layout.span}
      {...dragProps}
    >
      {layoutBar}
      <div className="fleet-card-head">
        <div className="fleet-card-title">
          <i className={statusTone === "good" ? "pulse" : "pill-dot"} data-tone={statusTone}
            role="img" aria-label={statusText} title={statusHint} />
          <button type="button" className="fleet-node-name" title={item.name} onClick={() => openNode("detail")}>
            <strong>{item.name}</strong>
          </button>
          <DistroBadge os={os} />
          <span className="fleet-flag" title={item.region}>{nodeMeta?.flag}</span>
        </div>
        <div className="fleet-card-tags">
          <GlassPill>{labels.uptime} {formatUptimeCompact(ov?.uptimeSec ?? ov?.system?.uptimeSec)}</GlassPill>
          <GlassPill>{labels.monthlyPrice(nodeMeta?.monthlyCost)}</GlassPill>
          <GlassPill tone="accent"><span className="truncate" title={role}>{role}</span></GlassPill>
        </div>
        {cached?.lastError && <p className="fleet-err">{cached.lastError}</p>}
      </div>
      <div className="fleet-card-resources">
        <CardResource icon={Cpu} name={labels.cpu} value={m?.cpu} caption={cpuCaption || labels.missing} />
        <CardResource icon={MemoryStick} name={labels.memory} value={m?.mem}
          caption={formatBytes(m?.memUsed) + " / " + formatBytes(m?.memTotal)} />
        <CardResource icon={HardDrive} name={labels.disk} value={m?.disk} caption={diskCaption} />
        <CardResource icon={ArrowUpDown} name={labels.traffic} value={traffic?.percent}
          displayValue={traffic?.displayPercent} hint={traffic?.detailHint}
          warnAt={uiConfig.thresholds.trafficWarnPct} caption={traffic?.caption ?? labels.pending} />
      </div>
      <FleetTiles item={item} ov={ov} samples={cached?.samples ?? []} traffic={traffic} expiry={nodeMeta?.expiry} />
      {gateway ? <GatewayCards item={item} wg={wg} health={frame.storageHealth} />
        : probeEnabled ? <button type="button" className="fleet-card-pair fleet-heat-action"
          aria-label={item.name + " · " + labels.openProbe} onClick={() => openNode("probe")}>
          <GlassCarrierMetricCard metric="latency" carriers={pill?.carriers} />
          <GlassCarrierMetricCard metric="loss" carriers={pill?.carriers} />
        </button> : <span className="fleet-no-probe">{labels.noProbe}</span>}
      <div className="fleet-card-tools">{links}{memberButton}{storageButton}{checkButton}</div>
    </GlassCard>
  }

  const loadPercent = Number.isFinite(loadValue) && cores ? loadValue / cores * 100 : undefined
  return <GlassCard className="fleet-node" data-risk={risk.tone === "danger" ? "high" : undefined} {...dragProps}>
    {layoutBar}
    <div className="fleet-node-head">
      <button type="button" className="fleet-node-name" onClick={() => openNode("detail")}>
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
      <GlassPill tone={statusTone} pulse={statusTone === "good"} dot>{statusText}</GlassPill>
      <span className="muted fleet-age"><Clock3 size={12} />
        {cached?.updatedAtMs ? formatRelativeAge(cached.updatedAtMs) : labels.pending}
      </span>
      {memberButton}
      {storageButton}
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
          <b>{traffic?.displayPercent ?? (traffic?.percent == null ? "—" : percentText(Math.max(0, 100 - traffic.percent)))}</b></div>
        <GlassSegmentedBar label={labels.remaining}
          value={traffic?.percent == null ? undefined : Math.max(0, 100 - traffic.percent)}
          tone={(traffic?.percent ?? 0) >= uiConfig.thresholds.trafficWarnPct ? "warn" : "good"} />
        <small className="muted" title={traffic?.detailHint}>{traffic?.caption ?? labels.pending}</small>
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
      </div> : probeEnabled ? <button type="button" className="fleet-heat-action" onClick={() => openNode("probe")}>
        {(["ct", "cu", "cm"] as const).map((carrier) => {
          const sample = pill?.carriers[carrier]
          return <GlassProbeHeatStrip key={carrier} label={carrier.toUpperCase()} rttMs={sample?.rttAvg}
            lossPct={sample?.lossPct} slots={sample?.heatSlots ?? []} />
        })}
      </button> : <span className="muted">{labels.noProbe}</span>}
    </div>
    <div className="fleet-node-links">{links}</div>
    <div className="fleet-node-footer">
      <span>{labels.uptime} {formatUptime(ov?.uptimeSec ?? ov?.system?.uptimeSec)}</span>
      <span>{labels.expiry} {nodeMeta?.expiry.text || labels.noExpiry}</span>
      <span>{labels.monthlyCost} ¥{nodeMeta?.monthlyCost?.toFixed(2) ?? "—"}</span>
      {checkButton}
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
  const { config, pool, nodes, frameStore, navigate, monitoring, setMonitoring, automatic, idleInterval, activeInterval, updatePreferences, toast } = useApp()
  const [eventsOpen, setEventsOpen] = useState(false)
  const [editingLayout, setEditingLayout] = useState(false)
  const [selectedGroup, setSelectedGroup] = useState("")
  const [onlyExpiring, setOnlyExpiring] = useState(false)
  const [dragId, setDragId] = useState<string | null>(null)
  const [dropId, setDropId] = useState<string | null>(null)
  const fleetView = config.uiFleetView === "list" ? "list" : "cards"
  const cardScale = config.uiFleetCardScale === "compact" || config.uiFleetCardScale === "wide"
    ? config.uiFleetCardScale
    : "comfortable"
  const cardSpans = config.uiFleetCardSpans ?? {}
  const labels = uiConfig.fleet.labels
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

  const orderedNodes = orderFleetNodes(nodes, config.uiFleetOrder)
  const orderedIds = orderedNodes.map((item) => item.id)
  const groups = collectFleetGroups(orderedNodes, labels.ungrouped)
  const activeGroup = selectedGroup && groups.some((g) => g.name === selectedGroup) ? selectedGroup : ""
  const metaById = new Map(pool.nodes.map((entry) => [entry.id, entry]))

  const rows = orderedNodes.map((item) => {
    const cached = telemetryCache.nodes[item.id]
    const ov = cached?.overview
    const risk = summarizeNodeRisk(freshNodes.has(item.id) ? cached?.sharing ?? ov?.sharingSummary : null)
    const pill = frameStore.get(item.id).pill ?? cached?.probeSummary
    const rates = latestFleetRates(cached?.samples ?? [], ov, uiConfig.fleet.maxRateGapMs)
    const expiryUrgent = Boolean(metaById.get(item.id)?.expiry.urgent)
    return { item, cached, ov, risk, pill, rates, expiryUrgent }
  })
  const onlineNodes = rows.filter((r) => r.ov && !r.cached?.lastError).length
  const riskNodes = rows.filter((r) => r.risk.tone === "danger").length
  const storageAlertNodes = rows.filter(
    (r) =>
      r.cached?.storageHealth &&
      ["low_disk_guard", "stale", "near_limit"].includes(r.cached.storageHealth.guardStatus),
  ).length
  const totals = summarizeFleetTotals(
    rows.map((r) => ({
      online: Boolean(r.ov && !r.cached?.lastError),
      rxBps: r.rates.rx,
      txBps: r.rates.tx,
      expiringUrgent: r.expiryUrgent,
    })),
  )
  const expiringFilterOn = onlyExpiring && totals.expiringCount > 0
  const visibleRows = rows.filter((r) => {
    if (expiringFilterOn && !r.expiryUrgent) return false
    if (activeGroup && (r.item.groupName.trim() || labels.ungrouped) !== activeGroup) return false
    return true
  })
  const visibleIds = visibleRows.map((r) => r.item.id)
  const upgradableIds = rows
    .filter((r) => Boolean(r.item.host) && isProbeNode(config.probePolicy, r.item.id) && (r.pill?.caps.status !== "ready" || r.pill.caps.updateAvailable))
    .map((r) => r.item.id)

  function commitOrder(nextOrder: string[]) {
    updatePreferences({ uiFleetOrder: nextOrder })
  }

  function toggleCardSpan(nodeId: string) {
    const next = { ...cardSpans }
    if (next[nodeId] === "wide") {
      delete next[nodeId]
    } else {
      next[nodeId] = "wide"
    }
    updatePreferences({ uiFleetCardSpans: next })
  }

  function resetLayout() {
    updatePreferences({
      uiFleetOrder: [],
      uiFleetCardScale: "comfortable",
      uiFleetCardSpans: {},
    })
    toast(labels.layoutResetToast)
  }

  return (
    <div className="stack fleet-view" style={{ "--spark-hover": uiConfig.monitoring.sparklineHoverMs + "ms" } as React.CSSProperties}>
      <GlassCard className="stack fleet-toolbar-card">
        <div className="toolbar between fleet-summary">
          <div className="row fleet-pills">
            <GlassPill tone="accent">共 {nodes.length} 台托管节点</GlassPill>
            <GlassPill tone={onlineNodes ? "good" : "neutral"} dot>
              {onlineNodes} 台已有快照
            </GlassPill>
            {totals.rxBps != null && totals.txBps != null && (
              <GlassPill title={labels.fleetRate}>
                <ArrowDown size={12} aria-hidden="true" />
                {formatRate(totals.rxBps, true)}
                <span>·</span>
                <ArrowUp size={12} aria-hidden="true" />
                {formatRate(totals.txBps, true)}
              </GlassPill>
            )}
            {totals.expiringCount > 0 && (
              <button
                type="button"
                className="fleet-filter-pill"
                aria-pressed={expiringFilterOn}
                onClick={() => setOnlyExpiring((v) => !v)}
              >
                <GlassPill tone={expiringFilterOn ? "danger" : "warn"} dot>
                  <CalendarDays size={12} aria-hidden="true" />
                  {expiringFilterOn ? labels.expiringFilterActive : labels.expiringSoon(totals.expiringCount)}
                </GlassPill>
              </button>
            )}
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
            <GlassSegmented value={fleetView} aria-label={labels.view}
              onChange={(view) => updatePreferences({ uiFleetView: view })}
              options={[{ value: "cards", label: labels.cards }, { value: "list", label: labels.list }]} />
            {nodes.length > 0 && (
              <GlassButton
                variant={editingLayout ? "pill" : "ghost"}
                aria-pressed={editingLayout}
                onClick={() => setEditingLayout((v) => !v)}
              >
                <LayoutGrid size={14} />
                {editingLayout ? labels.layoutDone : labels.layoutToggle}
              </GlassButton>
            )}
            <GlassButton variant="ghost" onClick={() => setEventsOpen(true)}>{labels.events}</GlassButton>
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
        </div>
        {groups.length >= 2 && (
          <div className="fleet-group-tabs row" role="tablist" aria-label="节点分组筛选">
            <button
              type="button"
              role="tab"
              aria-selected={activeGroup === ""}
              className="fleet-group-tab"
              onClick={() => setSelectedGroup("")}
            >
              {labels.allGroups} ({orderedNodes.length})
            </button>
            {groups.map((group) => (
              <button
                key={group.name}
                type="button"
                role="tab"
                aria-selected={activeGroup === group.name}
                className="fleet-group-tab"
                onClick={() => setSelectedGroup(group.name)}
              >
                {group.name} ({group.count})
              </button>
            ))}
          </div>
        )}
        {editingLayout && (
          <div className="fleet-layout-bar toolbar between">
            <div className="row">
              {fleetView === "cards" && (
                <>
                  <span className="muted">{labels.layoutScale}</span>
                  <GlassSegmented
                    aria-label={labels.layoutScale}
                    value={cardScale}
                    onChange={(uiFleetCardScale) => updatePreferences({ uiFleetCardScale })}
                    options={[...uiConfig.fleet.cardScales]}
                  />
                </>
              )}
              <span className="muted">{labels.dragHint}</span>
            </div>
            <GlassButton variant="ghost" onClick={resetLayout}>
              <RotateCcw size={14} />
              {labels.layoutReset}
            </GlassButton>
          </div>
        )}
      </GlassCard>

      {visibleRows.length ? (
        <div
          className={"fleet-nodes fleet-nodes-" + fleetView}
          data-scale={cardScale}
        >
          {visibleRows.map(({ item }, idx) => (
            <FleetRow
              key={item.id}
              item={item}
              viewMode={fleetView}
              busy={Boolean(busy)}
              fresh={freshNodes.has(item.id)}
              layout={{
                editing: editingLayout,
                span: cardSpans[item.id] === "wide" ? "wide" : "normal",
                canMovePrev: idx > 0,
                canMoveNext: idx < visibleRows.length - 1,
                dragging: dragId === item.id,
                dropTarget: dropId === item.id && dragId !== null && dragId !== item.id,
                onMove: (delta) => commitOrder(moveFleetId(orderedIds, item.id, delta, visibleIds)),
                onToggleSpan: () => toggleCardSpan(item.id),
                onDragStart: (event) => {
                  setDragId(item.id)
                  event.dataTransfer.effectAllowed = "move"
                  event.dataTransfer.setData("text/plain", item.id)
                },
                onDragOver: (event) => {
                  event.preventDefault()
                  event.dataTransfer.dropEffect = "move"
                  if (dropId !== item.id) setDropId(item.id)
                },
                onDrop: (event) => {
                  event.preventDefault()
                  const from = dragId || event.dataTransfer.getData("text/plain")
                  if (from && from !== item.id) commitOrder(reorderFleetIds(orderedIds, from, item.id))
                  setDragId(null)
                  setDropId(null)
                },
                onDragEnd: () => {
                  setDragId(null)
                  setDropId(null)
                },
              }}
            />
          ))}
        </div>
      ) : (
        <GlassEmptyState
          icon={Server}
          title={rows.length ? "当前筛选条件下暂无节点" : "尚未添加托管节点"}
          description={rows.length ? "切换分组或取消临期筛选后可查看全部节点。" : "前往资产管理添加机器，即可在此一屏巡检所有节点状态与三网质量。"}
        >
          {rows.length ? (
            <GlassButton variant="primary" onClick={() => { setSelectedGroup(""); setOnlyExpiring(false) }}>
              显示全部节点
            </GlassButton>
          ) : (
            <GlassButton variant="primary" onClick={() => navigate("assets")}>
              管理机器
            </GlassButton>
          )}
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
