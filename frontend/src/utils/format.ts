import { uiConfig } from "../config/uiConfig"
import type { Overview, SingboxInbound } from "../types/ipc"

export const clampPct = (value: number) => Math.max(0, Math.min(100, value || 0))
// 远端老版本只返回 shortId，普通 VLESS TLS 与同机 Reality 不能共用推断结果。
export const usesReality = (inbound: SingboxInbound) =>
  inbound.type === "vless" && (inbound.reality ?? Boolean(inbound.shortId))
const units = ["B", "KB", "MB", "GB", "TB", "PB"]
export function formatBytes(bytes?: number | null) {
  if (bytes == null || !Number.isFinite(bytes)) return "—"
  const index = Math.min(units.length - 1, Math.floor(Math.log2(Math.max(bytes, 1)) / 10))
  const value = bytes / 1024 ** index
  return Number(value.toFixed(index === 0 || value >= 100 ? 0 : value >= 10 ? 1 : 2)) + " " + units[index]
}
export const formatRate = (bytes?: number | null) => (bytes == null ? "—" : formatBytes(bytes) + "/s")
export const formatRtt = (ms?: number | null) => (ms == null || ms < 0 ? "—" : Math.round(ms) + " ms")
export function rttTone(ms?: number | null) {
  if (ms == null || ms < 0) return "neutral"
  if (ms < uiConfig.thresholds.rttGoodMs) return "good"
  return ms < uiConfig.thresholds.rttWarnMs ? "warn" : "danger"
}
const clock = new Intl.DateTimeFormat("zh-CN", {
  hourCycle: "h23",
  hour: "2-digit",
  minute: "2-digit",
  second: "2-digit",
})
const shortDateClock = new Intl.DateTimeFormat("zh-CN", {
  month: "2-digit",
  day: "2-digit",
  hourCycle: "h23",
  hour: "2-digit",
  minute: "2-digit",
})
export const formatTime = (timestampMs: number) => clock.format(timestampMs)
export const formatDateTime = (timestampMs: number) => shortDateClock.format(timestampMs)
export function formatRelativeAge(timestampMs?: number | null) {
  if (!timestampMs || !Number.isFinite(timestampMs)) return "未检测"
  const sec = Math.max(0, Math.round((Date.now() - timestampMs) / 1000))
  if (sec < 10) return "刚刚"
  if (sec < 60) return `${sec} 秒前`
  const min = Math.floor(sec / 60)
  if (min < 60) return `${min} 分钟前`
  const hr = Math.floor(min / 60)
  if (hr < 24) return `${hr} 小时前`
  return `${Math.floor(hr / 24)} 天前`
}
export function formatUptime(seconds?: number | null) {
  if (seconds == null) return "—"
  const minutes = Math.floor(seconds / 60)
  const hours = Math.floor(minutes / 60)
  if (hours >= 24) return Math.floor(hours / 24) + " 天 " + (hours % 24) + " 小时"
  return hours + " 小时 " + (minutes % 60) + " 分"
}
export function errorMessage(error: unknown): string {
  if (error instanceof Error) return error.message
  if (typeof error === "string" && error) return error
  if (error && typeof error === "object") {
    if ("error" in error && typeof error.error === "string" && error.error) return error.error
    if ("message" in error && typeof error.message === "string" && error.message) return error.message
  }
  return "操作未完成，请稍后重试"
}

export function metrics(data: Overview) {
  const { system, memory, network } = data
  const memTotal = memory?.total ?? (system ? system.memTotalMB * 1024 ** 2 : undefined)
  const memUsed = memory?.used ?? (system ? system.memUsedMB * 1024 ** 2 : undefined)
  return {
    cpu: data.cpu?.percent ?? data.cpuPercent ?? system?.cpuPct,
    mem: memory?.percent ?? (memTotal && memUsed != null ? (memUsed / memTotal) * 100 : undefined),
    memTotal,
    memUsed,
    disk: data.disk?.percent ?? system?.diskPct,
    rx: network.rxBps,
    tx: network.txBps,
    rxBytes: network.rxBytes,
    txBytes: network.txBytes,
  }
}
export type Sample = {
  time: number
  cpu?: number
  mem?: number
  disk?: number
  rx?: number
  tx?: number
  rxBytes?: number
  txBytes?: number
  memTotal?: number
  memUsed?: number
}

export function sampleOverview(data: Overview, time: number, previous?: Sample): Sample {
  const sample: Sample = { ...metrics(data), time }
  // 跨长断档不推算失真平均速率；若后端已返回瞬时速率则直接使用。
  if (!previous || previous.time >= time) return sample
  const seconds = (time - previous.time) / 1000
  if (seconds > uiConfig.timing.maxRateDeltaSec) return sample
  if (sample.rx == null && sample.rxBytes != null && previous.rxBytes != null && sample.rxBytes >= previous.rxBytes)
    sample.rx = (sample.rxBytes - previous.rxBytes) / seconds
  if (sample.tx == null && sample.txBytes != null && previous.txBytes != null && sample.txBytes >= previous.txBytes)
    sample.tx = (sample.txBytes - previous.txBytes) / seconds
  return sample
}
