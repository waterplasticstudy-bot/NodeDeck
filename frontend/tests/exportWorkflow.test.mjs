import assert from "node:assert/strict"
import test from "node:test"
import { alignMember, changeExportFilename, isDualStackTun, moveSelection, validExportFilename, optionsFromPreset, presetFromDraft, selectionFromPreset, endpointNodeId, selectedMember } from "../src/views/exportWorkflow.ts"

test("Unicode filenames are accepted and Windows traversal and device names rejected", () => {
  assert.equal(validExportFilename("纯自建三线-自用电脑(含运维).yaml", ".yaml"), true)
  for (const value of ["CON.yaml", "a/b.yaml", "a\\b.yaml", "x..yaml", "COM1.js", "a?.yaml", "x\n.yaml", "a. "]) assert.equal(validExportFilename(value), false, value)
})
test("member alignment and ordering retain per-node access and selected endpoints", () => {
  const choices = { a: { role: "landing", member: "Alice", access: "direct" }, b: { role: "front", member: "Bob" } }
  const aligned = alignMember(choices, "Carol")
  assert.equal(aligned.a.member, "Carol")
  assert.equal(aligned.a.access, "direct")
  assert.deepEqual(Object.keys(moveSelection(aligned, "b", -1)), ["b", "a"])
  assert.equal(choices.a.member, "Alice")
})
test("old presets retain defaults and explicit false flags", () => {
  const restored = optionsFromPreset({ format: "standalone_yaml", includeOps: false, includeCnFallbackDirect: null }, { includeCnFallbackDirect: true, includeOpsChannel: true, devicePreset: "universal" })
  assert.equal(restored.includeOpsChannel, false)
  assert.equal(restored.includeCnFallbackDirect, true)
  assert.equal(restored.devicePreset, "universal")
})

const defaults = { format: "standalone_yaml", devicePreset: "universal", standaloneLayout: "minimal", landingAccessMode: "direct", defaultOutboundMode: "landing", mrsMirrorId: "testingcf", includeOpsChannel: true, includeCnFallbackDirect: true, routeMediaToBackup: false }
test("dual-stack TUN is opt-in, retains its preset and gets a separate filename", () => {
  const experiment = { ...defaults, standaloneLayout: "dual_stack_tun", routeMediaToBackup: true }
  const saved = presetFromDraft("lab", "lab", "lab.yaml", experiment, {})
  const restored = optionsFromPreset(saved, defaults)
  assert.equal(isDualStackTun(restored), true)
  assert.equal(restored.routeMediaToBackup, true)
  assert.equal(optionsFromPreset({ format: "standalone_yaml" }, defaults).routeMediaToBackup, false)
  assert.equal(isDualStackTun(defaults), false)
  assert.equal(isDualStackTun({ ...experiment, format: "bettbox_js" }), false)
  const filename = changeExportFilename("电脑.yaml", defaults, experiment, "NodeDeck")
  assert.equal(filename, "电脑-dual-stack-tun.yaml")
  assert.equal(changeExportFilename(filename, experiment, defaults, "NodeDeck"), "电脑.yaml")
  assert.equal(changeExportFilename("电脑.yaml", defaults, { ...defaults, format: "bettbox_js" }, "NodeDeck"), "电脑.js")
})
test("deserialized legacy empty options restore legal defaults without nesting preset metadata", () => {
  const old = { ...Object.fromEntries(Object.keys(defaults).map(key => [key, ""])), includeOps: false, includeCnFallbackDirect: null, id: "old", selection: { x: {} }, options: { unexpected: true } }
  const options = optionsFromPreset(old, defaults)
  for (const key of ["format", "devicePreset", "standaloneLayout", "landingAccessMode", "defaultOutboundMode", "mrsMirrorId"]) assert.equal(options[key], defaults[key])
  assert.equal(options.includeOpsChannel, false)
  assert.equal(options.includeCnFallbackDirect, true)
  assert.equal("selection" in options, false)
  assert.equal("options" in options, false)
  assert.equal("id" in options, false)
})
test("preset order survives JSON object key sorting and legacy IDs resolve current endpoints", () => {
  const a = '["node-a","tls","trojan",443]', b = '["node-b","tls","trojan",443]'
  const choices = { [b]: { role: "landing", member: "Bob", access: "direct" }, [a]: { role: "front", member: "Alice" } }
  const preset = presetFromDraft("p", "p", "p.yaml", defaults, choices)
  preset.selection = Object.fromEntries(Object.entries(preset.selection).sort())
  assert.deepEqual(Object.keys(selectionFromPreset(preset)), [b,a])
  assert.equal(endpointNodeId(a), "node-a")
  assert.equal(endpointNodeId("node-a::tls::Alice"), "node-a")
  const entry = { id: a, node: { id: "node-a" }, inbound: { tag: "tls", index: 0, usersDetail: [{ name: "Alice" },{ name: "Bob" }] } }
  const restored = selectionFromPreset({ nodeKeys: ["node-a::tls::Bob"], frontNodeKeys: [] }, [entry])
  assert.deepEqual(restored[a], { role: "landing", member: "Bob" })
})
test("batch member selection rejects absent and disabled accounts without credential fallback", () => {
  const users = [{ name: "Alice", password: "demo-a" }, { name: "Bob", enabled: false, password: "demo-b" }]
  assert.equal(selectedMember(users, "Alice"), users[0])
  assert.equal(selectedMember(users, "Missing"), null)
  assert.equal(selectedMember(users, "Bob"), null)
  assert.equal(selectedMember([], "Alice"), null)
  assert.equal(selectedMember([], ""), undefined)
})
