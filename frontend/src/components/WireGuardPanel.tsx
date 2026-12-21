import { useCallback, useEffect, useMemo, useRef, useState } from "react"
import { ArrowRight, Network, RefreshCw, ShieldCheck } from "lucide-react"
import { useApp, useResource } from "../context/AppContext"
import { uiConfig } from "../config/uiConfig"
import { useCardReorder, type CardReorderItem } from "../hooks/useCardReorder"
import { api } from "../services/api"
import type { MeshBinding, MeshNode } from "../types/ipc"
import { errorMessage, formatBytes } from "../utils/format"
import { orderFleetItems } from "../utils/fleetPresentation"
import { GlassButton, GlassCard, GlassEmptyState, GlassNoticeBanner, GlassPill, GlassReorderControls } from "./glass"
import "./wireguard.css"

const text = uiConfig.mesh
const tones = { good: "good", warn: "warn", bad: "danger" } as const

function bindingsText(bindings: MeshBinding[]) {
  return bindings.map((binding) => {
    const name = binding.interface || text.unbound
    return binding.detour ? text.detour + " → " + name : name
  }).join(" · ")
}

function MeshCard({ row, names, testing, inspect, itemOrder, showReorder }: {
  row: MeshNode
  names: Map<string, string>
  testing: string | null
  inspect: (nodeId: string) => void
  itemOrder: CardReorderItem
  showReorder: boolean
}) {
  const result = row.dfResult
  const label = names.get(row.nodeId) || row.nodeId
  return <GlassCard className="mesh-node stack" {...itemOrder.cardProps}>
    <div className="toolbar between">
      <h3 className="row"><Network size={16} />{label}</h3>
      <div className="row">
        <GlassButton variant="ghost" disabled={!row.interfaces.length || testing !== null}
          loading={testing === row.nodeId} onClick={() => inspect(row.nodeId)}>
          <ShieldCheck size={15} />{text.df}
        </GlassButton>
        {showReorder && (
          <GlassReorderControls
            itemLabel={label}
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
    </div>
    <div className="mesh-meta row">
      <span>{text.defaultInterface} <b>{row.defaultInterface || text.unavailable}</b></span>
      <span>{text.mtuProbing} <b>{row.mtuProbing ?? text.unavailable}</b></span>
    </div>
    {row.note && <p className="muted">{row.note}</p>}
    {result && <GlassPill tone={result === "passed" ? "good" : result === "failed" ? "danger" : "warn"} dot>
      {result === "unavailable" ? text.dfUnavailable : text[result]}
    </GlassPill>}
    {row.interfaces.map((iface) => <section key={iface.name} className="mesh-interface stack">
      <div className="toolbar between">
        <strong>{iface.name} · <code>{iface.publicKeyPrefix}</code></strong>
        <span>MTU {iface.mtu ?? text.unavailable}</span>
      </div>
      {!iface.peers.length && <p className="muted">{text.noPeers}</p>}
      {iface.peers.map((peer, index) => <div key={peer.publicKeyPrefix + index} className="mesh-peer">
        <div className="row"><ArrowRight size={15} aria-hidden="true" />
          <strong>{peer.linkedNodeId ? names.get(peer.linkedNodeId) : text.peer}</strong>
          <code>{peer.publicKeyPrefix}</code>
        </div>
        <dl>
          <dt>{text.endpoint}</dt><dd>{peer.endpoint || text.noEndpoint}</dd>
          <dt>{text.allowed}</dt><dd>{peer.allowedIps.join(" · ") || text.unavailable}</dd>
          <dt>{text.latest}</dt><dd>{peer.handshakeAgeSec == null ? text.never : peer.handshakeAgeSec + " " + text.secondsAgo}</dd>
          <dt>{text.received} / {text.sent}</dt><dd>{formatBytes(peer.rxBytes)} / {formatBytes(peer.txBytes)}</dd>
        </dl>
      </div>)}
    </section>)}
    {!row.interfaces.length && !row.note && <p className="muted">{text.noInterface}</p>}
    <div className="mesh-checks">
      {row.checks.map(({ kind, status }) => {
        const bindings = kind === "dns" || kind === "outbound" || kind === "reality" ? row.bindings?.[kind] : null
        return <div className="mesh-check" key={kind}>
          <span>{text.checks[kind]}</span>
          <GlassPill tone={tones[status]} dot>{text.status[status]}</GlassPill>
          {bindings?.length ? <small>{bindingsText(bindings)}</small> : null}
        </div>
      })}
    </div>
  </GlassCard>
}

export function WireGuardPanel() {
  const { config, nodes, updatePreferences } = useApp()
  const nodeKey = JSON.stringify(
    [...nodes]
      .sort((a, b) => a.id.localeCompare(b.id))
      .map((node) => [node.id, node.host, node.sshPort]),
  )
  const resource = useResource(() => api.inspectWireguardMesh({}), [nodeKey], {
    localOnly: true, cacheKey: "wireguard:" + nodeKey, staleMs: uiConfig.monitoring.remoteSyncMs,
  })
  const rows = useMemo(
    () => orderFleetItems(resource.data ?? [], (row) => row.nodeId, config.uiFleetOrder),
    [resource.data, config.uiFleetOrder],
  )
  const allNodeIds = useMemo(() => {
    const ids = nodes.map((node) => node.id)
    for (const row of rows) {
      if (!ids.includes(row.nodeId)) ids.push(row.nodeId)
    }
    return ids
  }, [nodes, rows])
  const visibleIds = rows.map((row) => row.nodeId)
  const reorder = useCardReorder({
    allIds: allNodeIds,
    onCommit: (uiFleetOrder) => updatePreferences({ uiFleetOrder }),
    enabled: rows.length > 1,
  })
  const [testing, setTesting] = useState<string | null>(null)
  const [error, setError] = useState("")
  const generation = useRef(0)
  const names = new Map(nodes.map((node) => [node.id, node.name]))
  const inspect = useCallback(async (testNodeId?: string) => {
    const current = ++generation.current
    setTesting(testNodeId ?? "")
    setError("")
    try {
      const results = await api.inspectWireguardMesh({ testNodeId })
      if (generation.current === current) resource.setData(results)
    } catch (err) {
      if (generation.current === current) setError(errorMessage(err))
    } finally {
      if (generation.current === current) setTesting(null)
    }
  }, [resource.setData])
  useEffect(() => () => { generation.current++ }, [nodeKey])

  return <div className="stack mesh-panel">
    <div className="toolbar between">
      <h2 className="row"><ShieldCheck size={18} />{text.inspect}</h2>
      <GlassButton loading={testing === "" || resource.loading} disabled={testing !== null || resource.loading} onClick={() => void inspect()}>
        <RefreshCw size={15} />{text.refresh}
      </GlassButton>
    </div>
    {(error || resource.error) && <GlassNoticeBanner message={error || resource.error} onRetry={() => void inspect()} />}
    {!rows.length && !error && <GlassEmptyState icon={Network} title={testing === null && !resource.loading ? text.empty : text.loading} />}
    <div className="mesh-nodes">
      {rows.map((row) => (
        <MeshCard
          key={row.nodeId}
          row={row}
          names={names}
          testing={testing}
          inspect={inspect}
          itemOrder={reorder.item(row.nodeId, visibleIds)}
          showReorder={rows.length > 1}
        />
      ))}
    </div>
  </div>
}
