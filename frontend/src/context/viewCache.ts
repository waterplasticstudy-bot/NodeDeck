import type { FleetPill } from "../types/ipc"

export interface ViewSnapshot<T> {
  data?: T
  error: string
  loading: boolean
  updatedAt: number
}

const empty: ViewSnapshot<never> = { error: "", loading: false, updatedAt: 0 }

export function isFreshAt(updatedAt: number, maxAgeMs: number, now = Date.now()) {
  return updatedAt > 0 && updatedAt <= now && now - updatedAt < maxAgeMs
}

/** A host poll does not refresh its independent 15-minute probe summary. */
export function latestProbeSummary(
  live: FleetPill | undefined, cached: FleetPill | null | undefined,
  nodeId: string, bindingId: string | undefined, revision: string, now = Date.now(),
) {
  const valid = (p?: FleetPill | null): p is FleetPill => Boolean(p && p.nodeId === nodeId &&
    p.caps.nodeId === nodeId && p.caps.bindingId === p.bindingId && (!bindingId || p.bindingId === bindingId) &&
    p.caps.desiredRevision === revision && p.asOfMs > 0 && p.asOfMs <= now)
  if (!valid(live)) return valid(cached) ? cached : undefined
  return valid(cached) && cached.asOfMs > live.asOfMs ? cached : live
}

export function probeSummaryExpiry(pill: FleetPill, maxAge: number, slack: number, now: number) {
  const expires = pill.asOfMs + maxAge
  const stale = pill.stale || pill.caps.status !== "ready" || Boolean(pill.error) || !isFreshAt(pill.asOfMs, maxAge, now)
  let next = stale ? Infinity : expires
  let maxLossPct: number | null = null
  let worstCarrier: FleetPill["worstCarrier"] = null
  const carriers = { ...pill.carriers }
  for (const id of ["ct", "cu", "cm"] as const) {
    const row = carriers[id]
    const step = pill.caps.effectiveIntervalMs[id]
    const last = row.lastAtMs
    const until = last && step ? last + 2 * step + slack + 1 : expires
    if (stale || row.stale || !last || last > now + slack || now >= until) {
      carriers[id] = { ...row, stale: true }
      continue
    }
    next = Math.min(next, until)
    if (row.lossPct != null && (maxLossPct == null || row.lossPct > maxLossPct)) {
      maxLossPct = row.lossPct
      worstCarrier = id
    }
  }
  return { next, pill: { ...pill, stale, carriers, maxLossPct, worstCarrier,
    tcpRetransPct: stale ? null : pill.tcpRetransPct, tcpRetransPeakPct: stale ? null : pill.tcpRetransPeakPct } }
}

/** Session-local SWR state. Clearing invalidates every in-flight response. */
export class ViewCache {
  private entries = new Map<string, ViewSnapshot<unknown>>()
  private listeners = new Map<string, Set<() => void>>()
  private pending = new Map<string, Promise<void>>()
  private tickets = new Map<string, number>()
  private serial = 0
  private generation = 0

  get<T>(key: string): ViewSnapshot<T> {
    return (this.entries.get(key) ?? empty) as ViewSnapshot<T>
  }

  subscribe(key: string, listener: () => void) {
    const listeners = this.listeners.get(key) ?? new Set()
    listeners.add(listener)
    this.listeners.set(key, listeners)
    return () => {
      listeners.delete(listener)
      if (!listeners.size) this.listeners.delete(key)
    }
  }

  clearGeneration() {
    return this.generation
  }

  invalidatePrefix(prefix: string) {
    const affected: string[] = []
    for (const key of this.entries.keys()) {
      if (key.startsWith(prefix)) affected.push(key)
    }
    for (const key of this.pending.keys()) {
      if (key.startsWith(prefix) && !affected.includes(key)) affected.push(key)
    }
    for (const key of affected) {
      this.entries.delete(key)
      this.pending.delete(key)
      this.tickets.set(key, ++this.serial)
      this.listeners.get(key)?.forEach((listener) => listener())
    }
  }

  set<T>(key: string, data: T | undefined) {
    this.tickets.set(key, ++this.serial)
    this.publish(key, { data, error: "", loading: false, updatedAt: Date.now() })
  }

  private publish(key: string, entry: ViewSnapshot<unknown>) {
    this.entries.set(key, entry)
    this.listeners.get(key)?.forEach((listener) => listener())
  }

  async refresh<T>(key: string, fetcher: () => Promise<T>, force = false) {
    if (!force && this.pending.has(key)) return this.pending.get(key)
    const generation = this.generation
    const ticket = ++this.serial
    this.tickets.set(key, ticket)
    const valid = () => generation === this.generation && this.tickets.get(key) === ticket
    this.publish(key, { ...this.get<T>(key), loading: true, error: "" })
    const request = Promise.resolve().then(fetcher).then((data) => {
      if (valid()) this.publish(key, { data, error: "", loading: false, updatedAt: Date.now() })
    }, (error: unknown) => {
      if (valid()) this.publish(key, {
        ...this.get<T>(key), loading: false,
        error: error instanceof Error ? error.message : String(error),
      })
    }).finally(() => {
      if (this.pending.get(key) === request) this.pending.delete(key)
    })
    this.pending.set(key, request)
    return request
  }

  clear() {
    this.generation++
    this.entries.clear()
    this.pending.clear()
    this.tickets.clear()
    this.listeners.forEach((listeners) => listeners.forEach((listener) => listener()))
  }
}
