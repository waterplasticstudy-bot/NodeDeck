import { Database, Trash2 } from "lucide-react"
import { useAction, useApp } from "../context/AppContext"
import { useTelemetryCache } from "../context/nodeFrameStore"
import { formatBytes, formatRelativeAge } from "../utils/format"
import { GlassButton, GlassProgressBar } from "./glass"
import "../views/audit.css"

export function LocalCachePanel() {
  const { frameStore, node, nodes, constants, clearTelemetryCache, confirm, toast } = useApp()
  const cache = useTelemetryCache(frameStore)
  const { busy, run } = useAction()
  const entries = Object.values(cache.nodes)
  const counts = entries.map((entry) =>
    entry.samples.reduce((sum, sample) => sum + 1 + (sample.slotPoints?.length ?? 0), 0))
  const points = counts.reduce((total, count) => total + count, 0)
  const encoder = new TextEncoder()
  const rawNodeBytes = entries.map((entry) => encoder.encode(JSON.stringify(entry)).length)
  const rawSum = rawNodeBytes.reduce((sum, bytes) => sum + bytes, 0)
  const totalBytes = entries.length === 0 ? 0 : cache.cacheBytes > 0 ? cache.cacheBytes : rawSum
  const nodeBytes =
    rawSum > 0 && totalBytes > 0
      ? rawNodeBytes.map((bytes, index) =>
          index === rawNodeBytes.length - 1
            ? Math.max(0, totalBytes - rawNodeBytes.slice(0, -1).reduce((s, b) => s + Math.round((b / rawSum) * totalBytes), 0))
            : Math.round((bytes / rawSum) * totalBytes),
        )
      : rawNodeBytes
  const limit = constants.remoteV3MaxBytes

  async function clear(scope: "node" | "all") {
    const target = scope === "node" ? node?.id : null
    if (scope === "node" && !target) return
    const accepted = await confirm({
      title: scope === "node" ? `清空 ${node?.name} 的本机缓存？` : "清空全部本机缓存？",
      message: "将移除本机快照与曲线缓存。VPS 远端历史和节点配置保留，开启监测后会在下一采集周期重新填充。",
      confirmLabel: "清空本机缓存",
      danger: true,
    })
    if (!accepted) return
    await run(scope, async () => {
      const before = cache.cacheBytes
      const after = await clearTelemetryCache(target)
      toast(`本机缓存已清空 · 释放 ${formatBytes(Math.max(0, before - after.cacheBytes))}`)
    })
  }

  return (
    <section className="subcard stack local-cache-panel" aria-label="本机缓存">
      <div className="toolbar between">
        <strong className="row"><Database size={15} />本机缓存</strong>
        <span className="mono">{formatBytes(totalBytes)} / {formatBytes(limit)}</span>
      </div>
      <GlassProgressBar value={limit ? totalBytes / limit * 100 : 0} tone="accent" />
      <p className="muted audit-storage-sub">{entries.length} 个节点 · {points.toLocaleString()} 个采样点</p>
      {entries.length > 0 ? (
        <ul className="local-cache-list">
          {entries.map((entry, index) => (
            <li key={entry.nodeId}>
              <div className="stack">
                <span>{nodes.find((item) => item.id === entry.nodeId)?.name ?? entry.nodeId}</span>
                <span className="muted audit-storage-sub">
                  {counts[index]!.toLocaleString()} 点 · {formatRelativeAge(entry.updatedAtMs)}
                </span>
              </div>
              <span className="muted mono" title="按磁盘缓存总量同源拆分">
                {formatBytes(nodeBytes[index])}
              </span>
            </li>
          ))}
        </ul>
      ) : <p className="muted">本机缓存为空</p>}
      <div className="toolbar local-cache-actions">
        <GlassButton variant="ghost" disabled={!node || Boolean(busy)} loading={busy === "node"} onClick={() => void clear("node")}>
          <Trash2 size={14} />清空当前节点
        </GlassButton>
        <GlassButton variant="danger" disabled={!entries.length || Boolean(busy)} loading={busy === "all"} onClick={() => void clear("all")}>
          <Trash2 size={14} />清空全部本机缓存
        </GlassButton>
      </div>
    </section>
  )
}
