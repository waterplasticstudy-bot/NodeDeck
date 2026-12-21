import type { JsonValue, ManagedNode, Overview, ProbeHeatSlot, TelemetrySample } from "../types/ipc"

type HeatLevel = "empty" | "good" | "yellow" | "orange" | "danger"

export function detectDistro(os?: string | null) {
  const name = os?.toLowerCase() ?? ""
  if (name.includes("ubuntu")) return "ubuntu"
  if (name.includes("alpine")) return "alpine"
  if (name.includes("debian")) return "debian"
  return "linux"
}

export function formatBandwidth(mbps?: number | null) {
  if (mbps == null || !Number.isFinite(mbps) || mbps <= 0) return "—"
  return mbps >= 1000 ? mbps / 1000 + " Gbps" : mbps + " Mbps"
}

export function formatUptimeCompact(sec?: number | null) {
  if (sec == null || !Number.isFinite(sec) || sec < 0) return "—"
  const minutes = Math.floor(sec / 60)
  const hours = Math.floor(minutes / 60)
  if (hours >= 24) return Math.floor(hours / 24) + " 天"
  if (hours) return hours + " 小时"
  if (minutes) return minutes + " 分钟"
  return Math.floor(sec) + " 秒"
}

export function heatLevel(value: number | null | undefined, thresholds: readonly number[]): HeatLevel {
  if (value == null || !Number.isFinite(value)) return "empty"
  if (value <= thresholds[0]!) return "good"
  if (value <= thresholds[1]!) return "yellow"
  if (value <= thresholds[2]!) return "orange"
  return "danger"
}

export function recentHeatSlots(slots: ProbeHeatSlot[], count: number) {
  const recent = slots.slice(-count)
  const padding = Array.from({ length: count - recent.length }, () => null)
  return [...padding, ...recent]
}

function objectValue(value: JsonValue | undefined): Record<string, JsonValue> {
  return value && typeof value === "object" && !Array.isArray(value) ? value : {}
}

export function wireguardSummary(overview?: Overview | null) {
  const tunnel = objectValue(overview?.wgTunnel ?? overview?.network.wireguard)
  const interfaces = Array.isArray(tunnel.interfaces) ? tunnel.interfaces.map(objectValue) : [tunnel]
  const peers = interfaces.flatMap((item) => Array.isArray(item.peers) ? item.peers.map(objectValue) : [])
  const ages = peers.map((peer) => peer.handshakeAgeSec ?? peer.latestHandshakeSec)
  const rawAge = tunnel.handshakeAgeSec ?? ages[0]
  const rawRtt = overview?.wgRttMs ?? tunnel.rttMs ?? tunnel.latencyMs
  return {
    present: Boolean(tunnel.interface || interfaces.some((item) => item.name)),
    name: typeof tunnel.interface === "string" ? tunnel.interface : String(interfaces[0]?.name ?? ""),
    ages,
    ageSec: typeof rawAge === "number" ? rawAge : undefined,
    rttMs: typeof rawRtt === "number" ? rawRtt : undefined,
  }
}

export function isWireguardGateway(node: ManagedNode, overview?: Overview | null) {
  if (!overview || overview.singbox?.installed || overview.singbox?.active) return false
  return /wireguard/i.test(node.assetDetails?.serviceName ?? "") || wireguardSummary(overview).present
}

export function latestFleetRates(samples: TelemetrySample[], overview: Overview | null | undefined, maxGapMs: number) {
  const valid = (value?: number) => value != null && Number.isFinite(value) && value >= 0
  const recent = (key: "rx" | "tx", current?: number) => {
    if (valid(current)) return current
    for (let index = samples.length - 1; index >= 0; index--) {
      if (samples.at(-1)!.time - samples[index]!.time > maxGapMs) break
      const rate = samples[index]?.[key]
      if (valid(rate)) return rate
    }
    return undefined
  }
  return {
    rx: recent("rx", overview?.network.rxBps),
    tx: recent("tx", overview?.network.txBps),
  }
}

export function deriveResetDay(
  explicit?: number | null,
  expiresAt?: string | null,
  resetDate?: string | null,
) {
  if (typeof explicit === "number" && Number.isInteger(explicit) && explicit >= 1 && explicit <= 31) {
    return explicit
  }
  for (const candidate of [resetDate, expiresAt]) {
    const trimmed = String(candidate ?? "").trim()
    if (trimmed.length >= 10) {
      const day = Number.parseInt(trimmed.slice(8, 10), 10)
      if (Number.isInteger(day) && day >= 1 && day <= 31) return day
    }
  }
  return 1
}

export function summarizeFleetTotals(items: Array<{
  online: boolean
  rxBps?: number
  txBps?: number
  expiringUrgent?: boolean
}>) {
  let rxBps = 0
  let txBps = 0
  let hasRate = false
  let expiringCount = 0
  for (const item of items) {
    if (item.expiringUrgent) expiringCount += 1
    if (!item.online) continue
    if (typeof item.rxBps === "number" && Number.isFinite(item.rxBps) && item.rxBps >= 0) {
      rxBps += item.rxBps
      hasRate = true
    }
    if (typeof item.txBps === "number" && Number.isFinite(item.txBps) && item.txBps >= 0) {
      txBps += item.txBps
      hasRate = true
    }
  }
  return {
    rxBps: hasRate ? rxBps : undefined,
    txBps: hasRate ? txBps : undefined,
    expiringCount,
  }
}

export function orderFleetItems<T>(
  items: readonly T[],
  getId: (item: T) => string,
  order?: readonly string[] | null,
): T[] {
  if (!order?.length) return [...items]
  const byId = new Map(items.map((item) => [getId(item), item]))
  const ordered: T[] = []
  const seen = new Set<string>()
  for (const id of order) {
    const match = byId.get(id)
    if (match && !seen.has(id)) {
      ordered.push(match)
      seen.add(id)
    }
  }
  for (const item of items) {
    const id = getId(item)
    if (!seen.has(id)) ordered.push(item)
  }
  return ordered
}

export function orderFleetNodes<T extends { id: string }>(nodes: T[], order?: readonly string[] | null): T[] {
  return orderFleetItems(nodes, (node) => node.id, order)
}

export function reorderFleetIds(allIds: readonly string[], fromId: string, toId: string): string[] {
  if (!fromId || !toId || fromId === toId) return [...allIds]
  const next = [...allIds]
  const fromIdx = next.indexOf(fromId)
  const toIdx = next.indexOf(toId)
  if (fromIdx < 0 || toIdx < 0) return next
  const [moved] = next.splice(fromIdx, 1)
  next.splice(toIdx, 0, moved!)
  return next
}

export function reorderFleetBlock(
  allIds: readonly string[],
  movingIds: readonly string[],
  targetId: string,
  after = false,
): string[] {
  const movingSet = new Set(movingIds)
  if (!movingSet.size || !targetId || movingSet.has(targetId)) return [...allIds]
  const moving = allIds.filter((id) => movingSet.has(id))
  if (!moving.length) return [...allIds]
  const remaining = allIds.filter((id) => !movingSet.has(id))
  const targetIdx = remaining.indexOf(targetId)
  if (targetIdx < 0) return [...allIds]
  remaining.splice(after ? targetIdx + 1 : targetIdx, 0, ...moving)
  return remaining
}

export function reorderGroupedFleetIds(
  allIds: readonly string[],
  groups: readonly (readonly string[])[],
  fromId: string,
  toId: string,
): string[] {
  if (!fromId || !toId || fromId === toId) return [...allIds]
  const fromGroupIdx = groups.findIndex((group) => group.includes(fromId))
  const toGroupIdx = groups.findIndex((group) => group.includes(toId))
  if (fromGroupIdx < 0 || toGroupIdx < 0 || fromGroupIdx === toGroupIdx) {
    return reorderFleetIds(allIds, fromId, toId)
  }
  const fromGroup = groups[fromGroupIdx]!
  const toGroup = groups[toGroupIdx]!
  const movingDown = fromGroupIdx < toGroupIdx
  const anchorId = movingDown ? toGroup[toGroup.length - 1]! : toGroup[0]!
  return reorderFleetBlock(allIds, fromGroup, anchorId, movingDown)
}

export function moveGroupedFleetId(
  allIds: readonly string[],
  groups: readonly (readonly string[])[],
  id: string,
  delta: -1 | 1,
): string[] {
  const groupIdx = groups.findIndex((group) => group.includes(id))
  if (groupIdx < 0) return [...allIds]
  const group = groups[groupIdx]!
  const pos = group.indexOf(id)
  const targetPos = pos + delta
  if (targetPos >= 0 && targetPos < group.length) {
    return moveFleetId(allIds, id, delta, group)
  }
  const neighbor = groups[groupIdx + delta]
  if (!neighbor?.length) return [...allIds]
  const anchorId = delta > 0 ? neighbor[neighbor.length - 1]! : neighbor[0]!
  return reorderFleetBlock(allIds, group, anchorId, delta > 0)
}

export function moveFleetId(
  allIds: readonly string[],
  id: string,
  delta: -1 | 1,
  visibleIds?: readonly string[],
): string[] {
  const scope = visibleIds?.length ? visibleIds : allIds
  const pos = scope.indexOf(id)
  if (pos < 0) return [...allIds]
  const target = scope[pos + delta]
  if (!target) return [...allIds]
  return reorderFleetIds(allIds, id, target)
}

export function calibrationBytesForInput(
  billingMode: string,
  options: { split: boolean; totalGb: number; txGb: number; rxGb: number; unit: "GB" | "GiB" },
): { rxBytes: number; txBytes: number } | null {
  const factor = options.unit === "GB" ? 1e9 : 1024 ** 3
  const toBytes = (gb: number) => (Number.isFinite(gb) && gb >= 0 ? Math.round(gb * factor) : null)
  if (options.split) {
    const rx = toBytes(options.rxGb)
    const tx = toBytes(options.txGb)
    return rx == null || tx == null ? null : { rxBytes: rx, txBytes: tx }
  }
  const total = toBytes(options.totalGb)
  if (total == null) return null
  if (billingMode === "unidirectional" || billingMode === "max_direction") {
    return { rxBytes: 0, txBytes: total }
  }
  const tx = Math.floor(total / 2)
  return { rxBytes: total - tx, txBytes: tx }
}
