import { useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react"
import { createPortal } from "react-dom"
import { CheckCircle2, CircleAlert, CircleHelp, Info, X } from "lucide-react"
import type { QrMatrix } from "../../types/ipc"
import { uiConfig } from "../../config/uiConfig"
import { GlassButton, type Tone } from "./Controls"

interface ModalProps {
  title: string
  onClose: () => void
  children: ReactNode
  footer?: ReactNode
  className?: string
}

export function GlassModal({ title, onClose, children, footer, className = "" }: ModalProps) {
  const dialog = useRef<HTMLDialogElement>(null)
  const titleId = useId()
  useLayoutEffect(() => {
    const element = dialog.current!
    element.showModal()
    return () => element.close()
  }, [])
  return createPortal(
    <dialog
      className={"modal " + className}
      aria-labelledby={titleId}
      ref={dialog}
      onCancel={(event) => {
        event.preventDefault()
        onClose()
      }}
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose()
      }}
    >
      <div className="glass modal-sheet">
        <div className="row between modal-header">
          <h2 className="truncate" id={titleId} title={title}>
            {title}
          </h2>
          <GlassButton variant="ghost" className="icon-button" onClick={onClose} aria-label="关闭弹窗">
            <X size={18} />
          </GlassButton>
        </div>
        <div className="modal-body">{children}</div>
        {footer && <div className="modal-footer toolbar">{footer}</div>}
      </div>
    </dialog>,
    document.body,
  )
}

export interface ConfirmOptions {
  title: string
  message: string
  confirmLabel?: string
  danger?: boolean
}
export function GlassConfirmModal({
  options,
  onResult,
}: {
  options: ConfirmOptions
  onResult: (value: boolean) => void
}) {
  return (
    <GlassModal
      title={options.title}
      className="confirm-modal"
      onClose={() => onResult(false)}
      footer={
        <>
          <GlassButton onClick={() => onResult(false)}>取消</GlassButton>
          <GlassButton variant={options.danger ? "danger" : "primary"} onClick={() => onResult(true)}>
            {options.confirmLabel ?? "确认"}
          </GlassButton>
        </>
      }
    >
      <div className="row confirm-message" data-tone={options.danger ? "danger" : "accent"}>
        <CircleHelp size={23} />
        <p>{options.message}</p>
      </div>
    </GlassModal>
  )
}

export interface DrawerProps {
  open: boolean
  mode: "dock" | "modal" | "sheet"
  title: string
  subtitle?: ReactNode
  badge?: ReactNode
  headerActions?: ReactNode
  footer?: ReactNode
  onClose: () => void
  children: ReactNode
  className?: string
}

export function GlassDrawer({
  open,
  mode,
  title,
  subtitle,
  badge,
  headerActions,
  footer,
  onClose,
  children,
  className = "",
}: DrawerProps) {
  const dialogRef = useRef<HTMLDialogElement>(null)
  const titleId = useId()
  const openerRef = useRef<HTMLElement | null>(null)

  useEffect(() => {
    if (!open) return
    openerRef.current = document.activeElement instanceof HTMLElement ? document.activeElement : null
    return () => {
      const prev = openerRef.current
      if (prev && prev.isConnected) prev.focus({ preventScroll: true })
    }
  }, [open])

  useLayoutEffect(() => {
    if (!open || mode === "dock") return
    const el = dialogRef.current
    if (!el) return
    if (!el.open) el.showModal()
    return () => {
      if (el.open) el.close()
    }
  }, [open, mode])

  useEffect(() => {
    if (!open || mode !== "dock") return
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        // 若当前已存在更高层原生 modal（如确认弹窗），不抢占 Escape。
        if (document.querySelector("dialog[open]:modal")) return
        onClose()
      }
    }
    window.addEventListener("keydown", onKey)
    return () => window.removeEventListener("keydown", onKey)
  }, [open, mode, onClose])

  if (!open) return null

  const inner = (
    <>
      <div className="drawer-header">
        <div className="drawer-title-group">
          <div className="drawer-title-row">
            <h2 className="truncate" id={titleId} title={title}>
              {title}
            </h2>
            {badge}
          </div>
          {subtitle && <div className="drawer-subtitle">{subtitle}</div>}
        </div>
        <div className="drawer-header-actions">
          {headerActions}
          <GlassButton variant="ghost" className="icon-button" onClick={onClose} aria-label="关闭详情面板">
            <X size={18} />
          </GlassButton>
        </div>
      </div>
      <div className="drawer-body">{children}</div>
      {footer && <div className="drawer-footer">{footer}</div>}
    </>
  )

  if (mode === "dock") {
    return (
      <aside
        className={`glass drawer-dock ${className}`}
        role="complementary"
        aria-labelledby={titleId}
      >
        {inner}
      </aside>
    )
  }

  return createPortal(
    <dialog
      ref={dialogRef}
      className={`drawer-dialog ${className}`}
      data-mode={mode}
      aria-labelledby={titleId}
      onCancel={(event) => {
        event.preventDefault()
        onClose()
      }}
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose()
      }}
    >
      <div className="glass drawer-sheet">{inner}</div>
    </dialog>,
    document.body,
  )
}

export interface Toast {
  id: number
  startedAt: number
  message: string
  tone: Tone
}
function ToastItem({ item, dismiss }: { item: Toast; dismiss: (id: number) => void }) {
  const [elapsed] = useState(() => Date.now() - item.startedAt)
  const error = item.tone === "danger"
  const duration = error ? uiConfig.timing.toastErrorDurationMs : uiConfig.timing.toastDurationMs
  useEffect(() => {
    const timer = window.setTimeout(() => dismiss(item.id), Math.max(0, duration - (Date.now() - item.startedAt)))
    return () => window.clearTimeout(timer)
  }, [item.id, item.startedAt, duration, dismiss])
  const Icon = error || item.tone === "warn" ? CircleAlert : item.tone === "good" ? CheckCircle2 : Info
  return (
    <div className="glass toast row" role={error ? "alert" : "status"} data-tone={item.tone}>
      <Icon size={19} />
      <span>{item.message}</span>
      <GlassButton className="icon-button" variant="ghost" onClick={() => dismiss(item.id)} aria-label="关闭通知">
        <X size={16} />
      </GlassButton>
      <i className="toast-timer" style={{ animationDelay: -elapsed + "ms" }} />
    </div>
  )
}

export function GlassToastStack({ items, dismiss }: { items: Toast[]; dismiss: (id: number) => void }) {
  // 原生 showModal() dialog 位于浏览器顶层。仅向模态顶层迁移，避免非模态停靠面板劫持通知定位。
  const [host, setHost] = useState<Element>(document.body)
  useLayoutEffect(() => {
    const sync = () => {
      const modals = Array.from(document.querySelectorAll("dialog[open]:modal")).filter(
        (el) => !el.hasAttribute("data-nonmodal"),
      )
      setHost(modals.at(-1) ?? document.body)
    }
    const observer = new MutationObserver(sync)
    observer.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ["open"] })
    sync()
    return () => observer.disconnect()
  }, [])
  return createPortal(
    <div className="toast-stack">
      {items.map((item) => (
        <ToastItem key={item.id} item={item} dismiss={dismiss} />
      ))}
    </div>,
    host,
  )
}

export function QrCodeCanvas({ matrix }: { matrix: QrMatrix }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  useLayoutEffect(() => {
    const { width, modules } = matrix
    const element = canvas.current!
    const padding = 4 // QR 规范要求四个模块的静区
    const scale = Math.max(1, Math.floor(1024 / (width + padding * 2)))
    element.width = element.height = (width + padding * 2) * scale
    const ctx = element.getContext("2d")!
    const styles = getComputedStyle(element)
    ctx.fillStyle = styles.getPropertyValue("--fixed-white").trim()
    ctx.fillRect(0, 0, element.width, element.height)
    ctx.fillStyle = styles.getPropertyValue("--fixed-black").trim()
    modules.forEach((on, index) => {
      if (on)
        ctx.fillRect(
          (padding + (index % width)) * scale,
          (padding + Math.floor(index / width)) * scale,
          scale,
          scale,
        )
    })
  }, [matrix])
  return <canvas ref={canvas} className="qr-code" role="img" aria-label="离线节点二维码" />
}
