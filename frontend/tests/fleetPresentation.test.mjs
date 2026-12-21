import assert from "node:assert/strict"
import test from "node:test"
import { uiConfig } from "../src/config/uiConfig.ts"
import {
  calibrationBytesForInput, deriveResetDay, detectDistro, formatBandwidth,
  formatUptimeCompact, heatLevel, isWireguardGateway, latestFleetRates as readRates, moveFleetId,
  moveGroupedFleetId, orderFleetItems, orderFleetNodes, recentHeatSlots, reorderFleetBlock,
  reorderFleetIds, reorderGroupedFleetIds, summarizeFleetTotals, wireguardSummary,
} from "../src/utils/fleetPresentation.ts"

const latestFleetRates = (samples, overview) => readRates(samples, overview, uiConfig.fleet.maxRateGapMs)
const node = { assetDetails: { serviceName: "" } }
const overview = { network: { rxBytes: 0, txBytes: 0 }, singbox: { installed: false, active: false } }

test("fleet OS badges recognize distro names regardless of version or case", () => {
  assert.equal(detectDistro("Debian GNU/Linux 12 (bookworm)"), "debian")
  assert.equal(detectDistro("UBUNTU 24.04 LTS"), "ubuntu")
  assert.equal(detectDistro("alpine Linux 3.21 (LXC)"), "alpine")
  for (const name of ["Rocky Linux", "", null, undefined]) assert.equal(detectDistro(name), "linux")
})

test("nominal bandwidth uses decimal Gbps and omits missing ports", () => {
  assert.deepEqual([0, 100, 500, 1000, 2500].map(formatBandwidth),
    ["—", "100 Mbps", "500 Mbps", "1 Gbps", "2.5 Gbps"])
  for (const mbps of [-1, NaN, Infinity, null, undefined]) assert.equal(formatBandwidth(mbps), "—")
})

test("compact uptime shows the largest complete unit and preserves zero", () => {
  assert.deepEqual([0, 59.8, 60, 3599, 3600, 18 * 3600, 86400, 5 * 86400 + 3599].map(formatUptimeCompact),
    ["0 秒", "59 秒", "1 分钟", "59 分钟", "1 小时", "18 小时", "1 天", "5 天"])
  for (const sec of [-1, NaN, Infinity, null, undefined]) assert.equal(formatUptimeCompact(sec), "—")
})

test("both fleet metrics follow the configured telecom, unicom, mobile order", () => {
  assert.deepEqual(uiConfig.probeUi.carriers.map(({ value }) => [value, uiConfig.fleet.carriersShort[value]]),
    [["ct", "电信"], ["cu", "联通"], ["cm", "移动"]])
})

test("pure WireGuard gateway detection requires an overview and accepts service metadata or interface evidence", () => {
  assert.equal(isWireguardGateway(node), false)
  assert.equal(isWireguardGateway(node, overview), false)
  assert.equal(isWireguardGateway({ assetDetails: { serviceName: "WireGuard gateway" } }, overview), true)
  assert.equal(isWireguardGateway({ assetDetails: { serviceName: "WireGuard gateway" } }, { ...overview, singbox: { installed: true, active: true } }), false)
  assert.equal(isWireguardGateway(node, { ...overview, wgTunnel: { interface: "wg0", peers: [] } }), true)
  assert.equal(isWireguardGateway(node, { ...overview, singbox: { installed: true }, wgTunnel: { interface: "wg0" } }), false)
})

test("fleet rates retain fresh zero readings and fall back to continuous sample rates", () => {
  const samples = [{ time: 1000, rx: 30, tx: 50 }]
  assert.deepEqual(latestFleetRates(samples, { ...overview, network: { rxBps: 0, txBps: 7 } }), { rx: 0, tx: 7 })
  assert.deepEqual(latestFleetRates(samples, overview), { rx: 30, tx: 50 })
  assert.deepEqual(latestFleetRates([...samples, { time: 2000, tx: 0 }], overview), { rx: 30, tx: 0 })
  assert.deepEqual(latestFleetRates(samples, { ...overview, network: { rxBps: Number.NaN, txBps: -1 } }), { rx: 30, tx: 50 })
  assert.deepEqual(latestFleetRates([...samples, { time: 100_000 }], overview), { rx: undefined, tx: undefined })
  assert.deepEqual(latestFleetRates([], overview), { rx: undefined, tx: undefined })
})

test("WireGuard peer summaries accept full and legacy overview formats", () => {
  const result = wireguardSummary({ ...overview, network: { wireguard: { interface: "wg0", peers: [
    { latestHandshakeSec: 24, endpoint: "203.0.113.2:51820" },
  ] } } })
  assert.equal(result.present, true)
  assert.equal(result.ageSec, 24)
  assert.deepEqual(result.ages, [24])
  assert.equal(wireguardSummary(overview).present, false)
})


test("20-slot matrices preserve empty slots, zero loss and the most recent readings", () => {
  const { slots, rttThresholdsMs, lossThresholdsPct } = uiConfig.fleet
  assert.equal(slots, 20)
  const rows = Array.from({ length: 23 }, (_, t) => ({ t, rttMs: 180 + t, lossPct: 0 }))
  assert.deepEqual(recentHeatSlots(rows, slots), rows.slice(3))
  const padded = recentHeatSlots(rows.slice(0, 2), slots)
  assert.equal(padded.length, 20)
  assert.ok(padded.slice(0, 18).every((value) => value === null))
  assert.equal(heatLevel(padded[19].lossPct, lossThresholdsPct), "good")
  for (const levels of [rttThresholdsMs, lossThresholdsPct]) {
    assert.deepEqual([null, Number.NaN, ...levels, levels[2] + 1].map((v) => heatLevel(v, levels)),
      ["empty", "empty", "good", "yellow", "orange", "danger"])
  }
})

test("fleet totals and reset day derivation handle empty and mixed nodes", () => {
  assert.deepEqual(summarizeFleetTotals([]), { rxBps: undefined, txBps: undefined, expiringCount: 0 })
  assert.deepEqual(
    summarizeFleetTotals([
      { online: true, rxBps: 100, txBps: 200, expiringUrgent: true },
      { online: false, rxBps: 999, txBps: 999, expiringUrgent: true },
      { online: true, rxBps: 0, txBps: 50, expiringUrgent: false },
    ]),
    { rxBps: 100, txBps: 250, expiringCount: 2 },
  )
  assert.equal(deriveResetDay(5, "2027-01-20", "2027-01-04"), 5)
  assert.equal(deriveResetDay(0, "2027-01-20", "2027-01-04"), 4)
  assert.equal(deriveResetDay(null, "2027-01-04"), 4)
  assert.equal(deriveResetDay(null, ""), 1)
})

test("fleet layout ordering preserves unknown additions, prunes removed nodes and supports filtered reordering", () => {
  const list = [{ id: "a" }, { id: "b" }, { id: "c" }, { id: "d" }]
  assert.deepEqual(orderFleetNodes(list, ["c", "gone", "a"]).map((x) => x.id), ["c", "a", "b", "d"])
  assert.deepEqual(
    orderFleetItems([{ nodeId: "a" }, { nodeId: "b" }, { nodeId: "c" }], (x) => x.nodeId, ["c", "gone"]).map((x) => x.nodeId),
    ["c", "a", "b"],
  )
  assert.deepEqual(reorderFleetIds(["a", "b", "c", "d"], "d", "b"), ["a", "d", "b", "c"])
  // Only a and c are visible under a group filter; moving c backward swaps relative to a without losing b/d
  assert.deepEqual(moveFleetId(["a", "b", "c", "d"], "c", -1, ["a", "c"]), ["c", "a", "b", "d"])
  assert.deepEqual(moveFleetId(["a", "b", "c", "d"], "a", -1, ["a", "c"]), ["a", "b", "c", "d"])
})

test("grouped fleet reordering moves within groups and lifts/drops whole provider blocks across boundaries", () => {
  const all = ["r1", "p1", "hidden", "y1", "g1", "g2"]
  const groups = [["r1"], ["p1"], ["y1"], ["g1", "g2"]]
  // Moving within a multi-card group swaps inside the group
  assert.deepEqual(moveGroupedFleetId(all, groups, "g2", -1), ["r1", "p1", "hidden", "y1", "g2", "g1"])
  // Moving the first card of a group backward lifts the whole group before the previous provider
  assert.deepEqual(moveGroupedFleetId(all, groups, "g1", -1), ["r1", "p1", "hidden", "g1", "g2", "y1"])
  // Moving a single-card group forward places it after the entire next group
  assert.deepEqual(moveGroupedFleetId(all, groups, "y1", 1), ["r1", "p1", "hidden", "g1", "g2", "y1"])
  // Boundary no-op
  assert.deepEqual(moveGroupedFleetId(all, groups, "r1", -1), all)
  assert.deepEqual(moveGroupedFleetId(all, groups, "g2", 1), all)
  // Cross-group drag moves the whole source block without losing hidden nodes
  assert.deepEqual(reorderGroupedFleetIds(all, groups, "g2", "p1"), ["r1", "g1", "g2", "p1", "hidden", "y1"])
  assert.deepEqual(reorderGroupedFleetIds(all, groups, "r1", "g1"), ["p1", "hidden", "y1", "g1", "g2", "r1"])
  assert.deepEqual(reorderGroupedFleetIds(all, groups, "g2", "g1"), ["r1", "p1", "hidden", "y1", "g2", "g1"])
  // Direct block helper guards invalid inputs
  assert.deepEqual(reorderFleetBlock(all, ["g1", "g2"], "g1", false), all)
})

test("calibration byte helper converts decimal/binary units and rejects invalid values", () => {
  assert.deepEqual(
    calibrationBytesForInput("unidirectional", { split: false, totalGb: 200, txGb: 0, rxGb: 0, unit: "GB" }),
    { rxBytes: 0, txBytes: 200_000_000_000 },
  )
  assert.deepEqual(
    calibrationBytesForInput("bidirectional", { split: false, totalGb: 10, txGb: 0, rxGb: 0, unit: "GiB" }),
    { rxBytes: 5 * 1024 ** 3, txBytes: 5 * 1024 ** 3 },
  )
  assert.deepEqual(
    calibrationBytesForInput("bidirectional", { split: true, totalGb: 0, txGb: 1.5, rxGb: 2.5, unit: "GB" }),
    { rxBytes: 2_500_000_000, txBytes: 1_500_000_000 },
  )
  assert.equal(
    calibrationBytesForInput("bidirectional", { split: false, totalGb: -1, txGb: 0, rxGb: 0, unit: "GB" }),
    null,
  )
})
