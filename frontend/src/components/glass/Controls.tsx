import type { ButtonHTMLAttributes, ComponentProps, CSSProperties, ReactNode } from "react"
import { CheckCircle2, CircleAlert, Inbox, LoaderCircle, RefreshCw, type LucideIcon } from "lucide-react"
import { clampPct } from "../../utils/format"

export type Tone = "neutral" | "accent" | "good" | "warn" | "danger"

export function GlassCard({ className = "", ...props }: ComponentProps<"div">) {
  return <div {...props} className={"glass glass-card " + className} />
}

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: "primary" | "secondary" | "danger" | "ghost" | "pill"
  loading?: boolean
}
export function GlassButton({
  variant = "secondary",
  loading,
  disabled,
  className = "",
  children,
  ...props
}: ButtonProps) {
  return (
    <button
      type="button"
      {...props}
      className={"glass-btn btn-" + variant + " " + className}
      disabled={disabled || loading}
      aria-busy={loading || undefined}
    >
      {loading && <LoaderCircle className="spinner" size={16} aria-label="加载中" />}
      {children}
    </button>
  )
}

interface SegmentedProps<T> {
  options: readonly { value: T; label: ReactNode }[]
  value: T
  onChange: (value: T) => void
  className?: string
  "aria-label"?: string
  disabled?: boolean
  semantics?: "group" | "tabs"
}
export function GlassSegmented<T extends string | number>({
  options,
  value,
  onChange,
  className = "",
  disabled,
  semantics = "group",
  ...attrs
}: SegmentedProps<T>) {
  const index = options.findIndex((item) => item.value === value)
  const isTabs = semantics === "tabs"
  return (
    <div
      className={"segmented " + className}
      role={isTabs ? "tablist" : "group"}
      {...attrs}
      style={{ "--count": options.length, "--index": index } as CSSProperties}
    >
      {index >= 0 && <span className="segment-thumb" />}
      {options.map((item) => {
        const active = item.value === value
        return (
          <button
            type="button"
            key={item.value}
            role={isTabs ? "tab" : undefined}
            disabled={disabled}
            aria-pressed={isTabs ? undefined : active}
            aria-selected={isTabs ? active : undefined}
            onClick={() => {
              if (!active) onChange(item.value)
            }}
          >
            {item.label}
          </button>
        )
      })}
    </div>
  )
}

type PillProps = ComponentProps<"span"> & { tone?: Tone; pulse?: boolean; dot?: boolean }
export function GlassPill({ children, tone = "neutral", pulse, dot, className = "", ...rest }: PillProps) {
  // 仅在线健康态允许低频呼吸动画，警告与告警统一使用静止语义圆点，降低视觉焦虑。
  const showPulse = Boolean(pulse && tone === "good")
  const showDot = Boolean(dot || (pulse && tone !== "good"))
  return (
    <span {...rest} className={"glass-pill " + className} data-tone={tone}>
      {showPulse && <i className="pulse" />}
      {!showPulse && showDot && <i className="pill-dot" />}
      {children}
    </span>
  )
}

export function GlassProgressBar({
  value,
  tone = "accent",
  size = "default",
}: {
  value: number
  tone?: Tone
  size?: "default" | "hair"
}) {
  const pct = clampPct(value)
  return (
    <div
      className={size === "hair" ? "glass-progress progress-hair" : "glass-progress"}
      data-tone={tone}
      role="progressbar"
      aria-valuenow={Math.round(pct)}
      aria-valuemin={0}
      aria-valuemax={100}
    >
      <span style={{ width: pct + "%" }} />
    </div>
  )
}

export function GlassSkeleton({
  width = "100%",
  height = "16px",
  radius,
  className = "",
}: {
  width?: string
  height?: string
  radius?: string
  className?: string
}) {
  return (
    <span
      className={"glass-skeleton " + className}
      aria-hidden="true"
      style={{ width, height, ...(radius ? { borderRadius: radius } : {}) }}
    />
  )
}

interface EmptyProps {
  title: string
  description?: string
  icon?: LucideIcon
  children?: ReactNode
}
export function GlassEmptyState({ title, description, icon: Icon = Inbox, children }: EmptyProps) {
  return (
    <div className="empty-state">
      <span className="icon-tile">
        <Icon size={24} />
      </span>
      <h3>{title}</h3>
      {description && <p className="muted">{description}</p>}
      {children}
    </div>
  )
}

export function GlassNoticeBanner({
  message,
  onRetry,
  actionLabel = "重试",
  tone = "danger",
}: {
  message: string
  onRetry?: () => void
  actionLabel?: string
  tone?: Tone
}) {
  const Icon = tone === "good" ? CheckCircle2 : CircleAlert
  return (
    <div className="notice row" role={tone === "danger" ? "alert" : "status"} data-tone={tone}>
      <Icon size={17} />
      <span>{message}</span>
      {onRetry && (
        <GlassButton variant="ghost" onClick={onRetry}>
          <RefreshCw size={14} />
          {actionLabel}
        </GlassButton>
      )}
    </div>
  )
}
