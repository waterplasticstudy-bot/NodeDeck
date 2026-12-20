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
