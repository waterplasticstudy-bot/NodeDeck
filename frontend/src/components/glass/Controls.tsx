import type { ButtonHTMLAttributes, ComponentProps, CSSProperties, ReactNode } from "react"
import { CircleAlert, Inbox, LoaderCircle, RefreshCw, type LucideIcon } from "lucide-react"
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
}
export function GlassSegmented<T extends string | number>({
  options,
  value,
  onChange,
  className = "",
  disabled,
  ...attrs
}: SegmentedProps<T>) {
  const index = options.findIndex((item) => item.value === value)
  return (
    <div
      className={"segmented " + className}
      role="group"
      {...attrs}
      style={{ "--count": options.length, "--index": index } as CSSProperties}
    >
      {index >= 0 && <span className="segment-thumb" />}
      {options.map((item) => (
        <button
          type="button"
          key={item.value}
          disabled={disabled}
          aria-pressed={item.value === value}
          onClick={() => {
            if (item.value !== value) onChange(item.value)
          }}
        >
          {item.label}
        </button>
      ))}
    </div>
  )
}

type PillProps = ComponentProps<"span"> & { tone?: Tone; pulse?: boolean }
export function GlassPill({ children, tone = "neutral", pulse, className = "", ...rest }: PillProps) {
  return (
    <span {...rest} className={"glass-pill " + className} data-tone={tone}>
      {pulse && <i className="pulse" />}
      {children}
    </span>
  )
}

export function GlassProgressBar({ value, tone = "accent" }: { value: number; tone?: Tone }) {
  const pct = clampPct(value)
  return (
    <div
      className="glass-progress"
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
  return (
    <div className="notice row" role={tone === "danger" ? "alert" : "status"} data-tone={tone}>
      <CircleAlert size={17} />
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
