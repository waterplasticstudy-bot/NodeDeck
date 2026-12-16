import { useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react"
import { ChevronRight } from "lucide-react"
import { uiConfig } from "../../config/uiConfig"
import { formatBytes } from "../../utils/format"
import { formatCalmRate, type MemberViewModel } from "../../utils/members"
import { GlassPill, GlassProgressBar, GlassSparkline } from "../glass"
import "./members.css"

function initials(name: string): string {
  const trimmed = name.trim()
  return trimmed ? Array.from(trimmed)[0]!.toUpperCase() : "?"
}

function ipSummaryText(member: MemberViewModel): string {
  if (member.activeConns > 0) {
    const pools = member.activePools.length
    const ips = member.activeIps.length
    if (pools > 0) return `${member.activeConns} 连接 · ${ips || 1} IP / ${pools} 池`
    return `${member.activeConns} 条活动连接`
  }
  if (member.assessment.distinctIps24h > 0) {
    return `24h ${member.assessment.distinctIps24h} IP / ${member.assessment.distinctSubnets24h} 段`
  }
  return "24h 无活动记录"
}

export interface MemberRowProps {
  member: MemberViewModel
  density?: "default" | "compact"
  selected?: boolean
  sparkline?: number[]
  onSelect: (member: MemberViewModel) => void
}

export function MemberRow({ member, density = "default", selected = false, sparkline, onSelect }: MemberRowProps) {
  const rate = formatCalmRate(member.upBps, member.downBps, member.rateState, member.activeConns)
  const quotaLabel =
    member.quotaGb != null
      ? `配额 ${member.quotaGb} GB (${Math.round(member.quotaPct ?? 0)}%)`
      : member.todayBytes > 0
        ? `今日 ${formatBytes(member.todayBytes)}`
        : `占比 ${member.sharePct}%`

  return (
    <button
      type="button"
      className="member-row"
      data-density={density}
      data-selected={selected || undefined}
      data-risk={member.risk.level}
      aria-pressed={selected}
      aria-label={`查看成员 ${member.name} 详情，状态 ${member.risk.label}，本月 ${formatBytes(member.monthBytes)}`}
      onClick={() => onSelect(member)}
    >
      <span className="member-id">
        <span className="member-avatar" data-tone={member.online ? member.risk.tone : "neutral"} aria-hidden="true">
          {initials(member.name)}
        </span>
        <span className="member-id-text">
          <span className="member-name truncate">{member.name}</span>
          <span className="member-sub truncate">{ipSummaryText(member)}</span>
        </span>
      </span>

      <span className="member-status-cell">
        <GlassPill
          tone={member.risk.tone}
          pulse={member.online && member.risk.tone === "good"}
          dot={!member.online || member.risk.tone !== "good"}
        >
          {member.assessment.riskLabel || member.risk.label}
        </GlassPill>
        {density === "default" && member.activeIps.length > 0 && (
          <span className="member-sub mono truncate">
            {member.activeIps[0]}
            {member.activeIps.length > 1 ? ` +${member.activeIps.length - 1}` : ""}
          </span>
        )}
      </span>

      <span className="member-traffic-cell">
        <span className="member-traffic-top">
          <strong>{formatBytes(member.monthBytes)}</strong>
          <span className="member-traffic-meta">{quotaLabel}</span>
        </span>
        <GlassProgressBar value={member.barPct} tone={member.barTone} size="hair" />
      </span>

      {density === "default" && (
        <span className="member-rate-cell">
          <span className="member-rate-text" data-idle={rate.idle || undefined}>
            {rate.text}
          </span>
          {sparkline && sparkline.length >= 2 && (
            <GlassSparkline
              points={sparkline}
              width={72}
              height={16}
              tone={member.risk.isRedAnchor ? "danger" : "accent"}
              idle={rate.idle}
              label={`${member.name} 近期吞吐趋势`}
            />
          )}
        </span>
      )}

      <span className="member-chevron" aria-hidden="true">
        <ChevronRight size={16} />
      </span>
    </button>
  )
}

export interface MemberCardProps {
  member: MemberViewModel
  selected?: boolean
  onSelect: (member: MemberViewModel) => void
}

export function MemberCard({ member, selected = false, onSelect }: MemberCardProps) {
  const rate = formatCalmRate(member.upBps, member.downBps, member.rateState, member.activeConns)
  const rightMeta =
    member.quotaGb != null
      ? `${Math.round(member.quotaPct ?? 0)}% / ${member.quotaGb}G`
      : `今日 ${formatBytes(member.todayBytes)}`

  return (
    <button
      type="button"
      className="member-card"
      data-selected={selected || undefined}
      data-risk={member.risk.level}
      aria-pressed={selected}
      aria-label={`查看成员 ${member.name} 详情，状态 ${member.risk.label}，本月 ${formatBytes(member.monthBytes)}`}
      onClick={() => onSelect(member)}
    >
      <div className="member-card-head">
        <span className="member-id">
          <span className="member-avatar" data-tone={member.online ? member.risk.tone : "neutral"} aria-hidden="true">
            {initials(member.name)}
          </span>
          <span className="member-name truncate">{member.name}</span>
        </span>
        <GlassPill
          tone={member.risk.tone}
          pulse={member.online && member.risk.tone === "good"}
          dot={!member.online || member.risk.tone !== "good"}
        >
          {member.risk.shortLabel}
        </GlassPill>
      </div>

      <div className="stack" style={{ gap: 6 }}>
        <div className="member-card-metric">
          <strong>{formatBytes(member.monthBytes)}</strong>
          <span className="member-traffic-meta">{rightMeta}</span>
        </div>
        <GlassProgressBar value={member.barPct} tone={member.barTone} size="hair" />
      </div>

      <div className="member-card-foot">
        <span className="truncate">{ipSummaryText(member)}</span>
        <span className="member-rate-text" data-idle={rate.idle || undefined}>
          {rate.text}
        </span>
      </div>
    </button>
  )
}

/** 均衡画廊网格：通过 ResizeObserver 避开 3+1 孤卡布局（4 项时自动 2×2）。 */
export function MemberCardGrid({ count, children }: { count: number; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null)
  const [cols, setCols] = useState(2)

  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    const compute = (width: number) => {
      const minW = uiConfig.layout.memberCardMinPx
      const maxCols = Math.max(1, Math.min(4, Math.floor((width + 12) / (minW + 12))))
      if (count <= 1) return 1
      if (count === 2) return Math.min(2, maxCols)
      if (count === 4 && maxCols >= 2 && maxCols < 4) return 2
      if (count === 5 && maxCols === 4) return 3
      return Math.min(count, maxCols)
    }
    const update = (width: number) => setCols(compute(width))
    update(el.clientWidth)
    const observer = new ResizeObserver(([entry]) => {
      if (entry) update(entry.contentRect.width)
    })
    observer.observe(el)
    return () => observer.disconnect()
  }, [count])

  return (
    <div ref={ref} className="member-card-grid" style={{ "--member-cols": cols } as CSSProperties}>
      {children}
    </div>
  )
}
