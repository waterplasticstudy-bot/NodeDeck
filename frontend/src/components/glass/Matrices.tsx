import type { CSSProperties } from "react"
import { uiConfig } from "../../config/uiConfig"
import { clampPct, formatRtt, formatTime } from "../../utils/format"
import type { FleetPill, ProbeHeatSlot } from "../../types/ipc"
import { heatLevel, recentHeatSlots } from "../../utils/fleetPresentation"
import "./Matrices.css"

export function GlassThinBar({ value, label, tone = "good" }: {
  value?: number | null; label: string; tone?: "good" | "warn" | "danger" | "neutral"
}) {
  const known = value != null && Number.isFinite(value)
  const percent = known ? clampPct(value) : 0
  return <div className="glass-progress glass-thin-bar" role="progressbar" aria-label={label}
    data-tone={known ? tone : "neutral"} aria-valuemin={0} aria-valuemax={100}
    aria-valuenow={known ? percent : undefined}
    aria-valuetext={known ? value.toFixed(1) + "%" : uiConfig.fleet.labels.noData}>
    <span style={{ width: percent + "%" }} />
  </div>
}

function formatLoss(value?: number | null) {
  return value == null ? uiConfig.fleet.labels.missing : value.toFixed(1) + "%"
}

export function GlassCarrierMetricCard({ metric, carriers }: {
  metric: "latency" | "loss"; carriers?: FleetPill["carriers"]
}) {
  const config = uiConfig.fleet
  const latency = metric === "latency"
  const thresholds = latency ? config.rttThresholdsMs : config.lossThresholdsPct
  const format = latency ? formatRtt : formatLoss
  const label = config.labels[metric]
  return <span className="glass-carrier-card" data-metric={metric}
    style={{ "--matrix-count": config.slots } as CSSProperties}>
    <span className="carrier-card-heading"><strong>{label}</strong><span>{config.labels.triCarrier}</span></span>
    {uiConfig.probeUi.carriers.map(({ value: carrier }) => {
      const name = config.carriersShort[carrier]
      const sample = carriers?.[carrier]
      const stale = sample?.stale && sample.lastAtMs != null
      const slots = recentHeatSlots(stale ? [] : sample?.heatSlots ?? [], config.slots)
      return <span className="carrier-card-row" key={carrier} data-carrier={carrier}>
        <span className="carrier-card-reading">
          <i aria-hidden="true" />{name}<b>{stale ? config.labels.staleProbe : format(latency ? sample?.rttAvg : sample?.lossPct)}</b>
        </span>
        <span className="heat-slots" role="img" aria-label={name + " · " + label}>
          {slots.map((slot, index) => {
            const value = latency ? slot?.rttMs : slot?.lossPct
            return <i key={index} data-heat={heatLevel(value, thresholds)}
              title={slot ? formatTime(slot.t) + " · " + format(value) : config.labels.noData} />
          })}
        </span>
      </span>
    })}
  </span>
}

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

export function GlassProbeHeatStrip({ label, rttMs, lossPct, slots = [], stale }: {
  label: string; rttMs?: number | null; lossPct?: number | null; slots?: ProbeHeatSlot[]; stale?: boolean
}) {
  const config = uiConfig.fleet
  const padded = recentHeatSlots(stale ? [] : slots, config.slots)
  return <div className="glass-probe-heat">
    <span className="heat-carrier">{label}</span>
    <div className="heat-metric">
      <span>{stale ? config.labels.staleProbe : formatRtt(rttMs)}</span>
      <div className="heat-slots" role="img" aria-label={label + " · " + config.labels.latency}
        style={{ "--matrix-count": config.slots } as CSSProperties}>
        {padded.map((slot, index) => <i key={slot?.t ?? index} data-heat={heatLevel(slot?.rttMs, config.rttThresholdsMs)}
          title={slot ? formatTime(slot.t) + " · " + formatRtt(slot.rttMs) : config.labels.noData} />)}
      </div>
    </div>
    <div className="heat-metric">
      <span>{stale || lossPct == null ? "—" : Number(lossPct.toFixed(1)) + "%"}</span>
      <div className="heat-slots" role="img" aria-label={label + " · " + config.labels.loss}
        style={{ "--matrix-count": config.slots } as CSSProperties}>
        {padded.map((slot, index) => <i key={slot?.t ?? index} data-heat={heatLevel(slot?.lossPct, config.lossThresholdsPct)}
          title={slot ? formatTime(slot.t) + " · " + (slot.lossPct == null ? "—" : slot.lossPct.toFixed(1) + "%") : config.labels.noData} />)}
      </div>
    </div>
  </div>
}
