import { ArrowLeftRight } from "lucide-react"
import { uiConfig } from "../config/uiConfig"
import type { LocalLinkLatency, Overview, StorageHealth, TelemetrySample } from "../types/ipc"
import { formatBytes, formatRate, formatRtt, formatTime } from "../utils/format"
import { GlassPill, GlassSparkline } from "./glass"
import { latestFleetRates } from "../utils/fleetPresentation"

const guardLabels = {
  v3_healthy: "v3 守护 · 历史正常",
  v3_zombie: "v3 守护 · 写入异常",
  v2_only: "v2 历史 · 可升级 v3",
  none: "未开历史",
}

export function storageSummary(health?: StorageHealth | null) {
  const guard = health?.guard ?? (health?.ledgerActive ? "v2_only" : "none")
  const label = health ? guardLabels[guard] : "等待检测"
  return { guard, label }
}

export function StorageBadge({ health, manage }: { health?: StorageHealth | null; manage: () => void }) {
  const { guard, label } = storageSummary(health)
  const detail = health ? [
    "v3 曲线 " + formatBytes(health.v3MetricsBytes),
    "v3 探针 " + formatBytes(health.v3ProbeBytes),
    "保留 " + health.retentionDays + " 天",
    health.lastWriteAgeSec == null ? "" : "最近写入 " + health.lastWriteAgeSec + " 秒前",
  ].filter(Boolean).join(" · ") : ""
  return (
    <button className="fleet-storage row-hit-top" type="button" onClick={manage}
      aria-label={label + "，管理存储"} title={detail + " · 管理存储"}>
      <GlassPill dot tone={guard === "v3_healthy" ? "good" : guard === "v3_zombie" ? "warn" : "neutral"}>
        {label}
      </GlassPill>
    </button>
  )
}

export function LinkPill({ link, name }: { link?: LocalLinkLatency; name: string }) {
  if (!link || (link.sshRttMs == null && link.tcpHandshakeMs == null)) return null
  const info = [
    "本机 ⇄ " + name,
    link.sshRttMs != null && "SSH 往返 " + formatRtt(link.sshRttMs) + uiConfig.probeUi.sampleCount(link.sshSamples),
    link.tcpHandshakeMs != null && "TCP 握手 " + formatRtt(link.tcpHandshakeMs) + uiConfig.probeUi.sampleCount(link.tcpSamples),
    link.measuredAtSec && "采样于 " + formatTime(link.measuredAtSec * 1000),
    "本机到节点的接入延迟，三网曲线显示节点出向回程。",
  ].filter(Boolean).join("\n")
  return (
    <GlassPill className="local-link" title={info} tabIndex={0}>
      <ArrowLeftRight size={12} /> 本机 ⇄ 节点
      {link.sshRttMs != null && <b data-warn={link.sshRttMs > uiConfig.monitoring.linkWarningMs}>{formatRtt(link.sshRttMs)}</b>}
      {link.tcpHandshakeMs != null && <small>TCP {formatRtt(link.tcpHandshakeMs)}</small>}
    </GlassPill>
  )
}

export function fleetRateSummary(samples: TelemetrySample[], overview?: Overview | null) {
  const recent = samples.slice(-uiConfig.timing.sparklinePoints)
    .flatMap((sample) => [...(sample.slotPoints ?? []), sample])
    .slice(-uiConfig.timing.sparklinePoints)
  const rates = latestFleetRates(recent, overview, uiConfig.fleet.maxRateGapMs)
  const peak = (key: "rx" | "tx") => {
    const values = recent.flatMap((sample) => sample[key] == null ? [] : [sample[key]])
    return values.length ? formatRate(Math.max(...values)) : "—"
  }
  const span = recent.length ? formatTime(recent[0]!.time) + " – " + formatTime(recent.at(-1)!.time) : "等待采集"
  const hint = span + " · 峰值 ↓ " + peak("rx") + " / ↑ " + peak("tx")
  return { recent, rates, hint }
}

export function FleetLive({ samples, overview, paused, sparkline }: {
  samples: TelemetrySample[]; overview?: Overview | null; paused: boolean; sparkline: boolean
}) {
  const { recent, rates, hint } = fleetRateSummary(samples, overview)
  const points = recent.filter((s) => s.rx != null || s.tx != null).map((s) => (s.rx ?? 0) + (s.tx ?? 0))
  return (
    <div className="fleet-live row-hit-top" tabIndex={0} aria-label={hint}>
      <div className="fleet-rates">
        <span>↓ {formatRate(rates.rx, true)}</span>
        <span>↑ {formatRate(rates.tx, true)}</span>
      </div>
      {sparkline && <GlassSparkline fleet points={points} width={104} height={22} idle={paused || !points.length} label={hint} />}
      <span role="tooltip" className="fleet-peak">{hint}</span>
    </div>
  )
}
