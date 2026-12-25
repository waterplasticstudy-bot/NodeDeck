import assert from "node:assert/strict"
import test from "node:test"
import { isFreshAt, latestProbeSummary, probeSummaryExpiry, ViewCache } from "../src/context/viewCache.ts"

function summary(asOfMs) {
  const sample = { stale: false, lastAtMs: asOfMs - 80_000, lossPct: 40 }
  return {
    nodeId: "a", bindingId: "bind", asOfMs, stale: false,
    carriers: { ct: sample, cu: { ...sample, lossPct: 0, lastAtMs: asOfMs }, cm: { ...sample, lastAtMs: null } },
    caps: { nodeId: "a", bindingId: "bind", status: "ready", desiredRevision: "r1", effectiveIntervalMs: { ct: 60_000, cu: 60_000, cm: null } },
    maxLossPct: 40, worstCarrier: "ct", tcpRetransPeakPct: 12,
  }
}

test("summary selects the newer bound observation and rejects future, foreign and obsolete data", () => {
  const live = summary(100_000)
  const disk = summary(120_000)
  const pick = (a, b) => latestProbeSummary(a, b, "a", "bind", "r1", 140_000)
  assert.equal(pick(live, disk), disk)
  assert.equal(pick(disk, live), disk)
  assert.equal(pick(summary(150_000), disk), disk)
  assert.equal(pick({ ...live, nodeId: "b" }, { ...disk, bindingId: "b" }), undefined)
  assert.equal(pick({ ...live, caps: { ...live.caps, desiredRevision: "r0" } }, undefined), undefined)
})

test("per-carrier expiry removes alerts, retains real zero and never renews the observation", () => {
  const data = summary(200_000)
  const read = now => probeSummaryExpiry(data, 150_000, 30_000, now)
  const initial = read(200_000)
  assert.equal(initial.pill.maxLossPct, 40)
  assert.equal(initial.next, 270_001)
  assert.equal(initial.pill.carriers.cm.stale, true)
  const partial = read(initial.next)
  assert.equal(partial.pill.carriers.ct.stale, true)
  assert.equal(partial.pill.maxLossPct, 0)
  assert.equal(partial.pill.worstCarrier, "cu")
  const expired = read(350_000)
  assert.equal(expired.pill.stale, true)
  assert.equal(expired.pill.tcpRetransPeakPct, null)
  assert.equal(expired.pill.maxLossPct, null)
  assert.equal(expired.pill.worstCarrier, null)
  assert.equal(expired.pill.asOfMs, data.asOfMs)
  assert.equal(data.carriers.ct.stale, false)
  assert.equal(probeSummaryExpiry({ ...data, error: {} }, 150_000, 30_000, 200_000).pill.stale, true)
})

test("telemetry and probe freshness survives revisiting a cached window", () => {
  const received = 10_000
  assert.equal(isFreshAt(received, 60_000, received + 1000), true)
  assert.equal(isFreshAt(received, 60_000, received + 59_999), true)
  assert.equal(isFreshAt(received, 60_000, received + 60_000), false)
  assert.equal(isFreshAt(0, 60_000, 1), false)
  assert.equal(isFreshAt(received, 60_000, received - 1), false)
})

test("SWR retains a readable frame while refresh is pending and coalesces readers", async () => {
  const cache = new ViewCache()
  cache.set("node-a", { rows: [1] })
  let finish
  let calls = 0
  const fetcher = () => { calls++; return new Promise((resolve) => { finish = resolve }) }
  const first = cache.refresh("node-a", fetcher)
  const second = cache.refresh("node-a", fetcher)
  await Promise.resolve()
  assert.deepEqual(cache.get("node-a").data.rows, [1])
  assert.equal(cache.get("node-a").loading, true)
  assert.equal(calls, 1)
  finish({ rows: [2] })
  await Promise.all([first, second])
  assert.deepEqual(cache.get("node-a").data.rows, [2])
  assert.equal(cache.get("node-b").data, undefined)
})

test("clearing a generation rejects late responses and permits immediate refresh", async () => {
  const cache = new ViewCache()
  let finish
  const old = cache.refresh("node-a", () => new Promise((resolve) => { finish = resolve }))
  await Promise.resolve()
  cache.clear()
  await cache.refresh("node-a", async () => "new session")
  finish("old session")
  await old
  assert.equal(cache.get("node-a").data, "new session")
})

test("failed refresh preserves previous content and exposes retry feedback", async () => {
  const cache = new ViewCache()
  cache.set("node-a", "previous")
  await cache.refresh("node-a", async () => { throw new Error("offline") })
  assert.equal(cache.get("node-a").data, "previous")
  assert.equal(cache.get("node-a").loading, false)
  assert.equal(cache.get("node-a").error, "offline")
})

test("an explicit refresh after a mutation rejects the pre-mutation response", async () => {
  const cache = new ViewCache()
  let finish
  const old = cache.refresh("node-a", () => new Promise((resolve) => { finish = resolve }))
  await Promise.resolve()
  cache.set("node-a", "mutation")
  await cache.refresh("node-a", async () => "verified mutation", true)
  finish("before mutation")
  await old
  assert.equal(cache.get("node-a").data, "verified mutation")
})

test("invalidatePrefix clears only matching keys and clearGeneration increments on clear", async () => {
  const cache = new ViewCache()
  cache.set("protocols:a", ["vless"])
  cache.set("other:b", 42)
  let notified = 0
  const unsub = cache.subscribe("protocols:a", () => { notified++ })
  cache.invalidatePrefix("protocols:")
  assert.equal(cache.get("protocols:a").data, undefined)
  assert.equal(cache.get("other:b").data, 42)
  assert.equal(notified, 1)
  unsub()
  const before = cache.clearGeneration()
  cache.clear()
  assert.equal(cache.clearGeneration(), before + 1)
})
