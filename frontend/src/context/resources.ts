import {
  createContext,
  useCallback,
  useContext,
  useLayoutEffect,
  useRef,
  useState,
  type DependencyList,
} from "react"
import { errorMessage } from "../utils/format"

type Refresh = (manual: boolean) => Promise<void>
export const RefreshContext = createContext<Set<Refresh> | null>(null)

interface ResourceOptions<T> {
  enabled?: boolean
  paused?: boolean
  minIntervalMs?: number
  localOnly?: boolean
  initialData?: T
}

// 组件持有自己的数据。全局时钟只通知当前挂载的读取器，慢请求不会被定时器重入。
export function useResource<T>(fetcher: () => Promise<T>, deps: DependencyList, options: ResourceOptions<T> = {}) {
  const readers = useContext(RefreshContext)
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
  }, [])
  const reload = useCallback(() => read(true), [read])

  useLayoutEffect(() => {
    setData(current.current.options.initialData)
    setError("")
    setLoading(false)
    if (!enabled) return
    active.current = true
    if (!options.localOnly) readers?.add(read)
    // 跳过 StrictMode 探测挂载，避免两次采样污染速率计算。
    const version = ++generation.current
    queueMicrotask(() => {
      if (version === generation.current) void reload()
    })
    return () => {
      active.current = false
      generation.current++
      inFlight.current = false
      readers?.delete(read)
    }
  }, [readers, enabled, options.localOnly, read, reload, ...deps])
  return { data, setData, error, loading, reload }
}
