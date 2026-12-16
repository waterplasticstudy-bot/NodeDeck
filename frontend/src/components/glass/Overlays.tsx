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
  // 原生 dialog 位于浏览器顶层。通知随当前弹窗迁移，避免被遮罩挡住或无法关闭。
  const [host, setHost] = useState<Element>(document.body)
  useLayoutEffect(() => {
    const sync = () => setHost(Array.from(document.querySelectorAll("dialog[open]")).at(-1) ?? document.body)
    const observer = new MutationObserver(sync)
    observer.observe(document.body, { childList: true })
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
    ctx.fillStyle = "#fff"
    ctx.fillRect(0, 0, element.width, element.height)
    ctx.fillStyle = "#000"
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
