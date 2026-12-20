import type { CSSProperties } from "react"
import { uiConfig } from "../../config/uiConfig"
import { formatRtt, formatTime } from "../../utils/format"
import type { ProbeHeatSlot } from "../../types/ipc"
import { heatLevel, recentHeatSlots } from "../../utils/fleetPresentation"
import "./Matrices.css"

export function GlassSegmentedBar({ value, label, tone = "good" }: {
  value?: number | null; label: string; tone?: "good" | "warn" | "danger"
}) {
  const count = uiConfig.fleet.slots
  const known = value != null && Number.isFinite(value)
  const clamped = known ? Math.max(0, Math.min(100, value)) : 0
  const filled = Math.ceil(clamped / 100 * count)
  return <div className="glass-segmented-bar" role="progressbar" aria-label={label}
    aria-valuemin={0} aria-valuemax={100} aria-valuenow={known ? clamped : undefined}
    aria-valuetext={known ? value.toFixed(1) + "%" : uiConfig.fleet.labels.noData}
    style={{ "--matrix-count": count } as CSSProperties}>
    {Array.from({ length: count }, (_, index) =>
      <i key={index} data-heat={index < filled ? tone === "warn" ? "orange" : tone : "empty"} />)}
  </div>
}

export function GlassProbeHeatStrip({ label, rttMs, lossPct, slots = [] }: {
  label: string; rttMs?: number | null; lossPct?: number | null; slots?: ProbeHeatSlot[]
}) {
  const config = uiConfig.fleet
  const padded = recentHeatSlots(slots, config.slots)
  return <div className="glass-probe-heat">
    <span className="heat-carrier">{label}</span>
    <div className="heat-metric">
      <span>{formatRtt(rttMs)}</span>
      <div className="heat-slots" role="img" aria-label={label + " · " + config.labels.latency}
        style={{ "--matrix-count": config.slots } as CSSProperties}>
        {padded.map((slot, index) => <i key={slot?.t ?? index} data-heat={heatLevel(slot?.rttMs, config.rttThresholdsMs)}
          title={slot ? formatTime(slot.t) + " · " + formatRtt(slot.rttMs) : config.labels.noData} />)}
      </div>
    </div>
    <div className="heat-metric">
      <span>{lossPct == null ? "—" : Number(lossPct.toFixed(1)) + "%"}</span>
      <div className="heat-slots" role="img" aria-label={label + " · " + config.labels.loss}
        style={{ "--matrix-count": config.slots } as CSSProperties}>
        {padded.map((slot, index) => <i key={slot?.t ?? index} data-heat={heatLevel(slot?.lossPct, config.lossThresholdsPct)}
          title={slot ? formatTime(slot.t) + " · " + (slot.lossPct == null ? "—" : slot.lossPct.toFixed(1) + "%") : config.labels.noData} />)}
      </div>
    </div>
  </div>
}
