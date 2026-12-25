import { startTransition, useCallback, useEffect, useReducer, useSyncExternalStore } from "react"
import { uiConfig } from "../config/uiConfig"
import { api } from "../services/api"
import type {
  CachedNodeTelemetry, FleetPill, LocalLinkLatency, Overview, ProbeFrame, StorageHealth,
  TelemetryCacheSnapshot, TelemetryFrame, TelemetrySample, WindowId,
} from "../types/ipc"
import { errorMessage, metrics } from "../utils/format"
import { latestProbeSummary, probeSummaryExpiry } from "./viewCache"

const limits = uiConfig.monitoring
type Listener = () => void
type Kind = "telemetry" | "probe"
type FrameEntry<T> = { frame: T; receivedAt: number; syncedAt: number; requestEpoch: number }
interface NodeFrame {
  version: number
  telemetryTick: number
  cached?: CachedNodeTelemetry
  storageHealth?: StorageHealth | null
  localLinkLatency?: LocalLinkLatency
  pill?: FleetPill
  awaitingFirstSample?: number
  loading?: boolean
  failures: number
  retryAt: number
  telemetry: Partial<Record<WindowId, FrameEntry<TelemetryFrame>>>
  probe: Partial<Record<WindowId, FrameEntry<ProbeFrame>>>
  syncing?: string[]
}
const empty: NodeFrame = { version: 0, telemetryTick: 0, failures: 0, retryAt: 0, telemetry: {}, probe: {} }

function appendSample(previous: TelemetrySample[], data: Overview, time: number) {
  const { cpu, mem, disk } = metrics(data)
  const { network } = data
  const last = previous.at(-1)
  if (last && last.time > time) return previous
  const sample: TelemetrySample = {
    time, cpu, mem, disk, rx: network.rxBps, tx: network.txBps,
    iface: network.iface ?? data.iface, agentEpoch: network.agentEpoch ?? data.agentEpoch,
    monotonicSec: network.monotonicSec ?? data.monotonicSec,
    seq: (last?.seq ?? 0) + 1, source: "local",
    bucketStart: Math.floor(time / 1000 / limits.utcSlotSec) * limits.utcSlotSec,
  }
  if (last && last.iface === sample.iface && last.agentEpoch === sample.agentEpoch &&
      last.bucketStart === sample.bucketStart && last.source === sample.source) {
    const { slotPoints = [], ...point } = last
    const retry = Math.floor(last.time / limits.sampleBucketMs) === Math.floor(time / limits.sampleBucketMs)
    sample.slotPoints = retry ? slotPoints : [...slotPoints, point]
    sample.cpu ??= last.cpu
    sample.mem ??= last.mem
    sample.disk ??= last.disk
    sample.rx ??= last.rx
    sample.tx ??= last.tx
    return [...previous.slice(0, -1), sample]
  }
  return [...previous.slice(1 - limits.sampleCapacity), sample]
}

// A store belongs to exactly one live or Demo session. Every async write
// carries a generation ticket and a per-node, per-stream request number.
export class NodeFrameStore {
  private readonly entries = new Map<string, NodeFrame>()
  private readonly listeners = new Map<string, Set<Listener>>()
  private readonly histories = new Map<string, { sync: boolean; promise: Promise<void> }>()
  private readonly requests = new Map<string, number>()
  private readonly syncingPills = new Map<string, Promise<void>>()
  private readonly lru = new Set<string>()
  private serial = 0
  private active = ""
  private scanPending = false
  private readonly polling = new Map<string, boolean>()
  private snapshot: TelemetryCacheSnapshot
  private cacheGeneration: number
  private remoteGeneration: number
  private readonly cacheListeners = new Set<Listener>()

  constructor(cache: TelemetryCacheSnapshot) {
    this.snapshot = cache
    this.cacheGeneration = this.remoteGeneration = cache.generation ?? 0
    for (const [id, cached] of Object.entries(cache.nodes)) {
      this.entries.set(id, { ...empty, cached, storageHealth: cached.storageHealth })
    }
  }

  get = (id: string) => this.entries.get(id) ?? empty
  cache = () => this.snapshot
  subscribeCache = (fn: Listener) => {
    this.cacheListeners.add(fn)
    return () => { this.cacheListeners.delete(fn) }
  }
  subscribe(id: string, fn: Listener) {
    const set = this.listeners.get(id) ?? new Set()
    this.listeners.set(id, set)
    set.add(fn)
    return () => {
      set.delete(fn)
      if (!set.size) this.listeners.delete(id)
    }
  }
  private update(id: string, change: Partial<NodeFrame>) {
    const current = this.get(id)
    this.entries.set(id, { ...current, ...change, version: current.version + 1 })
    this.listeners.get(id)?.forEach((fn) => fn())
  }
  private publish(snapshot: TelemetryCacheSnapshot) {
    this.snapshot = snapshot
    this.cacheListeners.forEach((fn) => fn())
  }
  private ticket(id: string, channel: string) {
    const key = JSON.stringify([id, channel])
    const generation = this.cacheGeneration
    const epoch = ++this.serial
    this.requests.set(key, epoch)
    return { epoch, valid: () => generation === this.cacheGeneration && this.requests.get(key) === epoch }
  }
  focus(id: string) {
    this.active = id
    this.touch(id)
  }
  private touch(id: string) {
    this.lru.delete(id)
    this.lru.add(id)
    if (this.lru.size <= limits.frameCapacity) return
    const victim = [...this.lru].find((key) => key !== this.active)!
    this.lru.delete(victim)
    this.update(victim, { telemetry: {}, probe: {}, localLinkLatency: undefined })
  }

  private accept(id: string, data: Overview, time: number) {
    if ((data.nodeId && data.nodeId !== id) ||
        (data.generation != null && data.generation !== this.remoteGeneration)) return
    const current = this.get(id)
    const prev = current.cached
    if ((prev?.overview?.requestEpoch ?? 0) > (data.requestEpoch ?? Infinity) && current.telemetryTick) return
    // A light host poll supplies no member data. Keep the original sample's expiry.
    const keepMembers = data.light && !data.memberLive && prev?.memberSampledAtMs
    const cached: CachedNodeTelemetry = {
      ...prev, nodeId: id, updatedAtMs: time, lastError: null, lastErrorAtMs: null,
      overview: keepMembers ? { ...data, memberLive: prev.overview?.memberLive, auditSnapshot: prev.overview?.auditSnapshot } : data,
      sharing: keepMembers ? prev.sharing : data.sharingSummary,
      memberSampledAtMs: keepMembers ? prev.memberSampledAtMs : data.memberLive ? time : null,
      samples: appendSample(prev?.samples ?? [], data, time),
      storageHealth: data.storageHealth ?? current.storageHealth,
    }
    startTransition(() => {
      this.update(id, {
        cached, storageHealth: cached.storageHealth, loading: false, failures: 0, retryAt: 0,
        awaitingFirstSample: undefined, telemetryTick: current.telemetryTick + 1,
      })
      this.publish({ ...this.snapshot, updatedAtMs: time, nodes: { ...this.snapshot.nodes, [id]: cached } })
    })
  }
  invalidateMembers(id: string) {
    const prev = this.get(id).cached
    if (!prev?.memberSampledAtMs && !prev?.sharing) return
    const cached = { ...prev, memberSampledAtMs: null, sharing: null }
    this.update(id, { cached })
    this.publish({ ...this.snapshot, nodes: { ...this.snapshot.nodes, [id]: cached } })
  }
  private failed(id: string, message: string) {
    const current = this.get(id)
    const failures = current.failures + 1
    const delay = limits.retrySec[Math.min(failures, limits.retrySec.length) - 1]!
    const cached = { nodeId: id, updatedAtMs: 0, samples: [], ...current.cached,
      lastError: message, lastErrorAtMs: Date.now() }
    this.update(id, { cached, loading: false, failures, retryAt: Date.now() + delay * 1000 })
    this.publish({ ...this.snapshot, nodes: { ...this.snapshot.nodes, [id]: cached } })
  }

  async poll(id: string, light = false, force = false) {
    const pending = this.polling.get(id)
    if (!force && (this.scanPending || (pending != null && (light || !pending)))) return
    const token = this.ticket(id, "overview")
    this.polling.set(id, light)
    if (!this.get(id).cached?.overview) this.update(id, { loading: true })
    try {
      const data = await api.fetchOverview({ nodeId: id, light, force })
      if (token.valid()) this.accept(id, data, Date.now())
    } catch (reason) {
      if (token.valid()) this.failed(id, errorMessage(reason))
    } finally {
      if (token.valid()) {
        this.polling.delete(id)
        if (this.get(id).loading) this.update(id, { loading: false })
      }
    }
  }

  async scan(ids: string[]) {
    if (this.scanPending) return
    this.scanPending = true
    const tokens = new Map(ids.map((id) => [id, this.ticket(id, "overview")]))
    try {
      const rows = await api.scanAllNodesOverview()
      for (const row of rows) {
        if (!tokens.get(row.nodeId)?.valid()) continue
        if (row.ok && row.overview) this.accept(row.nodeId, row.overview, row.checkedAtMs)
        else this.failed(row.nodeId, row.error || "采集失败")
      }
    } finally {
      this.scanPending = false
      tokens.forEach((token, id) => {
        if (token.valid()) {
          this.polling.delete(id)
          this.update(id, { loading: false })
        }
      })
    }
  }

  async history(id: string, window: WindowId, kind: Kind, mode: "cacheOnly" | "sync" | "reproject", width: number) {
    const key = JSON.stringify([id, kind, window])
    const pending = this.histories.get(key)
    if (pending?.sync || (pending && mode !== "sync")) return pending.promise
    const generation = this.cacheGeneration
    const promise = (async () => {
      if (pending) await pending.promise
      if (generation === this.cacheGeneration) await this.readHistory(id, window, kind, mode, width)
    })()
    this.histories.set(key, { sync: mode === "sync", promise })
    try {
      await promise
    } finally {
      if (this.histories.get(key)?.promise === promise) this.histories.delete(key)
    }
  }

  private async readHistory(id: string, window: WindowId, kind: Kind, mode: "cacheOnly" | "sync" | "reproject", width: number) {
    const current = this.get(id)
    const channel = kind + window
    const entry = current[kind][window]
    if (current.awaitingFirstSample || current.syncing?.includes(channel)) return
    if (mode === "reproject" && !entry) return
    const token = this.ticket(id, channel)
    const query = { nodeId: id, window, mode, plotWidthPx: Math.max(48, Math.round(width)),
      frameId: mode === "reproject" ? entry?.frame.frameId : undefined, requestId: channel + "-" + token.epoch }
    if (mode === "sync") this.update(id, { syncing: [...(current.syncing ?? []), channel] })
    try {
      const frame = kind === "probe" ? await api.fetchProbeHistory({ query }) : await api.fetchStitchedHistory({ query })
      if (!token.valid() || frame.nodeId !== id || frame.window !== window || frame.requestId !== query.requestId) return
      if (entry && mode === "cacheOnly" && !frame.coveragePct && entry.frame.coveragePct) return
      const receivedAt = Date.now()
      const syncedAt = mode === "sync" ? receivedAt : entry?.syncedAt ?? 0
      this.touch(id)
      const next = { frame, receivedAt, syncedAt, requestEpoch: token.epoch }
      this.update(id, { [kind]: { ...this.get(id)[kind], [window]: next } })
    } catch {
      // Keep the last complete frame through transient remote or reproject failures.
    } finally {
      if (token.valid() && mode === "sync") {
        const syncing = this.get(id).syncing?.filter((key) => key !== channel)
        this.update(id, { syncing: syncing?.length ? syncing : undefined })
      }
    }
  }

  async links(ids: string[], stopped = () => false) {
    for (let index = 0; index < ids.length && !stopped(); index += limits.maxConcurrency) {
      await Promise.all(ids.slice(index, index + limits.maxConcurrency).map((id) => this.link(id, true)))
    }
  }

  async link(id: string, includeTcp?: boolean, forceRefresh = false) {
    const token = this.ticket(id, "link")
    try {
      const link = await api.getLocalLinkLatency({ nodeId: id, includeTcp, forceRefresh })
      if (token.valid() && link.nodeId === id) this.update(id, { localLinkLatency: link })
    } catch {
      if (token.valid()) this.update(id, { localLinkLatency: undefined })
    }
  }

  async fleet(ids: string[], mode: "sync" | "cacheOnly") {
    const unique = [...new Set(ids)].filter((id) => !this.get(id).awaitingFirstSample)
    const pending = unique.map((id) => this.syncingPills.get(id))
    const targets = unique.filter((id) => !this.syncingPills.has(id))
    if (targets.length) {
      const request = this.readPills(targets, mode)
      if (mode === "sync") {
        for (const id of targets) this.syncingPills.set(id, request)
        try { await request } finally {
          for (const id of targets) if (this.syncingPills.get(id) === request) this.syncingPills.delete(id)
        }
      } else await request
    }
    await Promise.all(pending)
  }

  private async readPills(targets: string[], mode: "sync" | "cacheOnly") {
    const tickets = new Map(targets.map((id) => [id, this.ticket(id, "pill")]))
    try {
      const pills = await api.fetchFleetProbeSummary({ nodeIds: targets, mode })
      for (const pill of pills) {
        if (tickets.get(pill.nodeId)?.valid()) this.update(pill.nodeId, { pill })
      }
    } catch { /* Preserve the last good summary. */ }
  }

  async reload(bootstrap = false) {
    const token = this.ticket("", "disk")
    const fresh = await api.loadTelemetryCache()
    if (token.valid() && (fresh.generation === this.remoteGeneration || bootstrap)) {
      this.remoteGeneration = fresh.generation
      const nodes = { ...this.snapshot.nodes }
      for (const [id, cached] of Object.entries(fresh.nodes)) {
        const old = this.get(id)
        if (!old.awaitingFirstSample && (!old.cached || cached.updatedAtMs >= old.cached.updatedAtMs)) {
          nodes[id] = cached
          this.update(id, { cached, storageHealth: cached.storageHealth ?? old.storageHealth })
        }
      }
      this.publish({ ...this.snapshot, generation: fresh.generation, nodes, cacheBytes: fresh.cacheBytes })
    }
    return fresh
  }

  invalidate(id: string, health?: StorageHealth | null) {
    this.cacheGeneration++
    this.syncingPills.clear()
    this.histories.clear()
    this.polling.clear()
    for (const key of this.entries.keys()) {
      if (this.get(key).syncing || this.get(key).loading) this.update(key, { syncing: undefined, loading: false })
    }
    const current = this.get(id)
    const storageHealth = health ?? current.storageHealth
    const overview = current.cached?.overview
    const cached = current.cached && {
      ...current.cached, probeSummary: undefined, storageHealth,
      overview: overview && { ...overview, storageHealth: storageHealth ?? overview.storageHealth },
    }
    this.update(id, { cached, telemetry: {}, probe: {}, pill: undefined, storageHealth })
    if (cached) this.publish({ ...this.snapshot, nodes: { ...this.snapshot.nodes, [id]: cached } })
  }

  forgetBinding(id: string) {
    this.invalidate(id)
    this.entries.delete(id)
    this.lru.delete(id)
    const nodes = { ...this.snapshot.nodes }
    delete nodes[id]
    this.publish({ ...this.snapshot, nodes })
    this.listeners.get(id)?.forEach((listener) => listener())
  }

  async clear(target: string | null, ids: string[]) {
    const result = await api.clearTelemetryCache({ nodeId: target })
    if (result.generation < this.remoteGeneration) return result
    this.remoteGeneration = result.generation
    this.cacheGeneration++
    this.syncingPills.clear()
    this.histories.clear()
    this.polling.clear()
    for (const id of new Set([...this.entries.keys(), ...ids])) {
      const old = this.get(id)
      if (target && id !== target) {
        this.update(id, { syncing: undefined, loading: false })
        continue
      }
      this.lru.delete(id)
      this.entries.delete(id)
      this.update(id, { storageHealth: old.storageHealth, awaitingFirstSample: Date.now() })
    }
    this.publish(result)
    return result
  }
}

export function useProbeSummary(frame: NodeFrame, id: string, binding: string | undefined, revision: string) {
  const [, redraw] = useReducer((n: number) => n + 1, 0)
  const now = Date.now()
  const latest = latestProbeSummary(frame.pill, frame.cached?.probeSummary, id, binding, revision, now)
  const slack = limits.utcSlotSec * 1000
  const result = latest && probeSummaryExpiry(latest, 2 * limits.probeSyncMs + slack, slack, now)
  const next = result?.next
  useEffect(() => {
    if (next == null || !Number.isFinite(next)) return
    const timer = window.setTimeout(redraw, Math.max(0, next - Date.now()))
    return () => window.clearTimeout(timer)
  }, [next])
  return result?.pill
}

export function useNodeFrame(store: NodeFrameStore, id = "") {
  return useSyncExternalStore(
    useCallback((fn: Listener) => store.subscribe(id, fn), [store, id]),
    () => store.get(id),
  )
}

export function useTelemetryCache(store: NodeFrameStore) {
  return useSyncExternalStore(store.subscribeCache, store.cache)
}
