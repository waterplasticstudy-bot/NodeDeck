import { useCallback, useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from "react"
import { Activity, ArrowRight, Copy, RefreshCw, Route } from "lucide-react"
import { uiConfig } from "../config/uiConfig"
import { useApp, useResource } from "../context/AppContext"
import { useNodeFrame } from "../context/nodeFrameStore"
import { useCardReorder } from "../hooks/useCardReorder"
import { api } from "../services/api"
import type { Carrier, FleetPacketLossReport, ManagedNode, PacketLossLeg, ProbeProto, WindowId } from "../types/ipc"
import { errorMessage, formatRtt } from "../utils/format"
import { collapseTrailingHops, isProbeNode, packetLossBucketView, protocolFrame, recommendedLines } from "../utils/probePresentation"
import { GlassButton, GlassCard, GlassEmptyState, GlassNoticeBanner, GlassPill, GlassReorderControls, GlassSegmented } from "./glass"
import { GlassProbeComparisonChart } from "./glass/Charts"
import "./probe-panel.css"

type Subview = typeof uiConfig.probeUi.subviews[number]["value"]
type TraceResult = Awaited<ReturnType<typeof api.runBidirectionalRouteTrace>>

function LinkStages({ node }: { node: ManagedNode }) {
  const { frameStore } = useApp()
  const frame = useNodeFrame(frameStore, node.id)
  const link = frame.localLinkLatency
  const tunnelRtt = frame.cached?.overview?.wgRttMs
  const text = uiConfig.probeUi
  return <GlassCard className="probe-link-stages">
    <div><span className="muted">{text.local}</span><strong>{link?.directBypassVerified ? formatRtt(link.tcpHandshakeMs) : text.localPending}</strong>
      {link?.directNote && <small className="muted">{link.directNote}</small>}</div>
    <ArrowRight aria-hidden="true" />
    <div><span className="muted">{text.current}</span><strong>{node.name}</strong></div>
    <ArrowRight aria-hidden="true" />
    <div><span className="muted">{text.tunnel}</span><strong>{tunnelRtt == null ? text.tunnelPending : formatRtt(tunnelRtt)}</strong></div>
  </GlassCard>
}

function ProbeComparison({ windowId, onWindowChange }: { windowId: WindowId; onWindowChange: (window: WindowId) => void }) {
  const { nodes, config, frameStore, automatic, windowVisible, updatePreferences } = useApp()
  const [carrier, setCarrier] = useState<Carrier>("ct")
  const [proto, setProto] = useState<ProbeProto | "primary">("primary")
  const text = uiConfig.probeUi
  const ids = nodes.filter((node) => node.host && isProbeNode(config.probePolicy, node.id))
  const nodeKey = JSON.stringify([
    config.probePolicy.revision,
    [...ids]
      .sort((a, b) => a.id.localeCompare(b.id))
      .map((node) => [node.id, node.name, node.host, node.servicePort]),
  ])
  const subscribe = useCallback((listener: () => void) => {
    const stops = ids.map(node => frameStore.subscribe(node.id, listener))
    return () => stops.forEach(stop => stop())
  }, [frameStore, nodeKey])
  useSyncExternalStore(subscribe, () => ids.map(node => frameStore.get(node.id).version).join(","))
  const { loading, error, reload: refresh } = useResource(async () => {
    await Promise.all(ids.map(async (node) => {
      if (!frameStore.get(node.id).probe[windowId]) {
        await frameStore.history(node.id, windowId, "probe", "cacheOnly", text.comparePlotWidth)
      }
      const entry = frameStore.get(node.id).probe[windowId]
      if (!entry || Date.now() - entry.syncedAt >= uiConfig.monitoring.probeSyncMs) {
        await frameStore.history(node.id, windowId, "probe", "sync", text.comparePlotWidth)
      }
    }))
    await frameStore.links(ids.filter((node) => !frameStore.get(node.id).localLinkLatency).map((node) => node.id))
  }, [nodeKey, windowId], { localOnly: true, cacheKey: "comparison:" + nodeKey + windowId })
  const lastWindow = useRef(windowId)
  const rowsFor = (window: WindowId) => ids.flatMap((node) => {
    const frame = frameStore.get(node.id).probe[window]?.frame
    return frame ? [{ node, frame: proto === "primary" ? frame : protocolFrame(frame, proto) }] : []
  })
  const current = rowsFor(windowId)
  const rows = current.length ? current : rowsFor(lastWindow.current)
  const visibleIds = rows.map(({ node }) => node.id)
  const reorder = useCardReorder({
    allIds: nodes.map((item) => item.id),
    onCommit: (uiFleetOrder) => updatePreferences({ uiFleetOrder }),
    enabled: rows.length > 1,
  })
  useEffect(() => { if (current.length) lastWindow.current = windowId }, [windowId, current.length])
  const recommended = recommendedLines(rows)
  useEffect(() => {
    if (!automatic || !windowVisible || loading) return
    const timer = window.setTimeout(() => void refresh(), uiConfig.monitoring.probeSyncMs)
    return () => window.clearTimeout(timer)
  }, [automatic, windowVisible, loading, refresh])
  return <div className="stack">
    <div className="toolbar between">
      <GlassSegmented<Carrier> aria-label={text.routeAria} value={carrier} onChange={setCarrier} options={text.carriers} />
      <GlassSegmented<WindowId> aria-label={text.compareTitle} value={windowId} onChange={onWindowChange} options={text.windows} />
      <GlassSegmented<ProbeProto | "primary"> aria-label={text.protocol} value={proto} onChange={setProto}
        options={[{ value: "primary", label: text.primaryProtocol }, ...text.protocolViews.filter((item) => item.value !== "both") as {value: ProbeProto; label: string}[]]} />
      <GlassButton loading={loading} onClick={() => void refresh()}><RefreshCw size={14} />{text.refresh}</GlassButton>
    </div>
    {error && <GlassNoticeBanner message={error} onRetry={() => void refresh()} />}
    {rows.length ? <>
      <GlassCard className="probe-matrix-scroll"><table className="probe-matrix">
        <thead><tr><th>{text.current}</th>{text.carriers.map((item) => <th key={item.value}>{item.label}</th>)}<th>{text.local}</th><th>{text.tunnel}</th></tr></thead>
        <tbody>{rows.map(({ node, frame }) => <tr key={node.id}><th>{node.name}</th>
          {text.carriers.map(({ value, label }) => <td key={value} data-label={label} data-best={recommended[value] === node.id || undefined}>
            {formatRtt(frame.carriers[value].sample?.rttAvg)}
            {recommended[value] === node.id && <small>{text.recommended}</small>}
            <small>{frame.carriers[value].score == null ? "—" : `${frame.carriers[value].score}${text.scoreUnit}`}</small>
          </td>)}
          <td data-label={text.local}>{frameStore.get(node.id).localLinkLatency?.directBypassVerified
            ? formatRtt(frameStore.get(node.id).localLinkLatency?.tcpHandshakeMs) : text.localPending}</td>
          <td data-label={text.tunnel}>{formatRtt(frameStore.get(node.id).cached?.overview?.wgRttMs)}</td>
        </tr>)}</tbody>
      </table></GlassCard>
      <GlassProbeComparisonChart rows={rows} carrier={carrier} />
      <div className="probe-comparison-cards">
        {rows.map(({ node, frame }) => {
          const sample = frame.carriers[carrier].sample
          const link = frameStore.get(node.id).localLinkLatency
          const itemOrder = reorder.item(node.id, visibleIds)
          return <GlassCard key={node.id} className="stack" {...itemOrder.cardProps}>
            <div className="row between">
              <h3>{node.name}{sample && " · " + sample.effectiveProto.toUpperCase()}</h3>
              {rows.length > 1 && (
                <GlassReorderControls
                  itemLabel={node.name}
                  orientation="horizontal"
                  canMovePrev={itemOrder.canMovePrev}
                  canMoveNext={itemOrder.canMoveNext}
                  onMovePrev={itemOrder.movePrev}
                  onMoveNext={itemOrder.moveNext}
                  onHandleDragStart={itemOrder.handleDragStart}
                  onHandleDragEnd={itemOrder.handleDragEnd}
                />
              )}
            </div>
            <dl className="probe-comparison-facts">
              <div><dt>{text.average}</dt><dd>{formatRtt(sample?.rttAvg)}</dd></div>
              <div><dt>{text.p95}</dt><dd>{formatRtt(sample?.rttP95)}</dd></div>
              <div><dt>{text.jitter}</dt><dd>{formatRtt(sample?.jitterMs)}</dd></div>
              <div><dt>{text.loss}</dt><dd>{sample?.lossPct == null ? "—" : `${sample.lossPct.toFixed(1)}%`}</dd></div>
              <div><dt>{text.retrans}</dt><dd>{frame.tcpCurrentPct == null ? "—" : `${frame.tcpCurrentPct.toFixed(1)}%`}</dd></div>
              <div><dt>{text.local}</dt><dd>{link?.directBypassVerified ? formatRtt(link.tcpHandshakeMs) : text.localPending}</dd></div>
            </dl>
          </GlassCard>
        })}
      </div>
    </> : <GlassEmptyState title={loading ? text.loading : text.empty} icon={Route} />}
  </div>
}

function RouteTrace({ node }: { node: ManagedNode }) {
  const { toast, viewCache } = useApp()
  const text = uiConfig.probeUi
  const [carrier, setCarrier] = useState<Carrier>("ct")
  const [result, setResult] = useState<TraceResult>()
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState("")
  const generation = useRef(0)
  const cacheKey = "route:" + JSON.stringify([node.id, node.host, node.sshPort, carrier])
  useEffect(() => {
    generation.current++
    setResult(viewCache.get<TraceResult>(cacheKey).data)
    setLoading(false)
    setError("")
    return () => { generation.current++ }
  }, [cacheKey, viewCache])
  async function trace() {
    const current = ++generation.current
    setLoading(true)
    setError("")
    try {
      const outboundKey = "route-outbound:" + JSON.stringify([node.id, node.host, node.sshPort])
      const outbound = viewCache.get<TraceResult["outbound"]>(outboundKey)
      const reuse = !!outbound.data && Date.now() - outbound.updatedAt < text.routeCacheMs
      const response = await api.runBidirectionalRouteTrace({ nodeId: node.id, carrier, skipLocalOutbound: reuse })
      if (generation.current === current) {
        setResult(response)
        viewCache.set(cacheKey, response)
        if (!response.outboundReused) viewCache.set(outboundKey, response.outbound)
      }
    } catch (err) {
      if (generation.current === current) setError(errorMessage(err))
    } finally {
      if (generation.current === current) setLoading(false)
    }
  }
  async function copy() {
    try {
      await navigator.clipboard.writeText(result?.endpoint || `${node.host.includes(":") ? `[${node.host}]` : node.host}:${node.servicePort}`)
      toast(text.copied, "good")
    } catch (err) { toast(errorMessage(err), "danger") }
  }
  return <div className="stack">
    <div className="toolbar between">
      <GlassSegmented<Carrier> aria-label={text.routeAria} value={carrier} onChange={setCarrier} options={text.carriers} />
      <div className="row"><GlassButton onClick={() => void copy()}><Copy size={14} />{text.routeCopy}</GlassButton>
        <GlassButton variant="primary" loading={loading} onClick={() => void trace()}><Route size={14} />{text.routeStart}</GlassButton></div>
    </div>
    {error && <GlassNoticeBanner message={error} onRetry={() => void trace()} />}
    {result ? <div className="probe-route-columns">
      {([ [text.routeForward, result.outbound], [text.routeReverse, result.inbound] ] as const).map(([title, side]) => <GlassCard key={title} className="stack">
        <h3>{title}</h3><GlassPill>{side.summary}</GlassPill>
        <p className="muted">{side.target}</p>
        {side === result.outbound && <GlassPill tone={side.tunDetected === false ? "good" : "warn"}>
          {side.tunDetected == null ? text.routeUnknown : side.tunDetected ? text.tun : text.physical}
        </GlassPill>}
        {side === result.outbound && result.outboundReused && <GlassPill>{text.routeReused}</GlassPill>}
        {side.note && <p className="muted">{side.note}</p>}
        <ol className="probe-route-hops">
          {collapseTrailingHops(side.hops).hops.map((hop) => <li key={hop.hop}>
            <b>{hop.hop}</b><span><code>{hop.ip ?? text.unknownHop}</code>{hop.label && <small>{hop.label}</small>}</span>
            <span>{formatRtt(hop.rttMs)}</span>
          </li>)}
          {collapseTrailingHops(side.hops).trailing && <li className="muted">
            {collapseTrailingHops(side.hops).trailing!.from}–{collapseTrailingHops(side.hops).trailing!.to} {text.trailingHops}
          </li>}
        </ol>
      </GlassCard>)}
    </div> : <GlassEmptyState title={text.routePending} icon={Route} />}
  </div>
}

function PacketLossLegCell({ leg, sizes, outbound = false }: { leg: PacketLossLeg | null; sizes: number[]; outbound?: boolean }) {
  const text = uiConfig.probeUi.packetLoss
  if (!leg) return <td className="muted">{text.unavailable}</td>
  return <td>
    <div className="packet-loss-buckets">{sizes.map((size) => {
      const bucket = leg.buckets.find((item) => item.sizeBytes === size)
      const view = packetLossBucketView(bucket, text)
      return <div key={size} className="packet-loss-bucket" data-tone={view.tone}
        tabIndex={0} title={view.tooltip} aria-label={`${text.size(size)} · ${view.metric} · ${view.tooltip}`}>
        <small>{text.size(size)}</small><strong>{view.metric}</strong>
        {bucket?.mtuBlocked && <GlassPill tone="danger">{text.mtuBlocked}</GlassPill>}
        {bucket?.error && <small className="packet-loss-error">{bucket.error}</small>}
      </div>
    })}</div>
    <div className="packet-loss-leg-detail">
      <code>{leg.target}</code>{leg.interface && <span>{leg.interface}</span>}
      {outbound && <GlassPill tone={leg.bypassVerified ? "good" : "warn"}>
        {leg.bypassVerified ? text.bypassVerified : text.bypassPending}
      </GlassPill>}
      {leg.note && <small>{leg.note}</small>}
    </div>
  </td>
}

function PacketLossComparison() {
  const { config, nodes, toast, viewCache } = useApp()
  const text = uiConfig.probeUi.packetLoss
  const policy = config.probePolicy
  const participants = nodes.filter((node) =>
    node.host.trim() && node.topologyRole !== "gateway" && isProbeNode(policy, node.id))
  const scope = "packet-loss:" + JSON.stringify([policy.revision, policy.enabled,
    participants.map((node) => [node.id, node.name, node.host, node.sshPort, node.servicePort,
      config.monitoring?.bindingIds?.[node.id], policy.egressInterfaces?.[node.id]])])
  const optionsKey = scope + ":options"
  const subscribeOptions = useCallback((listener: () => void) => viewCache.subscribe(optionsKey, listener), [optionsKey, viewCache])
  const options = useSyncExternalStore(subscribeOptions,
    () => viewCache.get<{ carrier: Carrier; count: number }>(optionsKey)).data
  const carrier = options?.carrier ?? policy.primary ?? text.defaultCarrier
  const count = options?.count ?? text.defaultCount
  const cacheKey = scope + JSON.stringify([carrier, count])
  const subscribe = useCallback((listener: () => void) => viewCache.subscribe(cacheKey, listener), [cacheKey, viewCache])
  const { data: report, loading, error } = useSyncExternalStore(subscribe, () => viewCache.get<FleetPacketLossReport>(cacheKey))
  const run = () => viewCache.refresh(cacheKey, async () => {
    try { return await api.runFleetPacketLossTest({ carrier, count }) }
    catch (err) { throw new Error(errorMessage(err)) }
  })
  async function copy(endpoint: string) {
    try { await navigator.clipboard.writeText(endpoint); toast(uiConfig.probeUi.copied, "good") }
    catch (err) { toast(errorMessage(err), "danger") }
  }
  return <div className="stack packet-loss-comparison" aria-busy={loading}>
    <div className="toolbar between">
      <GlassSegmented<Carrier> aria-label={text.carrierLabel} value={carrier} disabled={loading} options={uiConfig.probeUi.carriers}
        onChange={(next) => viewCache.set(optionsKey, { carrier: next, count })} />
      <GlassSegmented<number> aria-label={text.countLabel} value={count} disabled={loading} options={text.countOptions}
        onChange={(next) => viewCache.set(optionsKey, { carrier, count: next })} />
      <GlassButton variant="primary" loading={loading} disabled={!participants.length} onClick={() => void run()}>
        <Activity aria-hidden="true" />{text.start}
      </GlassButton>
    </div>
    <p className="muted packet-loss-hint" role="status">{loading ? text.running : text.hint}</p>
    {error && <GlassNoticeBanner message={error} onRetry={() => void run()} />}
    {report?.diagnostics.map((message, index) => <GlassNoticeBanner key={`${index}-${message}`} tone="warn" message={message} />)}
    {report?.rows.length ? <>
      <small className="muted">{text.testedAt} · {new Date(report.testedAtMs).toLocaleString()}</small>
      <GlassCard className="packet-loss-scroll" tabIndex={0} role="region" aria-label={text.carrierLabel}>
        <table className="packet-loss-table">
          <thead><tr><th scope="col">{text.node}</th><th scope="col">{text.outbound}</th><th scope="col">{text.inbound}</th><th scope="col">{text.wireguard}</th></tr></thead>
          <tbody>{report.rows.map((row) => <tr key={row.nodeId} data-best={report.bestNodeId === row.nodeId || undefined}>
            <th scope="row"><strong>{row.nodeName}</strong>
              {report.bestNodeId === row.nodeId && <GlassPill tone="good">{uiConfig.probeUi.recommended}</GlassPill>}
              {row.endpoint && <GlassButton variant="ghost" onClick={() => void copy(row.endpoint)}
                title={text.copy} aria-label={`${text.copy} ${row.endpoint}`}>
                <code>{row.endpoint}</code><Copy aria-hidden="true" />
              </GlassButton>}
              {row.error && <small className="packet-loss-error">{row.error}</small>}
            </th>
            <PacketLossLegCell leg={row.outbound} sizes={text.publicSizes} outbound />
            <PacketLossLegCell leg={row.inbound} sizes={text.publicSizes} />
            <PacketLossLegCell leg={row.wireguard} sizes={text.wireguardSizes} />
          </tr>)}</tbody>
        </table>
      </GlassCard>
    </> : !loading && !error && <GlassEmptyState title={report || !participants.length ? uiConfig.probeUi.empty : text.pending} icon={Activity} />}
  </div>
}

export function ProbePanel({ node, windowId, onWindowChange, children }: {
  node: ManagedNode; windowId: WindowId; onWindowChange: (window: WindowId) => void; children: ReactNode
}) {
  const [subview, setSubview] = useState<Subview>("single")
  return <div className="stack probe-panel">
    <LinkStages node={node} />
    <GlassSegmented<Subview> aria-label={uiConfig.probeUi.compareTitle} value={subview} onChange={setSubview} options={uiConfig.probeUi.subviews} />
    {subview === "single" ? children : subview === "compare"
      ? <ProbeComparison windowId={windowId} onWindowChange={onWindowChange} /> : subview === "route"
        ? <RouteTrace key={node.id} node={node} /> : <PacketLossComparison />}
  </div>
}
