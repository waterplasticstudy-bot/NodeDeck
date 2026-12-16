import { useId, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react"
import type { LucideIcon } from "lucide-react"
import { clampPct, formatTime, type Sample } from "../../utils/format"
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
  const id = useId()
  return (
    <GlassCard className="ring-card" style={{ "--ring": color } as CSSProperties}>
      <div className="row between">
        <h3>{title}</h3>
        <GlassPill tone={tone}>{status}</GlassPill>
      </div>
      <div className="ring-body">
        <div className="ring-gauge">
          <svg viewBox="0 0 80 80" aria-hidden="true">
            <defs>
              <linearGradient id={id} x1="0" y1="0" x2="1" y2="1">
                <stop stopColor="var(--ring)" />
                <stop offset="1" stopColor="color-mix(in srgb, var(--ring), white 36%)" />
              </linearGradient>
            </defs>
            <circle cx="40" cy="40" r="34" stroke="var(--track)" />
            {percent != null && percent > 0 && (
              <circle
                className="ring-arc"
                cx="40"
                cy="40"
                r="34"
                pathLength="100"
                stroke={"url(#" + id + ")"}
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
}
interface Point {
  x: number
  y: number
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

export function GlassDualAreaChart({ title, icon: Icon, samples, series, format, maximum }: ChartProps) {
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
  const latest = samples.at(-1)
  const start = samples[0]?.time ?? 0
  const span = (latest?.time ?? start) - start
  const maxValue = Math.max(1, ...samples.flatMap((sample) => series.map((line) => sample[line.key] ?? 0)))
  const top = maximum ?? 2 ** Math.ceil(Math.log2(maxValue))
  const left = maximum ? 37 : 68
  const right = Math.max(left, size.width - 8)
  const bottom = size.height - 26
  const xAt = (time: number) => (span ? left + ((time - start) / span) * (right - left) : right)
  const yAt = (v: number) => bottom - ((bottom - 11) * v) / top
  const selected =
    hover == null
      ? undefined
      : samples.reduce<Sample | undefined>(
          (prev, sample) =>
            !prev || Math.abs(xAt(sample.time) - hover) < Math.abs(xAt(prev.time) - hover) ? sample : prev,
          undefined,
        )
  const read = (sample: Sample | undefined, key: Series["key"]) => {
    const value = sample?.[key]
    return value == null ? "—" : format(value)
  }
  const tickCount = Math.min(samples.length, Math.max(2, Math.floor((right - left) / 78)))
  return (
    <GlassCard className="chart-card stack">
      <div className="toolbar between chart-head">
        <h3 className="row">
          <Icon size={17} />
          {title}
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
            {Array.from({ length: tickCount }, (_, i) => {
              const fraction = tickCount === 1 ? 1 : i / (tickCount - 1)
              const time = start + span * fraction
              return (
                <text
                  key={i}
                  x={xAt(time)}
                  y={size.height - 3}
                  textAnchor={fraction === 1 ? "end" : fraction === 0 ? "start" : "middle"}
                >
                  {formatTime(time)}
                </text>
              )
            })}
            {series.map((line) => {
              const points = samples.flatMap((sample) => {
                const value = sample[line.key]
                return value == null ? [] : [{ x: xAt(sample.time), y: yAt(value) }]
              })
              const first = points[0]
              const last = points.at(-1)
              if (!first || !last) return null
              const d = curve(points)
              const gradient = id + line.key
              return (
                <g key={line.key}>
                  <defs>
                    <linearGradient id={gradient} x1="0" y1="0" x2="0" y2="1">
                      <stop stopColor={line.color} stopOpacity=".28" />
                      <stop offset="1" stopColor={line.color} stopOpacity=".012" />
                    </linearGradient>
                  </defs>
                  <path d={d + " V" + bottom + " H" + first.x + " Z"} fill={"url(#" + gradient + ")"} />
                  <path d={d} fill="none" stroke={line.color} strokeWidth="2.4" strokeLinecap="round" />
                  <circle cx={last.x} cy={last.y} r="6" fill={line.color} opacity=".15" />
                  <circle cx={last.x} cy={last.y} r="3" fill={line.color} />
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
          </svg>
        )}
        {samples.length < 2 && !selected && (
          <span className="chart-wait muted">{latest ? "等待下一次采样" : "等待节点数据"}</span>
        )}
        {selected && (
          <div
            className="glass chart-float"
            style={{ left: Math.max(0, Math.min(size.width - 150, xAt(selected.time) + 10)) }}
          >
            <time>{formatTime(selected.time)}</time>
            {series.map((line) => (
              <div className="row between" key={line.key}>
                <span>{line.label}</span>
                <b style={{ color: line.color }}>{read(selected, line.key)}</b>
              </div>
            ))}
          </div>
        )}
      </div>
    </GlassCard>
  )
}
