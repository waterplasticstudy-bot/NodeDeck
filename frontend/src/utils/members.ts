import type { Tone } from "../components/glass"
import { uiConfig } from "../config/uiConfig"
import type {
  AppConfig,
  AuditRateState,
  AuditSnapshot,
  FlaggedConnection,
  MemberIpEntry,
  MemberPolicy,
  MemberSharingAssessment,
} from "../types/ipc"
import { formatDateTime, formatRate } from "./format"
import { getSharingMeta, isOnlineAssessment, type SharingRiskMeta } from "./sharing"

export interface MemberPoolGroup {
  poolPrefix: string
  isIpv6: boolean
  entries: MemberIpEntry[]
  activeCount: number
  trusted: boolean
}

export interface MemberViewModel {
  name: string
  online: boolean
  presence: keyof typeof memberPresence
  lastSeenMs: number
  activeConns: number
  upBps: number
  downBps: number
  totalBps: number
  rateState: AuditRateState
  todayBytes: number
  monthBytes: number
  monthUp: number
  monthDown: number
  totalBytes: number
  sharePct: number
  quotaGb: number | null
  quotaUnlimited: boolean
  quotaPct: number | null
  quotaTone: Tone
  barPct: number
  barTone: Tone
  assessment: MemberSharingAssessment
  risk: SharingRiskMeta
  policy?: MemberPolicy
  connections: FlaggedConnection[]
  activeIps: string[]
  activeSubnets: string[]
  activePools: string[]
  poolGroups: MemberPoolGroup[]
  suspiciousHosts: string[]
}

export const memberPresence = {
  active: { label: "活跃", tone: "good" },
  idle: { label: "空闲", tone: "warn" },
  online: { label: "在线", tone: "good" },
  offline: { label: "离线", tone: "neutral" },
  unknown: { label: "状态未知", tone: "neutral" },
} as const

export const unattributedMember = "未标注"

export function memberActivity(member: MemberViewModel) {
  if (member.presence === "unknown") return "等待有效采样"
  if (!member.online) return member.lastSeenMs ? `上次活跃 ${formatDateTime(member.lastSeenMs)}` : "暂无活跃记录"
  const count = member.activeConns ? `${member.activeConns} 条连接` : "连接数未知"
  return member.activeIps.length ? `${count} · ${member.activeIps.length} IP` : count
}

export function memberRate(member: MemberViewModel) {
  if (!member.online) return { text: "—", idle: true }
  if (member.presence === "idle") return { text: "暂无传输", idle: true }
  if (member.presence === "online" && (member.rateState === "ok" || member.rateState === "idle")) {
    return { text: "速率待采样", idle: true }
  }
  return formatCalmRate(member.upBps, member.downBps, member.rateState)
}

export function memberRiskLabel(member: MemberViewModel) {
  if (member.presence === "unknown") return "待检测"
  if (member.risk.level === "offline") return member.online ? "来源未知" : "—"
  return member.risk.shortLabel
}

export function summarizeMembers(members: MemberViewModel[], available: boolean) {
  const named = members.filter((member) => member.name !== unattributedMember)
  const online = named.filter((member) => member.online).length
  const alerts = named.filter((member) => member.risk.tone === "warn" || member.risk.isRedAnchor)
  const firstAlert = alerts.find((member) => member.risk.isRedAnchor) ?? alerts[0]
  return {
    label: available ? `${online} / ${named.length} 人在线` : memberPresence.unknown.label,
    online, firstAlert, alertCount: alerts.length,
  }
}

/** 解析单节点单成员的有效月度配额：显式不限开关优先于全局同名回退。 */
export function resolveMemberQuota(
  config: AppConfig | null | undefined,
  nodeId: string,
  member: string,
): { quotaGb: number | null; unlimited: boolean } {
  const scopedKey = `${nodeId}:${member}`
  if (config?.memberQuotaUnlimited?.[scopedKey]) {
    return { quotaGb: null, unlimited: true }
  }
  const scoped = config?.memberQuotasGb?.[scopedKey]
  if (typeof scoped === "number" && scoped > 0) {
    return { quotaGb: scoped, unlimited: false }
  }
  const bare = config?.memberQuotasGb?.[member]
  if (typeof bare === "number" && bare > 0) {
    return { quotaGb: bare, unlimited: false }
  }
  return { quotaGb: null, unlimited: false }
}

/** 格式化实时速率文案：用「空闲 / 预热中 / 已重计 / 中断」取代无意义的「0 B/s」。 */
export function formatCalmRate(
  upBps: number,
  downBps: number,
  rateState?: AuditRateState,
  activeConns?: number,
): { text: string; idle: boolean } {
  const total = Math.max(0, (upBps || 0) + (downBps || 0))
  if (rateState === "warming") return { text: "预热中", idle: true }
  if (rateState === "reset") return { text: "引擎重计", idle: true }
  if (rateState === "gap") return { text: "采样中断", idle: true }
  if (total === 0) {
    if (activeConns != null && activeConns === 0) return { text: "离线", idle: true }
    return { text: "空闲", idle: true }
  }
  return { text: `↓ ${formatRate(downBps)} · ↑ ${formatRate(upBps)}`, idle: false }
}

/** 将成员 24h IP 轨迹按 /16 或 /48 运营商地址池分组，方便一眼分辨 CGNAT 与跨网段共用。 */
export function groupIpsByPool(entries: MemberIpEntry[], trustedCidrs: string[] = []): MemberPoolGroup[] {
  const map = new Map<string, MemberPoolGroup>()
  const trustedSet = new Set(trustedCidrs)
  for (const entry of entries) {
    const pool = entry.poolPrefix || entry.subnet || entry.ip
    const existing = map.get(pool)
    if (existing) {
      existing.entries.push(entry)
      if (entry.active) existing.activeCount += 1
    } else {
      map.set(pool, {
        poolPrefix: pool,
        isIpv6: entry.isIpv6,
        entries: [entry],
        activeCount: entry.active ? 1 : 0,
        trusted: trustedSet.has(pool) || trustedSet.has(entry.subnet),
      })
    }
  }
  return Array.from(map.values())
    .map((group) => ({
      ...group,
      entries: [...group.entries].sort((a, b) => Number(b.active) - Number(a.active) || b.lastSeen - a.lastSeen),
    }))
    .sort((a, b) => b.activeCount - a.activeCount || b.entries.length - a.entries.length || a.poolPrefix.localeCompare(b.poolPrefix))
}

function fallbackAssessment(user: string): MemberSharingAssessment {
  return {
    user,
    riskLevel: "offline",
    riskLabel: "离线",
    activeIps: [],
    activeSubnets: [],
    activePoolPrefixes: [],
    activeV4Subnets: 0,
    activeV6Subnets: 0,
    activeV4Pools: 0,
    activeV6Pools: 0,
    distinctIps24h: 0,
    distinctSubnets24h: 0,
    peakConcurrentSubnets24h: 0,
    lastConcurrentAt: 0,
    lastConcurrentIps: [],
    recentIps: [],
    trustMultiExit: false,
    trustedCidrs: [],
    excludedRelayIps: [],
    reasonCodes: [],
  }
}

export function buildMemberModels(
  snapshot: AuditSnapshot | null | undefined,
  config: AppConfig | null | undefined,
  nodeId: string,
  available = Boolean(snapshot && snapshot.enabled !== false && snapshot.apiError == null),
): MemberViewModel[] {
  if (!snapshot) return []
  const names = new Set<string>()
  for (const name of snapshot.configuredUsers ?? []) if (name) names.add(name)
  for (const name of Object.keys(snapshot.memberSharing ?? {})) if (name) names.add(name)
  for (const name of Object.keys(snapshot.userSummary ?? {})) if (name) names.add(name)
  for (const name of Object.keys(snapshot.ledger?.users ?? {})) if (name) names.add(name)

  const connByUser = new Map<string, FlaggedConnection[]>()
  const lastSeen = new Map<string, number>()
  for (const conn of snapshot.recent ?? []) {
    if (conn.ended && conn.lastSeenMs > (lastSeen.get(conn.user) ?? 0)) lastSeen.set(conn.user, conn.lastSeenMs)
  }
  for (const conn of snapshot.connections ?? []) {
    if (!available || conn.ended) continue
    const key = conn.user || unattributedMember
    names.add(key)
    const list = connByUser.get(key)
    if (list) list.push(conn)
    else connByUser.set(key, [conn])
  }

  const rateState: AuditRateState = snapshot.rates?.rateState ?? (snapshot.rates?.hasSample ? "ok" : "warming")

  const rawRows = Array.from(names).map((name) => {
    const ledgerRow = snapshot.ledger?.users?.[name]
    const summaryRow = snapshot.userSummary?.[name]
    const conns = connByUser.get(name) ?? []
    const activeConns = available ? Math.max(summaryRow?.activeConnections ?? 0, conns.length) : 0
    const rate = snapshot.rates?.users?.[name]
    const upBps = rate?.upBps ?? 0
    const downBps = rate?.downBps ?? 0
    const monthUp = ledgerRow?.monthUp ?? ledgerRow?.upload ?? summaryRow?.upload ?? 0
    const monthDown = ledgerRow?.monthDown ?? ledgerRow?.download ?? summaryRow?.download ?? 0
    const monthBytes = monthUp + monthDown
    const todayBytes = (ledgerRow?.todayUp ?? 0) + (ledgerRow?.todayDown ?? 0)
    const totalBytes = Math.max(monthBytes, (ledgerRow?.totalUp ?? 0) + (ledgerRow?.totalDown ?? 0))
    const assessment = snapshot.memberSharing?.[name] ?? fallbackAssessment(name)
    const risk = getSharingMeta(available ? assessment.riskLevel : undefined)
    const online = available && isOnlineAssessment(assessment, activeConns)
    let presence: MemberViewModel["presence"] = available ? "offline" : "unknown"
    if (online) {
      presence = "online"
      if (rate && (rateState === "ok" || rateState === "idle")) {
        if (upBps + downBps > 0) presence = "active"
        else if (!snapshot.truncated || activeConns === conns.length) presence = "idle"
      }
    }
    const recentIps = assessment.recentIps?.length ? assessment.recentIps : ledgerRow?.recentIps ?? []
    const lastSeenMs = recentIps.reduce((latest, entry) => {
      const time = entry.lastSeen * 1000
      return time > latest && time <= Date.now() ? time : latest
    }, lastSeen.get(name) ?? 0)
    const policy = config?.memberPolicies?.find((p) => p.nodeId === nodeId && p.name === name)
    const { quotaGb, unlimited } = resolveMemberQuota(config, nodeId, name)
    const quotaBytes = quotaGb ? quotaGb * 1024 ** 3 : 0
    const quotaPct = quotaBytes > 0 ? Math.min(999, (monthBytes / quotaBytes) * 100) : null
    const quotaTone: Tone =
      quotaPct == null
        ? "accent"
        : quotaPct >= 100
          ? "danger"
          : quotaPct >= uiConfig.thresholds.trafficWarnPct
            ? "warn"
            : "accent"

    return {
      name,
      online,
      presence,
      lastSeenMs,
      activeConns,
      upBps,
      downBps,
      totalBps: upBps + downBps,
      rateState,
      todayBytes,
      monthBytes,
      monthUp,
      monthDown,
      totalBytes,
      quotaGb,
      quotaUnlimited: unlimited,
      quotaPct,
      quotaTone,
      assessment,
      risk,
      policy,
      connections: conns,
      activeIps: online ? (assessment.activeIps?.length ? assessment.activeIps : summaryRow?.sourceIPs ?? []) : [],
      activeSubnets: online ? assessment.activeSubnets ?? [] : [],
      activePools: online ? assessment.activePoolPrefixes ?? [] : [],
      poolGroups: groupIpsByPool(available ? recentIps : recentIps.map((ip) => ({ ...ip, active: false })), assessment.trustedCidrs ?? []),
      suspiciousHosts: summaryRow?.suspiciousHosts ?? [],
    }
  })

  const nodeMonthTotal = rawRows.reduce((sum, item) => sum + item.monthBytes, 0)
  const models: MemberViewModel[] = rawRows.map((row) => {
    const sharePct = nodeMonthTotal > 0 ? Math.round((row.monthBytes / nodeMonthTotal) * 100) : 0
    const barPct = row.quotaPct != null ? Math.min(100, row.quotaPct) : sharePct
    const barTone: Tone =
      row.risk.isRedAnchor
        ? "danger"
        : row.quotaPct != null
          ? row.quotaTone
          : row.online
            ? "accent"
            : "neutral"
    return {
      ...row,
      sharePct,
      barPct,
      barTone,
    }
  })

  // 先按连接状态分组，历史告警不会挤掉当前在线成员。
  return models.sort((a, b) => {
    if (a.online !== b.online) return a.online ? -1 : 1
    if (a.risk.rank !== b.risk.rank) return a.risk.rank - b.risk.rank
    if (!a.online && a.lastSeenMs !== b.lastSeenMs) return b.lastSeenMs - a.lastSeenMs
    if (a.monthBytes !== b.monthBytes) return b.monthBytes - a.monthBytes
    return a.name.localeCompare(b.name, "zh-CN")
  })
}
