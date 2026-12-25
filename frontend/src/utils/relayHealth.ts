import type { RelayStatus } from "../types/ipc"

export function relayTone(status?: RelayStatus) {
  switch (status) {
    case undefined: return "neutral"
    case "ok": case "listening": return "good"
    case "exitMismatch": case "routeMismatch": case "dnsMismatch":
    case "serviceDown": case "listenerMissing": return "danger"
    default: return "warn"
  }
}

export function relayAlert(landing: RelayStatus | undefined, fronts: (RelayStatus | undefined)[]) {
  if ([landing, ...fronts].some(s => s === "exitMismatch" || s === "routeMismatch" || s === "dnsMismatch"))
    return "stop"
  if (landing === "serviceDown" || landing === "listenerMissing") return "down"
  if (fronts.length > 1 && fronts.every(s => s === "probeFailed" || s === "domainFailed")) return "shared"
  return undefined
}
