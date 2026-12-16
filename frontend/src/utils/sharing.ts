import type { Tone } from "../components/glass"
import type { MemberSharingAssessment, NodeSharingSummary, SharingRiskLevel } from "../types/ipc"

export interface SharingRiskMeta {
  level: SharingRiskLevel
  label: string
  shortLabel: string
  tone: Tone
  rank: number
  isRedAnchor: boolean
  description: string
}

/** 成员防共用 10 级风险语义唯一真源（Overview / Audit / Inspector 共用） */
export const SHARING_RISK_META: Record<SharingRiskLevel, SharingRiskMeta> = {
  high: {
    level: "high",
    label: "疑似共用",
    shortLabel: "疑似共用",
    tone: "danger",
    rank: 0,
    isRedAnchor: true,
    description: "检测到跨运营商地址池持续并发访问，建议核对近期 IP 或临时断开/停用",
  },
  observing: {
    level: "observing",
    label: "跨段观察中",
    shortLabel: "观察中",
    tone: "warn",
    rank: 1,
    isRedAnchor: false,
    description: "短时出现跨地址池切换，系统正在连续多帧确认以排除网络瞬时切换误报",
  },
  recent_shared: {
    level: "recent_shared",
    label: "24h 曾并发",
    shortLabel: "曾并发",
    tone: "warn",
    rank: 2,
    isRedAnchor: false,
    description: "过去 24 小时内曾出现过跨段并发记录，当前已恢复单段或离线",
  },
  same_pool: {
    level: "same_pool",
    label: "同运营商池",
    shortLabel: "同池多段",
    tone: "warn",
    rank: 3,
    isRedAnchor: false,
    description: "多个公网出口同属一个 /16 或 /48 运营商地址池，常见于移动 CGNAT 或家庭宽带多拨",
  },
  dual_stack: {
    level: "dual_stack",
    label: "双栈在线",
    shortLabel: "双栈在线",
    tone: "good",
    rank: 4,
    isRedAnchor: false,
    description: "同一设备的 IPv4 与 IPv6 双栈并行连接，属正常单人行为",
  },
  trusted: {
    level: "trusted",
    label: "已信任多出口",
    shortLabel: "已信任",
    tone: "good",
    rank: 5,
    isRedAnchor: false,
    description: "命中当前成员的信任网段或已开启多出口白名单",
  },
  relay_only: {
    level: "relay_only",
    label: "经中转在线",
    shortLabel: "中转在线",
    tone: "good",
    rank: 6,
    isRedAnchor: false,
    description: "当前来源均来自已纳管的前置中转节点，已自动排除误判",
  },
  normal: {
    level: "normal",
    label: "在线",
    shortLabel: "在线",
    tone: "good",
    rank: 7,
    isRedAnchor: false,
    description: "当前处于单一公网网段正常连接",
  },
  roaming: {
    level: "roaming",
    label: "24h 多地漫游",
    shortLabel: "多地漫游",
    tone: "neutral",
    rank: 8,
    isRedAnchor: false,
    description: "24 小时内先后出现多组不同公网网段，但未形成跨池并发",
  },
  offline: {
    level: "offline",
    label: "离线",
    shortLabel: "离线",
    tone: "neutral",
    rank: 9,
    isRedAnchor: false,
    description: "当前无活动连接",
  },
}

export function getSharingMeta(level?: SharingRiskLevel | null): SharingRiskMeta {
  return SHARING_RISK_META[level ?? "offline"] ?? SHARING_RISK_META.offline
}

export function isOnlineAssessment(assessment?: MemberSharingAssessment | null, activeConns = 0): boolean {
  if (activeConns > 0) return true
  if (!assessment) return false
  return assessment.riskLevel !== "offline" && assessment.riskLevel !== "recent_shared" && assessment.riskLevel !== "roaming"
}

export function summarizeNodeRisk(summary?: NodeSharingSummary | null): {
  label: string
  tone: Tone
  pulse: boolean
  firstUser?: string
} {
  if (!summary) return { label: "未检测", tone: "neutral", pulse: false }
  if (summary.highRiskMembers > 0) {
    return {
      label: `${summary.highRiskMembers} 人疑似共用`,
      tone: "danger",
      pulse: false,
      firstUser: summary.flaggedUsers[0],
    }
  }
  if ((summary.observingMembers ?? 0) > 0) {
    return {
      label: `${summary.observingMembers} 人跨段观察`,
      tone: "warn",
      pulse: false,
    }
  }
  if ((summary.samePoolMembers ?? 0) > 0) {
    return {
      label: `${summary.samePoolMembers} 人同池多出口`,
      tone: "warn",
      pulse: false,
    }
  }
  if (summary.recentSharedMembers > 0) {
    return {
      label: `${summary.recentSharedMembers} 人 24h 曾并发`,
      tone: "warn",
      pulse: false,
    }
  }
  if (summary.onlineMembers > 0) {
    return {
      label: `${summary.onlineMembers} 人在线`,
      tone: "good",
      pulse: true,
    }
  }
  return { label: "当前空闲", tone: "neutral", pulse: false }
}
