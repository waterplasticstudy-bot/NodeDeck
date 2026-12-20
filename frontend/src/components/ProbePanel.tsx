import { useCallback, useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from "react"
import { ArrowRight, Copy, RefreshCw, Route } from "lucide-react"
import { uiConfig } from "../config/uiConfig"
import { useApp, useResource } from "../context/AppContext"
import { useNodeFrame } from "../context/nodeFrameStore"
import { api } from "../services/api"
import type { Carrier, ManagedNode, ProbeProto, WindowId } from "../types/ipc"
import { errorMessage, formatRtt } from "../utils/format"
import { collapseTrailingHops, isProbeNode, protocolFrame, recommendedLines } from "../utils/probePresentation"
import { GlassButton, GlassCard, GlassEmptyState, GlassNoticeBanner, GlassPill, GlassSegmented } from "./glass"
import { GlassProbeComparisonChart } from "./glass/Charts"
import "./probe-panel.css"

type Subview = "single" | "compare" | "route"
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
  const { nodes, config, frameStore, automatic, windowVisible } = useApp()
  const [carrier, setCarrier] = useState<Carrier>("ct")
  const [proto, setProto] = useState<ProbeProto | "primary">("primary")
  const text = uiConfig.probeUi
  const ids = nodes.filter((node) => node.host && isProbeNode(config.probePolicy, node.id))
  const nodeKey = JSON.stringify([config.probePolicy.revision, ids.map((node) => [node.id, node.name, node.host, node.servicePort])])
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
          return <GlassCard key={node.id} className="stack">
            <h3>{node.name}{sample && " · " + sample.effectiveProto.toUpperCase()}</h3>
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

export function ProbePanel({ node, windowId, onWindowChange, children }: {
  node: ManagedNode; windowId: WindowId; onWindowChange: (window: WindowId) => void; children: ReactNode
}) {
  const [subview, setSubview] = useState<Subview>("single")
  return <div className="stack probe-panel">
    <LinkStages node={node} />
    <GlassSegmented<Subview> aria-label={uiConfig.probeUi.compareTitle} value={subview} onChange={setSubview} options={uiConfig.probeUi.subviews} />
    {subview === "single" ? children : subview === "compare"
      ? <ProbeComparison windowId={windowId} onWindowChange={onWindowChange} /> : <RouteTrace key={node.id} node={node} />}
  </div>
}
