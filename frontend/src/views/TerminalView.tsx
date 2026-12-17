import { useEffect, useLayoutEffect, useRef, useState } from "react"
import { Terminal } from "@xterm/xterm"
import { FitAddon } from "@xterm/addon-fit"
import "@xterm/xterm/css/xterm.css"
import {
  ChevronDown,
  ChevronUp,
  ClipboardPaste,
  Command,
  Minus,
  Play,
  Plus,
  Server,
  SquareTerminal,
  Trash2,
  X,
} from "lucide-react"
import {
  GlassButton,
  GlassCard,
  GlassEmptyState,
  GlassModal,
  GlassNoticeBanner,
  GlassPill,
} from "../components/glass"
import { useAction, useApp } from "../context/AppContext"
import { uiConfig } from "../config/uiConfig"
import { api } from "../services/api"
import type { PtyEvent, PtySessionInfo, TerminalSnippet } from "../types/ipc"
import { errorMessage } from "../utils/format"
import "./terminal.css"

interface Session {
  info: PtySessionInfo
  exited: boolean
  pending: Uint8Array[]
  terminal?: Terminal
  resize?: () => void
  writes: Promise<void>
  approvedPaste?: boolean
}

interface PasteRequest {
  sessionId: string
  text: string
  label: string
}

function TerminalPane({
  session,
  visible,
  fontSize,
  scrollback,
  onInput,
  onPaste,
  onError,
  rightClickPaste,
}: {
  session: Session
  visible: boolean
  fontSize: number
  scrollback: number
  onInput: (id: string, text: string) => void
  onPaste: (id: string, text: string) => void
  onError: (error: unknown) => void
  rightClickPaste: boolean
}) {
  const host = useRef<HTMLDivElement>(null)
  const handlers = useRef({ onInput, onPaste, onError, rightClickPaste })
  handlers.current = { onInput, onPaste, onError, rightClickPaste }
  useLayoutEffect(() => {
    const element = host.current!
    const styles = getComputedStyle(element)
    const terminal = new Terminal({
      fontFamily: styles.getPropertyValue("--mono"),
      fontSize,
      scrollback,
      cursorBlink: true,
      allowTransparency: true,
      convertEol: false,
      theme: {
        background: styles.getPropertyValue("--terminal-background").trim(),
        foreground: styles.getPropertyValue("--terminal-foreground").trim(),
        cursor: styles.getPropertyValue("--terminal-cursor").trim(),
        selectionBackground: styles.getPropertyValue("--terminal-selection").trim(),
      },
    })
    const fit = new FitAddon()
    terminal.loadAddon(fit)
    terminal.open(element)
    session.terminal = terminal
    // StrictMode 可能在第一帧前重挂，等稳定挂载后再消费早到的数据。
    queueMicrotask(() => {
      if (session.terminal === terminal) session.pending.splice(0).forEach((bytes) => terminal.write(bytes))
    })
    const input = terminal.onData((text) => handlers.current.onInput(session.info.sessionId, text))
    let animation = 0
    let previous = ""
    const resize = () => {
      cancelAnimationFrame(animation)
      animation = requestAnimationFrame(() => {
        if (!element.clientWidth || !element.clientHeight) return
        fit.fit()
        const size = terminal.cols + "x" + terminal.rows
        if (size === previous || session.exited) return
        previous = size
        void api
          .ptyResize({ sessionId: session.info.sessionId, cols: terminal.cols, rows: terminal.rows })
          .catch((error) => handlers.current.onError(error))
      })
    }
    session.resize = resize
    const observer = new ResizeObserver(resize)
    observer.observe(element)
    function paste(event: ClipboardEvent) {
      event.preventDefault()
      event.stopImmediatePropagation()
      const text = event.clipboardData?.getData("text/plain")
      if (text) handlers.current.onPaste(session.info.sessionId, text)
    }
    function contextMenu(event: MouseEvent) {
      if (!handlers.current.rightClickPaste) return
      event.preventDefault()
      void navigator.clipboard
        .readText()
        .then((text) => {
          if (text) handlers.current.onPaste(session.info.sessionId, text)
        })
        .catch((error) => handlers.current.onError(error))
    }
    element.addEventListener("paste", paste, true)
    element.addEventListener("contextmenu", contextMenu)
    resize()
    return () => {
      cancelAnimationFrame(animation)
      observer.disconnect()
      element.removeEventListener("paste", paste, true)
      element.removeEventListener("contextmenu", contextMenu)
      input.dispose()
      terminal.dispose()
      session.terminal = undefined
      session.resize = undefined
    }
  }, [session, scrollback])
  useEffect(() => {
    if (session.terminal) session.terminal.options.fontSize = fontSize
    session.resize?.()
  }, [session, fontSize])
  useEffect(() => {
    if (visible) {
      session.resize?.()
      session.terminal?.focus()
    }
  }, [session, visible])
  return (
    <div className="terminal-pane" hidden={!visible}>
      <div className="terminal-host" ref={host} />
    </div>
  )
}

export default function TerminalView() {
  const { node, nodes, page, config, constants, saveConfig, toast, confirm } = useApp()
  const [targetId, setTargetId] = useState(node?.id ?? nodes[0]?.id ?? "")
  const [sessions, setSessions] = useState<Session[]>([])
  const sessionsRef = useRef(sessions)
  sessionsRef.current = sessions
  const [activeId, setActiveId] = useState("")
  const [ready, setReady] = useState(false)
  const [listenerAttempt, setListenerAttempt] = useState(0)
  const [connectionError, setConnectionError] = useState("")
  const [drawer, setDrawer] = useState(false)
  const [title, setTitle] = useState("")
  const [command, setCommand] = useState("")
  const [paste, setPaste] = useState<PasteRequest>()
  const pasteRef = useRef<PasteRequest>(undefined)
  const [fontSize, setFontSize] = useState(
    Math.max(
      uiConfig.terminal.minFontSize,
      Math.min(uiConfig.terminal.maxFontSize, config.termFontSize || uiConfig.terminal.defaultFontSize),
    ),
  )
  const { run, busy } = useAction()
  const spawning = useRef(false)
  const mounted = useRef(false)
  const earlyEvents = useRef<PtyEvent[]>([])
  const earlyBytes = useRef(0)
  const callbacks = useRef({ toast })
  callbacks.current = { toast }
  const selected = nodes.find((item) => item.id === targetId)
  const active = sessions.find((item) => item.info.sessionId === activeId)
  const builtins: TerminalSnippet[] = constants.terminalSnippets.map(([id, label, text]) => ({
    id,
    title: label,
    command: text,
    scope: "all",
  }))
  const activeNode = nodes.find((item) => item.id === active?.info.nodeId)
  const snippets = [...builtins, ...config.terminalSnippets].filter(
    (item) =>
      !item.scope ||
      item.scope === "all" ||
      item.scope === active?.info.nodeId ||
      item.scope === (activeNode ?? selected)?.nodeRole,
  )

  function routeEvent(event: PtyEvent) {
    const session = sessionsRef.current.find((item) => item.info.sessionId === event.sessionId)
    if (!session) {
      if (spawning.current && earlyBytes.current < constants.ptyFrameBytes) {
        earlyEvents.current.push(event)
        if (event.type === "data") earlyBytes.current += event.bytes.length
      }
      return
    }
    if (event.type === "data") {
      const bytes = Uint8Array.from(event.bytes)
      if (session.terminal) session.terminal.write(bytes)
      else session.pending.push(bytes)
    } else {
      session.exited = true
      const exitText = "\r\n\x1b[90m会话已结束\x1b[0m\r\n"
      if (session.terminal) session.terminal.write(exitText)
      else session.pending.push(new TextEncoder().encode(exitText))
      setSessions([...sessionsRef.current])
    }
  }
  const routeRef = useRef(routeEvent)
  routeRef.current = routeEvent
  useEffect(() => {
    mounted.current = true
    setReady(false)
    let alive = true
    let dispose: (() => void) | undefined
    void api
      .onPtyEvent((event) => routeRef.current(event))
      .then((unlisten) => {
        if (!alive) {
          unlisten()
          return
        }
        dispose = unlisten
        setReady(true)
      })
      .catch((error) => {
        if (alive) setConnectionError(errorMessage(error))
      })
    return () => {
      alive = false
      mounted.current = false
      dispose?.()
      sessionsRef.current.forEach((session) => {
        if (!session.exited) void api.ptyKill({ sessionId: session.info.sessionId }).catch(() => undefined)
      })
    }
  }, [listenerAttempt])

  useEffect(() => {
    if (!targetId || !nodes.some((item) => item.id === targetId)) setTargetId(node?.id ?? nodes[0]?.id ?? "")
  }, [nodes, node, targetId])
  useEffect(() => {
    setFontSize(
      Math.max(
        uiConfig.terminal.minFontSize,
        Math.min(uiConfig.terminal.maxFontSize, config.termFontSize || uiConfig.terminal.defaultFontSize),
      ),
    )
  }, [config.termFontSize])

  async function connect(openManager = false) {
    if (!ready || spawning.current || !selected || busy) return
    spawning.current = true
    setConnectionError("")
    await run("connect", async () => {
      try {
        const info = await api.ptySpawn({
          nodeId: selected.id,
          cols: uiConfig.terminal.initialCols,
          rows: uiConfig.terminal.initialRows,
        })
        if (!mounted.current) {
          await api.ptyKill({ sessionId: info.sessionId })
          return
        }
        const session: Session = { info, exited: false, pending: [], writes: Promise.resolve() }
        sessionsRef.current = [...sessionsRef.current, session]
        setSessions(sessionsRef.current)
        setActiveId(info.sessionId)
        const events = earlyEvents.current.splice(0)
        earlyBytes.current = 0
        events.forEach((event) => routeRef.current(event))
        if (openManager) sendCommand(info.sessionId, uiConfig.terminal.sbCommand)
      } catch (error) {
        setConnectionError(errorMessage(error))
        throw error
      }
    }).finally(() => {
      spawning.current = false
      earlyEvents.current = []
      earlyBytes.current = 0
    })
  }

  function write(sessionId: string, text: string) {
    const session = sessionsRef.current.find((item) => item.info.sessionId === sessionId)
    if (!session || session.exited || !text) return
    const chunkLimit = Math.max(1, Math.floor(constants.ptyFrameBytes / 4))
    // 按 Unicode 码点切分，保证每块 UTF-8 字节数不超过后端帧上限。
    const chars = Array.from(text)
    session.writes = session.writes
      .then(async () => {
        for (let i = 0; i < chars.length; i += chunkLimit) {
          if (session.exited) return
          await api.ptyWrite({ sessionId, data: chars.slice(i, i + chunkLimit).join("") })
        }
      })
      .catch((error) => callbacks.current.toast(errorMessage(error), "danger"))
  }

  function requestInput(sessionId: string, text: string) {
    const session = sessionsRef.current.find((item) => item.info.sessionId === sessionId)
    if (session?.approvedPaste) {
      write(sessionId, text)
      return
    }
    if (!/[\r\n]/.test(text) || text === "\r" || text === "\n") {
      write(sessionId, text)
      return
    }
    requestPaste(sessionId, text)
  }

  function sendCommand(sessionId: string, text: string) {
    if (/[\r\n]/.test(text)) requestPaste(sessionId, text + "\r")
    else write(sessionId, text + "\r")
  }

  function requestPaste(sessionId: string, text: string) {
    const session = sessionsRef.current.find((item) => item.info.sessionId === sessionId)
    if (!session || session.exited || pasteRef.current || activeId !== sessionId || page !== "terminal") return
    if (!/[\r\n]/.test(text)) {
      pasteToSession(sessionId, text)
      return
    }
    const request = { sessionId, text, label: session.info.nodeName }
    pasteRef.current = request
    setPaste(request)
  }

  function pasteToSession(sessionId: string, text: string) {
    const session = sessionsRef.current.find((item) => item.info.sessionId === sessionId)
    if (!session || session.exited) return
    if (!session.terminal) {
      write(sessionId, text)
      return
    }
    session.approvedPaste = true
    try {
      session.terminal.paste(text)
    } finally {
      session.approvedPaste = false
    }
  }

  function finishPaste(accepted: boolean) {
    const request = pasteRef.current
    pasteRef.current = undefined
    setPaste(undefined)
    if (accepted && request) pasteToSession(request.sessionId, request.text)
    sessionsRef.current.find((item) => item.info.sessionId === request?.sessionId)?.terminal?.focus()
  }

  async function closeSession(session: Session) {
    if (
      !session.exited &&
      !(await confirm({
        title: "关闭 SSH 会话",
        message: `关闭 ${session.info.nodeName} 的终端连接，正在运行的交互任务可能中断。`,
        confirmLabel: "关闭会话",
        danger: true,
      }))
    )
      return
    await run("close-" + session.info.sessionId, async () => {
      if (!session.exited) await api.ptyKill({ sessionId: session.info.sessionId })
      const remaining = sessionsRef.current.filter((item) => item !== session)
      sessionsRef.current = remaining
      setSessions(remaining)
      if (activeId === session.info.sessionId) setActiveId(remaining.at(-1)?.info.sessionId ?? "")
    })
  }

  async function adjustFont(delta: number) {
    const value = Math.max(
      uiConfig.terminal.minFontSize,
      Math.min(uiConfig.terminal.maxFontSize, fontSize + delta),
    )
    setFontSize(value)
    await run("font", async () => {
      try {
        await saveConfig((current) => ({ ...current, termFontSize: value }))
      } catch (error) {
        setFontSize(fontSize)
        throw error
      }
    })
  }

  async function removeSnippet(snippet: TerminalSnippet) {
    if (
      !(await confirm({
        title: "删除快捷命令？",
        message: "将从本机配置中移除“" + snippet.title + "”。",
        confirmLabel: "删除命令",
        danger: true,
      }))
    )
      return
    await run(
      "snippet-delete",
      () =>
        saveConfig((current) => ({
          ...current,
          terminalSnippets: current.terminalSnippets.filter((item) => item.id !== snippet.id),
        })),
      "快捷命令已删除",
    )
  }

  async function addSnippet() {
    if (!title.trim() || !command.trim()) return
    await run(
      "snippet-add",
      async () => {
        const snippet = { id: crypto.randomUUID(), title: title.trim(), command: command.trim(), scope: "all" }
        await saveConfig((current) => ({ ...current, terminalSnippets: [...current.terminalSnippets, snippet] }))
        setTitle("")
        setCommand("")
      },
      "快捷命令已保存",
    )
  }

  return (
    <div className="fill-view terminal-view">
      <GlassCard className="toolbar terminal-toolbar">
        <label className="terminal-target">
          <Server size={17} />
          <span className="muted">目标节点</span>
          <select aria-label="终端目标节点" value={targetId} onChange={(event) => setTargetId(event.target.value)}>
            {!nodes.length && <option value="">暂无托管节点</option>}
            {nodes.map((item) => (
              <option key={item.id} value={item.id}>
                {item.name} · {item.host || "未配置主机"}
              </option>
            ))}
          </select>
        </label>
        <GlassButton
          variant="primary"
          disabled={!ready || !selected?.host || !!busy}
          loading={busy === "connect"}
          onClick={() => void connect()}
        >
          <Plus size={16} />
          新建 SSH
        </GlassButton>
        <GlassButton
          disabled={!!busy || ((!active || active.exited) && (!ready || !selected?.host))}
          title={active && !active.exited ? "发送到当前会话" : "连接所选节点并打开管理脚本"}
          onClick={() =>
            active && !active.exited
              ? sendCommand(active.info.sessionId, uiConfig.terminal.sbCommand)
              : void connect(true)
          }
        >
          <Command size={16} />
          一键呼出 sb
        </GlassButton>
        <GlassButton variant="ghost" aria-expanded={drawer} onClick={() => setDrawer((value) => !value)}>
          {drawer ? <ChevronUp size={16} /> : <ChevronDown size={16} />}快捷命令
        </GlassButton>
        <div className="terminal-font">
          <GlassButton
            variant="ghost"
            className="icon-button"
            disabled={fontSize <= uiConfig.terminal.minFontSize || !!busy}
            aria-label="减小终端字号"
            onClick={() => void adjustFont(-uiConfig.terminal.fontStep)}
          >
            <Minus size={15} />
          </GlassButton>
          <output aria-label="终端字号">{fontSize}</output>
          <GlassButton
            variant="ghost"
            className="icon-button"
            disabled={fontSize >= uiConfig.terminal.maxFontSize || !!busy}
            aria-label="增大终端字号"
            onClick={() => void adjustFont(uiConfig.terminal.fontStep)}
          >
            <Plus size={15} />
          </GlassButton>
        </div>
      </GlassCard>
      {connectionError && (
        <GlassNoticeBanner
          message={connectionError}
          onRetry={
            ready
              ? () => void connect()
              : () => {
                  setConnectionError("")
                  setListenerAttempt((value) => value + 1)
                }
          }
        />
      )}
      {drawer && (
        <GlassCard className="stack terminal-snippets">
          <div className="section-heading">
            <h2>快捷命令</h2>
            <GlassPill>{snippets.length} 条</GlassPill>
          </div>
          <div className="terminal-snippet-grid">
            {snippets.map((snippet) => (
              <div key={snippet.id} className="subcard terminal-snippet">
                <div>
                  <h3>{snippet.title}</h3>
                  <code title={snippet.command}>{snippet.command}</code>
                </div>
                <GlassButton
                  variant="ghost"
                  aria-label={`执行 ${snippet.title}`}
                  title="发送到当前终端"
                  disabled={!active || active.exited}
                  onClick={() => active && sendCommand(active.info.sessionId, snippet.command)}
                >
                  <Play size={15} />
                </GlassButton>
                {config.terminalSnippets.some((item) => item.id === snippet.id) && (
                  <GlassButton
                    variant="ghost"
                    aria-label={`删除 ${snippet.title}`}
                    disabled={!!busy}
                    onClick={() => void removeSnippet(snippet)}
                  >
                    <Trash2 size={15} />
                  </GlassButton>
                )}
              </div>
            ))}
          </div>
          <form
            className="terminal-snippet-form"
            onSubmit={(event) => {
              event.preventDefault()
              void addSnippet()
            }}
          >
            <label>
              名称
              <input required value={title} onChange={(event) => setTitle(event.target.value)} />
            </label>
            <label>
              命令
              <textarea
                required
                value={command}
                onChange={(event) => setCommand(event.target.value)}
                spellCheck={false}
              />
            </label>
            <GlassButton
              type="submit"
              disabled={!!busy || !title.trim() || !command.trim()}
              loading={busy === "snippet-add"}
            >
              <Plus size={15} />
              保存快捷命令
            </GlassButton>
          </form>
        </GlassCard>
      )}
      {!!sessions.length && (
        <div className="terminal-tabs" role="tablist" aria-label="SSH 会话">
          {sessions.map((session) => (
            <div
              className="terminal-tab"
              key={session.info.sessionId}
              data-active={activeId === session.info.sessionId}
            >
              <button
                role="tab"
                aria-selected={activeId === session.info.sessionId}
                onClick={() => setActiveId(session.info.sessionId)}
              >
                <i className={`terminal-dot${session.exited ? " exited" : ""}`} />
                <span className="terminal-tab-name">{session.info.nodeName}</span>
                {session.exited && <span>已结束</span>}
              </button>
              <GlassButton
                variant="ghost"
                className="icon-button"
                aria-label={`关闭 ${session.info.nodeName} 会话`}
                disabled={!!busy}
                onClick={() => void closeSession(session)}
              >
                <X size={14} />
              </GlassButton>
            </div>
          ))}
        </div>
      )}
      <div className="terminal-workspace">
        {sessions.map((session) => (
          <TerminalPane
            key={session.info.sessionId}
            session={session}
            visible={activeId === session.info.sessionId && page === "terminal"}
            fontSize={fontSize}
            scrollback={constants.ptyScrollbackLines}
            onInput={requestInput}
            onPaste={requestPaste}
            onError={(error) => toast(errorMessage(error), "danger")}
            rightClickPaste={config.termRightClickPaste}
          />
        ))}
        {!sessions.length && (
          <div className="terminal-empty">
            <GlassEmptyState
              icon={SquareTerminal}
              title="连接你的节点"
              description={
                selected
                  ? `${selected.name} · ${selected.host || "请先配置主机地址"}`
                  : "添加托管节点后即可建立交互式 SSH 会话"
              }
            >
              <GlassButton
                variant="primary"
                disabled={!ready || !selected?.host || !!busy}
                loading={busy === "connect"}
                onClick={() => void connect()}
              >
                <Plus size={16} />
                连接所选节点
              </GlassButton>
            </GlassEmptyState>
          </div>
        )}
      </div>
      <div className="terminal-status">
        <span>
          {active
            ? `${active.info.host}:${active.info.port} · ${active.exited ? "会话结束" : "SSH 已连接"}`
            : ready
              ? "终端事件通道已就绪"
              : "正在连接终端事件通道…"}
        </span>
        <span>UTF-8 · ANSI 真彩色</span>
      </div>
      {paste && (
        <GlassModal
          title="确认多行粘贴"
          onClose={() => finishPaste(false)}
          footer={
            <>
              <GlassButton onClick={() => finishPaste(false)}>取消</GlassButton>
              <GlassButton variant="primary" onClick={() => finishPaste(true)}>
                <ClipboardPaste size={16} />
                粘贴到此会话
              </GlassButton>
            </>
          }
        >
          <div className="stack">
            <p className="terminal-paste-note">目标为 {paste.label}。换行可能立即执行命令，请检查后再发送。</p>
            <pre className="terminal-paste-preview">{paste.text}</pre>
          </div>
        </GlassModal>
      )}
    </div>
  )
}
