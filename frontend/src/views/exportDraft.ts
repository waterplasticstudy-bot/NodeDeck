import { useContext, useEffect, useMemo, useState } from "react"
import { uiConfig } from "../config/uiConfig"
import { api } from "../services/api"
import { ViewCacheContext } from "../context/resources"
import { useApp } from "../context/AppContext"
import { useTelemetryCache } from "../context/nodeFrameStore"
import { isWireguardGateway } from "../utils/fleetPresentation"
import { useProtocolScan } from "../hooks/useProtocolScan"
import type {
  ExportNodeCtx,
  ExportOptions,
  ExportPreview,
  ManagedNode,
  SingboxInbound,
} from "../types/ipc"
import { errorMessage } from "../utils/format"
import { exportNode } from "../utils/share"
import { isDualStackTun, memberId, selectedMember } from "./exportWorkflow"
export { memberId } from "./exportWorkflow"

export interface Endpoint {
  id: string
  label: string
  node: ManagedNode
  inbound: SingboxInbound
}
export interface Picked {
  role: "landing" | "front"
  member: string
  access?: "direct" | "chained"
  publicKey?: string
}
export type Selection = Record<string, Picked>
type Protocols = { entries: Endpoint[]; error?: string; gateway?: string }
// Members and exporter use the same session-local protocol inventory.
export function useProtocols(nodes: ManagedNode[]) {
  const { data, error, loading, reload } = useProtocolScan()
  const { frameStore } = useApp()
  const cache = useTelemetryCache(frameStore)
  const gateways = JSON.stringify(nodes.filter(node => isWireguardGateway(node, cache.nodes[node.id]?.overview) ||
    /wireguard/i.test(node.assetDetails?.serviceName ?? "")).map(node => node.id))
  const gatewayIds = useMemo(() => new Set<string>(JSON.parse(gateways)), [gateways])
  const results = useMemo(() => new Map<string, Protocols>((data ?? []).flatMap(current => {
    const node = nodes.find(node => node.id === current.nodeId)
    if (!node) return []
    const entries = current.inbounds.map((inbound, index) => ({
      id: JSON.stringify([node.id, inbound.tag, inbound.type, inbound.listenPort]),
      label: `${node.name} · ${inbound.tag} [${inbound.type} ${node.host}:${inbound.listenPort ?? "—"}]`,
      node, inbound: { ...inbound, index: inbound.index ?? index },
    }))
    const gateway = current.installed === false && !entries.length && gatewayIds.has(node.id)
    return [[node.id, { entries, ...(gateway ? { gateway: node.name } : current.error ? { error: node.name + " · " + current.error } : {}) }]]
  })), [data, nodes, gatewayIds])
  if (error && !results.size) results.set("error", { entries: [], error })
  return { results, syncing: loading && !data, refreshing: loading, sync: reload }
}

function endpointNode(entry: Endpoint, choice: Picked) {
  const { node, inbound } = entry
  const user = selectedMember(inbound.usersDetail, choice.member)
  if (user === null) throw new Error(uiConfig.exporter.text.missingMember + choice.member)
  const ctx = exportNode({ node, inbound, user }, choice.publicKey)
  const name = node.name + " · " + inbound.tag
  return { ...ctx, nodeName: name, landingName: name, directLanding: choice.access === "direct", dialerProxy: choice.access === "chained" ? uiConfig.exporter.chainFrontMarker : "" }
}

export function initialChoice(entry: Endpoint): Picked {
  const members = entry.inbound.usersDetail.filter((user) => user.enabled !== false)
  return { role: "landing", member: members[0] ? memberId(members[0]) : "" }
}
export function ready(entry: Endpoint) {
  try {
    endpointNode(entry, initialChoice(entry))
    return true
  } catch {
    return false
  }
}
function httpUrl(value: string) {
  try {
    return /^https?:\/\//i.test(value) && !!new URL(value).hostname && !/\s/.test(value)
  } catch {
    return false
  }
}
interface Draft {
  request?: { nodes: ExportNodeCtx[]; options: ExportOptions }
  problem?: string
}
export function createDraft(
  entries: Endpoint[],
  choices: Selection,
  options: ExportOptions,
  hosts: string[],
): Draft {
  const nodes: ExportNodeCtx[] = []
  const frontCtxs: ExportNodeCtx[] = []
  const experiment = isDualStackTun(options)
  if (!entries.length) return { problem: "未同步到有效协议，请检查节点后重试" }
  for (const [id, choice] of Object.entries(choices)) {
    const entry = entries.find((candidate) => candidate.id === id)
    if (!entry) return { problem: "已选入站已失效，请移除失效项或重新同步" }
    try {
      const context: ExportNodeCtx = endpointNode(entry, choice)
      if (experiment) {
        if (choice.role === "front" || choice.access === "chained")
          return { problem: uiConfig.exporter.text.dualStackDirect }
        const details = entry.node.assetDetails
        if (!/^\d+(\.\d+){3}$/.test(context.host.trim()) && typeof details?.ipv4 === "string")
          context.host = details.ipv4.trim()
        if (!nodes.length && typeof details?.ipv6 === "string") context.publicIpv6 = details.ipv6.trim()
      }
      if (choice.role === "landing") nodes.push(context)
      else frontCtxs.push(context)
    } catch (error) {
      return { problem: experiment ? errorMessage(error) : entry.label + " · " + errorMessage(error) }
    }
  }
  if (!nodes.length) return { problem: "请至少选择一个落地入站" }
  const standalone = options.format === "standalone_yaml"
  if (standalone && options.standaloneLayout === "dual_landing") {
    const hosts = new Set(nodes.map((node) => node.host.trim().toLowerCase()))
    if (hosts.size < 2) return { problem: "双落地布局需要选择来自两台不同主机的落地入站" }
  }
  const frontSubUrl = options.format === "all_platform_yaml" ? options.frontSubUrl.trim() : ""
  if (options.format === "all_platform_yaml" && !httpUrl(frontSubUrl))
    return { problem: "请填写有效的 HTTP(S) 前置订阅地址" }
  if (options.testUrl.trim() && !httpUrl(options.testUrl.trim())) return { problem: "测速地址需要使用 HTTP(S)" }
  const includeOpsChannel = !experiment && (options.devicePreset === "desktop_ops" || (!["mobile_cn", "desktop_daily"].includes(options.devicePreset) && options.includeOpsChannel))
  const extraManagedIps = includeOpsChannel && (options.includeAllManagedIps || options.devicePreset === "desktop_ops") ? [...new Set(hosts)] : []
  return {
    request: {
      nodes,
      options: {
        ...options,
        includeOpsChannel,
        frontCtxs,
        frontSubUrl,
        extraManagedIps,
        testUrl: options.testUrl.trim(),
        customExclude: options.format === "all_platform_yaml" ? options.customExclude : "",
      },
    },
  }
}

interface PreviewState {
  draft: Draft
  preview?: ExportPreview
  error?: string
}
export function usePreview(draft: Draft) {
  const viewCache = useContext(ViewCacheContext)
  const [result, setResult] = useState<PreviewState | undefined>(() => viewCache?.get<PreviewState>("export-preview").data)
  const [attempt, setAttempt] = useState(0)
  useEffect(() => {
    const { request } = draft
    if (!request) return
    let active = true
    const timer = window.setTimeout(async () => {
      try {
        const preview = await api.domainBuildExportPreview(request)
        if (!active) return
        const errors = [...preview.validation.errors, ...(preview.lint?.errors ?? [])]
        if (
          !preview.validation.ok ||
          !preview.lint?.ok ||
          errors.length ||
          !preview.content.trim() ||
          preview.content.includes("REPLACE_WITH_FRONT_AIRPORT_SUB_URL")
        )
          throw new Error(errors.join(" · ") || "成品未通过结构自检")
        const next = { draft, preview }
        setResult(next)
        if (!isDualStackTun(request.options)) viewCache?.set("export-preview", next)
      } catch (reason) {
        if (active) setResult({ draft, error: errorMessage(reason) })
      }
    }, uiConfig.timing.exportPreviewDelayMs)
    return () => {
      active = false
      clearTimeout(timer)
    }
  }, [draft, attempt, viewCache])
  const current = result?.draft === draft ? result : undefined
  return {
    preview: current?.preview,
    previousPreview: draft.problem ? undefined : result?.preview,
    error: draft.problem || current?.error,
    retry: current?.error
      ? () => {
          setResult(undefined)
          setAttempt((n) => n + 1)
        }
      : undefined,
  }
}
