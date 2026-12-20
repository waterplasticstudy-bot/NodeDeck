import assert from "node:assert/strict"
import test from "node:test"
import { uiConfig } from "../src/config/uiConfig.ts"
import {
  comparisonDraft, demoPresetRegions, hasProbeOverride, isProbeNode, matchPresetFromDraft, presetDraft,
  probeCadenceText, probeLossSpans, probeSavePolicy, snapshotToDraft, probeStepMs, splitProbePoints,
  collapseTrailingHops, packetLossBucketView, plannedProbeSchedule, protocolFrame, recommendedLines,
} from "../src/utils/probePresentation.ts"

const regions = demoPresetRegions(uiConfig.probePresetRegions)
const sh = regions.find((region) => region.id === "sh")
const policy = { enabled: true, preset: "preset:gd:tcping", overrides: {} }

test("packet loss display uses shared thresholds and distinguishes unavailable samples from total loss", () => {
  const config = uiConfig.probeUi.packetLoss
  const bucket = { sizeBytes: 56, sent: 10, received: 10, lossPct: 0, avgMs: 12.34,
    p95Ms: 15.15, jitterMs: 1.25, mtuBlocked: false, error: null }
  const view = packetLossBucketView(bucket, config)
  assert.equal(view.tone, "good")
  assert.equal(view.metric, "12.3 ms · 0.0%")
  assert.match(view.tooltip, /P95 15\.2 ms.*抖动 1\.3 ms.*发送 10 \/ 接收 10/)
  assert.equal(packetLossBucketView({ ...bucket, lossPct: config.thresholds.warn }, config).tone, "warn")
  assert.equal(packetLossBucketView({ ...bucket, lossPct: config.thresholds.danger }, config).tone, "danger")
  assert.equal(packetLossBucketView({ ...bucket, mtuBlocked: true }, config).tone, "danger")
  assert.equal(packetLossBucketView(undefined, config).metric, config.unavailable)
  const failed = packetLossBucketView({ ...bucket, sent: 0, received: 0, avgMs: null, error: "unavailable" }, config)
  assert.equal(failed.tone, "neutral")
  assert.equal(failed.metric, config.noSamples)
  assert.match(failed.tooltip, /unavailable/)
  const lost = packetLossBucketView({ ...bucket, received: 0, lossPct: 100, avgMs: null }, config)
  assert.equal(lost.tone, "danger")
  assert.equal(lost.metric, "— · 100.0%")
})

test("packet loss controls expose both packet counts and safe public and tunnel payloads", () => {
  const config = uiConfig.probeUi.packetLoss
  assert.deepEqual(config.countOptions.map(option => option.value), [10, 20])
  assert.deepEqual(config.publicSizes, [56, 512, 1400])
  assert.deepEqual(config.wireguardSizes, [56, 512, 1292])
  assert.ok(config.wireguardSizes.every(size => size <= 1292))
  assert.equal(uiConfig.probeUi.subviews.at(-1).value, "packetLoss")
})

test("dual protocol schedules use the shared active cap and preserve high-frequency estimates", () => {
  const drafts = [presetDraft(sh, "icmp"), presetDraft(sh, "tcping")]
  const budget = plannedProbeSchedule(drafts, "budget20m", uiConfig)
  assert.ok(budget.bytes <= uiConfig.probeUi.budget.activeCapBytes)
  assert.ok(budget.bytes > 0)
  assert.ok(plannedProbeSchedule(drafts, "highFreq60s", uiConfig).bytes > budget.bytes)
})

test("matrix recommendations compare each carrier independently with RTT tie breaks", () => {
  const frame = (scores, rtt) => ({ carriers: Object.fromEntries(["ct", "cu", "cm"].map((id, i) =>
    [id, { score: scores[i], sample: { rttAvg: rtt[i] } }])) })
  const first = { node: { id: "first" }, frame: frame([90, 80, null], [20, 30, null]) }
  const second = { node: { id: "second" }, frame: frame([80, 80, 70], [10, 20, 40]) }
  assert.deepEqual(recommendedLines([first, second]), { ct: "first", cu: "second", cm: "second" })
  const protocol = { carriers: second.frame.carriers, buckets: [{ t: 10 }] }
  const projected = protocolFrame({ ...first.frame, protocols: { tcping: protocol } }, "tcping")
  assert.equal(projected.buckets, protocol.buckets)
  assert.deepEqual(projected.scores, { ct: 80, cu: 80, cm: 70 })
})

test("dual overlay shares the time axis and never recommends an unavailable protocol", () => {
  const carriers = Object.fromEntries(["ct","cu","cm"].map(key =>
    [key, { score: 90, sample: { effectiveProto: "tcping", rttAvg: 20 } }]))
  const tcping = { carriers, buckets: [{ t: 100 }, { t: 200 }], gaps: [] }
  const frame = { startMs: 100, endMs: 300, bucketMs: 100, carriers, protocols: { tcping } }
  const empty = protocolFrame(frame, "icmp")
  assert.equal(empty.buckets.length, 0)
  assert.equal(recommendedLines([{ node: { id: "tcp" }, frame: empty }]).ct, undefined)
  const icmp = { carriers, buckets: [{ t: 200 }], gaps: [{ from: 100, to: 200 }] }
  frame.protocols.icmp = icmp
  const a = protocolFrame(frame, "icmp")
  const b = protocolFrame(frame, "tcping")
  assert.deepEqual([a.startMs, a.endMs, a.bucketMs], [b.startMs, b.endMs, b.bucketMs])
  assert.equal(a.buckets[0].t, b.buckets[1].t)
  assert.deepEqual(a.gaps, icmp.gaps)
  assert.deepEqual(b.gaps, [])
})

test("trailing route timeouts collapse without losing intermediate unanswered hops", () => {
  const hops = [{ hop: 1, ip: "192.0.2.1" }, { hop: 2, ip: null }, { hop: 3, ip: "192.0.2.3" },
    { hop: 4, ip: null }, { hop: 5, ip: null }]
  assert.deepEqual(collapseTrailingHops(hops), { hops: hops.slice(0, 3), trailing: { from: 4, to: 5 } })
  assert.deepEqual(collapseTrailingHops(hops.slice(0, 4)), { hops: hops.slice(0, 4), trailing: undefined })
})

test("15 minute curves follow actual 60s and 240s cadence and retain real gaps", () => {
  for (const intervalMs of [60_000, 240_000]) {
    const points = Array.from({ length: 4 }, (_, i) => ({ t: i * intervalMs }))
    const frame = { bucketMs: 30_000, carriers: { ct: { sample: { intervalMs } } },
      buckets: points.map((p) => ({ ...p, ct: { intervalMs } })) }
    const step = probeStepMs(frame, "ct")
    assert.equal(step, intervalMs)
    assert.equal(splitProbePoints(points, [], step, "ct").length, 1)
    assert.equal(splitProbePoints([...points, { t: 7 * intervalMs }], [], step, "ct").length, 2)
    assert.equal(splitProbePoints(points, [{ from: intervalMs, to: 2 * intervalMs, tracks: ["ct"] }], step, "ct").length, 2)
  }
})

test("six regional presets and their demo mappings remain distinct", () => {
  assert.equal(regions.length, 6)
  assert.deepEqual(regions.slice(0, 2).map((region) => region.id), ["js", "jx"])
  for (const proto of ["icmp", "tcping"]) {
    assert.equal(new Set(regions.map((region) => region[proto].ct.host)).size, 6)
    for (const region of regions) {
      assert.match(region[proto].ct.host, /^192\.0\.2\./)
      assert.match(region[proto].cu.host, /^198\.51\.100\./)
      assert.match(region[proto].cm.host, /^203\.0\.113\./)
    }
  }
})

test("dual protocol saves retain independent endpoints and single-node edits preserve global settings", () => {
  const snap = { nodeId: "first", policy: { ...policy, catalog: [], defaults: { ct: null, cu: null, cm: null },
    approvedEndpoints: [], overrides: {} }, effective: {} }
  const primary = presetDraft(sh, "icmp")
  const comparison = comparisonDraft(snap, regions, primary)
  assert.deepEqual(comparison, presetDraft(sh, "tcping"))
  const next = probeSavePolicy(snap, "global", primary, regions, "budget20m", false, ["first"],
    { enabled: true, draft: comparison })
  assert.equal(next.dualProtocol, true)
  assert.equal(next.comparisonTargets.ct.proto, "tcping")
  assert.equal(next.comparisonTargets.ct.host, sh.tcping.ct.host)
  const disabled = probeSavePolicy({ ...snap, policy: next }, "global", primary, regions, "budget20m", false,
    ["first"], { enabled: false, draft: comparison })
  assert.equal(disabled.dualProtocol, false)
  assert.deepEqual(disabled.comparisonTargets, { ct: null, cu: null, cm: null })
  const restored = comparisonDraft({ ...snap, policy: next }, regions, primary)
  assert.deepEqual(restored, comparison)
  const overridden = { ...snap, policy: { ...snap.policy, overrides: { first: { ct: { mode: "off" } } } } }
  const preserved = probeSavePolicy(overridden, "global", primary, regions, "budget20m", false,
    ["first"], undefined, false)
  assert.deepEqual(preserved.overrides.first, overridden.policy.overrides.first)
  const local = probeSavePolicy({ ...snap, policy: next }, "node", primary, regions, "budget20m", false, ["first"],
    { enabled: false, draft: comparison })
  assert.equal(local.dualProtocol, true)
  assert.deepEqual(local.comparisonTargets, next.comparisonTargets)
  assert.deepEqual(snap.policy.catalog, [])
})

test("global and node edits reopen their own targets, with the gateway excluded", () => {
  const lines = ["first", "second", "third"]
  const initial = {
    ...policy, probeNodeIds: lines, egressInterfaces: { first: "eth0" },
    defaults: { ct: null, cu: null, cm: null }, approvedEndpoints: [], catalog: [],
  }
  const snap = { nodeId: "first", policy: initial, effective: {} }
  const save = (scope, draft, follow = false) => {
    snap.policy = probeSavePolicy(snap, scope, draft, regions, "highFreq60s", follow, lines)
    snap.effective = Object.fromEntries(["ct", "cu", "cm"].map((key) => {
      const slot = snap.policy.overrides.first?.[key]
      const id = slot?.mode === "use" ? slot.id : snap.policy.defaults[key]
      return [key, snap.policy.catalog.find((entry) => entry.id === id)?.target ?? null]
    }))
  }
  assert.equal(isProbeNode(initial, "gateway"), false)
  assert.equal(isProbeNode(policy, "legacy"), true)
  for (const region of regions) {
    for (const proto of ["icmp", "tcping"]) {
      const global = presetDraft(region, proto)
      const local = presetDraft(region, proto === "icmp" ? "tcping" : "icmp")
      save("global", global)
      save("node", local)
      assert.deepEqual(snapshotToDraft(snap, regions).draft, local)
      assert.deepEqual(snapshotToDraft(snap, regions, "global").draft, global)
      assert.equal(snap.policy.preset, `preset:${region.id}:${proto}`)
      assert.equal(hasProbeOverride(snap.policy, "second"), false)
      save("node", local, true)
      assert.equal(hasProbeOverride(snap.policy, "first"), false)
      assert.deepEqual(snapshotToDraft(snap, regions).draft, global)
      save("node", local)
      save("global", global)
      assert.equal(snapshotToDraft(snap, regions).scoped, false)
      assert.deepEqual(snapshotToDraft(snap, regions).draft, global)
      assert.equal(snap.policy.egressInterfaces.first, "eth0")
      assert.equal(snap.policy.catalog.length, 6)
    }
  }
  assert.equal(probeCadenceText(presetDraft(sh, "icmp"), "highFreq60s"), "ICMP 每 60 秒")
  assert.equal(probeCadenceText(presetDraft(sh, "tcping"), "highFreq60s"), "TCPing 每 60 秒")
  assert.deepEqual(initial.overrides, {})
})

test("reopen and restore all six regions and both protocols, including legacy custom saves", () => {
  for (const region of regions) {
    for (const proto of ["icmp", "tcping"]) {
      const effective = structuredClone(region[proto])
      for (const target of Object.values(effective)) {
        if (proto === "icmp") delete target.port
        else target.port = Number(target.port)
      }
      for (const preset of ["custom", policy.preset]) {
        const snap = { nodeId: "first", policy: { ...policy, preset }, effective }
        const { draft, preferredProto } = snapshotToDraft(snap, regions)
        assert.deepEqual(matchPresetFromDraft(draft, regions), { regionId: region.id, proto })
        assert.equal(preferredProto, proto)
        draft.ct.host = "192.0.2.240"
        assert.equal(matchPresetFromDraft(draft, regions), "custom")
        assert.deepEqual(snapshotToDraft(snap, regions).draft, presetDraft(region, proto))
      }
    }
  }
})

test("node overrides and disabled carriers win over global metadata", () => {
  const overrides = { second: { ct: { mode: "off" }, cu: { mode: "inherit" }, cm: { mode: "inherit" } } }
  const restored = snapshotToDraft({
    nodeId: "second", policy: { ...policy, overrides }, effective: { ...sh.icmp, ct: null },
  }, regions)
  assert.equal(restored.scoped, true)
  assert.equal(matchPresetFromDraft(restored.draft, regions), "custom")
  const legacy = snapshotToDraft({ nodeId: "first", policy, effective: {} }, regions)
  assert.deepEqual(matchPresetFromDraft(legacy.draft, regions), { regionId: "gd", proto: "tcping" })
  const draft = presetDraft(sh, "tcping")
  draft.cu.port = String(Number(sh.tcping.cu.port) + 1)
  assert.equal(matchPresetFromDraft(draft, regions), "custom")
  draft.cu.port = sh.tcping.cu.port
  draft.cm.proto = "icmp"
  assert.equal(matchPresetFromDraft(draft, regions), "custom")
  const icmp = presetDraft(sh, "icmp")
  icmp.cm.port = "80"
  assert.deepEqual(matchPresetFromDraft(icmp, regions), { regionId: "sh", proto: "icmp" })
})

test("east China TCP presets retain HTTPS ports in the demo and restored draft", () => {
  const draft = presetDraft(sh, "tcping")
  assert.deepEqual(Object.values(draft).map((target) => target.port), ["443", "443", "443"])
  const effective = Object.fromEntries(Object.entries(sh.tcping).map(([carrier, target]) => [
    carrier, { ...target, port: Number(target.port) },
  ]))
  const restored = snapshotToDraft({ nodeId: "first", policy, effective }, regions)
  assert.deepEqual(restored.draft, draft)
  assert.deepEqual(matchPresetFromDraft(restored.draft, regions), { regionId: "sh", proto: "tcping" })
})

test("loss bars use one half-open slot per carrier and promote stronger events", () => {
  const event = { track: "ct", kind: "loss", from: 0, to: 30, severity: "danger" }
  const frame = {
    startMs: 0, endMs: 85, bucketMs: 30, thresholds: { lossAlarm: 5 },
    buckets: [
      { t: 0, ct: { lossPeakPct: 50 } },
      { t: 30, ct: { lossPct: 1 } },
      { t: 60, ct: { lossPct: 2 } },
    ],
    events: [
      event, event, { ...event, from: 10, to: 20, severity: "warn" },
      { ...event, from: 30, to: 60 }, { ...event, from: 85, to: 100 },
      { ...event, track: "cu", from: 65, to: 95 }, { ...event, track: "cm", kind: "gap" },
    ],
  }
  assert.deepEqual(probeLossSpans(frame, "ct"), [
    { from: 0, to: 30, tone: "danger" },
    { from: 30, to: 60, tone: "danger" },
    { from: 60, to: 85, tone: "carrier" },
  ])
  assert.deepEqual(probeLossSpans(frame, "cu"), [{ from: 65, to: 85, tone: "danger" }])
  assert.deepEqual(probeLossSpans(frame, "cm"), [])
})
