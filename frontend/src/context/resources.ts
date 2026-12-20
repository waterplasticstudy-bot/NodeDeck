import {
  createContext,
  useCallback,
  useContext,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type DependencyList,
} from "react"
import { errorMessage } from "../utils/format"
import { isFreshAt, ViewCache } from "./viewCache"

type Refresh = (manual: boolean) => Promise<void>
export const RefreshContext = createContext<Set<Refresh> | null>(null)
export const ViewCacheContext = createContext<ViewCache | null>(null)

interface ResourceOptions<T> {
  enabled?: boolean
  paused?: boolean
  minIntervalMs?: number
  localOnly?: boolean
  initialData?: T
  cacheKey?: string
  staleMs?: number
}

// 组件持有自己的数据。全局时钟只通知当前挂载的读取器，慢请求不会被定时器重入。
export function useResource<T>(fetcher: () => Promise<T>, deps: DependencyList, options: ResourceOptions<T> = {}) {
  const readers = useContext(RefreshContext)
  const cache = useContext(ViewCacheContext)
  const key = options.cacheKey ?? ""
  const snapshot = useSyncExternalStore(
    useCallback((listener) => key && cache ? cache.subscribe(key, listener) : () => {}, [cache, key]),
    () => cache?.get<T>(key),
  )
  const cacheGeneration = key && cache ? cache.clearGeneration() : 0
  const lastGeneration = useRef(cacheGeneration)
  const [data, setData] = useState<T | undefined>(options.initialData)
  const [error, setError] = useState("")
  const [loading, setLoading] = useState(false)
  const current = useRef({ fetcher, options })
  current.current = { fetcher, options }
  const generation = useRef(0)
  const active = useRef(false)
  const inFlight = useRef(false)
  const lastStarted = useRef(0)
  const enabled = options.enabled ?? true

  const read = useCallback(async (manual: boolean) => {
    const { options, fetcher } = current.current
    if (!active.current || options.enabled === false) return
    if (key && cache) {
      if (!manual && (options.paused || isFreshAt(cache.get<T>(key).updatedAt, options.staleMs ?? 0))) return
      await cache.refresh(key, async () => {
        try { return await fetcher() } catch (reason) { throw new Error(errorMessage(reason)) }
      }, manual)
      return
    }
    if (
      !manual &&
      (inFlight.current || options.paused || Date.now() - lastStarted.current < (options.minIntervalMs ?? 0))
    )
      return
    const ticket = ++generation.current
    inFlight.current = true
    lastStarted.current = Date.now()
    setLoading(true)
    try {
      const next = await fetcher()
      if (ticket === generation.current) {
        setData(next)
        setError("")
      }
    } catch (reason) {
      if (ticket === generation.current) setError(errorMessage(reason))
    } finally {
      if (ticket === generation.current) {
        inFlight.current = false
        setLoading(false)
      }
    }
  }, [cache, key])
  const reload = useCallback(() => read(true), [read])

  useLayoutEffect(() => {
    if (!key) setData(current.current.options.initialData)
    setError("")
    setLoading(false)
    if (!enabled) return
    active.current = true
    // Voluntary refreshes include SWR readers, but the automatic clock skips local-only views.
    const onRefresh: Refresh = options.localOnly
      ? async (manual) => { if (manual) await read(true) }
      : read
    if (key || !options.localOnly) readers?.add(onRefresh)
    // 跳过 StrictMode 探测挂载，避免两次采样污染速率计算。
    const version = ++generation.current
    queueMicrotask(() => {
      if (version === generation.current) void read(false)
    })
    return () => {
      active.current = false
      generation.current++
      inFlight.current = false
      readers?.delete(onRefresh)
    }
  }, [readers, enabled, options.localOnly, read, key, ...deps])
  useLayoutEffect(() => {
    if (cacheGeneration === lastGeneration.current) return
    lastGeneration.current = cacheGeneration
    if (key && cache && enabled && active.current) void read(false)
  }, [cacheGeneration, cache, key, enabled, read])
  const updateData: typeof setData = useCallback((next) => {
    if (key && cache) {
      const value = typeof next === "function"
        ? (next as (value: T | undefined) => T | undefined)(cache.get<T>(key).data) : next
      cache.set(key, value)
    } else setData(next)
  }, [cache, key])
  return key && cache
    ? { data: snapshot?.data ?? options.initialData, setData: updateData, error: snapshot?.error ?? "", loading: snapshot?.loading ?? false, reload }
    : { data, setData: updateData, error, loading, reload }
}
