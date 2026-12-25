import { useCallback, useEffect, useState } from "react"
import { RefreshCw, Route } from "lucide-react"
import { uiConfig } from "../config/uiConfig"
import { useApp, useResource } from "../context/AppContext"
import { api } from "../services/api"
import type { ManagedNode, RelayGroup, RelayStatus } from "../types/ipc"
import { formatDateTime } from "../utils/format"
import { relayAlert, relayTone } from "../utils/relayHealth"
import { GlassButton, GlassCard, GlassNoticeBanner, GlassPill } from "./glass"

const text = uiConfig.relayHealth

function RelayRow({ node, landing, report }: {
  node: ManagedNode
  landing: ManagedNode
  report: (nodeId: string, status?: RelayStatus) => void
}) {
  const { automatic, windowVisible, switching } = useApp()
  const { data, error, loading, reload } = useResource(
    () => api.inspectRelayHealth({ nodeId: node.id, landingId: landing.id }),
    [automatic],
    {
      cacheKey: "relay:" + JSON.stringify([node.id, node.host, node.engineProfile.configPath,
        landing.id, landing.host, landing.servicePort]),
      enabled: windowVisible && !switching,
      paused: !automatic,
      staleMs: text.intervalMs,
    },
  )
  const status = error ? "unverified" : data?.status
  useEffect(() => report(node.id, status), [node.id, status, report])
  return <div className="row">
    <strong>{node.name}</strong>
    <GlassPill tone={relayTone(status)} dot>
      {status ? text.status[status] : loading ? text.loading : text.idle}
    </GlassPill>
    {data && !error && <small className="muted">{formatDateTime(data.checkedAt)}</small>}
    <GlassButton variant="ghost" loading={loading} disabled={switching}
      aria-label={text.retry + " " + node.name} onClick={() => void reload()}>
      {!loading && <RefreshCw size={14} />}{status ? text.retry : text.check}
    </GlassButton>
  </div>
}

function RelayCard({ group }: { group: RelayGroup }) {
  const { nodes } = useApp()
  const [states, setStates] = useState<Record<string, RelayStatus | undefined>>({})
  const report = useCallback((id: string, status?: RelayStatus) => {
    setStates(previous => previous[id] === status ? previous : { ...previous, [id]: status })
  }, [])
  const landing = nodes.find(n => n.id === group.landingId)
  if (!landing) return null
  const alert = relayAlert(states[landing.id], group.frontIds.map(id => states[id]))
  return <GlassCard className="stack">
    <div className="toolbar between">
      <h2 className="row"><Route size={18} />{text.title}</h2>
      <RelayRow node={landing} landing={landing} report={report} />
    </div>
    <div className="toolbar between" aria-live="polite">
      {nodes.filter(n => group.frontIds.includes(n.id)).map(n =>
        <RelayRow key={n.id} node={n} landing={landing} report={report} />)}
    </div>
    {alert ? <GlassNoticeBanner message={text[alert]} tone={alert === "shared" ? "warn" : "danger"} />
      : <small className="muted">{text.scope}</small>}
  </GlassCard>
}

export function RelayHealthPanel() {
  const { pool } = useApp()
  return pool.relayGroups.map(group => <RelayCard key={JSON.stringify(group)} group={group} />)
}
