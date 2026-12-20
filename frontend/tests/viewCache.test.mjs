import assert from "node:assert/strict"
import test from "node:test"
import { isFreshAt, ViewCache } from "../src/context/viewCache.ts"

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
