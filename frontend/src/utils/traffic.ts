export function billedTrafficBytes(rxBytes: number, txBytes: number, mode: string) {
  if (mode === "max_direction") return Math.max(rxBytes, txBytes)
  if (mode === "unidirectional") return txBytes
  return rxBytes + txBytes
}

export function trafficQuotaBytes(quotaGB: number, unit?: string) {
  return quotaGB * (unit === "GB" ? 1000 ** 3 : 1024 ** 3)
}
