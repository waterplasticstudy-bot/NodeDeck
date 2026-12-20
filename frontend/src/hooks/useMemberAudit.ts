import { useEffect, useMemo, useState } from "react"
import { uiConfig } from "../config/uiConfig"
import { useApp, useResource } from "../context/AppContext"
import type { TelemetryCacheSnapshot } from "../types/ipc"
import { api } from "../services/api"
import { formatTime } from "../utils/format"
import { buildMemberModels, summarizeMembers } from "../utils/members"
import { useRateHistory } from "./useRateHistory"
import { useNodeFrame } from "../context/nodeFrameStore"

function memberExpiryMs(sampledAt: number, intervalSec: number) {
  return sampledAt + (intervalSec || uiConfig.monitoring.defaultIdleSec) * uiConfig.monitoring.stalePeriods * 1000
}

/** 仅在下一批样本过期时重绘，手动模式也不会无限期显示旧状态。 */
function useMemberExpiry(deadline: number) {
  const [, setExpiredAt] = useState(0)
  useEffect(() => {
    if (!Number.isFinite(deadline) || !deadline) return
    const timer = window.setTimeout(() => setExpiredAt(deadline), Math.max(0, deadline - Date.now()))
    return () => window.clearTimeout(timer)
  }, [deadline])
}

export function useFreshMemberNodes(cache: TelemetryCacheSnapshot) {
  const { node, activeInterval, idleInterval } = useApp()
  const now = Date.now()
  const freshNodes = new Set<string>()
  let nextExpiry = Infinity
  for (const cached of Object.values(cache.nodes)) {
    const stamp = cached.memberSampledAtMs
    if (!stamp || cached.lastError || stamp > now) continue
    const deadline = memberExpiryMs(stamp, cached.nodeId === node?.id ? activeInterval : idleInterval)
    if (deadline > now) {
      freshNodes.add(cached.nodeId)
      nextExpiry = Math.min(nextExpiry, deadline)
    }
  }
  useMemberExpiry(nextExpiry)
  return freshNodes
}

export function useMemberAudit(nodeId: string, paused = false, preferOverview = false) {
  const { config, activeInterval, frameStore, nodes } = useApp()
  const node = nodes.find((item) => item.id === nodeId)
  const bindingKey = JSON.stringify([nodeId, node?.host, node?.sshPort, node?.sshUser, node?.sshKeyPath])
  const frame = useNodeFrame(frameStore, nodeId)
  const overviewAudit = preferOverview ? frame.cached?.overview?.auditSnapshot : undefined
  const overviewFresh = Boolean(overviewAudit?.connections && frame.cached?.memberSampledAtMs &&
    Date.now() < memberExpiryMs(frame.cached.memberSampledAtMs, activeInterval))
  const resource = useResource(async () => {
    if (overviewFresh && overviewAudit) return { ...overviewAudit, receivedAt: frame.cached!.memberSampledAtMs!, nodeId }
    const snapshot = await api.fetchAudit({ nodeId })
    return { ...snapshot, receivedAt: Date.now(), nodeId }
  }, [bindingKey], { enabled: Boolean(nodeId) && (!preferOverview || !!frame.cached?.overview), paused, cacheKey: "audit:" + bindingKey })
  const error = overviewFresh ? "" : resource.error
  const data = overviewFresh && overviewAudit
    ? { ...overviewAudit, receivedAt: frame.cached!.memberSampledAtMs!, nodeId }
    : resource.data?.nodeId === nodeId ? resource.data : undefined
  const [previous, setPrevious] = useState({ nodeId, time: 0 })
  const valid = data && data.enabled !== false && data.apiError == null
  useEffect(() => {
    if (error || (data && !valid)) frameStore.invalidateMembers(nodeId)
  }, [data, error, frameStore, nodeId, valid])
  const sampleTime = valid ? data.receivedAt : 0
  useEffect(() => {
    if (sampleTime) setPrevious({ nodeId, time: sampleTime })
    else setPrevious((prev) => prev.nodeId === nodeId ? prev : { nodeId, time: 0 })
  }, [nodeId, sampleTime])
  const lastUpdate = sampleTime || (previous.nodeId === nodeId ? previous.time : 0)
  const deadline = sampleTime ? memberExpiryMs(sampleTime, activeInterval) : 0
  useMemberExpiry(deadline)
  const available = !error && Date.now() < deadline
  const members = useMemo(() => buildMemberModels(data, config, nodeId, available), [data, config, nodeId, available])
  const summary = useMemo(() => summarizeMembers(members, available), [members, available])
  const history = useRateHistory(nodeId, available ? data : undefined, config.pollIntervalSec)
  const updateText = lastUpdate ? `${formatTime(lastUpdate)} 更新` : ""
  let status = updateText
  if (data?.enabled === false) status = "连接审计未开启"
  else if (error || data?.apiError != null) status = [updateText, "采集失败"].filter(Boolean).join(" · ")
  else if (sampleTime && !available) status = `${updateText} · 已过期`
  else if (paused || !activeInterval) status = [updateText, paused ? "已暂停" : "手动刷新"].filter(Boolean).join(" · ")

  return {
    ...resource, data, members, summary, history, available, status,
    error: error || (data?.apiError != null ? "无法读取节点连接列表，请检查统计接口后重试。" : ""),
  }
}
