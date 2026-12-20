import type { uiConfig } from "../config/uiConfig"
import type { Carrier, GapSpan, PacketLossBucket, ProbeCadenceMode, ProbeFrame, ProbePolicy, ProbeProto, ProbeTarget, TargetSnapshot } from "../types/ipc"

type Regions = typeof uiConfig.probePresetRegions

export function packetLossBucketView(bucket: PacketLossBucket | undefined, config: typeof uiConfig.probeUi.packetLoss) {
  if (!bucket) return { tone: "neutral" as const, metric: config.unavailable, tooltip: config.unavailable }
  const measurable = bucket.sent > 0 && Number.isFinite(bucket.lossPct) && (!bucket.error || bucket.received > 0)
  const tone = bucket.mtuBlocked ? "danger" : !measurable || bucket.error ? "neutral"
    : bucket.lossPct >= config.thresholds.danger ? "danger" : bucket.lossPct >= config.thresholds.warn ? "warn" : "good"
  return {
    tone,
    metric: measurable ? config.metric(bucket.avgMs, bucket.lossPct) : config.noSamples,
    tooltip: [config.tooltip(bucket.p95Ms, bucket.jitterMs, bucket.sent, bucket.received), bucket.error].filter(Boolean).join(" · "),
  }
}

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

export type ProbeScope = "global" | "node"

export function isProbeNode(policy: ProbePolicy, nodeId: string) {
  return policy.probeNodeIds?.includes(nodeId) ?? true
}

export function probeSavePolicy(
  snap: TargetSnapshot,
  scope: ProbeScope,
  draft: DraftMap,
  regions: Regions,
  cadence: ProbeCadenceMode,
  followGlobal: boolean,
  applyIds: string[],
  comparison?: { enabled: boolean; draft: DraftMap },
  replaceOverrides = true,
): ProbePolicy {
  const next = structuredClone(snap.policy)
  const nodeId = snap.nodeId
  if (scope === "node" && followGlobal) {
    delete next.overrides[nodeId]
    return next
  }
  if (scope === "global") {
    const preset = matchPresetFromDraft(draft, regions)
    next.preset = preset === "custom" ? "custom" : `preset:${preset.regionId}:${preset.proto}`
    next.cadenceMode = cadence
    next.enabled = carriers.some((key) => draft[key].enabled)
    if (comparison) {
      next.dualProtocol = next.enabled && comparison.enabled
      next.comparisonTargets = Object.fromEntries(carriers.map((key) => [key,
        next.dualProtocol && draft[key].enabled ? draftTarget(comparison.draft[key]) : null,
      ])) as ProbePolicy["comparisonTargets"]
      for (const target of Object.values(next.comparisonTargets ?? {})) {
        if (target?.proto === "tcping" && target.port && ![80, 443].includes(target.port) &&
          !next.approvedEndpoints.some((entry) => entry.proto === target.proto && entry.host === target.host && entry.port === target.port)) {
          next.approvedEndpoints.push({ host: target.host, proto: target.proto, port: target.port })
        }
      }
    }
    for (const id of replaceOverrides ? applyIds : []) {
      if (isProbeNode(next, id)) delete next.overrides[id]
    }
  } else {
    next.enabled ||= carriers.some((key) => draft[key].enabled)
    next.overrides[nodeId] = { ct: { mode: "off" }, cu: { mode: "off" }, cm: { mode: "off" } }
  }

  for (const key of carriers) {
    const row = draft[key]
    if (!row.enabled) {
      if (scope === "global") next.defaults[key] = null
      continue
    }
    const target = draftTarget(row)
    if (target.proto === "tcping" && target.port && ![80, 443].includes(target.port)) {
      const approved = next.approvedEndpoints.some((ep) =>
        ep.proto === target.proto && ep.host.toLowerCase() === target.host.toLowerCase() && ep.port === target.port)
      if (!approved) next.approvedEndpoints.push({ host: target.host, proto: target.proto, port: target.port })
    }
    const id = scope === "global" ? `user_${key}` : `user_${nodeId}_${key}`
    const index = next.catalog.findIndex((entry) => entry.id === id)
    const entry = {
      id, carrier: key, name: `${key.toUpperCase()} 自定义目标`, region: key.toUpperCase(),
      provenance: "user", verifiedAtMs: Date.now(), target, fallback: null,
    }
    if (index < 0) next.catalog.push(entry)
    else next.catalog[index] = entry
    if (scope === "global") next.defaults[key] = id
    else next.overrides[nodeId]![key] = { mode: "use", id }
  }
  return next
}

export function protocolFrame(frame: ProbeFrame, proto: ProbeProto): ProbeFrame {
  const protocol = frame.protocols?.[proto]
  if (protocol) return { ...frame, ...protocol, scores: {
    ct: protocol.carriers.ct.score, cu: protocol.carriers.cu.score, cm: protocol.carriers.cm.score,
  } }
  // Older frames can contain a primary series without protocol projections.
  if (carriers.every((key) => !frame.carriers[key].sample || frame.carriers[key].sample?.effectiveProto === proto)) return frame
  const empty = { sample: null, score: null, grade: null, provisional: false, reason: null, coveragePct: null }
  return {
    ...frame, buckets: [], gaps: [], events: [], scores: { ct: null, cu: null, cm: null },
    carriers: { ct: empty, cu: empty, cm: empty },
    drawIndices: { ct: [], cu: [], cm: [] }, heatSlots: { ct: [], cu: [], cm: [] },
  }
}

export function recommendedLines(rows: { node: { id: string }; frame: ProbeFrame }[]) {
  return Object.fromEntries(carriers.map((carrier) => {
    const candidates = rows.filter(({ frame }) => frame.carriers[carrier].sample?.rttAvg != null &&
      frame.carriers[carrier].score != null)
    candidates.sort((a, b) => (b.frame.carriers[carrier].score! - a.frame.carriers[carrier].score!) ||
      (a.frame.carriers[carrier].sample!.rttAvg! - b.frame.carriers[carrier].sample!.rttAvg!))
    return [carrier, candidates[0]?.node.id]
  })) as Partial<Record<Carrier, string>>
}

export function collapseTrailingHops<T extends { hop: number; ip: string | null }>(hops: T[]) {
  let last = hops.length - 1
  while (last >= 0 && hops[last]!.ip == null) last--
  const trailing = hops.slice(last + 1)
  return { hops: trailing.length > 1 ? hops.slice(0, last + 1) : hops,
    trailing: trailing.length > 1 ? { from: trailing[0]!.hop, to: trailing.at(-1)!.hop } : undefined }
}

export function draftTarget(row: DraftMap[Carrier]): ProbeTarget {
  const target = { host: row.host.trim(), proto: row.proto, timeoutMs: row.timeoutMs }
  return row.proto === "tcping" ? { ...target, port: Number(row.port) } : target
}

export function comparisonDraft(snap: TargetSnapshot, regions: Regions, primary: DraftMap): DraftMap {
  const matched = matchPresetFromDraft(primary, regions)
  const region = matched === "custom" ? undefined : regions.find((item) => item.id === matched.regionId)
  const row = (carrier: Carrier): DraftMap[Carrier] => {
    const target = snap.policy.comparisonTargets?.[carrier]
    const proto = primary[carrier].proto === "icmp" ? "tcping" : "icmp"
    const fallback = region?.[proto][carrier]
    return { enabled: primary[carrier].enabled, host: target?.host ?? fallback?.host ?? primary[carrier].host,
      proto: target?.proto ?? proto, port: String(target?.port ?? fallback?.port ?? primary[carrier].port),
      timeoutMs: target?.timeoutMs ?? primary[carrier].timeoutMs }
  }
  return { ct: row("ct"), cu: row("cu"), cm: row("cm") }
}

export function hasProbeOverride(policy: ProbePolicy, nodeId: string) {
  const slots = policy.overrides[nodeId]
  return Boolean(slots && carriers.some((key) => slots[key].mode !== "inherit"))
}

export function snapshotToDraft(snap: TargetSnapshot, regions: Regions, scope?: ProbeScope) {
  const [prefix, id, proto, extra] = snap.policy.preset.split(":")
  const saved = prefix === "preset" && extra === undefined && (proto === "icmp" || proto === "tcping")
    ? regions.find((region) => region.id === id)?.[proto] : undefined
  const scoped = scope ? scope === "node" : hasProbeOverride(snap.policy, snap.nodeId)
  const row = (key: Carrier): DraftMap[Carrier] => {
    let target: ProbeTarget | null | undefined = snap.effective[key]
    if (!scoped && snap.policy.defaults) {
      const id = snap.policy.defaults[key]
      const active = snap.policy.enabled && (snap.policy.preset !== "primaryOnly" || snap.policy.primary === key)
      target = active && id ? snap.policy.catalog.find((entry) => entry.id === id)?.target : null
    }
    // Only an omitted legacy field may inherit the preset. Null means disabled.
    const displayed = target === undefined && !scoped && snap.policy.enabled ? saved?.[key] : target
    return {
      enabled: Boolean(displayed),
      host: displayed?.host ?? "",
      proto: displayed?.proto ?? "tcping",
      port: String(displayed?.port ?? 443),
      timeoutMs: displayed?.timeoutMs ?? 1000,
    }
  }
  const draft = { ct: row("ct"), cu: row("cu"), cm: row("cm") }
  const active = carriers.map((key) => draft[key]).filter((item) => item.enabled)
  const preferredProto = active[0] && active.every((item) => item.proto === active[0]!.proto)
    ? active[0].proto : saved?.ct.proto ?? "icmp"
  return { draft, preferredProto, scoped }
}

export function probeCadenceText(draft: DraftMap, cadence: ProbeCadenceMode) {
  const active = carriers.map((key) => draft[key]).filter((row) => row.enabled)
  const labels = []
  if (active.some((row) => row.proto === "icmp")) labels.push("ICMP 每 60 秒")
  if (active.some((row) => row.proto === "tcping")) {
    if (cadence === "highFreq60s") labels.push("TCPing 每 60 秒")
    else {
      const tcp = active.filter((row) => row.proto === "tcping")
      if (tcp.some((row) => !row.host.includes(":"))) labels.push("TCPing IPv4 每 4 分钟")
      if (tcp.some((row) => row.host.includes(":"))) labels.push("TCPing IPv6 每 5 分钟")
    }
  }
  return labels.join(" / ") || "已关闭三网探测"
}

export function plannedProbeSchedule(drafts: DraftMap[], cadence: ProbeCadenceMode, config: typeof uiConfig) {
  const budget = config.probeUi.budget
  const monthMs = budget.periodDays * 86_400_000
  const rows = drafts.flatMap((draft) => carriers.flatMap((carrier) => {
    const row = draft[carrier]
    if (!row.enabled || !row.host.trim()) return []
    const ipv4 = /^(?:\d{1,3}\.){3}\d{1,3}$/.test(row.host.trim())
    const rule = row.proto === "icmp" ? budget.icmp : ipv4 ? budget.tcp4 : budget.tcp6
    return [{ proto: row.proto, bytes: rule.bytes,
      intervalMs: cadence === "highFreq60s" ? budget.fastIntervalMs : rule.intervalMs }]
  }))
  const unscaled = rows.reduce((sum, row) => sum + monthMs / row.intervalMs * row.bytes, 0)
  const scale = cadence === "budget20m" ? Math.max(1, unscaled / budget.activeCapBytes) : 1
  const slotMs = config.monitoring.utcSlotSec * 1000
  const effective = rows.map((row) => ({ ...row, intervalMs: Math.ceil(row.intervalMs * scale / slotMs) * slotMs }))
  return { bytes: effective.reduce((sum, row) => sum + Math.floor(monthMs / row.intervalMs) * row.bytes, 0),
    labels: [...new Set(effective.map((row) => `${row.proto.toUpperCase()} ${row.intervalMs / 1000}s`))].join(" / ") }
}

type LossSpan = { from: number; to: number; tone: "carrier" | "warn" | "danger" }

/** The sampling cadence is independent of the display bucket width. */
export function probeStepMs(frame: ProbeFrame, carrier: Carrier): number {
  return Math.max(frame.bucketMs, frame.carriers[carrier].sample?.intervalMs ?? 0,
    ...frame.buckets.map((bucket) => bucket[carrier]?.intervalMs ?? 0))
}

export function splitProbePoints<T extends { t: number }>(
  points: T[], gaps: GapSpan[], stepMs: number, carrier: string,
): T[][] {
  if (!points.length) return []
  const relevant = gaps.filter((gap) => !gap.tracks.length || gap.tracks.includes(carrier))
  const segments: T[][] = [[points[0]!]]
  for (let index = 1; index < points.length; index++) {
    const before = points[index - 1]!
    const next = points[index]!
    const explicit = relevant.some((gap) => gap.from < next.t && gap.to > before.t && gap.to > gap.from)
    if (explicit || next.t - before.t >= stepMs * 2.5) segments.push([])
    segments[segments.length - 1]!.push(next)
  }
  return segments
}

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
