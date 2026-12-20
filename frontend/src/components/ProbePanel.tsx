import { useCallback, useEffect, useRef, useState, type ReactNode } from "react"
import { ArrowRight, Copy, RefreshCw, Route } from "lucide-react"
import { uiConfig } from "../config/uiConfig"
import { useApp } from "../context/AppContext"
import { useNodeFrame } from "../context/nodeFrameStore"
import { api } from "../services/api"
import type { Carrier, ManagedNode, ProbeFrame, WindowId } from "../types/ipc"
import { errorMessage, formatRtt } from "../utils/format"
import { isProbeNode } from "../utils/probePresentation"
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
  const [rows, setRows] = useState<{ node: ManagedNode; frame: ProbeFrame }[]>([])
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState("")
  const generation = useRef(0)
  const text = uiConfig.probeUi
  const ids = nodes.filter((node) => node.host && isProbeNode(config.probePolicy, node.id))
  const nodeKey = JSON.stringify([config.probePolicy.revision, ids.map((node) => [node.id, node.name, node.host, node.servicePort])])
  const refresh = useCallback(async () => {
    const current = ++generation.current
    setLoading(true)
    setError("")
    const links = frameStore.links(ids.map((node) => node.id), () => current !== generation.current)
    const results = await Promise.allSettled(ids.map(async (node) => {
      const frame = await api.fetchProbeHistory({ query: { nodeId: node.id, window: windowId, mode: "sync",
        plotWidthPx: uiConfig.probeUi.comparePlotWidth, requestId: `compare-${current}-${node.id}` } })
      return { node, frame }
    }))
    await links
    if (generation.current !== current) return
    setRows(results.flatMap((result) => result.status === "fulfilled" && result.value ? [result.value] : []))
    const failure = results.find((result) => result.status === "rejected")
    if (failure?.status === "rejected") setError(errorMessage(failure.reason))
    setLoading(false)
  }, [nodeKey, windowId, frameStore])
  useEffect(() => {
    setRows([])
    void refresh()
    return () => { generation.current++ }
  }, [refresh])
  useEffect(() => {
    if (!automatic || !windowVisible || loading) return
    const timer = window.setTimeout(() => void refresh(), uiConfig.monitoring.probeSyncMs)
    return () => window.clearTimeout(timer)
  }, [automatic, windowVisible, loading, refresh])
  return <div className="stack">
    <div className="toolbar between">
      <GlassSegmented<Carrier> aria-label={text.routeAria} value={carrier} onChange={setCarrier} options={text.carriers} />
      <GlassSegmented<WindowId> aria-label={text.compareTitle} value={windowId} onChange={onWindowChange} options={text.windows} />
      <GlassButton loading={loading} onClick={() => void refresh()}><RefreshCw size={14} />{text.refresh}</GlassButton>
    </div>
    {error && <GlassNoticeBanner message={error} onRetry={() => void refresh()} />}
    {rows.length ? <>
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
  const { toast } = useApp()
  const text = uiConfig.probeUi
  const [carrier, setCarrier] = useState<Carrier>("ct")
  const [result, setResult] = useState<TraceResult>()
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState("")
  const generation = useRef(0)
  useEffect(() => {
    generation.current++
    setResult(undefined)
    setLoading(false)
    setError("")
    return () => { generation.current++ }
  }, [node.id, carrier])
  async function trace() {
    const current = ++generation.current
    setLoading(true)
    setResult(undefined)
    setError("")
    try {
      const response = await api.runBidirectionalRouteTrace({ nodeId: node.id, carrier })
      if (generation.current === current) setResult(response)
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
        {side.note && <p className="muted">{side.note}</p>}
        <ol className="probe-route-hops">
          {side.hops.map((hop) => <li key={hop.hop}>
            <b>{hop.hop}</b><span><code>{hop.ip ?? text.unknownHop}</code>{hop.label && <small>{hop.label}</small>}</span>
            <span>{formatRtt(hop.rttMs)}</span>
          </li>)}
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
