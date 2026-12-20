export function billedTrafficBytes(rxBytes: number, txBytes: number, mode: string) {
  if (mode === "max_direction") return Math.max(rxBytes, txBytes)
  if (mode === "unidirectional") return txBytes
  return rxBytes + txBytes
}

export function trafficQuotaBytes(quotaGB: number, unit?: string) {
  return quotaGB * (unit === "GB" ? 1000 ** 3 : 1024 ** 3)
}

export interface TrafficCycleLabels {
  unlimitedQuota: string
  cycleSourceV3: string
  cycleSourceVnstat: string
  cycleSince: (date: string) => string
}

export interface OverviewTrafficInput {
  rxBytes: number
  txBytes: number
  monthlyBilled?: Record<string, unknown> | null
  trafficBillingMode?: string
}

export interface OverviewTrafficNode {
  monthlyQuotaGb: number
  trafficBillingMode: string
  assetDetails?: { quotaUnit?: "GB" | string } | null
}

export function summarizeOverviewTraffic(
  network: OverviewTrafficInput,
  node: OverviewTrafficNode,
  labels: TrafficCycleLabels,
  formatBinaryBytes: (bytes: number) => string,
  exits?: { usedBytes?: number; totalBytes?: number },
) {
  const month = network.monthlyBilled && typeof network.monthlyBilled === "object" && !Array.isArray(network.monthlyBilled)
    ? network.monthlyBilled
    : {}
  const rx = typeof month.rxBytes === "number" ? month.rxBytes : undefined
  const tx = typeof month.txBytes === "number" ? month.txBytes : undefined
  const hasMonth = rx != null && tx != null && rx >= 0 && tx >= 0
  const source = typeof month.source === "string" ? month.source : ""
  const cycleStart = typeof month.cycleStart === "string" ? month.cycleStart : ""
  const mode = node.trafficBillingMode || network.trafficBillingMode || ""
  const monthly = exits?.usedBytes ?? (hasMonth ? billedTrafficBytes(rx, tx, mode) : undefined)
  const unit = node.assetDetails?.quotaUnit
  const quota = exits?.totalBytes || trafficQuotaBytes(node.monthlyQuotaGb, unit)
  const formatTraffic = unit === "GB"
    ? (bytes: number) => `${Number((bytes / 1e9).toFixed(2)).toLocaleString("zh-CN")} GB`
    : formatBinaryBytes
  const sourceLabel = source === "v3_cycle"
    ? labels.cycleSourceV3
    : source === "vnstat"
      ? labels.cycleSourceVnstat
      : ""
  const detailHint = [
    cycleStart ? labels.cycleSince(cycleStart) : "",
    sourceLabel,
  ].filter(Boolean).join(" · ") || undefined

  if (monthly == null) {
    const counters = billedTrafficBytes(network.rxBytes, network.txBytes, mode)
    return {
      title: "网卡累计",
      percent: undefined,
      displayPercent: undefined,
      unlimited: false,
      caption: formatTraffic(counters) + " · 无月统计",
      monthlyRx: undefined,
      monthlyTx: undefined,
      source: undefined,
      detailHint: undefined,
    }
  }
  const unlimited = quota <= 0
  return {
    title: exits?.usedBytes != null ? "本月流量" : source === "v3_cycle" ? "本账期流量" : "本月网卡流量",
    percent: unlimited ? undefined : (monthly / quota) * 100,
    displayPercent: unlimited ? labels.unlimitedQuota : undefined,
    unlimited,
    caption: formatTraffic(monthly) + (unlimited ? " / " + labels.unlimitedQuota : " / " + formatTraffic(quota)),
    monthlyRx: rx,
    monthlyTx: tx,
    source: source || undefined,
    detailHint,
  }
}
