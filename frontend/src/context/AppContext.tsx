import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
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
  MonitoringConfig,
  NodePool,
  SaveTargetsInput,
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
import { errorMessage } from "../utils/format"
import { orderFleetNodes } from "../utils/fleetPresentation"
import { RefreshContext, ViewCacheContext } from "./resources"
import { ViewCache } from "./viewCache"
import { NodeFrameStore, useNodeFrame } from "./nodeFrameStore"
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
type Preferences = Pick<
  AppConfig,
  | "uiTheme"
  | "uiAccent"
  | "uiCompact"
  | "pollIntervalSec"
  | "uiMemberView"
  | "uiFleetView"
  | "uiFleetOrder"
  | "uiFleetCardScale"
  | "uiFleetCardSpans"
>
interface Session {
  meta: AppMeta
  constants: DomainConstants
  config: AppConfig
  pool: NodePool
  telemetryCache: TelemetryCacheSnapshot
}

async function loadSession(preferences?: Preferences): Promise<Session> {
  const [meta, constants, saved] = await Promise.all([
    api.getAppMeta(),
    api.domainGetConstants(),
    api.loadConfig(),
  ])
  const pool = await api.domainNormalizePool({ config: saved })
  const config = { ...saved, ...preferences }
  if (!uiConfig.timing.pollIntervalOptionsSec.includes(config.pollIntervalSec)) {
    config.pollIntervalSec =
      uiConfig.timing.pollIntervalOptionsSec.find((sec) => sec === constants.defaultConfig.pollIntervalSec) ?? 0
  }
  return { meta, constants, config, pool, telemetryCache: { generation: 0, version: 2, updatedAtMs: 0, cacheBytes: 0, nodes: {} } }
}

function appearance(config: AppConfig): Preferences {
  const {
    uiTheme, uiAccent, uiCompact, pollIntervalSec, uiMemberView, uiFleetView,
    uiFleetOrder, uiFleetCardScale, uiFleetCardSpans,
  } = config
  return {
    uiTheme, uiAccent, uiCompact, pollIntervalSec, uiMemberView, uiFleetView,
    uiFleetOrder, uiFleetCardScale, uiFleetCardSpans,
  }
}

function useSessionState(session: Session, switchMode: (preferences: Preferences) => Promise<void>) {
  const { meta, constants } = session
  const [pool, setPool] = useState(session.pool)
  const [config, setConfig] = useState(session.config)
  const nodes = useMemo(
    () => orderFleetNodes(pool.nodes, config.uiFleetOrder),
    [pool.nodes, config.uiFleetOrder],
  )
  const orderedPool: NodePool = useMemo(() => ({ ...pool, nodes }), [pool, nodes])
  const [exportTarget, setExportTarget] = useState<{ nodeId: string; tag: string; publicKey?: string }>()
  const changingMode = useRef(false)
  const [page, setPage] = useState<Page>("overview")
  const [nodeId, setNodeId] = useState(() => {
    const initial = orderFleetNodes(session.pool.nodes, session.config.uiFleetOrder)
    return initial.find((item) => item.host)?.id ?? initial[0]?.id
  })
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
  const enqueue = useCallback(<T,>(operation: () => Promise<T>) => {
    if (changingMode.current) return Promise.reject<T>(new Error("正在切换运行模式"))
    const result = writes.current.then(operation)
    writes.current = result.then(
      () => undefined,
      () => undefined,
    )
    return result
  }, [])

  const commitSnapshot = useCallback(async (saved: AppConfig) => {
    const nextPool = await api.domainNormalizePool({ config: saved })
    const nextOrdered = orderFleetNodes(nextPool.nodes, saved.uiFleetOrder)
    setPool(nextPool)
    setConfig((previous) => ({ ...saved, ...appearance(previous) }))
    setNodeId((previous) =>
      nextOrdered.some((item) => item.id === previous && item.host)
        ? previous
        : (nextOrdered.find((item) => item.host)?.id ?? nextOrdered[0]?.id),
    )
    return saved
  }, [])

  const saveMemberConfig = (operation: () => Promise<AppConfig>) =>
    enqueue(async () => commitSnapshot(await operation()))

  const saveProbeTargets = (request: SaveTargetsInput) =>
    enqueue(async () => {
      const result = await api.saveProbeTargets({ request })
      setConfig((previous) => ({ ...previous, probePolicy: result.snapshot.policy }))
      return result
    })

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
      const saved = await api.saveConfig({ config: { ...latest, ...patch } })
      setConfig((previous) => {
        const next = { ...previous }
        // A slower save must not undo a newer selection in this session.
        for (const key of Object.keys(patch) as (keyof Preferences)[]) {
          if (previous[key] === patch[key]) Object.assign(next, { [key]: saved[key] })
        }
        return next
      })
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
  const [frameStore] = useState(() => new NodeFrameStore(session.telemetryCache))
  const [viewCache] = useState(() => new ViewCache())
  useEffect(() => { void frameStore.reload(true).catch(() => undefined) }, [frameStore])
  const bindingKeys = new Map(pool.nodes.map((item) => [item.id,
    JSON.stringify([item.host, item.sshPort, item.sshUser, item.sshKeyPath])]))
  const previousBindings = useRef(bindingKeys)
  const bindingsKey = JSON.stringify([...bindingKeys])
  useEffect(() => {
    const changed = [...previousBindings.current].filter(([id, key]) => bindingKeys.get(id) !== key)
    if (changed.length) {
      viewCache.clear()
      changed.forEach(([id]) => frameStore.forgetBinding(id))
    }
    previousBindings.current = bindingKeys
  }, [bindingsKey, frameStore, viewCache])
  const [overviewMode, setOverviewMode] = useState<"detail" | "fleet" | "probe" | "mesh">("detail")
  const monitoring = config.monitoring ?? constants.defaultConfig.monitoring
  const fleet = page === "overview" && overviewMode === "fleet"
  const limits = uiConfig.monitoring
  const activeSec = config.pollIntervalSec ? monitoring.activeIntervalSec || config.pollIntervalSec : 0
  const activeInterval = activeSec && unfocusedThrottled ? Math.max(activeSec, uiConfig.timing.unfocusedPollSec) : activeSec
  const idleInterval = Math.min(limits.maxIdleSec, Math.max(limits.minIdleSec,
    monitoring.idleIntervalSec || limits.defaultIdleSec, unfocusedThrottled ? uiConfig.timing.unfocusedPollSec : 0))
  const automatic = !switching && windowVisible && activeInterval > 0
  const eligible = pool.nodes.filter((item) => item.host && (fleet || item.id === nodeId ||
    !monitoring.backgroundNodeIds.length || monitoring.backgroundNodeIds.includes(item.id)))
  const maxNodes = Math.max(1, Math.min(limits.frameCapacity, monitoring.maxMonitoredNodes || limits.defaultNodeLimit))
  const idleIds = eligible.filter((item) => item.id !== nodeId).map((item) => item.id)
  const monitoredIds = fleet ? idleIds : monitoring.backgroundEnabled ? idleIds.slice(0, maxNodes - (node?.host ? 1 : 0)) : []
  const idleKey = JSON.stringify(monitoredIds)
  const nodeKey = JSON.stringify([nodeId, node?.host, node?.sshPort, node?.sshUser, node?.sshKeyPath])
  const setMonitoring = useCallback((patch: Partial<MonitoringConfig>) =>
    enqueue(async () => {
      const latest = await api.loadConfig()
      return commitSnapshot(await api.setMonitoringConfig({ monitoring: { ...latest.monitoring, ...patch } }))
    }), [enqueue, commitSnapshot])
  const reloadTelemetryCache = useCallback(() => frameStore.reload(), [frameStore])
  const [cleared, setCleared] = useState<{ target: string | null; at: number }>()
  const clearTelemetryCache = useCallback(async (target: string | null = null) => {
    const result = await frameStore.clear(target, nodes.map((item) => item.id))
    viewCache.clear()
    setCleared({ target, at: Date.now() })
    return result
  }, [frameStore, nodes, viewCache])

  const subscription = useRef(0)
  useEffect(() => {
    const generation = ++subscription.current
    const target = page === "overview" ? overviewMode : "other"
    void api.setTelemetrySubscription({ nodeId: nodeId ?? null, page: target, generation }).catch(() => undefined)
  }, [page, overviewMode, nodeId])

  const activeOverviewMode = useRef(overviewMode)
  activeOverviewMode.current = overviewMode
  // Active polling is independent of idle work. Manual refresh bypasses C1.
  useLayoutEffect(() => {
    if (!node?.host || !nodeId || switching || !windowVisible) return
    frameStore.focus(nodeId)
    const read = (force: boolean) => frameStore.poll(nodeId, false, force)
    const manual = async (force: boolean) => {
      if (force) await Promise.all([read(true), frameStore.link(nodeId, activeOverviewMode.current === "probe" ? true : undefined, true)])
    }
    readers.add(manual)
    const first = window.setTimeout(() => void read(false), limits.switchDebounceMs)
    const interval = activeInterval ? window.setInterval(() => void read(false), activeInterval * 1000) : undefined
    return () => {
      readers.delete(manual)
      window.clearTimeout(first)
      window.clearInterval(interval)
    }
  }, [nodeKey, frameStore, readers, switching, windowVisible, activeInterval])

  const pollBatch = useCallback(async (pending: string[], cancelled: () => boolean) => {
    async function worker() {
      while (!cancelled() && pending.length) {
        const id = pending.shift()!
        await frameStore.poll(id, id !== nodeId)
      }
    }
    await Promise.all(Array.from({ length: Math.min(pending.length, limits.maxConcurrency) }, worker))
  }, [frameStore, nodeId])

  useEffect(() => {
    if (!automatic || !monitoredIds.length) return
    let stopped = false
    let timer: number
    async function round() {
      const pending = monitoredIds.filter((id) => {
        const row = frameStore.get(id)
        const due = row.failures ? row.retryAt : (row.cached?.updatedAtMs ?? 0) + idleInterval * 1000
        return Date.now() >= due
      })
      await pollBatch(pending, () => stopped)
      if (!stopped) {
        const next = Math.min(...monitoredIds.map((id) => {
          const row = frameStore.get(id)
          return row.failures ? row.retryAt : (row.cached?.updatedAtMs ?? 0) + idleInterval * 1000
        }))
        timer = window.setTimeout(round, Math.max(uiConfig.timing.clockMs, next - Date.now()))
      }
    }
    timer = window.setTimeout(round, limits.switchDebounceMs)
    return () => { stopped = true; window.clearTimeout(timer) }
  }, [automatic, idleInterval, idleKey, frameStore, pollBatch])

  useEffect(() => {
    if (!automatic || !cleared) return
    let stopped = false
    const timer = window.setTimeout(() => {
      const ids = [...(node?.host ? [node.id] : []), ...monitoredIds]
      const pending = ids.filter((id) => (!cleared.target || cleared.target === id) &&
        frameStore.get(id).awaitingFirstSample)
      void pollBatch(pending, () => stopped)
    }, Math.max(0, cleared.at + limits.refillMs - Date.now()))
    return () => { stopped = true; window.clearTimeout(timer) }
  }, [cleared, nodeKey, idleKey, automatic, frameStore, pollBatch])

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
  const clearExportTarget = useCallback(() => setExportTarget(undefined), [])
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
    viewCache,
    meta,
    config,
    saveMemberConfig,
    saveProbeTargets,
    constants,
    pool: orderedPool,
    saveConfig,
    reloadConfig,
    changePrimary,
    exportTarget,
    clearExportTarget,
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
    frameStore,
    overviewMode,
    setOverviewMode,
    monitoring,
    setMonitoring,
    monitoredIds,
    activeInterval,
    idleInterval,
    automatic,
    windowVisible,
    reloadTelemetryCache,
    clearTelemetryCache,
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

export function useOverview() {
  const { frameStore, node } = useApp()
  const frame = useNodeFrame(frameStore, node?.id)
  return {
    data: frame.cached?.overview ?? undefined,
    error: frame.cached?.lastError ?? "",
    loading: frame.loading ?? false,
    reload: async () => { if (node?.host) await frameStore.poll(node.id, false, true) },
  }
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
    <ViewCacheContext.Provider value={state.viewCache}><AppContext.Provider value={state}>
      {children}
      {overlays}
      {state.switching && (
        <div className="switch-mask">
          <LoaderCircle className="spinner" />
          正在切换模式…
        </div>
      )}
    </AppContext.Provider></ViewCacheContext.Provider>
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
