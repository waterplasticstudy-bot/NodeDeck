import type { uiConfig } from "../config/uiConfig"
import type { Carrier, ProbeFrame, ProbeProto, TargetSnapshot } from "../types/ipc"

type Regions = typeof uiConfig.probePresetRegions
const carriers: Carrier[] = ["ct", "cu", "cm"]
export type DraftMap = Record<Carrier, {
  enabled: boolean
  host: string
  proto: ProbeProto
  port: string
  timeoutMs: number
}>

// Keep Demo targets deterministic and inside the documentation networks.
export function demoPresetRegions(regions: Regions): Regions {
  return regions.map((region, index) => {
    const pack = <T extends Regions[number]["icmp" | "tcping"]>(targets: T) => ({
      ...targets,
      ct: { ...targets.ct, host: "192.0.2." + (index + 1) },
      cu: { ...targets.cu, host: "198.51.100." + (index + 1) },
      cm: { ...targets.cm, host: "203.0.113." + (index + 1) },
    })
    return { ...region, icmp: pack(region.icmp), tcping: pack(region.tcping) }
  })
}

export function presetDraft(region: Regions[number], proto: ProbeProto): DraftMap {
  const pack = region[proto]
  return {
    ct: { enabled: true, ...pack.ct },
    cu: { enabled: true, ...pack.cu },
    cm: { enabled: true, ...pack.cm },
  }
}

export function matchPresetFromDraft(draft: DraftMap, regions: Regions) {
  for (const region of regions) {
    for (const proto of ["icmp", "tcping"] as const) {
      const matches = carriers.every((id) => {
        const row = draft[id]
        const target = region[proto][id]
        return row.enabled && row.host.trim() === target.host && row.proto === proto &&
          (proto === "icmp" || row.port === target.port)
      })
      if (matches) return { regionId: region.id, proto }
    }
  }
  return "custom" as const
}

export function snapshotToDraft(snap: TargetSnapshot, regions: Regions) {
  const [prefix, id, proto, extra] = snap.policy.preset.split(":")
  const saved = prefix === "preset" && extra === undefined && (proto === "icmp" || proto === "tcping")
    ? regions.find((region) => region.id === id)?.[proto] : undefined
  const override = snap.policy.overrides[snap.nodeId]
  const scoped = override && carriers.some((key) => override[key].mode !== "inherit")
  const row = (key: Carrier): DraftMap[Carrier] => {
    // Explicit null means disabled. Only an omitted legacy field may inherit the preset.
    const effective = snap.effective[key]
    const target = effective === undefined && !scoped && snap.policy.enabled ? saved?.[key] : effective
    return {
      enabled: Boolean(target),
      host: target?.host ?? "",
      proto: target?.proto ?? "tcping",
      port: String(target?.port ?? 443),
      timeoutMs: target?.timeoutMs ?? 1000,
    }
  }
  const draft = { ct: row("ct"), cu: row("cu"), cm: row("cm") }
  const active = carriers.map((key) => draft[key]).filter((item) => item.enabled)
  const preferredProto = active[0] && active.every((item) => item.proto === active[0]!.proto)
    ? active[0].proto : saved?.ct.proto ?? "icmp"
  return { draft, preferredProto, scoped: Boolean(scoped) }
}

type LossSpan = { from: number; to: number; tone: "carrier" | "warn" | "danger" }

export function probeLossSpans(frame: ProbeFrame, carrier: Carrier): LossSpan[] {
  const { startMs, endMs, bucketMs } = frame
  const slots = new Map<number, LossSpan>()
  for (const bucket of frame.buckets) {
    const sample = bucket[carrier]
    const loss = Math.max(sample?.lossPct ?? 0, sample?.lossPeakPct ?? 0)
    if (!loss || bucket.t >= endMs) continue
    slots.set(bucket.t, {
      from: bucket.t,
      to: Math.min(endMs, bucket.t + bucketMs),
      tone: loss >= frame.thresholds.lossAlarm ? "danger" : "carrier",
    })
  }

  // Raw subwindows share the bucket's UTC grid. Promote a weaker bar in place.
  const events = new Map<number, LossSpan>()
  const rank = { carrier: 0, warn: 1, danger: 2 }
  for (const event of frame.events) {
    if (event.kind !== "loss" || event.track !== carrier) continue
    const from = Math.max(startMs, event.from)
    const to = Math.min(endMs, event.to)
    if (from >= to) continue
    const slot = startMs + Math.floor((from - startMs) / bucketMs) * bucketMs
    const bar = slots.get(slot) ?? events.get(from)
    const tone = event.severity === "danger" ? "danger" : event.severity === "warn" ? "warn" : "carrier"
    if (bar) {
      if (rank[tone] > rank[bar.tone]) bar.tone = tone
    } else {
      events.set(from, { from, to, tone })
    }
  }
  return [...slots.values(), ...events.values()]
}
