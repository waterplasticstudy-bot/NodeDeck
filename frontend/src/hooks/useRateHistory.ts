import { useEffect, useRef, useState } from "react"
import { uiConfig } from "../config/uiConfig"
import type { AuditSnapshot } from "../types/ipc"

export interface RateHistoryStore {
  nodeTotal: number[]
  members: Record<string, number[]>
}

const EMPTY_HISTORY: RateHistoryStore = { nodeTotal: [], members: {} }

function appendCapped(prev: number[] | undefined, value: number, cap: number): number[] {
  const next = prev ? [...prev, value] : [value]
  return next.length > cap ? next.slice(next.length - cap) : next
}

/**
 * 内存环形速率缓冲区（节点总吞吐 + 成员速率，供 96px 状态带与成员检查抽屉 Sparkline 使用）。
 * 切换节点时立即清空；手动模式或采样预热/断档期间不写入失真点。
 */
export function useRateHistory(
  nodeId: string,
  snapshot: AuditSnapshot | undefined,
  pollIntervalSec: number,
): RateHistoryStore {
  const [history, setHistory] = useState<RateHistoryStore>(EMPTY_HISTORY)
  const prevNodeRef = useRef(nodeId)
  const lastSnapRef = useRef<AuditSnapshot | undefined>(undefined)

  useEffect(() => {
    if (prevNodeRef.current !== nodeId) {
      prevNodeRef.current = nodeId
      lastSnapRef.current = undefined
      setHistory(EMPTY_HISTORY)
    }
  }, [nodeId])

  useEffect(() => {
    if (!snapshot || snapshot === lastSnapRef.current) return
    lastSnapRef.current = snapshot
    if (pollIntervalSec <= 0) return
    const state = snapshot.rates?.rateState
    if (state === "warming" || state === "reset" || state === "gap") return

    const cap = uiConfig.timing.sparklinePoints
    const nodeBps = (snapshot.rates?.totalUpBps ?? 0) + (snapshot.rates?.totalDownBps ?? 0)
    const userRates = snapshot.rates?.users ?? {}

    setHistory((prev) => {
      const nextMembers: Record<string, number[]> = { ...prev.members }
      const seen = new Set<string>([...Object.keys(prev.members), ...Object.keys(userRates)])
      for (const name of seen) {
        const u = userRates[name]
        const bps = u ? (u.upBps || 0) + (u.downBps || 0) : 0
        nextMembers[name] = appendCapped(prev.members[name], bps, cap)
      }
      return {
        nodeTotal: appendCapped(prev.nodeTotal, nodeBps, cap),
        members: nextMembers,
      }
    })
  }, [snapshot, pollIntervalSec])

  return history
}
