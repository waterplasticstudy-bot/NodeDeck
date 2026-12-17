import assert from "node:assert/strict"
import test from "node:test"
import { uiConfig } from "../src/config/uiConfig.ts"
import {
  demoPresetRegions, matchPresetFromDraft, presetDraft, probeLossSpans, snapshotToDraft,
} from "../src/utils/probePresentation.ts"

const regions = demoPresetRegions(uiConfig.probePresetRegions)
const sh = regions.find((region) => region.id === "sh")
const policy = { enabled: true, preset: "preset:gd:tcping", overrides: {} }

test("reopen and restore all eight presets from effective targets, including legacy custom saves", () => {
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
  draft.cu.port = "443"
  assert.equal(matchPresetFromDraft(draft, regions), "custom")
  draft.cu.port = "80"
  draft.cm.proto = "icmp"
  assert.equal(matchPresetFromDraft(draft, regions), "custom")
  const icmp = presetDraft(sh, "icmp")
  icmp.cm.port = "80"
  assert.deepEqual(matchPresetFromDraft(icmp, regions), { regionId: "sh", proto: "icmp" })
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
