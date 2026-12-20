import type { JsonValue, ManagedNode, NatExits, Overview } from "../types/ipc"
import { billedTrafficBytes, trafficQuotaBytes } from "./traffic"
import { formatBytes } from "./format"
const record = (value: JsonValue | undefined): Record<string, JsonValue> => value && typeof value === "object" && !Array.isArray(value) ? value : {}
const numeric = (value: JsonValue | undefined) => typeof value === "number" ? value : undefined

export function totalTraffic(data: Overview, node: ManagedNode, exits?: NatExits) {
  const month = record(data.network.monthlyBilled)
  const rx = numeric(month.rxBytes)
  const tx = numeric(month.txBytes)
  const hasMonth = rx != null && tx != null && rx >= 0 && tx >= 0
  const mode = node.trafficBillingMode || data.trafficBillingMode || ""
  const monthly = exits?.usedBytes ?? (hasMonth ? billedTrafficBytes(rx, tx, mode) : undefined)
  const unit = node.assetDetails?.quotaUnit
  const quota = exits?.totalBytes || trafficQuotaBytes(node.monthlyQuotaGb, unit)
  const formatTraffic = unit === "GB"
    ? (bytes: number) => `${Number((bytes / 1e9).toFixed(2)).toLocaleString("zh-CN")} GB`
    : formatBytes
  if (monthly == null) {
    const counters = billedTrafficBytes(data.network.rxBytes, data.network.txBytes, mode)
    return { title: "网卡累计", percent: undefined, caption: formatTraffic(counters) + " · 无月统计", monthlyRx: undefined, monthlyTx: undefined }
  }
  return {
    title: exits?.usedBytes != null ? "本月流量" : "本月网卡流量",
    percent: quota ? (monthly / quota) * 100 : undefined,
    caption: formatTraffic(monthly) + (quota ? " / " + formatTraffic(quota) : " · 未设配额"),
    monthlyRx: rx,
    monthlyTx: tx,
  }
}
