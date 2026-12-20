import assert from "node:assert/strict"
import test from "node:test"
import { billedTrafficBytes, trafficQuotaBytes } from "../src/utils/traffic.ts"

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
