import { useId, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react"
import type { LucideIcon } from "lucide-react"
import { uiConfig } from "../../config/uiConfig"
import { clampPct, formatDateTime, formatTime, type Sample } from "../../utils/format"
import { GlassCard, GlassPill, type Tone } from "./Controls"

interface RingProps {
  title: string
  icon: LucideIcon
  percent?: number
  color: string
  caption: ReactNode
  status: string
  tone: Tone
}
export function GlassRingCard({ title, icon: Icon, percent, color, caption, status, tone }: RingProps) {
  return (
    <GlassCard className="ring-card" style={{ "--ring": color } as CSSProperties}>
      <div className="row between">
        <h3>{title}</h3>
        <GlassPill tone={tone}>{status}</GlassPill>
      </div>
      <div className="ring-body">
        <div className="ring-gauge">
          <svg viewBox="0 0 80 80" aria-hidden="true">
            <circle cx="40" cy="40" r="34" stroke="var(--track)" />
            {percent != null && percent > 0 && (
              <circle
                className="ring-arc"
                cx="40"
                cy="40"
                r="34"
                pathLength="100"
                stroke="var(--ring)"
                strokeLinecap="round"
                strokeDasharray="100"
                strokeDashoffset={100 - clampPct(percent)}
              />
            )}
          </svg>
          <Icon size={24} />
        </div>
        <strong>
          {percent == null ? "—" : Number(percent.toFixed(1))}
          {percent != null && <small>%</small>}
        </strong>
      </div>
      <div className="ring-caption muted">{caption}</div>
    </GlassCard>
  )
}

type Series = { key: "cpu" | "mem" | "rx" | "tx"; label: string; color: string }
interface ChartProps {
  title: string
  icon: LucideIcon
  samples: Sample[]
  series: [Series, Series]
  format: (value: number) => string
  maximum?: number
  gapBreakMs?: number
  badge?: ReactNode
}
interface Point {
  x: number
  y: number
  time: number
}

// 在相邻采样点之间用水平切线插值，避免过冲产生负速率或大于 100% 的占用率。
function curve(points: Point[]) {
  const head = points[0]
  if (!head) return ""
  let d = "M" + head.x + " " + head.y
  for (let i = 1; i < points.length; i++) {
    const prev = points[i - 1]!
    const next = points[i]!
    const mid = (prev.x + next.x) / 2
    d += " C" + [mid, prev.y, mid, next.y, next.x, next.y].join(" ")
  }
  return d
}

function splitSegments(points: Point[], gapBreakMs: number): Point[][] {
  if (!points.length) return []
  const segments: Point[][] = []
  let current: Point[] = [points[0]!]
  for (let i = 1; i < points.length; i++) {
    const prev = points[i - 1]!
    const next = points[i]!
    if (gapBreakMs > 0 && next.time - prev.time > gapBreakMs) {
      segments.push(current)
      current = [next]
    } else {
      current.push(next)
    }
  }
  segments.push(current)
  return segments
}

export function GlassDualAreaChart({
  title,
  icon: Icon,
  samples,
  series,
  format,
  maximum,
  gapBreakMs = 120_000,
  badge,
}: ChartProps) {
  const id = useId()
  const frame = useRef<HTMLDivElement>(null)
  const [size, setSize] = useState({ width: 0, height: 0 })
  const [hover, setHover] = useState<number>()
  useLayoutEffect(() => {
    const observer = new ResizeObserver(([entry]) => {
      if (entry) setSize({ width: entry.contentRect.width, height: entry.contentRect.height })
    })
    observer.observe(frame.current!)
    return () => observer.disconnect()
  }, [])
  const ordered = [...samples].sort((a, b) => a.time - b.time)
  const latest = ordered.at(-1)
  const start = ordered[0]?.time ?? 0
  const span = (latest?.time ?? start) - start
  const longSpan = span >= 12 * 3_600_000
  const formatAxisTime = (ts: number) => (longSpan ? formatDateTime(ts) : formatTime(ts))
  const maxValue = Math.max(1, ...ordered.flatMap((sample) => series.map((line) => sample[line.key] ?? 0)))
  const top = maximum ?? 2 ** Math.ceil(Math.log2(maxValue))
  const left = maximum ? 37 : 68
  const right = Math.max(left, size.width - 8)
  const bottom = size.height - 26
  const xAt = (time: number) => (span ? left + ((time - start) / span) * (right - left) : right)
  const yAt = (v: number) => bottom - ((bottom - 11) * v) / top

  // 统计有效采样间隙（超过断档阈值自动渲染“未采集空档”底带，避免跨 40 分钟拉假直线）
  const gaps: { x1: number; x2: number }[] = []
  if (span > 0 && gapBreakMs > 0) {
    for (let i = 1; i < ordered.length; i++) {
      const prev = ordered[i - 1]!
      const next = ordered[i]!
      if (next.time - prev.time > gapBreakMs) {
        gaps.push({ x1: xAt(prev.time), x2: xAt(next.time) })
      }
    }
  }

  let selected: Sample | undefined
  let hoverGapTime: number | undefined
  if (hover != null && ordered.length > 0) {
    let closest = ordered[0]!
    let minDist = Math.abs(xAt(closest.time) - hover)
    for (let i = 1; i < ordered.length; i++) {
      const cand = ordered[i]!
      const dist = Math.abs(xAt(cand.time) - hover)
      if (dist < minDist) {
        minDist = dist
        closest = cand
      }
    }
    const inGap = gaps.some((g) => hover > g.x1 + 6 && hover < g.x2 - 6)
    if (inGap && minDist > uiConfig.timing.chartHoverSnapPx) {
      const ratio = right > left ? Math.max(0, Math.min(1, (hover - left) / (right - left))) : 1
      hoverGapTime = start + span * ratio
    } else {
      selected = closest
    }
  }

  const read = (sample: Sample | undefined, key: Series["key"]) => {
    const value = sample?.[key]
    return value == null ? "—" : format(value)
  }
  const tickCount = Math.min(Math.max(ordered.length, 1), Math.max(2, Math.floor((right - left) / 84)))
  const validSeriesCount = ordered.filter((s) => series.some((line) => s[line.key] != null)).length
  return (
    <GlassCard className="chart-card stack">
      <div className="toolbar between chart-head">
        <h3 className="row">
          <Icon size={17} />
          {title}
          {badge}
        </h3>
        <div className="row chart-legend">
          {series.map((line) => (
            <span key={line.key}>
              <i style={{ background: line.color }} />
              {line.label} <b>{read(latest, line.key)}</b>
            </span>
          ))}
        </div>
      </div>
      <div
        className="chart-frame"
        ref={frame}
        onPointerMove={(event) => setHover(event.clientX - event.currentTarget.getBoundingClientRect().left)}
        onPointerLeave={() => setHover(undefined)}
        onPointerCancel={() => setHover(undefined)}
      >
        {size.height > 0 && (
          <svg width="100%" height="100%" role="img" aria-label={title + "，本机时间"}>
            {[0, 1, 2, 3, 4].map((tick) => {
              const val = (top * tick) / 4
              return (
                <g key={tick}>
                  <line
                    x1={left}
                    x2={right}
                    y1={yAt(val)}
                    y2={yAt(val)}
                    stroke="var(--line)"
                    strokeDasharray={tick ? "3 4" : undefined}
                  />
                  <text x="0" y={yAt(val)} dy="0.35em">
                    {format(val)}
                  </text>
                </g>
              )
            })}
            {gaps.map((g, idx) => (
              <g key={`gap-${idx}`}>
                <rect
                  x={g.x1}
                  y={11}
                  width={Math.max(1, g.x2 - g.x1)}
                  height={Math.max(0, bottom - 11)}
                  fill="var(--line)"
                  fillOpacity="0.28"
                />
                {g.x2 - g.x1 >= 64 && (
                  <text x={(g.x1 + g.x2) / 2} y={Math.max(24, (11 + bottom) / 2)} textAnchor="middle" opacity="0.72">
                    未采集空档
                  </text>
                )}
              </g>
            ))}
            {ordered.length > 0 &&
              Array.from({ length: tickCount }, (_, i) => {
                const fraction = tickCount === 1 ? 1 : i / (tickCount - 1)
                const time = start + span * fraction
                return (
                  <text
                    key={i}
                    x={xAt(time)}
                    y={size.height - 3}
                    textAnchor={fraction === 1 ? "end" : fraction === 0 ? "start" : "middle"}
                  >
                    {formatAxisTime(time)}
                  </text>
                )
              })}
            {series.map((line) => {
              const points: Point[] = ordered.flatMap((sample) => {
                const value = sample[line.key]
                return value == null ? [] : [{ x: xAt(sample.time), y: yAt(value), time: sample.time }]
              })
              if (!points.length) return null
              const segments = splitSegments(points, gapBreakMs)
              const gradient = id + line.key
              return (
                <g key={line.key}>
                  <defs>
                    <linearGradient id={gradient} x1="0" y1="0" x2="0" y2="1">
                      <stop stopColor={line.color} stopOpacity=".13" />
                      <stop offset="1" stopColor={line.color} stopOpacity=".01" />
                    </linearGradient>
                  </defs>
                  {segments.map((seg, segIdx) => {
                    const first = seg[0]!
                    const last = seg.at(-1)!
                    if (seg.length === 1) {
                      return <circle key={segIdx} cx={first.x} cy={first.y} r="3.2" fill={line.color} />
                    }
                    const d = curve(seg)
                    return (
                      <g key={segIdx}>
                        <path d={d + " V" + bottom + " H" + first.x + " Z"} fill={"url(#" + gradient + ")"} />
                        <path d={d} fill="none" stroke={line.color} strokeWidth="2" strokeLinecap="round" />
                        <circle cx={last.x} cy={last.y} r="2.8" fill={line.color} />
                      </g>
                    )
                  })}
                </g>
              )
            })}
            {selected && (
              <g>
                <line
                  x1={xAt(selected.time)}
                  x2={xAt(selected.time)}
                  y1="8"
                  y2={bottom}
                  stroke="var(--muted)"
                  strokeDasharray="3 3"
                />
                {series.map((line) => {
                  const v = selected[line.key]
                  return v == null ? null : (
                    <circle
                      key={line.key}
                      cx={xAt(selected.time)}
                      cy={yAt(v)}
                      r="4"
                      fill={line.color}
                      stroke="var(--panel)"
                      strokeWidth="2"
                    />
                  )
                })}
              </g>
            )}
            {hoverGapTime != null && hover != null && (
              <line x1={hover} x2={hover} y1="8" y2={bottom} stroke="var(--muted)" strokeDasharray="2 4" opacity="0.6" />
            )}
          </svg>
        )}
        {validSeriesCount < 2 && !selected && hoverGapTime == null && (
          <span className="chart-wait muted">
            {validSeriesCount === 1 ? "已采集首点，等待下一次采样" : "等待节点数据"}
          </span>
        )}
        {selected && (
          <div
            className="glass chart-float"
            style={{ left: Math.max(0, Math.min(size.width - 158, xAt(selected.time) + 10)) }}
          >
            <time>{formatAxisTime(selected.time)}</time>
            {series.map((line) => (
              <div className="row between" key={line.key}>
                <span>{line.label}</span>
                <b style={{ color: line.color }}>{read(selected, line.key)}</b>
              </div>
            ))}
          </div>
        )}
        {hoverGapTime != null && hover != null && (
          <div
            className="glass chart-float"
            style={{ left: Math.max(0, Math.min(size.width - 158, hover + 10)) }}
          >
            <time>{formatAxisTime(hoverGapTime)}</time>
            <span className="muted">该时段未采集数据</span>
          </div>
        )}
      </div>
    </GlassCard>
  )
}

interface SparklineProps {
  points: number[]
  width?: number
  height?: number
  tone?: Tone
  label: string
  idle?: boolean
}

export function GlassSparkline({
  points,
  width = 84,
  height = 24,
  tone = "accent",
  label,
  idle = false,
}: SparklineProps) {
  const gradId = useId()
  const clean = points.filter((v) => Number.isFinite(v) && v >= 0)
  const padY = 3
  const baseline = height - padY
  const maxVal = clean.length ? Math.max(...clean) : 0
  const plotted: Point[] =
    clean.length >= 2
      ? clean.map((v, i) => ({
          x: (i / (clean.length - 1)) * width,
          y: maxVal > 0 ? baseline - ((baseline - padY) * v) / maxVal : baseline,
          time: i,
        }))
      : []
  const d = plotted.length >= 2 ? curve(plotted) : ""
  const last = plotted.at(-1)
  return (
    <span className="glass-sparkline" data-tone={idle ? "neutral" : tone}>
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} role="img" aria-label={label}>
        {d ? (
          <>
            <defs>
              <linearGradient id={gradId} x1="0" y1="0" x2="0" y2="1">
                <stop stopColor="var(--tone)" stopOpacity=".22" />
                <stop offset="1" stopColor="var(--tone)" stopOpacity=".01" />
              </linearGradient>
            </defs>
            <path d={`${d} V${height} H0 Z`} fill={`url(#${gradId})`} />
            <path
              d={d}
              fill="none"
              stroke="var(--tone)"
              strokeWidth="1.6"
              strokeLinecap="round"
              strokeLinejoin="round"
              opacity={idle ? 0.45 : 0.95}
            />
            {last && !idle && <circle cx={last.x} cy={last.y} r="2.2" fill="var(--tone)" />}
          </>
        ) : (
          <line
            x1="0"
            x2={width}
            y1={baseline}
            y2={baseline}
            stroke="var(--line)"
            strokeWidth="1.2"
            strokeDasharray="3 3"
          />
        )}
      </svg>
    </span>
  )
}
