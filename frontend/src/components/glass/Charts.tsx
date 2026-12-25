import {
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
} from "react"
import type { LucideIcon } from "lucide-react"
import { AlertTriangle, SlidersHorizontal } from "lucide-react"
import { probeLossSpans, probeStepMs, protocolFrame, splitProbePoints } from "../../utils/probePresentation"
import { uiConfig } from "../../config/uiConfig"
import type {
  Carrier,
  CarrierSample,
  FleetPill,
  GapReason,
  GapSpan,
  ProbeFrame,
  ProbeProto,
  ManagedNode,
  SourceSpan,
  TelemetryPoint,
  TelemetrySeries,
} from "../../types/ipc"
import { clampPct, formatDateTime, formatRate, formatTime } from "../../utils/format"
import { GlassButton, GlassCard, GlassPill, GlassSegmented, type Tone } from "./Controls"

// ============================================================================
// 共享 KPI 环与迷你趋势线
// ============================================================================

export function GlassProbeComparisonChart({ rows, carrier }: {
  rows: { node: ManagedNode; frame: ProbeFrame }[]
  carrier: Carrier
}) {
  const element = useRef<HTMLDivElement>(null)
  const [width, setWidth] = useState(0)
  const [hoverTime, setHoverTime] = useState<number>()
  const config = uiConfig.probeUi
  const plot = config.plot
  useLayoutEffect(() => {
    if (!element.current) return
    const observer = new ResizeObserver(([entry]) => setWidth(entry?.contentRect.width ?? 0))
    observer.observe(element.current)
    return () => observer.disconnect()
  }, [])
  const start = Math.min(...rows.map((row) => row.frame.startMs))
  const end = Math.max(...rows.map((row) => row.frame.endMs))
  const max = niceUpperBound(Math.max(0, ...rows.flatMap((row) =>
    row.frame.buckets.map((bucket) => bucket[carrier]?.rttAvg ?? 0))), "ms")
  const xAt = (t: number) => plot.padLeft + (t - start) / Math.max(1, end - start) * Math.max(1, width - plot.padLeft - plot.padRight)
  const yAt = (ms: number) => plot.padTop + (1 - ms / max) * (plot.height - plot.padTop - plot.padBottom)
  return <GlassCard className="stack glass-readout">
    <h3>{config.compareTitle}</h3>
    <div className="toolbar">
      {rows.map((row, index) => <span key={row.node.id} className="row">
        <i className="tri-dot" style={{ "--dot-color": `var(${config.colors[index % config.colors.length]})` } as CSSProperties} />
        {row.node.name}
      </span>)}
    </div>
    <div ref={element} className="probe-comparison-plot" role="img" aria-label={config.compareAria} tabIndex={0}
      onPointerMove={(event) => {
        const x = event.clientX - event.currentTarget.getBoundingClientRect().left - plot.padLeft
        setHoverTime(start + Math.max(0, Math.min(1, x / Math.max(1, width - plot.padLeft - plot.padRight))) * (end - start))
      }} onPointerLeave={() => setHoverTime(undefined)}
      onKeyDown={(event) => {
        if (event.key === "Escape") setHoverTime(undefined)
        if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
          event.preventDefault()
          const step = rows[0]?.frame.bucketMs ?? 1
          setHoverTime(Math.max(start, Math.min(end, (hoverTime ?? start) + (event.key === "ArrowRight" ? step : -step))))
        }
      }}>
      {rows.length > 0 && width > 0 && <svg width="100%" height={plot.height} className="chart-svg">
        {[0, max / 2, max].map((value) => <g key={value}>
          <line x1={plot.padLeft} x2={width - plot.padRight} y1={yAt(value)} y2={yAt(value)} stroke="var(--chart-grid)" />
          <text x={plot.padLeft - plot.padRight} y={yAt(value)} textAnchor="end">{Math.round(value)}ms</text>
        </g>)}
        {[start, end].map((time, index) => <text key={time} x={xAt(time)} y={plot.height - plot.padRight} textAnchor={index ? "end" : "start"}>{formatTime(time)}</text>)}
        {rows.map((row, index) => {
          const lossGaps = row.frame.buckets.flatMap((bucket) => (bucket[carrier]?.lossPct ?? 0) >= row.frame.thresholds.lossBreak
            ? [{ from: bucket.t, to: bucket.t + row.frame.bucketMs, tracks: [carrier], evidence: "confirmed" as const }] : [])
          const points = row.frame.buckets.flatMap((bucket) => {
            const sample = bucket[carrier]
            if (sample?.rttAvg == null || (sample.lossPct ?? 0) >= row.frame.thresholds.lossBreak) return []
            return [{ t: bucket.t, x: xAt(bucket.t), y: yAt(sample.rttAvg), v: sample.rttAvg }]
          })
          const segments = splitProbePoints(points, [...row.frame.gaps, ...lossGaps], probeStepMs(row.frame, carrier), carrier)
          const color = `var(${config.colors[index % config.colors.length]})`
          return <g key={row.node.id}>
            {segments.map((segment, part) => segment.length === 1
              ? <circle key={part} cx={segment[0]!.x} cy={segment[0]!.y} r={plot.pointRadius} fill={color} />
              : <path key={part} d={monotonePath(segment)} stroke={color} strokeWidth={plot.strokeWidth} fill="none" />)}
          </g>
        })}
        {hoverTime != null && <line x1={xAt(hoverTime)} x2={xAt(hoverTime)} y1={plot.padTop}
          y2={plot.height - plot.padBottom} stroke="var(--muted)" strokeDasharray="3 3" />}
      </svg>}
      {hoverTime != null && <div className="toolbar" aria-live="polite"><time>{formatTime(hoverTime)}</time>
        {rows.map(({ node, frame }) => {
          const nearest = frame.buckets.reduce<typeof frame.buckets[number] | undefined>((best, bucket) =>
            !best || Math.abs(bucket.t - hoverTime) < Math.abs(best.t - hoverTime) ? bucket : best, undefined)
          return <span key={node.id}>{node.name} {nearest?.[carrier]?.rttAvg?.toFixed(1) ?? "—"}ms · {frame.carriers[carrier].score ?? "—"}{config.scoreUnit}</span>
        })}</div>}
    </div>
  </GlassCard>
}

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
    <GlassCard className="ring-card glass-readout" style={{ "--ring": color } as CSSProperties}>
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

interface XYPoint {
  x: number
  y: number
  t: number
  v: number
}

/**
 * Fritsch–Carlson 单调三次 Hermite 样条：永不产生过冲、永不画出假负值。
 * 点数 < 8 时退化为折线；连续平台锁零切线。
 */
export function monotonePath(pts: XYPoint[]): string {
  const n = pts.length
  if (n === 0) return ""
  if (n === 1) return `M${pts[0]!.x.toFixed(2)},${pts[0]!.y.toFixed(2)}`
  if (n < 8) {
    return pts.map((p, i) => `${i ? "L" : "M"}${p.x.toFixed(2)},${p.y.toFixed(2)}`).join("")
  }

  const dx: number[] = new Array(n - 1)
  const dy: number[] = new Array(n - 1)
  const slope: number[] = new Array(n - 1)
  for (let i = 0; i < n - 1; i++) {
    dx[i] = Math.max(0.001, pts[i + 1]!.x - pts[i]!.x)
    dy[i] = pts[i + 1]!.y - pts[i]!.y
    slope[i] = dy[i]! / dx[i]!
  }

  const m: number[] = new Array(n)
  m[0] = slope[0]!
  m[n - 1] = slope[n - 2]!
  for (let i = 1; i < n - 1; i++) {
    const sPrev = slope[i - 1]!
    const sCurr = slope[i]!
    if (sPrev * sCurr <= 0) {
      m[i] = 0
    } else {
      const w1 = 2 * dx[i]! + dx[i - 1]!
      const w2 = dx[i]! + 2 * dx[i - 1]!
      m[i] = (w1 + w2) / (w1 / sPrev + w2 / sCurr)
    }
  }

  // α² + β² ≤ 9 约束防过冲
  for (let i = 0; i < n - 1; i++) {
    const s = slope[i]!
    if (Math.abs(s) < 1e-9) {
      m[i] = 0
      m[i + 1] = 0
      continue
    }
    const a = m[i]! / s
    const b = m[i + 1]! / s
    const hypot = Math.hypot(a, b)
    if (hypot > 3) {
      const tau = 3 / hypot
      m[i] = tau * a * s
      m[i + 1] = tau * b * s
    }
  }

  let d = `M${pts[0]!.x.toFixed(2)},${pts[0]!.y.toFixed(2)}`
  for (let i = 0; i < n - 1; i++) {
    const p0 = pts[i]!
    const p1 = pts[i + 1]!
    const h = dx[i]! / 3
    const c1x = p0.x + h
    const c1y = p0.y + m[i]! * h
    const c2x = p1.x - h
    const c2y = p1.y - m[i + 1]! * h
    d += `C${c1x.toFixed(2)},${c1y.toFixed(2)} ${c2x.toFixed(2)},${c2y.toFixed(2)} ${p1.x.toFixed(2)},${p1.y.toFixed(2)}`
  }
  return d
}

export function niceUpperBound(rawMax: number, kind: "pct" | "Bps" | "ms"): number {
  if (!Number.isFinite(rawMax) || rawMax <= 0) {
    return kind === "pct" ? 100 : kind === "ms" ? 50 : 4 * 1024
  }
  if (kind === "pct") return 100
  if (kind === "ms") {
    const steps = [10, 20, 50, 100, 150, 200, 250, 300, 400, 500, 750, 1000]
    for (const s of steps) {
      if (rawMax * 1.12 <= s) return s
    }
    return Math.ceil((rawMax * 1.15) / 100) * 100
  }
  const required = rawMax * 1.15
  const steps = uiConfig.monitoring.rateScaleKiB.map((value) => value * 1024)
  return steps.find((value) => value >= required) ?? Math.ceil(required / steps.at(-1)!) * steps.at(-1)!

}

function seriesColor(series: TelemetrySeries) {
  return `var(${series.id === "mem" ? "--chart-mem" : series.colorVar})`
}

function RateAxisLabel({ value }: { value: number }) {
  const divisor = value >= 1024 ** 2 ? 1024 ** 2 : 1024
  const unit = value >= 1024 ** 2 ? "MiB/s" : "KiB/s"
  return <><tspan className="chart-axis-value">{Number((value / divisor).toFixed(1))}</tspan><tspan className="chart-axis-unit"> {unit}</tspan></>
}

function burstPoint(series: TelemetrySeries): TelemetryPoint | undefined {
  if (series.unit !== "Bps" || series.points.length < 3) return undefined
  const values = series.points.map((point) => point.vMax ?? point.v).sort((a, b) => a - b)
  const median = values[Math.floor(values.length / 2)]!
  const bursts = series.points.filter((point) => (point.vMax ?? point.v) > median * uiConfig.monitoring.burstRatio)
  return bursts.length === 1 ? bursts[0] : undefined
}

export function gapReasonLabel(reason?: GapReason): string {
  switch (reason) {
    case "daemonOffline":
      return "守护离线"
    case "reboot":
      return "节点重启"
    case "collectionFailed":
      return "采集失败"
    case "clockJump":
      return "时钟跳变"
    case "retention":
      return "超出保留期"
    case "budgetPaused":
      return "预算暂停"
    case "diskGuard":
      return "磁盘保护"
    case "readFailed":
      return "读取失败"
    default:
      return "该时段未采集"
  }
}

function formatDurationMinutes(ms: number): string {
  const mins = Math.max(1, Math.round(ms / 60_000))
  if (mins >= 60) {
    const h = Math.floor(mins / 60)
    const m = mins % 60
    return m ? `${h} 小时 ${m} 分钟` : `${h} 小时`
  }
  return `${mins} 分钟`
}

// ============================================================================
// 共享克制断档刻度条（彻底删除大灰块）
// ============================================================================

interface GapMarkerProps {
  gaps: GapSpan[]
  startMs: number
  endMs: number
  xAt: (t: number) => number
  baselineY: number
  midY: number
  activeGapIndex: number | null
}

export function GlassGapMarker({
  gaps,
  startMs,
  endMs,
  xAt,
  baselineY,
  midY,
  activeGapIndex,
}: GapMarkerProps) {
  const windowMs = Math.max(1, endMs - startMs)
  return (
    <g className="glass-gap-markers" aria-hidden="true">
      {gaps.map((g, idx) => {
        const x1 = xAt(Math.max(startMs, g.from))
        const x2 = xAt(Math.min(endMs, g.to))
        const width = Math.max(2, x2 - x1)
        const ratio = (g.to - g.from) / windowMs
        const isLarge = ratio >= 0.35
        const hovered = activeGapIndex === idx
        return (
          <g key={`gap-${g.from}-${idx}`}>
            {!isLarge ? (
              <>
                <rect
                  x={x1}
                  y={baselineY - 4}
                  width={width}
                  height={3}
                  rx={1.5}
                  fill="var(--chart-gap)"
                  opacity={hovered ? 0.95 : 0.72}
                />
                <line x1={x1} x2={x1} y1={baselineY - 6} y2={baselineY} stroke="var(--chart-gap)" strokeWidth={1} />
                <line x1={x2} x2={x2} y1={baselineY - 6} y2={baselineY} stroke="var(--chart-gap)" strokeWidth={1} />
              </>
            ) : (
              <>
                <line
                  x1={x1}
                  x2={x2}
                  y1={midY}
                  y2={midY}
                  stroke="var(--chart-gap)"
                  strokeWidth={1}
                  strokeDasharray="2 4"
                />
                {width >= 92 && (
                  <text x={(x1 + x2) / 2} y={midY - 6} textAnchor="middle" className="chart-gap-label">
                    该时段无采集
                  </text>
                )}
              </>
            )}
          </g>
        )
      })}
    </g>
  )
}

// ============================================================================
// 增强纯 SVG 遥测趋势图（单调样条 + 单渐变 / 镜面双向流 + 峰值伴随 + 键盘准星）
// ============================================================================

export interface GlassTelemetryChartProps {
  title: string
  icon: LucideIcon
  mode: "area" | "mirror"
  series: TelemetrySeries[]
  startMs: number
  endMs: number
  bucketMs: number
  gaps?: GapSpan[]
  sources?: SourceSpan[]
  height?: number
  defaultShowPeak?: boolean
  maximum?: number
  valueFormat: (v: number) => string
  summary?: { avgDown?: number; avgUp?: number; p95Down?: number; p95Up?: number }
  badge?: ReactNode
  emptyText?: string
  ariaLabel: string
  onPlotWidthChange?: (plotWidthPx: number) => void
}

export function GlassTelemetryChart({
  title,
  icon: Icon,
  mode,
  series,
  startMs,
  endMs,
  bucketMs,
  gaps = [],
  sources = [],
  height,
  defaultShowPeak = false,
  maximum,
  valueFormat,
  summary,
  badge,
  emptyText = "等待首个采集周期（30s）",
  ariaLabel,
  onPlotWidthChange,
}: GlassTelemetryChartProps) {
  const uid = useId()
  const frameRef = useRef<HTMLDivElement>(null)
  const [size, setSize] = useState({ width: 0, height: 0 })
  const [hoverIdx, setHoverIdx] = useState<number | null>(null)
  const [hoverGapIdx, setHoverGapIdx] = useState<number | null>(null)
  const [showPeak, setShowPeak] = useState(defaultShowPeak)

  useLayoutEffect(() => {
    const el = frameRef.current
    if (!el) return
    const obs = new ResizeObserver(([entry]) => {
      if (!entry) return
      const w = Math.round(entry.contentRect.width)
      const h = Math.round(entry.contentRect.height)
      setSize({ width: w, height: h })
      const plotW = Math.max(48, w - 58)
      onPlotWidthChange?.(plotW)
    })
    obs.observe(el)
    return () => obs.disconnect()
  }, [onPlotWidthChange])

  const span = Math.max(1, endMs - startMs)
  const longSpan = span >= 12 * 3_600_000
  const fmtAxisTime = (ts: number) => (longSpan ? formatDateTime(ts) : formatTime(ts))

  const padL = maximum === 100 ? 38 : 54
  const padR = 12
  const padT = 14
  const padB = 24
  const plotW = Math.max(1, size.width - padL - padR)
  const plotH = Math.max(1, size.height - padT - padB)
  const effectiveMirror = mode === "mirror" && plotW >= uiConfig.timing.chartMirrorMinPx
  const baselineY = effectiveMirror ? padT + plotH / 2 : padT + plotH

  // 合并所有可见时间槽供准星与键盘遍历（使用完整未抽稀 points）
  const timeline = useMemo(() => {
    const set = new Set<number>()
    for (const s of series) {
      for (const p of s.points) set.add(p.t)
    }
    return Array.from(set).sort((a, b) => a - b)
  }, [series])

  const pointLookup = useMemo(() => {
    const maps = new Map<string, Map<number, TelemetryPoint>>()
    for (const s of series) {
      const m = new Map<number, TelemetryPoint>()
      for (const p of s.points) m.set(p.t, p)
      maps.set(s.id, m)
    }
    return maps
  }, [series])

  const top = useMemo(() => {
    if (maximum != null) return maximum
    let mx = 0
    for (const s of series) {
      mx = Math.max(mx, s.current ?? 0, s.p95 ?? 0)
      for (const p of s.points) {
        mx = Math.max(mx, p.v, p.vMax ?? p.v)
      }
    }
    return niceUpperBound(mx, series[0]?.unit === "pct" ? "pct" : "Bps")
  }, [maximum, series])

  const axisLabel = (value: number) => mode === "mirror" ? <RateAxisLabel value={value} /> : valueFormat(value)
  const xAt = (t: number) => padL + ((t - startMs) / span) * plotW
  const yArea = (v: number) => padT + plotH - (Math.max(0, Math.min(top, v)) / top) * plotH
  const yMirror = (v: number, dir: "up" | "down") => {
    const half = plotH / 2
    const frac = Math.max(0, Math.min(top, v)) / top
    return dir === "up" ? baselineY - frac * (half - 4) : baselineY + frac * (half - 4)
  }

  function handlePointerMove(clientX: number) {
    const el = frameRef.current
    if (!el || !size.width) return
    const x = clientX - el.getBoundingClientRect().left
    // 检查是否悬浮在真实缺口热区
    const gIdx = gaps.findIndex((g) => {
      const x1 = xAt(Math.max(startMs, g.from))
      const x2 = xAt(Math.min(endMs, g.to))
      return x >= x1 + 4 && x <= x2 - 4 && x2 - x1 >= 10
    })
    if (gIdx >= 0) {
      setHoverGapIdx(gIdx)
      setHoverIdx(null)
      return
    }
    setHoverGapIdx(null)
    if (!timeline.length) {
      setHoverIdx(null)
      return
    }
    let best = 0
    let bestDist = Math.abs(xAt(timeline[0]!) - x)
    for (let i = 1; i < timeline.length; i++) {
      const d = Math.abs(xAt(timeline[i]!) - x)
      if (d < bestDist) {
        bestDist = d
        best = i
      }
    }
    setHoverIdx(best)
  }

  function handleKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    if (!timeline.length) return
    if (e.key === "ArrowRight") {
      e.preventDefault()
      setHoverGapIdx(null)
      setHoverIdx((cur) => (cur == null ? 0 : Math.min(timeline.length - 1, cur + 1)))
    } else if (e.key === "ArrowLeft") {
      e.preventDefault()
      setHoverGapIdx(null)
      setHoverIdx((cur) => (cur == null ? timeline.length - 1 : Math.max(0, cur - 1)))
    } else if (e.key === "Home") {
      e.preventDefault()
      setHoverIdx(0)
    } else if (e.key === "End") {
      e.preventDefault()
      setHoverIdx(timeline.length - 1)
    } else if (e.key === "Escape") {
      setHoverIdx(null)
      setHoverGapIdx(null)
    }
  }

  const activeTime = hoverIdx != null ? timeline[hoverIdx] : undefined
  const activeGap = hoverGapIdx != null ? gaps[hoverGapIdx] : undefined
  const xTicks = [startMs, startMs + span / 2, endMs]
  const hasAnyPeak = series.some((s) => s.peakIndices.length > 0)
  const frameStyle = height ? ({ height } as CSSProperties) : undefined

  const hoverX =
    activeTime != null
      ? xAt(activeTime)
      : activeGap
        ? (xAt(Math.max(startMs, activeGap.from)) + xAt(Math.min(endMs, activeGap.to))) / 2
        : 0
  const flipLeft = hoverX > size.width - 190

  return (
    <GlassCard className="chart-card stack glass-readout">
      <div className="toolbar between chart-head">
        <h3 className="row">
          <Icon size={17} />
          {title}
          {badge}
        </h3>
        <div className="row chart-head-right">
          <div className="row chart-legend">
            {series.map((s) => (
              <span key={s.id}>
                <i style={{ background: seriesColor(s) }} />
                {s.label} <b>{s.current == null ? "—" : valueFormat(s.current)}</b>
              </span>
            ))}
          </div>
          {hasAnyPeak && (
            <button
              type="button"
              className="chart-peak-toggle"
              aria-pressed={showPeak}
              onClick={() => setShowPeak((v) => !v)}
              title="切换显示每桶峰值伴随虚线"
            >
              峰线
            </button>
          )}
        </div>
      </div>
      {summary && (summary.avgDown != null || summary.avgUp != null) ? (
        <div className="chart-subline muted">
          均值 ↓ {summary.avgDown != null ? formatRate(summary.avgDown) : "—"} · ↑{" "}
          {summary.avgUp != null ? formatRate(summary.avgUp) : "—"}
          {summary.p95Down != null && ` · P95 ${formatRate(Math.max(summary.p95Down, summary.p95Up ?? 0))}`}
        </div>
      ) : (
        <div className="chart-subline muted" aria-hidden="true">
          {series
            .map((s) => `${s.label} 均 ${s.mean != null ? valueFormat(s.mean) : "—"}`)
            .join(" · ")}
        </div>
      )}

      <div
        className="chart-frame"
        style={frameStyle}
        ref={frameRef}
        tabIndex={0}
        role="img"
        aria-label={ariaLabel}
        onKeyDown={handleKeyDown}
        onPointerMove={(e) => handlePointerMove(e.clientX)}
        onPointerLeave={() => {
          setHoverIdx(null)
          setHoverGapIdx(null)
        }}
        onPointerCancel={() => {
          setHoverIdx(null)
          setHoverGapIdx(null)
        }}
      >
        {size.height > 0 && (
          <svg width="100%" height="100%" className="chart-svg">
            <defs>
              {series.map((s, idx) => {
                const isUpMirror = effectiveMirror && idx === 1
                return (
                  <linearGradient
                    key={s.id}
                    id={`${uid}-grad-${s.id}`}
                    x1="0"
                    y1={isUpMirror ? "1" : "0"}
                    x2="0"
                    y2={isUpMirror ? "0" : "1"}
                  >
                    <stop offset="0%" stopColor={seriesColor(s)} stopOpacity={effectiveMirror ? 0.15 : 0.18} />
                    <stop offset="55%" stopColor={seriesColor(s)} stopOpacity={0.04} />
                    <stop offset="100%" stopColor={seriesColor(s)} stopOpacity={0} />
                  </linearGradient>
                )
              })}
            </defs>

            {/* 网格线：至多 2 条极淡水平实线，零竖网格 */}
            {effectiveMirror ? (
              <>
                <line x1={padL} x2={padL + plotW} y1={yMirror(top * 0.5, "up")} y2={yMirror(top * 0.5, "up")} stroke="var(--chart-grid)" strokeWidth={1} />
                <line x1={padL} x2={padL + plotW} y1={yMirror(top * 0.5, "down")} y2={yMirror(top * 0.5, "down")} stroke="var(--chart-grid)" strokeWidth={1} />
                <line x1={padL} x2={padL + plotW} y1={baselineY} y2={baselineY} stroke="var(--line)" strokeWidth={1} />
                <text x={padL - 6} y={padT + 4} textAnchor="end">{axisLabel(top)}</text>
                <text x={padL - 6} y={yMirror(top * 0.5, "up") + 3.5} textAnchor="end">{axisLabel(top * 0.5)}</text>
                <text x={padL - 6} y={baselineY + 3.5} textAnchor="end">0</text>
                <text x={padL - 6} y={yMirror(top * 0.5, "down") + 3.5} textAnchor="end">{axisLabel(top * 0.5)}</text>
                <text x={padL - 6} y={padT + plotH - 2} textAnchor="end">{axisLabel(top)}</text>
                <text x={padL + 6} y={padT + 10} className="chart-corner-tag">↓ 下行</text>
                <text x={padL + 6} y={padT + plotH - 6} className="chart-corner-tag">↑ 上行</text>
              </>
            ) : (
              <>
                <line x1={padL} x2={padL + plotW} y1={yArea(top * 0.5)} y2={yArea(top * 0.5)} stroke="var(--chart-grid)" strokeWidth={1} />
                <line x1={padL} x2={padL + plotW} y1={yArea(top)} y2={yArea(top)} stroke="var(--chart-grid)" strokeWidth={1} />
                <line x1={padL} x2={padL + plotW} y1={baselineY} y2={baselineY} stroke="var(--line)" strokeWidth={1} />
                <text x={padL - 6} y={yArea(top) + 3.5} textAnchor="end">{axisLabel(top)}</text>
                <text x={padL - 6} y={yArea(top * 0.5) + 3.5} textAnchor="end">{axisLabel(top * 0.5)}</text>
                <text x={padL - 6} y={baselineY + 3.5} textAnchor="end">{axisLabel(0)}</text>
              </>
            )}

            {/* X 轴时间刻度（首 / 中 / 尾） */}
            {xTicks.map((ts, i) => (
              <text
                key={i}
                x={xAt(ts)}
                y={size.height - 4}
                textAnchor={i === 0 ? "start" : i === xTicks.length - 1 ? "end" : "middle"}
              >
                {fmtAxisTime(ts)}
              </text>
            ))}

            {/* 曲线、单渐变填充、断档虚线桥与峰值伴随线 */}
            {series.map((s, sIdx) => {
              const drawnPts = (s.drawIndices.length ? s.drawIndices.map((i) => s.points[i]).filter(Boolean) : s.points) as TelemetryPoint[]
              if (!drawnPts.length) return null
              const isMirrorDown = effectiveMirror && sIdx === 0
              const isMirrorUp = effectiveMirror && sIdx === 1
              const isPrimaryFill = s.id !== "mem" && (effectiveMirror || (s.role !== "secondary" && sIdx === 0))
              const isNarrowSecondary = mode === "mirror" && !effectiveMirror && sIdx === 1
              const yFn = (val: number) =>
                isMirrorDown ? yMirror(val, "up") : isMirrorUp ? yMirror(val, "down") : yArea(val)

              const xyPts: XYPoint[] = drawnPts.map((p) => ({ x: xAt(p.t), y: yFn(p.v), t: p.t, v: p.v }))
              const segs = splitProbePoints(xyPts, gaps, bucketMs, s.id)
              const peakSegs = showPeak
                ? splitProbePoints(
                    drawnPts.map((p) => ({ x: xAt(p.t), y: yFn(p.vMax ?? p.v), t: p.t, v: p.vMax ?? p.v })),
                    gaps,
                    bucketMs,
                    s.id,
                  )
                : []
              const color = seriesColor(s)
              const burst = burstPoint(s)

              return (
                <g key={s.id}>
                  {/* 断档两端空心收笔圆点 + 1px 22% 透明直虚线桥 */}
                  {segs.slice(0, -1).map((seg, idx) => {
                    const endP = seg.at(-1)!
                    const nextStartP = segs[idx + 1]![0]!
                    return (
                      <g key={`bridge-${idx}`} aria-hidden="true">
                        <line
                          x1={endP.x}
                          y1={endP.y}
                          x2={nextStartP.x}
                          y2={nextStartP.y}
                          stroke={color}
                          strokeWidth={1}
                          strokeDasharray="2 4"
                          opacity="var(--chart-bridge-opacity)"
                        />
                        <circle cx={endP.x} cy={endP.y} r={2.5} fill="var(--panel)" stroke={color} strokeWidth={1.25} opacity={0.72} />
                        <circle cx={nextStartP.x} cy={nextStartP.y} r={2.5} fill="var(--panel)" stroke={color} strokeWidth={1.25} opacity={0.72} />
                      </g>
                    )
                  })}

                  {/* 峰值伴随虚线（无填充） */}
                  {peakSegs.map((pseg, idx) =>
                    pseg.length >= 2 ? (
                      <path
                        key={`peak-${idx}`}
                        d={monotonePath(pseg)}
                        fill="none"
                        stroke={color}
                        strokeWidth={1}
                        strokeDasharray="1 3"
                        opacity="var(--chart-peak-opacity)"
                      />
                    ) : null,
                  )}

                  {burst && (
                    <path
                      d={`M${xAt(burst.t)},${yFn(burst.vMax ?? burst.v) - 4} l4,4 l-4,4 l-4,-4 Z`}
                      fill={color}
                      stroke="var(--panel)"
                      strokeWidth={1}
                    >
                      <title>瞬时突发 · {valueFormat(burst.vMax ?? burst.v)}</title>
                    </path>
                  )}

                  {/* 主曲线 + 克制单填充 */}
                  {segs.map((seg, idx) => {
                    if (seg.length === 1) {
                      return <circle key={`pt-${idx}`} cx={seg[0]!.x} cy={seg[0]!.y} r={2.6} fill={color} />
                    }
                    const d = monotonePath(seg)
                    const first = seg[0]!
                    const last = seg.at(-1)!
                    return (
                      <g key={`seg-${idx}`}>
                        {isPrimaryFill && (
                          <path
                            d={`${d} L${last.x.toFixed(2)},${baselineY.toFixed(2)} L${first.x.toFixed(2)},${baselineY.toFixed(2)} Z`}
                            fill={`url(#${uid}-grad-${s.id})`}
                          />
                        )}
                        <path
                          d={d}
                          fill="none"
                          stroke={color}
                          strokeWidth={s.id === "mem" ? 1.35 : isPrimaryFill ? 1.6 : 1.25}
                          strokeDasharray={isNarrowSecondary ? "4 3" : undefined}
                          opacity={isPrimaryFill ? 1 : s.id === "mem" ? 0.85 : 0.6}
                          strokeLinecap="round"
                          strokeLinejoin="round"
                          vectorEffect="non-scaling-stroke"
                        />
                        {seg.length <= 12 &&
                          seg.map((pt, pIdx) => (
                            <circle key={pIdx} cx={pt.x} cy={pt.y} r={2.2} fill={color} opacity={0.85} />
                          ))}
                      </g>
                    )
                  })}
                </g>
              )
            })}

            {/* 底部缺失刻度条（零灰块） */}
            <GlassGapMarker
              gaps={gaps}
              startMs={startMs}
              endMs={endMs}
              xAt={xAt}
              baselineY={padT + plotH}
              midY={padT + plotH / 2}
              activeGapIndex={hoverGapIdx}
            />

            {/* 悬浮准星 */}
            {activeTime != null && (
              <g aria-hidden="true">
                <line
                  x1={xAt(activeTime)}
                  x2={xAt(activeTime)}
                  y1={padT}
                  y2={padT + plotH}
                  stroke="var(--chart-crosshair)"
                  strokeWidth={1}
                  strokeDasharray="3 3"
                />
                {series.map((s, sIdx) => {
                  const pt = pointLookup.get(s.id)?.get(activeTime)
                  if (!pt) return null
                  const yPos =
                    effectiveMirror && sIdx === 0
                      ? yMirror(pt.v, "up")
                      : effectiveMirror && sIdx === 1
                        ? yMirror(pt.v, "down")
                        : yArea(pt.v)
                  return (
                    <circle
                      key={s.id}
                      cx={xAt(activeTime)}
                      cy={yPos}
                      r={3.5}
                      fill={seriesColor(s)}
                      stroke="var(--panel)"
                      strokeWidth={1.5}
                    />
                  )
                })}
              </g>
            )}
          </svg>
        )}

        {timeline.length === 0 && (
          <span className="chart-wait muted">{emptyText}</span>
        )}

        {/* 玻璃悬浮卡 */}
        {activeTime != null && (
          <div
            className="glass chart-tooltip"
            style={{
              left: flipLeft ? Math.max(8, hoverX - 182) : Math.min(size.width - 178, hoverX + 12),
            }}
          >
            <time>{fmtAxisTime(activeTime)}</time>
            {series.map((s) => {
              const pt = pointLookup.get(s.id)?.get(activeTime)
              return (
                <div className="row between chart-tooltip-row" key={s.id}>
                  <span className="row">
                    <i style={{ background: seriesColor(s) }} />
                    {s.label}
                  </span>
                  <b>
                    {pt ? valueFormat(pt.v) : "—"}
                    {pt && burstPoint(s)?.t === pt.t && <small className="muted"> 瞬时突发</small>}
                    {showPeak && pt?.vMax != null && pt.vMax > pt.v * 1.15 && (
                      <small className="muted"> 峰 {valueFormat(pt.vMax)}</small>
                    )}
                  </b>
                </div>
              )
            })}
            <div className="muted chart-tooltip-sub">
              来源 {Array.from(new Set(sources.filter((source) => activeTime >= source.from && activeTime < source.to)
                .map((source) => ({ local: "本机采样", remote: "VPS 历史", merged: "混合口径", demo: "演示数据" })[source.source]))).join(" / ") || "采样记录"}
            </div>
          </div>
        )}

        {activeGap && (
          <div
            className="glass chart-tooltip"
            style={{
              left: flipLeft ? Math.max(8, hoverX - 186) : Math.min(size.width - 182, hoverX + 12),
            }}
          >
            <time>
              {formatTime(activeGap.from)} – {formatTime(activeGap.to)}
            </time>
            <div className="chart-tooltip-row">
              <span>未采集 · {formatDurationMinutes(activeGap.to - activeGap.from)}</span>
            </div>
            <div className="muted chart-tooltip-sub">{gapReasonLabel(activeGap.reason)}</div>
          </div>
        )}

        <span className="sr-only" aria-live="polite">
          {activeTime != null
            ? `${fmtAxisTime(activeTime)} ${series
                .map((s) => {
                  const pt = pointLookup.get(s.id)?.get(activeTime)
                  return `${s.label} ${pt ? valueFormat(pt.v) : "无"}`
                })
                .join(" ")}`
            : ""}
        </span>
      </div>
    </GlassCard>
  )
}

// ============================================================================
// 5 段健康评分胶囊（GlassProbeScore）
// ============================================================================

export function GlassProbeScore({
  score,
  grade,
  provisional = false,
}: {
  score: number | null
  grade: string | null
  provisional?: boolean
}) {
  const tone: Tone = score == null ? "neutral" : score >= 85 ? "good" : score >= 70 ? "warn" : "danger"
  return (
    <span className="probe-score" data-tone={tone} title={score == null ? "需要至少 2 次连续成功探测" : provisional ? "样本量较小，评分仅供参考" : undefined}>
      <span className="probe-score-bars" aria-hidden="true">
        {[0, 1, 2, 3, 4].map((i) => {
          const fill = score == null ? 0 : Math.max(0, Math.min(1, score / 20 - i))
          return (
            <span key={i} className="probe-score-seg">
              <i style={{ transform: `scaleX(${fill})` }} />
            </span>
          )
        })}
      </span>
      <strong className="probe-score-text">
        {score == null ? "—" : `${grade ?? ""} · ${score}`}
      </strong>
      {provisional && score != null && <small className="muted">小样本</small>}
    </span>
  )
}

// ============================================================================
// 三网紧凑三联胶囊（用于单节点详情页头 & Fleet 列表行）
// ============================================================================

const CARRIER_META: { id: Carrier; short: string; name: string; colorVar: string }[] = [
  { id: "ct", short: "CT", name: "电信", colorVar: "--chart-ct" },
  { id: "cu", short: "CU", name: "联通", colorVar: "--chart-cu" },
  { id: "cm", short: "CM", name: "移动", colorVar: "--chart-cm" },
]

export function GlassTriCarrierPill({
  pill,
  compact = false,
  onClick,
}: {
  pill?: FleetPill | null
  compact?: boolean
  onClick?: () => void
}) {
  const ready = pill?.caps.status === "ready"
  const hasLoss = ready && !pill.stale && (pill.maxLossPct ?? 0) >= 1
  const hasRetrans = ready && !pill.stale && (pill.tcpRetransPeakPct ?? 0) > 1
  const content = (
    <>
      {CARRIER_META.map((c, idx) => {
        const item = pill?.carriers[c.id]
        const unreachable = !item || item.stale || item.rttAvg == null
        return (
          <span key={c.id} className="tri-pill-cell">
            {idx > 0 && <span className="tri-pill-sep" aria-hidden="true" />}
            <i
              className={unreachable ? "tri-dot tri-dot-hollow" : "tri-dot"}
              style={{ "--dot-color": `var(${c.colorVar})` } as CSSProperties}
            />
            <span className="tri-code">{c.short}</span>
            <b className="tri-val">{!unreachable && item?.rttAvg != null ? Math.round(item.rttAvg) : "—"}</b>
          </span>
        )
      })}
      {hasLoss && (
        <span className="tri-pill-alert" data-tone="danger">
          <AlertTriangle size={11} />
          丢 {pill!.maxLossPct!.toFixed(1)}%
        </span>
      )}
      {!hasLoss && hasRetrans && (
        <span className="tri-pill-alert" data-tone={(pill?.tcpRetransPeakPct ?? 0) > 3 ? "danger" : "warn"}>
          重传 {pill!.tcpRetransPeakPct!.toFixed(1)}%
        </span>
      )}
      {ready && (pill.stale || CARRIER_META.some((c) => {
        const row = pill.carriers[c.id]
        return row.stale && row.lastAtMs != null
      })) && <span className="tri-pill-status muted">{uiConfig.fleet.labels.staleProbe}</span>}
      {!ready && pill && (
        <span className="tri-pill-status muted">
          {pill.caps.status === "legacy" ? "待升 v3" : pill.caps.status === "offline" ? "离线" : "未开探针"}
        </span>
      )}
    </>
  )

  return (
    <button
      type="button"
      className={`tri-carrier-pill ${compact ? "tri-compact" : ""}`}
      onClick={onClick}
      title="点击查看三网质量探针大屏（电信 / 联通 / 移动 延迟、丢包与 TCP 重传）"
    >
      {content}
    </button>
  )
}

// ============================================================================
// 三网探针四维共轴大屏（延迟多线 + 3×12px 丢包轨道 + 32px TCP 重传微图 + 摘要评分）
// ============================================================================

export interface GlassProbeChartProps {
  frame: ProbeFrame
  focus: Carrier | null
  onFocusChange: (c: Carrier | null) => void
  onOpenTargets?: () => void
  onPlotWidthChange?: (plotWidthPx: number) => void
}

export function GlassProbeChart(props: GlassProbeChartProps) {
  const available = (["icmp", "tcping"] as const).filter((proto) => props.frame.protocols?.[proto])
  const primary = CARRIER_META.map(({ id }) => props.frame.carriers[id].sample?.effectiveProto)
    .find(proto => proto != null) ?? available[0] ?? "icmp"
  const [choice, setView] = useState<ProbeProto | "both">()
  const view = choice ?? primary
  const selected = available.includes(view as ProbeProto) || (view === "both" && available.length > 1) ? view : available[0]
  const frame = selected === "both" ? protocolFrame(props.frame, "icmp") : selected ? protocolFrame(props.frame, selected) : props.frame
  const comparisonFrame = selected === "both" ? protocolFrame(props.frame, "tcping") : undefined
  return <div className="stack">
    {available.length > 1 && <GlassSegmented<ProbeProto | "both"> value={selected ?? "both"} onChange={setView}
      aria-label={uiConfig.probeUi.dualToggle} options={uiConfig.probeUi.protocolViews} />}
    {comparisonFrame && <div className="toolbar"><span className="muted">{uiConfig.probeUi.overlayLegend}</span>
      {CARRIER_META.map((carrier) => {
        const icmp = frame.carriers[carrier.id].sample?.rttAvg
        const tcp = comparisonFrame.carriers[carrier.id].sample?.rttAvg
        return <GlassPill key={carrier.id}>{carrier.short} {uiConfig.probeUi.handshakeDelta} {icmp == null || tcp == null ? "—" : `${(tcp - icmp).toFixed(1)}ms`}</GlassPill>
      })}</div>}
    <ProbeChartLayer {...props} frame={frame} comparisonFrame={comparisonFrame} />
  </div>
}

function ProbeChartLayer({
  frame,
  focus,
  onFocusChange,
  onOpenTargets,
  onPlotWidthChange,
  comparisonFrame,
}: GlassProbeChartProps & { comparisonFrame?: ProbeFrame }) {
  const frameRef = useRef<HTMLDivElement>(null)
  const [width, setWidth] = useState(0)
  const [hoverIdx, setHoverIdx] = useState<number | null>(null)
  const [showP95Band, setShowP95Band] = useState(false)

  useLayoutEffect(() => {
    const el = frameRef.current
    if (!el) return
    const obs = new ResizeObserver(([entry]) => {
      if (!entry) return
      const w = Math.round(entry.contentRect.width)
      setWidth(w)
      onPlotWidthChange?.(Math.max(48, w - 58))
    })
    obs.observe(el)
    return () => obs.disconnect()
  }, [onPlotWidthChange])

  const buckets = frame.buckets
  const startMs = frame.startMs
  const endMs = frame.endMs
  const span = Math.max(1, endMs - startMs)
  const longSpan = span >= 12 * 3_600_000
  const fmtAxisTime = (ts: number) => (longSpan ? formatDateTime(ts) : formatTime(ts))

  const padL = 44
  const padR = 14
  const rttTopPad = 14
  const rttH = uiConfig.layout.probeChartHeightPx
  const lossTop = rttTopPad + rttH + 20
  const lossRowH = 6
  const lossGap = 6
  const lossBlockH = lossRowH * 3 + lossGap * 2
  const retransTop = lossTop + lossBlockH + 18
  const retransH = 36
  const totalSvgH = retransTop + retransH + 28
  const plotW = Math.max(1, width - padL - padR)

  const rttMax = useMemo(() => {
    let mx = 0
    for (const b of [...buckets, ...(comparisonFrame?.buckets ?? [])]) {
      for (const c of CARRIER_META) {
        const s = b[c.id]
        if (s?.rttAvg != null) mx = Math.max(mx, s.rttAvg)
        if (showP95Band && s?.rttP95 != null) mx = Math.max(mx, s.rttP95)
      }
    }
    return niceUpperBound(mx, "ms")
  }, [buckets, showP95Band, comparisonFrame])

  const retransMax = useMemo(() => {
    let mx = 1.5
    for (const b of buckets) {
      if (b.tcpRetransPct != null) mx = Math.max(mx, b.tcpRetransPct)
      if (b.tcpRetransPeakPct != null) mx = Math.max(mx, b.tcpRetransPeakPct)
    }
    return Math.min(100, Math.max(4, Math.ceil(mx * 1.2)))
  }, [buckets])

  const xAt = (t: number) => padL + ((t - startMs) / span) * plotW
  const yRtt = (ms: number) => rttTopPad + rttH - (Math.max(0, Math.min(rttMax, ms)) / rttMax) * rttH
  const yRetrans = (pct: number) =>
    retransTop + retransH - (Math.max(0, Math.min(retransMax, pct)) / retransMax) * (retransH - 4)

  const lossTracks = useMemo(() => CARRIER_META.map((carrier) => ({
    carrier, bars: probeLossSpans(frame, carrier.id),
  })), [frame])

  function handlePointer(clientX: number) {
    const el = frameRef.current
    if (!el || !buckets.length) return
    const x = clientX - el.getBoundingClientRect().left
    let best = 0
    let minDist = Math.abs(xAt(buckets[0]!.t) - x)
    for (let i = 1; i < buckets.length; i++) {
      const d = Math.abs(xAt(buckets[i]!.t) - x)
      if (d < minDist) {
        minDist = d
        best = i
      }
    }
    setHoverIdx(best)
  }

  function handleKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    if (!buckets.length) return
    if (e.key === "ArrowRight") {
      e.preventDefault()
      setHoverIdx((i) => (i == null ? 0 : Math.min(buckets.length - 1, i + 1)))
    } else if (e.key === "ArrowLeft") {
      e.preventDefault()
      setHoverIdx((i) => (i == null ? buckets.length - 1 : Math.max(0, i - 1)))
    } else if (e.key === "Escape") {
      setHoverIdx(null)
      onFocusChange(null)
    }
  }

  const activeBucket = hoverIdx != null ? buckets[hoverIdx] : undefined
  const activeX = activeBucket ? xAt(activeBucket.t) : 0
  const flipLeft = activeX > width - 250
  const xTicks = [startMs, startMs + span / 2, endMs]

  return (
    <GlassCard className="probe-board stack glass-readout">
      {/* 顶部三张等高运营商摘要块（点击即聚焦该运营商曲线） */}
      <div className="probe-summary-grid">
        {CARRIER_META.map((c) => {
          const sum = frame.carriers[c.id]
          const s = sum.sample
          const selected = focus === c.id
          const dimmed = focus != null && !selected
          const lossHigh = (s?.lossPct ?? 0) >= frame.thresholds.lossAlarm
          return (
            <button
              key={c.id}
              type="button"
              className="probe-carrier-card"
              aria-pressed={selected}
              data-dimmed={dimmed ? "true" : undefined}
              style={{ "--carrier-color": `var(${c.colorVar})` } as CSSProperties}
              onClick={() => onFocusChange(selected ? null : c.id)}
            >
              <div className="row between">
                <span className="row probe-carrier-title">
                  <i className="tri-dot" style={{ "--dot-color": `var(${c.colorVar})` } as CSSProperties} />
                  <strong>
                    {c.short} {c.name}
                  </strong>
                  {s?.effectiveProto && <GlassPill>{s.effectiveProto.toUpperCase()}</GlassPill>}
                </span>
                <GlassProbeScore score={sum.score} grade={sum.grade} provisional={sum.provisional} />
              </div>
              <div className="row between probe-carrier-metrics">
                <span className="probe-rtt-big">
                  {s?.rttAvg != null ? `${Math.round(s.rttAvg)}` : "—"}
                  {s?.rttAvg != null && <small>ms</small>}
                </span>
                <span className="row probe-sub-stats muted">
                  <span>抖动 {s?.jitterMs != null ? `${s.jitterMs.toFixed(1)}ms` : "—"}</span>
                  <span className={lossHigh ? "probe-loss-bad" : undefined}>
                    丢包 {s?.lossPct != null ? `${s.lossPct.toFixed(1)}%` : "—"}
                  </span>
                </span>
              </div>
              <div className="row between probe-carrier-foot muted">
                <span>
                  {s ? `有效 ${s.recv}/${s.sent}` : "待配置目标"}
                  {s?.rttP95 != null ? ` · P95 ${Math.round(s.rttP95)}ms` : ""}
                </span>
                <span>
                  {s?.lastSuccessAtMs != null
                    ? `最近成功 ${Math.max(0, Math.floor((frame.asOfMs - s.lastSuccessAtMs) / 1000))} 秒前`
                    : "尚无成功探测"}
                </span>
              </div>
            </button>
          )
        })}
      </div>

      {/* 交互控制栏 */}
      <div className="toolbar between probe-chart-controls">
        <div className="row probe-legend-pills">
          {CARRIER_META.map((c) => {
            const s = frame.carriers[c.id].sample
            const active = focus === c.id
            return (
              <button
                key={c.id}
                type="button"
                className="probe-legend-chip"
                aria-pressed={active}
                disabled={!s}
                onClick={() => onFocusChange(active ? null : c.id)}
              >
                <i className="tri-dot" style={{ "--dot-color": `var(${c.colorVar})` } as CSSProperties} />
                <span>{c.name} {c.short}</span>
                <b>{s?.rttAvg != null ? `${Math.round(s.rttAvg)}ms` : "—"}</b>
              </button>
            )
          })}
          {focus && (
            <button type="button" className="probe-reset-focus" onClick={() => onFocusChange(null)}>
              恢复三线
            </button>
          )}
        </div>
        <div className="row">
          <button
            type="button"
            className="chart-peak-toggle"
            aria-pressed={showP95Band}
            onClick={() => setShowP95Band((v) => !v)}
          >
            P95 线
          </button>
          {onOpenTargets && (
            <GlassButton variant="ghost" onClick={onOpenTargets}>
              <SlidersHorizontal size={14} />
              目标设置与测速
            </GlassButton>
          )}
        </div>
      </div>

      {/* 三层共轴 SVG 大屏 */}
      <div
        className="probe-svg-frame"
        ref={frameRef}
        tabIndex={0}
        role="img"
        aria-label="三网质量探针：延迟多线图、丢包柱轨道与 TCP 重传微图"
        onKeyDown={handleKeyDown}
        onPointerMove={(e) => handlePointer(e.clientX)}
        onPointerLeave={() => setHoverIdx(null)}
        onPointerCancel={() => setHoverIdx(null)}
      >
        {width > 0 && (
          <svg width="100%" height={totalSvgH} className="chart-svg">
            {/* Layer 1: RTT 水平网格与刻度 */}
            <line x1={padL} x2={padL + plotW} y1={yRtt(rttMax)} y2={yRtt(rttMax)} stroke="var(--chart-grid)" strokeWidth={1} />
            <line x1={padL} x2={padL + plotW} y1={yRtt(rttMax / 2)} y2={yRtt(rttMax / 2)} stroke="var(--chart-grid)" strokeWidth={1} />
            <line x1={padL} x2={padL + plotW} y1={rttTopPad + rttH} y2={rttTopPad + rttH} stroke="var(--line)" strokeWidth={1} />
            <text x={padL - 6} y={yRtt(rttMax) + 3.5} textAnchor="end">{Math.round(rttMax)}ms</text>
            <text x={padL - 6} y={yRtt(rttMax / 2) + 3.5} textAnchor="end">{Math.round(rttMax / 2)}ms</text>
            <text x={padL - 6} y={rttTopPad + rttH + 3.5} textAnchor="end">0</text>

            {/* Layer 1: 三网 RTT 纯线（永不填充，高丢包标红圈 / ≥50% 断开） */}
            {CARRIER_META.map((c) => {
              const color = `var(${c.colorVar})`
              const dimmed = focus != null && focus !== c.id
              const opacity = dimmed ? 0.18 : 1
              const indices = frame.drawIndices[c.id]
              const drawnBuckets = indices.length ? indices.map((i) => buckets[i]).filter(Boolean) : buckets

              const validPts: (XYPoint & { sample: CarrierSample })[] = []
              for (const b of drawnBuckets) {
                const s = b?.[c.id]
                if (s && s.rttAvg != null && (s.lossPct ?? 0) < frame.thresholds.lossBreak) {
                  validPts.push({ x: xAt(b.t), y: yRtt(s.rttAvg), t: b.t, v: s.rttAvg, sample: s })
                }
              }
              const lossGaps: GapSpan[] = buckets.flatMap((bucket) => {
                const sample = bucket[c.id]
                return sample && (sample.lossPct ?? 0) >= frame.thresholds.lossBreak
                  ? [{ from: bucket.t, to: bucket.t + frame.bucketMs, tracks: [c.id], evidence: "confirmed" as const }]
                  : []
              })
              const segs = splitProbePoints(validPts, [...frame.gaps, ...lossGaps], probeStepMs(frame, c.id), c.id)

              return (
                <g key={c.id} opacity={opacity}>
                  {showP95Band && (!focus || focus === c.id) && segs.map((seg, idx) => {
                    const p95Pts = seg.map((pt) => ({
                      ...pt,
                      y: yRtt(pt.sample.rttP95 ?? pt.v),
                    }))
                    return p95Pts.length >= 2 ? (
                      <path
                        key={`p95-${idx}`}
                        d={monotonePath(p95Pts)}
                        fill="none"
                        stroke={color}
                        strokeWidth={1}
                        strokeDasharray="1 3"
                        opacity={0.35}
                      />
                    ) : null
                  })}
                  {segs.map((seg, idx) =>
                    seg.length === 1 ? (
                      <circle key={`p-${idx}`} cx={seg[0]!.x} cy={seg[0]!.y} r={2.5} fill={color} />
                    ) : (
                      <path
                        key={`s-${idx}`}
                        d={monotonePath(seg)}
                        fill="none"
                        stroke={color}
                        strokeWidth={focus === c.id ? 2 : 1.5}
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        vectorEffect="non-scaling-stroke"
                      />
                    ),
                  )}
                  {/* 丢包 ≥ 1% 的红圈锚点（直接读取完整未抽稀 buckets，绝不漏失） */}
                  {buckets.map((b, idx) => {
                    const s = b[c.id]
                    if (!s || s.rttAvg == null) return null
                    const loss = Math.max(s.lossPct ?? 0, s.lossPeakPct ?? 0)
                    if (loss < frame.thresholds.lossOnLine) return null
                    return (
                      <circle
                        key={`loss-ring-${idx}`}
                        cx={xAt(b.t)}
                        cy={yRtt(s.rttAvg)}
                        r={3.2}
                        fill="var(--panel)"
                        stroke="var(--danger)"
                        strokeWidth={1.5}
                      />
                    )
                  })}
                </g>
              )
            })}

            {comparisonFrame && CARRIER_META.map((carrier) => {
              const points = comparisonFrame.buckets.flatMap((bucket) => {
                const sample = bucket[carrier.id]
                return sample?.rttAvg != null && (sample.lossPct ?? 0) < frame.thresholds.lossBreak
                  ? [{ t: bucket.t, x: xAt(bucket.t), y: yRtt(sample.rttAvg), v: sample.rttAvg }] : []
              })
              const segments = splitProbePoints(points, comparisonFrame.gaps, probeStepMs(comparisonFrame, carrier.id), carrier.id)
              return <g key={carrier.id} opacity={focus && focus !== carrier.id ? 0.18 : 1}>
                {segments.map((segment, index) => segment.length === 1
                  ? <circle key={index} cx={segment[0]!.x} cy={segment[0]!.y} r={2.5} fill="var(--panel)" stroke={`var(${carrier.colorVar})`} />
                  : <path key={index} d={monotonePath(segment)} fill="none"
                    stroke={`var(${carrier.colorVar})`} strokeWidth={1.5} strokeDasharray="5 4" />)}
              </g>
            })}
            {/* 缺口底部齿条（共享 X 轴） */}
            <GlassGapMarker
              gaps={frame.gaps}
              startMs={startMs}
              endMs={endMs}
              xAt={xAt}
              baselineY={rttTopPad + rttH}
              midY={rttTopPad + rttH / 2}
              activeGapIndex={null}
            />

            {/* Layer 2: 三行丢包柱轨道（CT / CU / CM 完整事件保真，永不被 LTTB 抽掉） */}
            <g className="probe-loss-strip">
              {lossTracks.map(({ carrier: c, bars }, rowIdx) => {
                const y = lossTop + rowIdx * (lossRowH + lossGap)
                const dimmed = focus != null && focus !== c.id
                return (
                  <g key={c.id} data-carrier={c.id} opacity={dimmed ? 0.22 : 1}>
                    <text x={padL - 6} y={y + lossRowH - 0.2} textAnchor="end" className="probe-strip-label">
                      {c.short}
                    </text>
                    <line x1={padL} x2={padL + plotW} y1={y + lossRowH / 2} y2={y + lossRowH / 2} stroke="var(--chart-grid)" strokeWidth={1} />
                    {bars.map(({ from, to, tone }) => (
                      <rect
                        key={from}
                        x={xAt(from)}
                        y={y}
                        width={Math.max(2.5, xAt(to) - xAt(from))}
                        height={lossRowH}
                        rx={1}
                        fill={tone === "carrier" ? "var(" + c.colorVar + ")" : "var(--" + tone + ")"}
                        opacity={tone === "carrier" ? 0.6 : 0.85}
                      />
                    ))}
                  </g>
                )
              })}
            </g>

            {/* Layer 3: 34px Linux 内核 TCP 重传微图（常态石板灰，>1% 琥珀，>3% 红） */}
            <g className="probe-retrans-strip">
              <text x={padL + plotW} y={retransTop + 9} textAnchor="end" className="probe-strip-label">
                {uiConfig.probeUi.retrans} {frame.tcpCurrentPct != null ? `${frame.tcpCurrentPct.toFixed(2)}%` : "—"}
                {frame.tcpP95Pct != null ? ` · P95 ${frame.tcpP95Pct.toFixed(2)}%` : ""}
              </text>
              <line x1={padL} x2={padL + plotW} y1={retransTop + retransH} y2={retransTop + retransH} stroke="var(--line)" strokeWidth={1} />
              {(() => {
                const rPts = buckets
                  .filter((b) => b.tcpRetransPct != null)
                  .map((b) => ({ x: xAt(b.t), y: yRetrans(b.tcpRetransPct!), t: b.t, v: b.tcpRetransPct! }))
                if (rPts.length < 2) return null
                const lineD = rPts.map((p, i) => `${i ? "L" : "M"}${p.x.toFixed(2)},${p.y.toFixed(2)}`).join("")
                return (
                  <>
                    <path
                      d={`${lineD} L${rPts.at(-1)!.x.toFixed(2)},${(retransTop + retransH).toFixed(2)} L${rPts[0]!.x.toFixed(2)},${(retransTop + retransH).toFixed(2)} Z`}
                      fill="var(--chart-retrans)"
                      opacity={0.09}
                    />
                    <path d={lineD} fill="none" stroke="var(--chart-retrans)" strokeWidth={1.1} />
                  </>
                )
              })()}
              {/* 重传异常点高亮（读取原生峰值与事件，永不漏尖峰） */}
              {buckets.map((b, idx) => {
                const peak = Math.max(b.tcpRetransPct ?? 0, b.tcpRetransPeakPct ?? 0)
                if (peak <= frame.thresholds.retransWarn) return null
                const color = peak > frame.thresholds.retransDanger ? "var(--danger)" : "var(--warn)"
                return (
                  <circle
                    key={`ret-${idx}`}
                    cx={xAt(b.t)}
                    cy={yRetrans(peak)}
                    r={2.8}
                    fill={color}
                    stroke="var(--panel)"
                    strokeWidth={1}
                  />
                )
              })}
            </g>

            {/* 底部共用 X 轴时间刻度 */}
            {xTicks.map((ts, i) => (
              <text
                key={i}
                x={xAt(ts)}
                y={totalSvgH - 9}
                textAnchor={i === 0 ? "start" : i === xTicks.length - 1 ? "end" : "middle"}
              >
                {fmtAxisTime(ts)}
              </text>
            ))}

            {/* 贯穿三层的同步准星 */}
            {activeBucket && (
              <g aria-hidden="true">
                <line
                  x1={activeX}
                  x2={activeX}
                  y1={rttTopPad}
                  y2={retransTop + retransH}
                  stroke="var(--chart-crosshair)"
                  strokeWidth={1}
                  strokeDasharray="3 3"
                />
                {CARRIER_META.map((c) => {
                  const s = activeBucket[c.id]
                  if (!s || s.rttAvg == null) return null
                  return (
                    <circle
                      key={c.id}
                      cx={activeX}
                      cy={yRtt(s.rttAvg)}
                      r={3.5}
                      fill={`var(${c.colorVar})`}
                      stroke="var(--panel)"
                      strokeWidth={1.5}
                    />
                  )
                })}
              </g>
            )}
          </svg>
        )}

        {/* 同步三网 + 内核玻璃悬浮卡 */}
        {activeBucket && (
          <div
            className="glass chart-tooltip probe-tooltip"
            style={{
              left: flipLeft ? Math.max(8, activeX - 246) : Math.min(width - 242, activeX + 12),
            }}
          >
            <time>{fmtAxisTime(activeBucket.t)}</time>
            {CARRIER_META.map((c) => {
              const s = activeBucket[c.id]
              const lossAlarm = (s?.lossPct ?? 0) >= frame.thresholds.lossAlarm
              return (
                <div key={c.id} className="probe-tip-group">
                  <div className="row between chart-tooltip-row">
                    <span className="row">
                      <i style={{ background: `var(${c.colorVar})` }} />
                      <span>
                        {c.short} {c.name}
                      </span>
                    </span>
                    <b>
                      {s?.rttAvg != null ? `${Math.round(s.rttAvg)} ms` : s ? s.state : "—"}
                      {s?.deltaPrevMs != null && Math.abs(s.deltaPrevMs) >= 1 && (
                        <small className="muted">
                          {" "}
                          {s.deltaPrevMs > 0 ? `↑${Math.round(s.deltaPrevMs)}` : `↓${Math.round(Math.abs(s.deltaPrevMs))}`}
                        </small>
                      )}
                    </b>
                  </div>
                  {s && (
                    <div className="row between chart-tooltip-sub muted">
                      <span>
                        抖动 {s.jitterMs != null ? `${s.jitterMs.toFixed(1)}ms` : "—"} ·{" "}
                        {s.rttMin != null ? `${Math.round(s.rttMin)}/${Math.round(s.rttP95 ?? s.rttAvg ?? 0)}/${Math.round(s.rttMax ?? 0)}` : "无实测"}
                      </span>
                      <span className={lossAlarm ? "probe-loss-bad" : undefined}>
                        丢 {s.lossPct != null ? `${s.lossPct.toFixed(1)}%` : "—"} ({s.recv}/{s.sent})
                      </span>
                    </div>
                  )}
                </div>
              )
            })}
            <div className="probe-tip-divider" />
            <div className="row between chart-tooltip-sub">
              <span>
                {uiConfig.probeUi.retrans}{" "}
                <b className={(activeBucket.tcpRetransPeakPct ?? 0) > frame.thresholds.retransDanger ? "probe-loss-bad" : undefined}>
                  {activeBucket.tcpRetransPct != null ? `${activeBucket.tcpRetransPct.toFixed(2)}%` : "—"}
                </b>
                {activeBucket.tcpRetransPeakPct != null &&
                  activeBucket.tcpRetransPct != null &&
                  activeBucket.tcpRetransPeakPct > activeBucket.tcpRetransPct + 0.5 && (
                    <small className="muted"> (峰 {activeBucket.tcpRetransPeakPct.toFixed(1)}%)</small>
                  )}
              </span>
              <span>
                网卡丢弃 <b>{activeBucket.nicDropPct != null ? `${activeBucket.nicDropPct.toFixed(2)}%` : "—"}</b>
              </span>
            </div>
          </div>
        )}
      </div>

      {/* 无障碍隐藏数据表（读屏友好） */}
      <details className="sr-only">
        <summary>三网探针逐桶原始数据表</summary>
        <table>
          <thead>
            <tr>
              <th>时间</th>
              <th>CT RTT</th>
              <th>CU RTT</th>
              <th>CM RTT</th>
              <th>{uiConfig.probeUi.retrans}</th>
            </tr>
          </thead>
          <tbody>
            {buckets.slice(-12).map((b) => (
              <tr key={b.t}>
                <td>{fmtAxisTime(b.t)}</td>
                <td>{b.ct?.rttAvg ?? "—"}</td>
                <td>{b.cu?.rttAvg ?? "—"}</td>
                <td>{b.cm?.rttAvg ?? "—"}</td>
                <td>{b.tcpRetransPct ?? "—"}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </details>
    </GlassCard>
  )
}

// ============================================================================
// 紧凑 Sparkline（供审计成员抽屉等复用）
// ============================================================================

// Largest-Triangle-Three-Buckets keeps endpoints and salient changes while
// bounding fleet SVG complexity independently of the retained history.
export function sampleSparkline(points: XYPoint[], threshold: number): XYPoint[] {
  if (points.length <= threshold || threshold < 3) return points
  const sampled = [points[0]!]
  const bucketSize = (points.length - 2) / (threshold - 2)
  let selected = 0
  for (let bucket = 0; bucket < threshold - 2; bucket++) {
    const nextStart = Math.floor((bucket + 1) * bucketSize) + 1
    const nextEnd = Math.min(Math.floor((bucket + 2) * bucketSize) + 1, points.length)
    const following = points.slice(nextStart, nextEnd)
    const avgX = following.reduce((sum, point) => sum + point.x, 0) / following.length
    const avgY = following.reduce((sum, point) => sum + point.y, 0) / following.length
    const rangeStart = Math.floor(bucket * bucketSize) + 1
    const rangeEnd = Math.min(Math.floor((bucket + 1) * bucketSize) + 1, points.length - 1)
    const anchor = points[selected]!
    let bestArea = -1
    for (let i = rangeStart; i < rangeEnd; i++) {
      const point = points[i]!
      const area = Math.abs((anchor.x - avgX) * (point.y - anchor.y) - (anchor.x - point.x) * (avgY - anchor.y))
      if (area > bestArea) {
        bestArea = area
        selected = i
      }
    }
    sampled.push(points[selected]!)
  }
  sampled.push(points.at(-1)!)
  return sampled
}

interface SparklineProps {
  points: number[]
  width?: number
  height?: number
  tone?: Tone
  label: string
  idle?: boolean
  fleet?: boolean
}

export function GlassSparkline({
  points,
  width,
  height,
  tone = "accent",
  label,
  idle = false,
  fleet = false,
}: SparklineProps) {
  width ??= fleet ? 104 : 84
  height ??= fleet ? 22 : 24
  const gradId = useId()
  const clean = points.filter((v) => Number.isFinite(v) && v >= 0).slice(-uiConfig.timing.sparklinePoints)
  const padY = 3
  const baseline = height - padY
  const maxVal = clean.length ? Math.max(...clean) : 0
  const plotted: XYPoint[] =
    clean.length >= 2
      ? clean.map((v, i) => ({
          x: (i / (clean.length - 1)) * width,
          y: maxVal > 0 ? baseline - ((baseline - padY) * v) / maxVal : baseline,
          t: i,
          v,
        }))
      : []
  const reduced = fleet ? sampleSparkline(plotted, uiConfig.monitoring.sparklineMaxPoints) : plotted
  const d = reduced.length >= 2 ? monotonePath(reduced) : ""
  const last = reduced.at(-1)
  return (
    <span className="glass-sparkline" data-tone={tone} data-fleet={fleet || undefined}>
      <svg
        width={width}
        height={height}
        viewBox={`0 0 ${width} ${height}`}
        preserveAspectRatio={fleet ? "none" : undefined}
        role="img"
        aria-label={label}
      >
        {d ? (
          <>
            <defs>
              <linearGradient id={gradId} x1="0" y1="0" x2="0" y2="1">
                <stop stopColor="var(--tone)" stopOpacity={fleet ? 0.08 : 0.22} />
                <stop offset="1" stopColor="var(--tone)" stopOpacity=".01" />
              </linearGradient>
            </defs>
            <path d={`${d} V${height} H0 Z`} fill={`url(#${gradId})`} opacity={idle ? 0.45 : 1} />
            <path
              d={d}
              fill="none"
              stroke="var(--tone)"
              strokeWidth={fleet ? 1.25 : 1.6}
              vectorEffect={fleet ? "non-scaling-stroke" : undefined}
              strokeLinecap="round"
              strokeLinejoin="round"
              opacity={idle ? 0.45 : 0.95}
            />
            {last && !idle && !fleet && <circle cx={last.x} cy={last.y} r="2.2" fill="var(--tone)" />}
          </>
        ) : (
          <line
            x1="0"
            x2={width}
            y1={baseline}
            y2={baseline}
            stroke="var(--line)"
            strokeWidth="1.2"
            vectorEffect={fleet ? "non-scaling-stroke" : undefined}
            strokeDasharray={fleet ? undefined : "3 3"}
          />
        )}
      </svg>
    </span>
  )
}
