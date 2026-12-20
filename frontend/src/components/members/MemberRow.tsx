import { useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react"
import { ChevronDown, ChevronRight, ChevronUp, ShieldAlert } from "lucide-react"
import { uiConfig } from "../../config/uiConfig"
import { formatBytes } from "../../utils/format"
import {
  memberActivity, memberPresence, memberRate, memberRiskLabel, type MemberViewModel, type summarizeMembers,
} from "../../utils/members"
import { GlassPill, GlassProgressBar, GlassSparkline } from "../glass"
import "./members.css"

function initials(name: string): string {
  const trimmed = name.trim()
  return trimmed ? Array.from(trimmed)[0]!.toUpperCase() : "?"
}

export interface MemberRowProps {
  member: MemberViewModel
  density?: "default" | "compact"
  selected?: boolean
  sparkline?: number[]
  onSelect: (member: MemberViewModel) => void
}

export function MemberSummary({ summary, onAlert }: {
  summary: ReturnType<typeof summarizeMembers>
  onAlert: (member: MemberViewModel) => void
}) {
  const { online, label, firstAlert, alertCount } = summary
  return (
    <span className="member-summary">
      <GlassPill tone={online ? "good" : "neutral"} pulse={online > 0} dot={!online}>{label}</GlassPill>
      {firstAlert && (
        <button type="button" className="member-alert" onClick={() => onAlert(firstAlert)}
          title={`查看 ${firstAlert.name} · ${firstAlert.risk.label}`}>
          <GlassPill tone={firstAlert.risk.tone}>
            <ShieldAlert size={13} />
            {alertCount} 人需关注
          </GlassPill>
        </button>
      )}
    </span>
  )
}

function MemberIdentity({ member }: { member: MemberViewModel }) {
  const presence = memberPresence[member.presence]
  return (
    <span className="member-id">
      <span className="member-avatar" data-tone={presence.tone} aria-hidden="true">{initials(member.name)}</span>
      <span className="member-id-text">
        <span className="member-name-line">
          <span className="member-name truncate" title={member.name}>{member.name}</span>
          <span className="member-presence" data-tone={presence.tone}>
            <i className={member.presence === "active" ? "pulse" : "pill-dot"} />
            {presence.label}
          </span>
        </span>
        <span className="member-sub truncate" title={memberActivity(member)}>{memberActivity(member)}</span>
      </span>
    </span>
  )
}

function MemberRate({ member, sparkline }: Pick<MemberRowProps, "member" | "sparkline">) {
  const rate = memberRate(member)
  return (
    <span className="member-rate-cell">
      <span className="member-rate-text" data-idle={rate.idle || undefined}>{rate.text}</span>
      {member.online && sparkline && sparkline.length >= 2 && (
        <GlassSparkline points={sparkline} width={80} height={16} tone="accent" idle={rate.idle}
          label={`${member.name} 近期吞吐趋势`} />
      )}
    </span>
  )
}

function RiskBadge({ member }: { member: MemberViewModel }) {
  const label = memberRiskLabel(member)
  if (label === "—" || member.presence === "unknown") return <span className="member-sub">{label}</span>
  return <GlassPill tone={member.risk.tone} title={member.risk.description}>{label}</GlassPill>
}

function Traffic({ member }: { member: MemberViewModel }) {
  const quota = member.quotaGb != null
    ? `配额 ${member.quotaGb} GB (${Math.round(member.quotaPct ?? 0)}%)`
    : `今日 ${formatBytes(member.todayBytes)}`
  return (
    <span className="member-traffic-cell">
      <span className="member-traffic-top">
        <strong>本月 {formatBytes(member.monthBytes)}</strong>
        <span className="member-traffic-meta" title={quota}>{quota}</span>
      </span>
      <GlassProgressBar value={member.barPct} tone={member.barTone} size="hair" />
    </span>
  )
}

export function MemberRow({ member, density = "default", selected = false, sparkline, onSelect }: MemberRowProps) {
  return (
    <button type="button" className="member-row" data-density={density}
      data-selected={selected || undefined} data-risk={member.risk.level}
      aria-pressed={selected} onClick={() => onSelect(member)}>
      <MemberIdentity member={member} />
      <MemberRate member={member} sparkline={sparkline} />
      <span className="member-status-cell">
        <RiskBadge member={member} />
        {density === "default" && member.activeIps.length > 0 && (
          <span className="member-sub mono truncate" title={member.activeIps.join(", ")}>
            {member.activeIps[0]}{member.activeIps.length > 1 ? ` +${member.activeIps.length - 1}` : ""}
          </span>
        )}
      </span>
      {density === "default" && <Traffic member={member} />}
      <span className="member-chevron" aria-hidden="true"><ChevronRight size={16} /></span>
    </button>
  )
}

export function MemberCard({ member, selected = false, sparkline, onSelect }: MemberRowProps) {
  return (
    <button type="button" className="member-card" data-selected={selected || undefined}
      data-risk={member.risk.level} aria-pressed={selected} onClick={() => onSelect(member)}>
      <span className="member-card-head">
        <MemberIdentity member={member} />
        <RiskBadge member={member} />
      </span>
      <MemberRate member={member} sparkline={sparkline} />
      <Traffic member={member} />
    </button>
  )
}

export function MemberList({ members, history, mode, selected, onSelect, searching = false }: {
  members: MemberViewModel[]
  history: Record<string, number[]>
  mode: "compact" | "list" | "cards"
  selected?: string
  onSelect: MemberRowProps["onSelect"]
  searching?: boolean
}) {
  const [expanded, setExpanded] = useState(false)
  const offline = searching ? [] : members.filter((m) => m.presence === "offline")
  const visible = offline.length ? members.filter((m) => m.presence !== "offline") : members
  const Item = mode === "cards" ? MemberCard : MemberRow
  const group = (rows: MemberViewModel[]) => {
    const items = rows.map((member) => (
      <Item key={member.name} density={mode === "compact" ? "compact" : "default"}
        member={member} selected={selected === member.name} sparkline={history[member.name]} onSelect={onSelect} />
    ))
    return mode === "cards" ? <MemberCardGrid count={rows.length}>{items}</MemberCardGrid>
      : <div className="member-list">{items}</div>
  }
  return (
    <div className="member-groups">
      {visible.length > 0 && group(visible)}
      {offline.length > 0 && (
        <button type="button" className="member-offline-toggle" aria-expanded={expanded}
          onClick={() => setExpanded((value) => !value)}>
          <span>{offline.length} 人离线 · 本月 {formatBytes(offline.reduce((sum, m) => sum + m.monthBytes, 0))}</span>
          <span className="row">{expanded ? "收起" : "展开"}{expanded ? <ChevronUp size={15} /> : <ChevronDown size={15} />}</span>
        </button>
      )}
      {expanded && offline.length > 0 && group(offline)}
    </div>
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
