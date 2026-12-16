import { useEffect, useRef, useState } from "react"
import { uiConfig } from "../config/uiConfig"
import { api } from "../services/api"
import type {
  ExportNodeCtx,
  ExportOptions,
  ExportPreview,
  InboundUser,
  ManagedNode,
  SingboxInbound,
} from "../types/ipc"
import { errorMessage } from "../utils/format"
import { exportNode } from "../utils/share"

export interface Endpoint {
  id: string
  label: string
  node: ManagedNode
  inbound: SingboxInbound
}
export interface Picked {
  role: "landing" | "front"
  member: string
  publicKey?: string
}
export type Selection = Record<string, Picked>
type Protocols = { entries: Endpoint[]; error?: string }
export function memberId(user: InboundUser) {
  return user.name || user.username || ""
}

async function syncNode(node: ManagedNode): Promise<Protocols> {
  try {
    const current = await api.fetchSingboxConfig({ nodeId: node.id })
    if (!current.installed) throw new Error("未安装 sing-box")
    if (!current.inbounds.length) throw new Error("没有可用入站")
    const entries = current.inbounds.map((inbound, index) => ({
      id: JSON.stringify([node.id, inbound.tag, inbound.type, inbound.listenPort]),
      label: `${node.name} · ${inbound.tag} [${inbound.type} ${node.host}:${inbound.listenPort ?? "—"}]`,
      node,
      inbound: { ...inbound, index: inbound.index ?? index },
    }))
    return { entries }
  } catch (reason) {
    return { entries: [], error: node.name + " · " + errorMessage(reason) }
  }
}

// 只在进入页面、机器变更和显式同步时读取协议，避免全局轮询不断重新建立 SSH 连接。
export function useProtocols(nodes: ManagedNode[]) {
  const [results, setResults] = useState<Map<string, Protocols>>(new Map())
  const [syncing, setSyncing] = useState(true)
  const generation = useRef(0)
  const running = useRef(false)
  async function sync(all: boolean) {
    if (running.current) return
    running.current = true
    setSyncing(true)
    const ticket = ++generation.current
    const next = new Map(results)
    const queue = nodes.filter((node) => all || !next.get(node.id)?.entries.length)
    async function worker() {
      while (ticket === generation.current) {
        const node = queue.shift()
        if (!node) return
        next.set(node.id, await syncNode(node))
      }
    }
    await Promise.all(Array.from({ length: Math.min(queue.length, uiConfig.exporter.syncConcurrency) }, worker))
    if (ticket === generation.current) {
      setResults(next)
      setSyncing(false)
      running.current = false
    }
  }
  useEffect(() => {
    const ticket = ++generation.current
    queueMicrotask(() => {
      if (ticket === generation.current) void sync(false)
    })
    return () => {
      generation.current++
      running.current = false
    }
  }, [])
  return { results, syncing, sync }
}

function endpointNode(entry: Endpoint, choice: Picked) {
  const { node, inbound } = entry
  const user = inbound.usersDetail.find((item) => memberId(item) === choice.member)
  const ctx = exportNode({ node, inbound, user }, choice.publicKey)
  const name = node.name + " · " + inbound.tag
  return { ...ctx, nodeName: name, landingName: name }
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
  if (!entries.length) return { problem: "未同步到有效协议，请检查节点后重试" }
  for (const [id, choice] of Object.entries(choices)) {
    const entry = entries.find((candidate) => candidate.id === id)
    if (!entry) return { problem: "已选入站已失效，请移除失效项或重新同步" }
    try {
      const context = endpointNode(entry, choice)
      if (choice.role === "landing") nodes.push(context)
      else frontCtxs.push(context)
    } catch (error) {
      return { problem: entry.label + " · " + errorMessage(error) }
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
  const includeOpsChannel = options.format === "bettbox_js" || options.includeOpsChannel
  const extraManagedIps = includeOpsChannel && options.includeAllManagedIps ? [...new Set(hosts)] : []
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
  const [result, setResult] = useState<PreviewState>()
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
        setResult({ draft, preview })
      } catch (reason) {
        if (active) setResult({ draft, error: errorMessage(reason) })
      }
    }, uiConfig.timing.exportPreviewDelayMs)
    return () => {
      active = false
      clearTimeout(timer)
    }
  }, [draft, attempt])
  const current = result?.draft === draft ? result : undefined
  return {
    preview: current?.preview,
    error: draft.problem || current?.error,
    retry: current?.error
      ? () => {
          setResult(undefined)
          setAttempt((n) => n + 1)
        }
      : undefined,
  }
}
