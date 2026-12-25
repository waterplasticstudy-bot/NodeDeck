import type { ExportOptions, ExportPresetConfig, InboundUser } from "../types/ipc"
import type { Endpoint, Picked, Selection } from "./exportDraft"

export const dualStackLayout = "dual_stack_tun"
export const dualStackSuffix = "-dual-stack-tun"

export function isDualStackTun(options: ExportOptions) {
  return options.format === "standalone_yaml" && options.standaloneLayout === dualStackLayout
}

export function changeExportFilename(filename: string, previous: ExportOptions, next: ExportOptions, baseName: string) {
  let stem = filename.replace(/\.(yaml|js)$/i, "") || baseName
  if (isDualStackTun(previous) && stem.endsWith(dualStackSuffix)) stem = stem.slice(0, -dualStackSuffix.length)
  if (isDualStackTun(next) && !stem.endsWith(dualStackSuffix)) stem += dualStackSuffix
  return stem + (next.format === "bettbox_js" ? ".js" : ".yaml")
}

export function memberId(user: InboundUser) {
  return user.name || user.username || ""
}

export function selectedMember(users: InboundUser[], member: string) {
  const user = users.find(user => memberId(user) === member)
  if ((member || users.length) && (!user || user.enabled === false)) return null
  return user
}

export function validExportFilename(filename: string, extension?: string) {
  const stem = (filename.split(".")[0] ?? "").trim().toUpperCase()
  return !!filename.trim() && !/[\\/:*?"<>|\p{Cc}]/u.test(filename) &&
    !filename.includes("..") && !/[ .]$/.test(filename) &&
    !/^(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])$/.test(stem) && (!extension || filename.endsWith(extension))
}

export function alignMember(choices: Selection, member: string): Selection {
  return Object.fromEntries(Object.entries(choices).map(([id, choice]) => [id, { ...choice, member }]))
}

export function moveSelection(choices: Selection, id: string, direction: number): Selection {
  const rows = Object.entries(choices)
  const from = rows.findIndex(([key]) => key === id)
  const to = from + direction
  if (from < 0 || to < 0 || to >= rows.length) return choices
  ;[rows[from], rows[to]] = [rows[to]!, rows[from]!]
  return Object.fromEntries(rows)
}

export function presetFromDraft(id: string, name: string, filename: string, options: ExportOptions, selection: Selection): ExportPresetConfig {
  return {
    ...options, id, name, filename, nodeKeys: Object.keys(selection).filter(key => selection[key]?.role === "landing"),
    frontNodeKeys: Object.keys(selection).filter(key => selection[key]?.role === "front"),
    includeOps: options.includeOpsChannel, exitFallbackMode: "", exitFallbackRegions: [], frontRegionMode: "", frontRegions: [],
    selection, selectionOrder: Object.keys(selection), options,
  }
}

export function optionsFromPreset(preset: ExportPresetConfig, defaults: ExportOptions): ExportOptions {
  const stored = preset.options && typeof preset.options === "object" ? preset.options as Partial<ExportOptions> : {}
  // Project only option keys. Repeated saves must not nest entire presets in options.
  const result = { ...defaults } as ExportOptions
  for (const key of Object.keys(defaults) as (keyof ExportOptions)[]) {
    const value = stored[key] ?? preset[key]
    if (value != null && typeof value === typeof defaults[key]) Object.assign(result, { [key]: value })
  }
  const enumeration = <T extends string>(value: T, valid: readonly string[], fallback: T) => valid.includes(value) ? value : fallback
  result.format = enumeration(result.format, ["standalone_yaml", "all_platform_yaml", "bettbox_js"], defaults.format)
  result.devicePreset = enumeration(result.devicePreset, ["universal", "desktop_ops", "desktop_daily", "mobile_cn"], defaults.devicePreset)
  result.standaloneLayout = enumeration(result.standaloneLayout, ["minimal", "standard", "dual_landing", dualStackLayout], defaults.standaloneLayout)
  result.landingAccessMode = enumeration(result.landingAccessMode, ["direct", "chained", "direct_with_chain_backup"], defaults.landingAccessMode)
  result.defaultOutboundMode = enumeration(result.defaultOutboundMode, ["landing", "airport"], defaults.defaultOutboundMode)
  if (!result.mrsMirrorId) result.mrsMirrorId = defaults.mrsMirrorId
  result.includeOpsChannel = stored.includeOpsChannel ?? preset.includeOps ?? defaults.includeOpsChannel
  result.includeCnFallbackDirect = stored.includeCnFallbackDirect ?? preset.includeCnFallbackDirect ?? defaults.includeCnFallbackDirect
  return result
}

export function endpointNodeId(key: string): string {
  try {
    const parsed: unknown = JSON.parse(key)
    if (Array.isArray(parsed) && typeof parsed[0] === "string") return parsed[0]
  } catch { /* Older presets use node::inbound identifiers. */ }
  return key.split("::")[0] ?? ""
}

export function selectionFromPreset(preset: ExportPresetConfig, entries: Endpoint[] = []): Selection {
  const stored = preset.selection && typeof preset.selection === "object" ? preset.selection as Selection : {}
  const keys = Array.from(new Set([
    ...(Array.isArray(preset.selectionOrder) ? preset.selectionOrder.filter((key): key is string => typeof key === "string") : []),
    ...preset.nodeKeys, ...preset.frontNodeKeys, ...Object.keys(stored),
  ]))
  return Object.fromEntries(keys.map(key => {
    const previous = stored[key]
    const parts = key.split("::")
    const candidates = entries.filter(entry => entry.node.id === endpointNodeId(key))
    const entry = entries.find(entry => entry.id === key) ?? candidates.find(entry =>
      parts.slice(1).includes(entry.inbound.tag) || parts.slice(1).includes(String(entry.inbound.index))) ??
      (candidates.length === 1 ? candidates[0] : undefined)
    const users = entry?.inbound.usersDetail.filter(user => user.enabled !== false) ?? []
    const memberName = (user: typeof users[number]) => user.name || user.username || ""
    const legacyMember = users.find(user => parts.slice(1).includes(memberName(user)))
    const choice: Picked = previous ?? {
      role: preset.frontNodeKeys.includes(key) ? "front" : "landing",
      member: legacyMember ? memberName(legacyMember) : users[0] ? memberName(users[0]) : "",
    }
    return [entry?.id ?? key, choice]
  }))
}
