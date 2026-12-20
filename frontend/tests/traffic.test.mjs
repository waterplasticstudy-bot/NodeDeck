import assert from "node:assert/strict"
import test from "node:test"
import { uiConfig } from "../src/config/uiConfig.ts"
import { billedTrafficBytes, summarizeOverviewTraffic, trafficQuotaBytes } from "../src/utils/traffic.ts"

const fmtBin = (b) => `${b} B`

test("traffic billing handles asymmetric traffic and preserves legacy modes", () => {
  assert.equal(billedTrafficBytes(240, 80, "max_direction"), 240)
  assert.equal(billedTrafficBytes(80, 240, "max_direction"), 240)
  assert.equal(billedTrafficBytes(240, 80, "unidirectional"), 80)
  assert.equal(billedTrafficBytes(240, 80, "bidirectional"), 320)
  assert.equal(billedTrafficBytes(240, 80, ""), 320)
  assert.equal(billedTrafficBytes(240, 80, "legacy-mode"), 320)
  assert.equal(billedTrafficBytes(0, 0, "max_direction"), 0)
})

test("verified decimal quotas and legacy binary quotas keep their unit", () => {
  assert.equal(trafficQuotaBytes(1500, "GB"), 1_500_000_000_000)
  assert.equal(trafficQuotaBytes(1500), 1500 * 1024 ** 3)
  assert.equal(trafficQuotaBytes(1500, "GiB"), 1500 * 1024 ** 3)
  assert.equal(trafficQuotaBytes(0, "GB"), 0)
})

test("summarizeOverviewTraffic annotates v3 billing cycles, vnstat fallback and unlimited quotas", () => {
  const baseNet = {
    rxBytes: 1_000_000,
    txBytes: 2_000_000,
    monthlyBilled: {
      rxBytes: 100_000_000_000,
      txBytes: 150_000_000_000,
      cycleStart: "2026-12-05",
      resetDay: 5,
      source: "v3_cycle",
    },
  }
  const limited = summarizeOverviewTraffic(
    baseNet,
    { monthlyQuotaGb: 1000, trafficBillingMode: "unidirectional", assetDetails: { quotaUnit: "GB" } },
    uiConfig.fleet.labels,
    fmtBin,
  )
  assert.equal(limited.title, "本账期流量")
  assert.equal(limited.percent, 15)
  assert.equal(limited.unlimited, false)
  assert.match(limited.detailHint, /2026-12-05/)
  assert.match(limited.detailHint, /v3 账期累计/)

  const unlimited = summarizeOverviewTraffic(
    baseNet,
    { monthlyQuotaGb: 0, trafficBillingMode: "bidirectional", assetDetails: { quotaUnit: "GB" } },
    uiConfig.fleet.labels,
    fmtBin,
  )
  assert.equal(unlimited.unlimited, true)
  assert.equal(unlimited.percent, undefined)
  assert.equal(unlimited.displayPercent, "∞")
  assert.match(unlimited.caption, /\/ ∞$/)

  const vnstat = summarizeOverviewTraffic(
    { rxBytes: 0, txBytes: 0, monthlyBilled: { rxBytes: 500, txBytes: 500, source: "vnstat" } },
    { monthlyQuotaGb: 100, trafficBillingMode: "bidirectional" },
    uiConfig.fleet.labels,
    fmtBin,
  )
  assert.equal(vnstat.title, "本月网卡流量")
  assert.equal(vnstat.detailHint, "vnstat 自然月")
})
