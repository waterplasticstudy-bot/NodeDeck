import assert from "node:assert/strict"
import test from "node:test"
import { uiConfig } from "../src/config/uiConfig.ts"
import {
  detectDistro, formatBandwidth, formatUptimeCompact, heatLevel, recentHeatSlots,
  isWireguardGateway, latestFleetRates as readRates, wireguardSummary,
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
