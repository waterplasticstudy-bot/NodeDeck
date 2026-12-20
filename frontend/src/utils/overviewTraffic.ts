import type { ManagedNode, NatExits, Overview } from "../types/ipc"
import { uiConfig } from "../config/uiConfig"
import { summarizeOverviewTraffic } from "./traffic"
import { formatBytes } from "./format"

export function totalTraffic(data: Overview, node: ManagedNode, exits?: NatExits) {
  const monthlyBilled =
    data.network.monthlyBilled && typeof data.network.monthlyBilled === "object" && !Array.isArray(data.network.monthlyBilled)
      ? (data.network.monthlyBilled as Record<string, unknown>)
      : null
  return summarizeOverviewTraffic(
    {
      rxBytes: data.network.rxBytes,
      txBytes: data.network.txBytes,
      monthlyBilled,
      trafficBillingMode: data.trafficBillingMode,
    },
    node,
    uiConfig.fleet.labels,
    formatBytes,
    exits,
  )
}
