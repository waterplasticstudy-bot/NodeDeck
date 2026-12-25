import assert from "node:assert/strict"
import test from "node:test"
import { relayAlert, relayTone } from "../src/utils/relayHealth.ts"
import { uiConfig } from "../src/config/uiConfig.ts"

test("separate a shared incident from one path or an inconclusive control-plane read", () => {
  assert.equal(relayAlert("listening", ["ok", "ok"]), undefined)
  assert.equal(relayAlert("listening", ["probeFailed", "ok"]), undefined)
  assert.equal(relayAlert("timeout", ["unreachable", "timeout"]), undefined)
  assert.equal(relayAlert(undefined, ["probeFailed", undefined]), undefined)
  assert.equal(relayAlert("listening", ["domainFailed", "probeFailed"]), "shared")
  assert.equal(relayAlert("listenerMissing", ["ok", "ok"]), "down")
  assert.equal(relayAlert("serviceDown", ["exitMismatch", "ok"]), "stop")
  assert.equal(relayAlert("listening", ["dnsMismatch", "ok"]), "stop")
})

test("only verified exits and live listeners receive the healthy tone", () => {
  const statuses = Object.keys(uiConfig.relayHealth.status)
  assert.deepEqual(statuses.filter(status => relayTone(status) === "good"), ["ok", "listening"])
  assert.equal(relayTone(), "neutral")
  assert.equal(relayTone("unverified"), "warn")
})
