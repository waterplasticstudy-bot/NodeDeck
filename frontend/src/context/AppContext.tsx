import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react"
import { LoaderCircle, Monitor } from "lucide-react"
import { api, isDesktop } from "../services/api"
import type {
  AppConfig,
  AppMeta,
  DomainConstants,
  ManagedNode,
  NodeOverviewScanResult,
  NodePool,
  TelemetryCacheSnapshot,
} from "../types/ipc"
import {
  GlassButton,
  GlassCard,
  GlassConfirmModal,
  GlassToastStack,
  type ConfirmOptions,
  type Toast,
  type Tone,
} from "../components/glass"
import { ShareModal } from "../components/ShareModal"
import type { ShareRequest } from "../utils/share"
import InboundEditorModal from "../components/InboundEditorModal"
import SetupWizardModal from "../components/SetupWizardModal"
import RemotePanelModal from "../components/RemotePanelModal"
import { accents, uiConfig } from "../config/uiConfig"
import { errorMessage, sampleOverview, type Sample } from "../utils/format"
import { RefreshContext, useResource } from "./resources"
export { useResource } from "./resources"

export type Page =
  | "overview"
  | "mihomo"
  | "singbox"
  | "audit"
  | "users"
  | "assets"
  | "exporter"
  | "terminal"
  | "logs"
  | "settings"
export interface AuditIntent {
  inspect?: string
  section?: "members" | "connections" | "maintenance"
  tab?: "overview" | "connections" | "ips" | "access"
  filter?: string
}
type Editor = "inbound" | "panel" | "wizard"
const editors = { inbound: InboundEditorModal, panel: RemotePanelModal, wizard: SetupWizardModal }
type Preferences = Pick<AppConfig, "uiTheme" | "uiAccent" | "uiCompact" | "pollIntervalSec" | "uiMemberView">
interface Session {
  meta: AppMeta
  constants: DomainConstants
  config: AppConfig
  pool: NodePool
  telemetryCache: TelemetryCacheSnapshot
}

async function loadSession(preferences?: Preferences): Promise<Session> {
  const [meta, constants, saved, telemetryCache] = await Promise.all([
    api.getAppMeta(),
    api.domainGetConstants(),
    api.loadConfig(),
    api.loadTelemetryCache().catch(() => ({ version: 1, updatedAtMs: 0, cacheBytes: 0, nodes: {} })),
  ])
  const pool = await api.domainNormalizePool({ config: saved })
  const config = { ...saved, ...preferences }
  if (!uiConfig.timing.pollIntervalOptionsSec.includes(config.pollIntervalSec)) {
    config.pollIntervalSec =
      uiConfig.timing.pollIntervalOptionsSec.find((sec) => sec === constants.defaultConfig.pollIntervalSec) ?? 0
  }
  return { meta, constants, config, pool, telemetryCache }
}

function appearance(config: AppConfig): Preferences {
  const { uiTheme, uiAccent, uiCompact, pollIntervalSec, uiMemberView } = config
  return { uiTheme, uiAccent, uiCompact, pollIntervalSec, uiMemberView }
}

function useSessionState(session: Session, switchMode: (preferences: Preferences) => Promise<void>) {
  const { meta, constants } = session
  const [pool, setPool] = useState(session.pool)
  const nodes: ManagedNode[] = pool.nodes
  const [config, setConfig] = useState(session.config)
  const [exportTarget, setExportTarget] = useState<{ nodeId: string; tag: string; publicKey?: string }>()
  const changingMode = useRef(false)
  const [page, setPage] = useState<Page>("overview")
  const [nodeId, setNodeId] = useState(nodes.find((item) => item.host)?.id ?? nodes[0]?.id)
  const node = nodes.find((item) => item.id === nodeId)
  const [auditIntent, setAuditIntent] = useState<AuditIntent>()
  const [usersSearchPrefill, setUsersSearchPrefill] = useState("")
  const [windowVisible, setWindowVisible] = useState(() => document.visibilityState !== "hidden")
  const [unfocusedThrottled, setUnfocusedThrottled] = useState(false)
  const [editor, openEditor] = useState<Editor>()
  const EditorModal = editor && editors[editor]
  const [share, setShare] = useState<ShareRequest>()
  const [confirmation, setConfirmation] = useState<ConfirmOptions>()
  const resolveConfirm = useRef<(accepted: boolean) => void>(undefined)
  const [toasts, setToasts] = useState<Toast[]>([])
  const toastId = useRef(0)
  const [refreshing, setRefreshing] = useState(false)
  const readers = useContext(RefreshContext)!
  const writes = useRef(Promise.resolve())
  const [switching, setSwitching] = useState(false)

  const toast = useCallback((message: string, tone: Tone = "good") => {
    const item = { id: ++toastId.current, tone, message, startedAt: Date.now() }
    setToasts((previous) => [...previous, item].slice(-uiConfig.timing.toastMaxStack))
  }, [])
  const dismiss = useCallback((id: number) => setToasts((items) => items.filter((item) => item.id !== id)), [])
  function confirm(options: ConfirmOptions) {
    resolveConfirm.current?.(false)
    setConfirmation(options)
    return new Promise<boolean>((resolve) => {
      resolveConfirm.current = resolve
    })
  }
  function answer(accepted: boolean) {
    resolveConfirm.current?.(accepted)
    resolveConfirm.current = undefined
    setConfirmation(undefined)
  }
  useEffect(() => () => resolveConfirm.current?.(false), [])

  useLayoutEffect(() => {
    const root = document.documentElement
    root.dataset.theme = config.uiTheme === "dark" ? "dark" : "light"
    root.dataset.accent = Object.hasOwn(accents, config.uiAccent) ? config.uiAccent : "blue"
    root.toggleAttribute("data-compact", config.uiCompact)
  }, [config.uiTheme, config.uiAccent, config.uiCompact])

  // 配置和主机绑定共用单一写队列。前一项失败不阻塞后续修改。
  const enqueue = useCallback((operation: () => Promise<AppConfig>) => {
    if (changingMode.current) return Promise.reject<AppConfig>(new Error("正在切换运行模式"))
    const result = writes.current.then(operation)
    writes.current = result.then(
      () => undefined,
      () => undefined,
    )
    return result
  }, [])

  const commitSnapshot = useCallback(async (saved: AppConfig) => {
    const nextPool = await api.domainNormalizePool({ config: saved })
    setPool(nextPool)
    setConfig((previous) => ({ ...saved, ...appearance(previous) }))
    setNodeId((previous) =>
      nextPool.nodes.some((item) => item.id === previous && item.host)
        ? previous
        : (nextPool.nodes.find((item) => item.host)?.id ?? nextPool.nodes[0]?.id),
    )
    return saved
  }, [])

  const saveConfig = useCallback(
    (change: (current: AppConfig) => AppConfig) =>
      enqueue(async () => {
        const current = await api.loadConfig()
        const updated = change(current)
        return commitSnapshot(await api.saveConfig({ config: updated }))
      }),
    [commitSnapshot, enqueue],
  )
  const reloadConfig = useCallback(
    () => enqueue(async () => commitSnapshot(await api.loadConfig())),
    [commitSnapshot, enqueue],
  )
  const changePrimary = useCallback(
    (id: string | null) =>
      enqueue(async () => {
        const saved = id === null ? await api.unbindPrimaryNode() : await api.promotePrimaryNode({ nodeId: id })
        await commitSnapshot(saved)
        if (id !== null) setNodeId(constants.mainVpsNodeId)
        setAuditIntent(undefined)
        return saved
      }),
    [constants.mainVpsNodeId, commitSnapshot, enqueue],
  )

  function updatePreferences(patch: Partial<Preferences>) {
    if (changingMode.current) return
    setConfig((previous) => ({ ...previous, ...patch }))
    void enqueue(async () => {
      const latest = await api.loadConfig()
      return api.saveConfig({ config: { ...latest, ...patch } })
    }).catch((reason) => toast("偏好仅在本次会话生效 · " + errorMessage(reason), "danger"))
  }

  async function toggleDemo() {
    if (meta.demoLocked || switching) return
    const accepted = await confirm({
      title: meta.demoMode ? "返回本机模式？" : "切换到演示模式？",
      message: meta.demoMode
        ? "演示中的修改将被清除，随后读取本机配置并连接托管节点。"
        : "当前终端和隧道将关闭。演示数据只在内存中运行，外观偏好会保留。",
      confirmLabel: meta.demoMode ? "返回本机" : "进入演示",
    })
    if (!accepted) return
    changingMode.current = true
    setSwitching(true)
    try {
      await writes.current
      await switchMode(appearance(config))
    } catch (reason) {
      toast(errorMessage(reason), "danger")
    } finally {
      changingMode.current = false
      setSwitching(false)
    }
  }
  const [telemetryCache, setTelemetryCache] = useState<TelemetryCacheSnapshot>(session.telemetryCache)
  const nodeKey = JSON.stringify([nodeId, node?.host, node?.sshPort, node?.sshUser, node?.sshKeyPath])
  const cachedOverview = nodeId ? telemetryCache.nodes[nodeId]?.overview ?? undefined : undefined
  const overview = useResource(() => api.fetchOverview({ nodeId: node!.id }), [nodeKey], {
    enabled: !!node?.host,
    initialData: cachedOverview,
  })
  const [histories, setHistories] = useState<Map<string, Sample[]>>(() => {
    const initial = new Map<string, Sample[]>()
    for (const item of session.pool.nodes) {
      const cached = session.telemetryCache.nodes[item.id]
      if (!cached?.samples?.length) continue
      const key = JSON.stringify([item.id, item.host, item.sshPort, item.sshUser, item.sshKeyPath])
      initial.set(key, cached.samples.slice(-uiConfig.timing.chartSamples))
    }
    return initial
  })
  useEffect(() => {
    const data = overview.data
    if (!data || !nodeId || (data.nodeId && data.nodeId !== nodeId)) return
    // 跳过初始直接回显的旧缓存快照，避免在未发新请求时重复追加当前时间点。
    if (data === cachedOverview) return
    const time = Date.now()
    setHistories((previous) => {
      const past = previous.get(nodeKey) ?? []
      const base = sampleOverview(data, time, past.at(-1))
      if (meta.demoMode && past.length === 0) {
        const { stepSec, cpuOffsets, memOffsets, rxFactors, txFactors } = uiConfig.demoTelemetry
        const count = cpuOffsets.length
        const seeded: Sample[] = cpuOffsets.map((cpuDelta, i) => ({
          ...base,
          time: time - (count - 1 - i) * stepSec * 1000,
          cpu: base.cpu == null ? undefined : Math.max(1, Math.min(99, Number((base.cpu + cpuDelta).toFixed(1)))),
          mem: base.mem == null ? undefined : Math.max(1, Math.min(99, Number((base.mem + (memOffsets[i] ?? 0)).toFixed(1)))),
          rx: base.rx == null ? undefined : Math.max(0, Math.round(base.rx * (rxFactors[i] ?? 1))),
          tx: base.tx == null ? undefined : Math.max(0, Math.round(base.tx * (txFactors[i] ?? 1))),
        }))
        return new Map(previous).set(nodeKey, seeded.slice(-uiConfig.timing.chartSamples))
      }
      let sample = base
      if (meta.demoMode && past.length > 0) {
        const idx = past.length % uiConfig.demoTelemetry.cpuOffsets.length
        const cpuDelta = (uiConfig.demoTelemetry.cpuOffsets[idx] ?? 0) * 0.45
        const memDelta = (uiConfig.demoTelemetry.memOffsets[idx] ?? 0) * 0.35
        const rxFactor = 0.85 + ((uiConfig.demoTelemetry.rxFactors[idx] ?? 1) - 0.85) * 0.65
        const txFactor = 0.85 + ((uiConfig.demoTelemetry.txFactors[idx] ?? 1) - 0.85) * 0.65
        sample = {
          ...base,
          cpu: base.cpu == null ? undefined : Math.max(1, Math.min(99, Number((base.cpu + cpuDelta).toFixed(1)))),
          mem: base.mem == null ? undefined : Math.max(1, Math.min(99, Number((base.mem + memDelta).toFixed(1)))),
          rx: base.rx == null ? undefined : Math.max(0, Math.round(base.rx * rxFactor)),
          tx: base.tx == null ? undefined : Math.max(0, Math.round(base.tx * txFactor)),
        }
      }
      const history = [...past, sample].slice(-uiConfig.timing.chartSamples)
      return new Map(previous).set(nodeKey, history)
    })
    setTelemetryCache((prev) => {
      const existing = prev.nodes[nodeId]
      return {
        ...prev,
        updatedAtMs: time,
        nodes: {
          ...prev.nodes,
          [nodeId]: {
            nodeId,
            updatedAtMs: time,
            lastError: null,
            lastErrorAtMs: null,
            overview: data,
            sharing: data.sharingSummary ?? existing?.sharing ?? null,
            storageHealth: data.storageHealth ?? existing?.storageHealth ?? null,
            samples: existing?.samples ?? [],
          },
        },
      }
    })
  }, [overview.data])
  const reloadTelemetryCache = useCallback(async () => {
    const fresh = await api.loadTelemetryCache()
    setTelemetryCache(fresh)
    return fresh
  }, [])
  const clearTelemetryCache = useCallback(async (targetNodeId?: string | null) => {
    const fresh = await api.clearTelemetryCache({ nodeId: targetNodeId ?? null })
    setTelemetryCache(fresh)
    if (!targetNodeId) {
      setHistories(new Map())
    } else {
      setHistories((prev) => {
        const next = new Map(prev)
        for (const key of next.keys()) {
          if (key.startsWith(`[${JSON.stringify(targetNodeId)},`)) next.delete(key)
        }
        return next
      })
    }
    return fresh
  }, [])
  const applyOverviewScan = useCallback((rows: NodeOverviewScanResult[]) => {
    setTelemetryCache((prev) => {
      const nextNodes = { ...prev.nodes }
      for (const row of rows) {
        const existing = nextNodes[row.nodeId]
        nextNodes[row.nodeId] = {
          nodeId: row.nodeId,
          updatedAtMs: row.ok ? row.checkedAtMs : (existing?.updatedAtMs ?? row.checkedAtMs),
          lastError: row.ok ? null : row.error,
          lastErrorAtMs: row.ok ? null : row.checkedAtMs,
          overview: row.overview ?? existing?.overview ?? null,
          sharing: row.sharing ?? existing?.sharing ?? null,
          storageHealth: row.storageHealth ?? existing?.storageHealth ?? null,
          samples: existing?.samples ?? [],
        }
      }
      return { ...prev, updatedAtMs: Date.now(), nodes: nextNodes }
    })
  }, [])
  const refresh = useCallback(async () => {
    if (switching || refreshing) return
    setRefreshing(true)
    try {
      await Promise.all(Array.from(readers, (read) => read(true)))
    } finally {
      setRefreshing(false)
    }
  }, [switching, refreshing, readers])
  // 窗口隐藏至托盘或最小化时彻底暂停自动轮询；失焦超过 30 秒降频至 30 秒，减少后台 SSH 开销。
  useEffect(() => {
    let unlisten: (() => void) | undefined
    let active = true
    if (isDesktop && constants.windowVisibilityEvent) {
      void api
        .onWindowVisibility(constants.windowVisibilityEvent, (visible) => {
          if (active) setWindowVisible(visible)
        })
        .then((stop) => {
          if (active) unlisten = stop
          else stop()
        })
        .catch(() => undefined)
    }
    const onVisChange = () => setWindowVisible(document.visibilityState !== "hidden")
    document.addEventListener("visibilitychange", onVisChange)
    return () => {
      active = false
      document.removeEventListener("visibilitychange", onVisChange)
      unlisten?.()
    }
  }, [constants.windowVisibilityEvent])

  useEffect(() => {
    let graceTimer: number | undefined
    const onBlur = () => {
      window.clearTimeout(graceTimer)
      graceTimer = window.setTimeout(
        () => setUnfocusedThrottled(true),
        uiConfig.timing.unfocusedThrottleGraceMs,
      )
    }
    const onFocus = () => {
      window.clearTimeout(graceTimer)
      setUnfocusedThrottled(false)
    }
    window.addEventListener("blur", onBlur)
    window.addEventListener("focus", onFocus)
    return () => {
      window.clearTimeout(graceTimer)
      window.removeEventListener("blur", onBlur)
      window.removeEventListener("focus", onFocus)
    }
  }, [])

  const prevVisibleRef = useRef(windowVisible)
  useEffect(() => {
    const wasVisible = prevVisibleRef.current
    prevVisibleRef.current = windowVisible
    if (!wasVisible && windowVisible && !switching && config.pollIntervalSec > 0) {
      const frame = window.requestAnimationFrame(() => {
        readers.forEach((read) => void read(false))
      })
      return () => window.cancelAnimationFrame(frame)
    }
  }, [windowVisible, switching, config.pollIntervalSec, readers])

  useEffect(() => {
    if (switching || !config.pollIntervalSec || !windowVisible) return
    const effectiveSec = unfocusedThrottled
      ? Math.max(config.pollIntervalSec, uiConfig.timing.unfocusedPollSec)
      : config.pollIntervalSec
    const timer = window.setInterval(() => {
      readers.forEach((read) => void read(false))
    }, effectiveSec * 1000)
    return () => window.clearInterval(timer)
  }, [config.pollIntervalSec, readers, switching, windowVisible, unfocusedThrottled])
  useEffect(() => {
    function shortcut(event: KeyboardEvent) {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "r") {
        if (event.target instanceof Element && event.target.closest(".xterm")) return
        event.preventDefault()
        if (!event.repeat) void refresh()
      }
    }
    window.addEventListener("keydown", shortcut)
    return () => window.removeEventListener("keydown", shortcut)
  }, [refresh])

  function selectNode(id: string) {
    if (!nodes.some((candidate) => candidate.id === id)) return
    setNodeId(id)
    setAuditIntent(undefined)
    setShare(undefined)
    openEditor(undefined)
  }
  function navigate(next: Page, intent?: AuditIntent) {
    if (next === "audit") setAuditIntent(intent)
    else setAuditIntent(undefined)
    if (next !== "users") setUsersSearchPrefill("")
    if (next !== "exporter") setExportTarget(undefined)
    setPage(next)
  }
  function openAudit(intent?: AuditIntent, targetNodeId?: string) {
    if (targetNodeId && nodes.some((candidate) => candidate.id === targetNodeId)) {
      setNodeId(targetNodeId)
    }
    setAuditIntent(intent)
    setExportTarget(undefined)
    setPage("audit")
  }
  function openUsersWithSearch(search: string) {
    setUsersSearchPrefill(search)
    setAuditIntent(undefined)
    setExportTarget(undefined)
    setPage("users")
  }
  const clearAuditIntent = useCallback(() => setAuditIntent(undefined), [])
  const clearUsersSearchPrefill = useCallback(() => setUsersSearchPrefill(""), [])
  function openExporter(nodeId: string, tag: string, publicKey?: string) {
    setExportTarget({ nodeId, tag, publicKey })
    navigate("exporter")
  }
  function openShare(
    node: ManagedNode,
    inbound: ShareRequest["inbound"],
    user?: ShareRequest["user"],
    tab: ShareRequest["tab"] = "qr",
  ) {
    setShare({ node, inbound, user, tab })
  }
  return {
    meta,
    config,
    setConfig,
    constants,
    pool,
    saveConfig,
    reloadConfig,
    changePrimary,
    exportTarget,
    openExporter,
    nodes,
    node,
    page,
    navigate,
    openAudit,
    auditIntent,
    clearAuditIntent,
    usersSearchPrefill,
    openUsersWithSearch,
    clearUsersSearchPrefill,
    selectNode,
    updatePreferences,
    toggleDemo,
    switching,
    overview,
    samples: histories.get(nodeKey) ?? [],
    telemetryCache,
    reloadTelemetryCache,
    clearTelemetryCache,
    applyOverviewScan,
    refreshing,
    refresh,
    toast,
    notify: toast,
    confirm,
    openShare,
    openEditor,
    overlays: (
      <>
        {EditorModal && <EditorModal onClose={() => openEditor(undefined)} />}
        {share && <ShareModal request={share} constants={constants} onClose={() => setShare(undefined)} />}
        {confirmation && <GlassConfirmModal options={confirmation} onResult={answer} />}
        <GlassToastStack items={toasts} dismiss={dismiss} />
      </>
    ),
  }
}

const AppContext = createContext<Omit<ReturnType<typeof useSessionState>, "overlays"> | null>(null)
export function useApp() {
  const app = useContext(AppContext)
  if (!app) throw new Error("缺少 NodeDeck 应用上下文")
  return app
}

export function useAction() {
  const { toast } = useApp()
  const [busy, setBusy] = useState<string | null>(null)
  const locked = useRef(false)
  async function run(key: string, task: () => Promise<unknown>, success?: string) {
    if (locked.current) return
    locked.current = true
    setBusy(key)
    try {
      const result = await task()
      if (result && typeof result === "object" && "ok" in result && result.ok === false) throw result
      if (success) toast(success)
    } catch (reason) {
      toast(errorMessage(reason), "danger")
    } finally {
      locked.current = false
      setBusy(null)
    }
  }
  return { busy, run }
}

interface SessionProps {
  session: Session
  switchMode: (appearance: Preferences) => Promise<void>
  children: ReactNode
}
function ActiveSession({ session, switchMode, children }: SessionProps) {
  const { overlays, ...state } = useSessionState(session, switchMode)
  return (
    <AppContext.Provider value={state}>
      {children}
      {overlays}
      {state.switching && (
        <div className="switch-mask">
          <LoaderCircle className="spinner" />
          正在切换模式…
        </div>
      )}
    </AppContext.Provider>
  )
}

export function AppProvider({ children }: { children: ReactNode }) {
  const [session, setSession] = useState<Session>()
  const [error, setError] = useState("")
  const [attempt, setAttempt] = useState(0)
  const [readers] = useState(() => new Set<(manual: boolean) => Promise<void>>())
  const pendingPreferences = useRef<Preferences>(undefined)
  useEffect(() => {
    if (!isDesktop) return
    let mounted = true
    setError("")
    loadSession(pendingPreferences.current).then(
      (next) => {
        if (mounted) setSession(next)
      },
      (reason) => {
        if (mounted) setError(errorMessage(reason))
      },
    )
    return () => {
      mounted = false
    }
  }, [attempt])
  async function switchMode(preferences: Preferences) {
    await api.setDemoMode({ enabled: !session!.meta.demoMode })
    pendingPreferences.current = preferences
    // 后端已经换代；后续即使加载失败，也不能用旧节点执行操作。
    setSession(undefined)
    setAttempt((value) => value + 1)
  }
  if (!session)
    return (
      <div className="boot" data-tauri-drag-region="">
        <GlassCard className="stack">
          <img src="/app-icon.png" alt="" />
          <h1>NodeDeck</h1>
          {!isDesktop ? (
            <p className="row">
              <Monitor size={18} />
              请在 NodeDeck 桌面应用中连接本地服务
            </p>
          ) : error ? (
            <>
              <p role="alert">{error}</p>
              <GlassButton onClick={() => setAttempt((i) => i + 1)}>重试</GlassButton>
            </>
          ) : (
            <p className="row">
              <LoaderCircle size={17} className="spinner" />
              正在加载本机服务…
            </p>
          )}
        </GlassCard>
      </div>
    )
  return (
    <RefreshContext.Provider value={readers}>
      <ActiveSession session={session} switchMode={switchMode}>
        {children}
      </ActiveSession>
    </RefreshContext.Provider>
  )
}
