import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties } from "react"
import {
  CheckCircle2,
  LoaderCircle,
  Minimize2,
  Play,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
  Sparkles,
  XCircle,
} from "lucide-react"
import {
  GlassButton,
  GlassDrawer,
  GlassModal,
  GlassNoticeBanner,
  GlassPill,
  GlassProgressBar,
  GlassSegmented,
  type Tone,
} from "./glass"
import { uiConfig } from "../config/uiConfig"
import { useApp } from "../context/AppContext"
import { api, isDesktop } from "../services/api"
import type {
  Carrier,
  DeployJob,
  DeployPlan,
  ManagedNode,
  ProbeCadenceMode,
  ProbeProto,
  ProbeTarget,
  TargetSnapshot,
  TrialResult,
} from "../types/ipc"
import { errorMessage, formatBytes } from "../utils/format"
import {
  comparisonDraft, demoPresetRegions, draftTarget, hasProbeOverride, isProbeNode, matchPresetFromDraft,
  plannedProbeSchedule, presetDraft, probeSavePolicy, snapshotToDraft, type DraftMap, type ProbeScope,
} from "../utils/probePresentation"

const CARRIERS = uiConfig.probeUi.carriers.map(({ value, label }) => ({
  id: value, short: value.toUpperCase(), label, colorVar: "--chart-" + value,
}))

function validateHostDraft(host: string): string | null {
  const h = host.trim()
  if (!h) return "请输入公网 IP 或域名"
  if (/[\s/\\[\]%@?#;|&$`'"*]/.test(h)) return "包含非法字符（禁止 URL、CIDR 与命令字符）"
  return null
}

function recommendationMeta(rec: string): { label: string; tone: Tone } {
  switch (rec) {
    case "candidateBetter":
      return { label: "候选更优", tone: "good" }
    case "keepCurrent":
      return { label: "建议保留当前", tone: "warn" }
    case "insufficient":
      return { label: "基线样本不足", tone: "neutral" }
    default:
      return { label: "差异不显著", tone: "neutral" }
  }
}

export function GlassProbeTargetDrawer({
  open,
  node,
  onClose,
  onSaved,
  onOpenDeploy,
}: {
  open: boolean
  node: ManagedNode
  onClose: () => void
  onSaved: () => void
  onOpenDeploy: () => void
}) {
  const { toast, nodes, constants, meta, saveProbeTargets } = useApp()
  const regions = useMemo(() => meta.demoMode
    ? demoPresetRegions(uiConfig.probePresetRegions) : uiConfig.probePresetRegions, [meta.demoMode])
  const [snapshot, setSnapshot] = useState<TargetSnapshot>()
  const [loading, setLoading] = useState(false)
  const [loadErr, setLoadErr] = useState("")
  const [draft, setCurrentDraft] = useState<DraftMap>({
    ct: { enabled: false, host: "", proto: "tcping", port: "443", timeoutMs: 1000 },
    cu: { enabled: false, host: "", proto: "tcping", port: "443", timeoutMs: 1000 },
    cm: { enabled: false, host: "", proto: "tcping", port: "443", timeoutMs: 1000 },
  })
  const [cadence, setCadence] = useState<ProbeCadenceMode>("budget20m")
  const [globalDual, setDualProtocol] = useState(false)
  const [globalComparison, setComparison] = useState<DraftMap>()
  const [scope, setScope] = useState<ProbeScope>("global")
  const [followGlobal, setFollowGlobal] = useState(false)
  const [replaceOverrides, setReplaceOverrides] = useState(false)
  const [egressInterface, setEgressInterface] = useState("")
  const dualProtocol = scope === "global" ? globalDual : Boolean(snapshot?.policy.dualProtocol)
  const comparison = useMemo(() => {
    if (!snapshot || !globalComparison) return undefined
    if (scope === "node") return comparisonDraft(snapshot, regions, draft)
    const rows = structuredClone(globalComparison)
    for (const { id } of CARRIERS) {
      rows[id].enabled = draft[id].enabled
      rows[id].proto = draft[id].proto === "icmp" ? "tcping" : "icmp"
    }
    return rows
  }, [scope, snapshot, globalComparison, regions, draft])
  const drafts = useRef<Partial<Record<ProbeScope, { draft: DraftMap; preferredProto: ProbeProto; followGlobal: boolean }>>>({})
  const applyIds = scope === "node" ? [node.id] : nodes
    .filter((item) => item.host && snapshot && isProbeNode(snapshot.policy, item.id))
    .map((item) => item.id)
  const overrideCount = snapshot ? applyIds.filter((id) => hasProbeOverride(snapshot.policy, id)).length : 0
  const [preferredProto, setPreferredProto] = useState<ProbeProto>("icmp")
  const matched = matchPresetFromDraft(draft, regions)
  const presetRegion = matched === "custom" ? "custom" : matched.regionId
  const presetProto = matched === "custom" ? preferredProto : matched.proto
  const [trialLoading, setTrialLoading] = useState(false)
  const [trialReqId, setTrialReqId] = useState<string | null>(null)
  const [trialResult, setTrialResult] = useState<TrialResult>()
  const [fleetTrials, setFleetTrials] = useState<TrialResult[]>([])
  // Results belong to one target set. Switching scope or editing a target invalidates both trials.
  useEffect(() => {
    setTrialResult(undefined)
    setFleetTrials([])
  }, [open, node.id, draft, globalComparison, scope, dualProtocol, egressInterface])
  const [saving, setSaving] = useState(false)
  const drawerSession = useRef(0)
  useLayoutEffect(() => {
    if (!open) return
    setSaving(false)
    setTrialLoading(false)
    setTrialReqId(null)
    return () => { drawerSession.current++ }
  }, [open, node.id])

  function setDraft(change: React.SetStateAction<DraftMap>) {
    setCurrentDraft(change)
    setFollowGlobal(false)
  }

  function changeScope(next: ProbeScope) {
    if (!snapshot || next === scope) return
    drafts.current[scope] = { draft, preferredProto, followGlobal }
    const saved = drafts.current[next]
    const restored = saved ?? snapshotToDraft(snapshot, regions, next)
    setScope(next)
    setCurrentDraft(restored.draft)
    setPreferredProto(restored.preferredProto)
    setFollowGlobal(saved?.followGlobal ?? false)
  }

  function inheritTargets() {
    if (!snapshot) return
    const inherited = snapshotToDraft(snapshot, regions, "global")
    setCurrentDraft(inherited.draft)
    setPreferredProto(inherited.preferredProto)
    setFollowGlobal(true)
  }

  const restoreSnapshot = useCallback((snap: TargetSnapshot) => {
    drafts.current = {}
    setFollowGlobal(false)
    const restored = snapshotToDraft(snap, regions)
    setSnapshot(snap)
    setReplaceOverrides(false)
    setCurrentDraft(restored.draft)
    setPreferredProto(restored.preferredProto)
    setScope(restored.scoped ? "node" : "global")
    setEgressInterface(snap.policy.egressInterfaces?.[node.id] ?? "")
    setCadence(snap.policy.cadenceMode ?? "budget20m")
    setDualProtocol(snap.policy.dualProtocol ?? false)
    setComparison(comparisonDraft(snap, regions, snapshotToDraft(snap, regions, "global").draft))
  }, [regions, node.id])

  useEffect(() => {
    if (!open) return
    let cancelled = false
    setLoading(true)
    setSnapshot(undefined)
    setLoadErr("")
    api
      .getProbeTargets({ nodeId: node.id, refresh: true })
      .then((snap) => {
        if (cancelled) return
        restoreSnapshot(snap)
      })
      .catch((err) => {
        if (!cancelled) setLoadErr(errorMessage(err))
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [open, node.id, restoreSnapshot])

  const validationErrors = useMemo(() => {
    const errs: Partial<Record<Carrier, string>> = {}
    for (const c of CARRIERS) {
      const r = draft[c.id]
      if (!r.enabled) continue
      const hErr = validateHostDraft(r.host)
      if (hErr) {
        errs[c.id] = hErr
        continue
      }
      if (r.proto === "tcping") {
        const p = Number(r.port)
        if (!Number.isInteger(p) || p < 1 || p > 65535) {
          errs[c.id] = "TCPing 端口必须为 1–65535 整数"
        }
      }
      if (dualProtocol && comparison) {
        const other = comparison[c.id]
        const otherError = validateHostDraft(other.host)
        if (otherError) errs[c.id] = otherError
        if (other.proto === r.proto) errs[c.id] = uiConfig.probeUi.dualProtocolConflict
        if (other.proto === "tcping" && (!Number.isInteger(Number(other.port)) || Number(other.port) < 1 || Number(other.port) > 65535)) {
          errs[c.id] = uiConfig.probeUi.dualPortInvalid
        }
      }
    }
    return errs
  }, [draft, dualProtocol, comparison])

  const currentCadence = scope === "node" && snapshot ? snapshot.policy.cadenceMode : cadence
  const schedule = plannedProbeSchedule([draft, ...(dualProtocol && comparison ? [comparison] : [])], currentCadence, uiConfig)
  const estBytes = schedule.bytes
  const editingDisabled = !snapshot || loading || saving || trialLoading
  const hasValidationErr = Object.keys(validationErrors).length > 0
  const needsUpgrade = snapshot != null && snapshot.caps.status !== "ready"

  function applySelectedPreset(regionId: string, proto: ProbeProto) {
    setPreferredProto(proto)
    const region = regions.find((item) => item.id === regionId)
    if (region) {
      setDraft(presetDraft(region, proto))
      if (scope === "global") setComparison(presetDraft(region, proto === "icmp" ? "tcping" : "icmp"))
    } else if (presetRegion !== "custom") {
      setDraft({
        ct: { ...draft.ct, host: "" },
        cu: { ...draft.cu, host: "" },
        cm: { ...draft.cm, host: "" },
      })
    } else {
      setDraft({
        ct: { ...draft.ct, proto },
        cu: { ...draft.cu, proto },
        cm: { ...draft.cm, proto },
      })
    }
  }

  /** 若用户从 itdog 等工具粘贴了 `IP:端口` 或 `域名:端口`，自动拆分到右侧端口框并切为 TCPing。 */
  function handleHostChange(carrier: Carrier, raw: string) {
    const trimmed = raw.trim()
    const hp = /^([a-zA-Z0-9.-]+):(\d{1,5})$/.exec(trimmed)
    if (hp) {
      const portNum = Number(hp[2])
      if (portNum >= 1 && portNum <= 65535) {
        setDraft((prev) => ({
          ...prev,
          [carrier]: { ...prev[carrier], host: hp[1]!, port: String(portNum), proto: "tcping" },
        }))
        return
      }
    }
    setDraft((prev) => ({
      ...prev,
      [carrier]: { ...prev[carrier], host: raw },
    }))
  }

  function buildCandidates(): Record<Carrier, ProbeTarget | null> {
    const mk = (c: Carrier): ProbeTarget | null => {
      const r = draft[c]
      if (!r.enabled || !r.host.trim()) return null
      return draftTarget(r)
    }
    return { ct: mk("ct"), cu: mk("cu"), cm: mk("cm") }
  }

  async function handleRunTrial(fleet = false) {
    if (!snapshot || hasValidationErr) return
    const reqId = `trial-${Date.now()}`
    const session = drawerSession.current
    setTrialReqId(reqId)
    setTrialLoading(true)
    setTrialResult(undefined)
    setFleetTrials([])
    try {
      const request = {
        request: {
          nodeId: node.id,
          bindingId: snapshot.caps.bindingId,
          expectedRevision: snapshot.policy.revision,
          clientRequestId: reqId,
          candidates: buildCandidates(),
        },
      }
      if (fleet) {
        const results = await api.runProbeTrialFleet(request)
        if (session === drawerSession.current) setFleetTrials(results)
      } else {
        const res = await api.runProbeNow(request)
        if (session === drawerSession.current) setTrialResult(res)
      }
    } catch (err) {
      if (session === drawerSession.current) toast(errorMessage(err), "danger")
    } finally {
      if (session === drawerSession.current) {
        setTrialLoading(false)
        setTrialReqId(null)
      }
    }
  }

  async function handleClose() {
    if (saving) return
    if (trialReqId) {
      void api.cancelProbeTrial({ clientRequestId: trialReqId }).catch(() => undefined)
    }
    onClose()
  }

  async function handleSave() {
    if (!snapshot || editingDisabled || hasValidationErr || !applyIds.length) return
    const session = drawerSession.current
    setSaving(true)
    try {
      const nextPolicy = probeSavePolicy(snapshot, scope, draft, regions, cadence, followGlobal, applyIds,
        comparison ? { enabled: dualProtocol, draft: comparison } : undefined, replaceOverrides)
      nextPolicy.egressInterfaces = { ...nextPolicy.egressInterfaces }
      if (egressInterface) nextPolicy.egressInterfaces[node.id] = egressInterface
      else delete nextPolicy.egressInterfaces[node.id]
      const res = await saveProbeTargets({
        nodeId: node.id,
        expectedRevision: snapshot.policy.revision,
        clientRequestId: "save-" + Date.now(),
        scope,
        policy: nextPolicy,
        applyNodeIds: applyIds,
      })
      if (session !== drawerSession.current) return
      restoreSnapshot(res.snapshot)
      const appliedCnt = res.rows.filter((r) => r.state === "applied").length
      const pending = nodes.filter((item) => applyIds.includes(item.id) &&
        !res.rows.some((row) => row.nodeId === item.id && row.state === "applied"))
      if (pending.length) {
        const reason = res.rows.find((row) => row.error)?.error?.error
        toast(`目标已保存，待同步：${pending.map((item) => item.name).join("、")}。${reason || "请重试同步"}`, "warn")
      } else {
        toast(`三网目标已同步到 ${appliedCnt} 台节点，等待首测结果`, "good")
      }
      onSaved()
      onClose()
    } catch (err) {
      toast(errorMessage(err), "danger")
    } finally {
      if (session === drawerSession.current) setSaving(false)
    }
  }

  return (
    <GlassDrawer
      open={open}
      mode="modal"
      title="三网探针目标与 3 秒测速"
      subtitle={`${node.name} · 配置与试测均在抽屉内完成，未保存不改动主图`}
      onClose={() => void handleClose()}
      footer={
        <div className="row between probe-drawer-footer">
          <GlassButton
            variant="ghost"
            disabled={!snapshot || saving || trialLoading}
            onClick={() => snapshot && restoreSnapshot(snapshot)}
          >
            <RotateCcw size={14} />
            还原
          </GlassButton>
          <div className="row">
            <GlassButton
              disabled={!snapshot || loading || hasValidationErr || trialLoading || saving || needsUpgrade}
              loading={trialLoading}
              onClick={() => void handleRunTrial()}
            >
              <Play size={14} />
              立即测速 (3s)
            </GlassButton>
            <GlassButton disabled={!snapshot || editingDisabled || hasValidationErr || needsUpgrade}
              loading={trialLoading} onClick={() => void handleRunTrial(true)}>{uiConfig.probeUi.fleetTrial}</GlassButton>
            <GlassButton
              variant="primary"
              disabled={editingDisabled || hasValidationErr || !applyIds.length}
              loading={saving}
              onClick={() => void handleSave()}
            >
              保存并应用
            </GlassButton>
          </div>
        </div>
      }
    >
      <div className="stack probe-drawer-body">
        {loadErr && <GlassNoticeBanner message={loadErr} />}
        {needsUpgrade && (
          <GlassNoticeBanner
            tone="warn"
            message="当前节点尚未运行 v3 探针守护；你可先编辑并保存全局目标模板，再一键部署 v3 守护。"
            actionLabel="部署 v3 守护"
            onRetry={() => {
              onClose()
              onOpenDeploy()
            }}
          />
        )}

        <div className="probe-drawer-controls stack" inert={editingDisabled}>
          <div className="row between">
            <span className="muted">生效范围</span>
            <GlassSegmented<"global" | "node">
              aria-label="生效范围"
              value={scope}
              disabled={editingDisabled}
              onChange={changeScope}
              options={[
                { value: "global", label: "全局模板" },
                { value: "node", label: "仅当前节点" },
              ]}
            />
          </div>
          {snapshot && scope === "global" && (
            <div className="probe-budget-hint muted" role="status">
              应用到 {applyIds.length} 台探测节点{overrideCount > 0 && `，其中 ${overrideCount} 台有独立目标`}
              <label className="row"><input type="checkbox" checked={replaceOverrides}
                onChange={(event) => setReplaceOverrides(event.target.checked)} />{uiConfig.probeUi.replaceOverrides}</label>
            </div>
          )}
          {snapshot && scope === "node" && (
            <div className="row between probe-budget-hint">
              <span className="muted">{followGlobal ? "保存后跟随全局模板" : "只修改当前节点的三网目标"}</span>
              {hasProbeOverride(snapshot.policy, node.id) && (
                <GlassButton variant="pill" disabled={editingDisabled || followGlobal} onClick={inheritTargets}>跟随全局</GlassButton>
              )}
            </div>
          )}
          <div className="row between">
            <span className="muted">{uiConfig.probeUi.egressInterface}</span>
            <select aria-label={uiConfig.probeUi.egressInterface} value={egressInterface}
              onChange={(event) => setEgressInterface(event.target.value)}>
              <option value="">{uiConfig.probeUi.systemRoute}</option>
              {[...new Set([...(snapshot?.caps.physicalInterfaces ?? []), ...(egressInterface ? [egressInterface] : [])])]
                .map((iface) => <option key={iface} value={iface}>{iface}</option>)}
            </select>
          </div>
          <div className="row between">
            <span className="muted">{scope === "node" ? "频率跟随全局" : "全局采样频率"}</span>
            <GlassSegmented<ProbeCadenceMode>
              aria-label="探针频率档位"
              value={currentCadence}
              disabled={editingDisabled || scope === "node"}
              onChange={setCadence}
              options={[
                { value: "budget20m", label: "省流档 <20MB" },
                { value: "highFreq60s", label: "高频档 60s" },
              ]}
            />
          </div>
          <div className="row between probe-budget-hint">
            <span className="muted">
              {schedule.labels}
            </span>
            <GlassPill tone={estBytes <= constants.probeMonthlyBudgetBytes ? "good" : "warn"}>
              {uiConfig.probeUi.proposedSchedule} {formatBytes(estBytes)} / {uiConfig.probeUi.budget.periodDays}天
            </GlassPill>
          </div>
          <label className="row probe-enable-toggle">
            <input type="checkbox" checked={dualProtocol} disabled={editingDisabled || scope === "node"}
              onChange={(event) => { setDualProtocol(event.target.checked) }} />
            {uiConfig.probeUi.dualToggle}
          </label>
          <p className="muted">{uiConfig.probeUi.dualHint}
            {snapshot && " · " + uiConfig.probeUi.savedSchedule + " " + formatBytes(snapshot.estimatedMonthlyBytes)}
          </p>
          {dualProtocol && currentCadence === "budget20m" && estBytes > uiConfig.probeUi.budget.activeCapBytes &&
            <p className="muted">{uiConfig.probeUi.dualBudgetCapped}</p>}
          <div className="stack probe-preset-box">
            <div className="row between">
              <span className="muted">{uiConfig.probeUi.presetLabel}</span>
              <span className="muted probe-preset-tip">支持粘贴 IP:端口 自动拆分</span>
            </div>
            <div className="probe-preset-controls">
              <select
                aria-label="选择国内大区"
                value={presetRegion}
                disabled={loading || saving}
                onChange={(e) => applySelectedPreset(e.target.value, presetProto)}
              >
                <option value="custom">自定义目标</option>
                {regions.map((r) => (
                  <option key={r.id} value={r.id}>
                    {r.label}
                  </option>
                ))}
              </select>
              <GlassSegmented<ProbeProto>
                aria-label="预设协议"
                value={presetProto}
                onChange={(proto) => applySelectedPreset(presetRegion, proto)}
                options={[
                  { value: "icmp", label: "ICMP 回程" },
                  { value: "tcping", label: "TCPing" },
                ]}
              />
              <GlassButton
                variant="pill"
                disabled={loading || saving || presetRegion === "custom"}
                onClick={() => applySelectedPreset(presetRegion, presetProto)}
              >
                一键填入
              </GlassButton>
            </div>
          </div>
        </div>

        {dualProtocol && comparison && <div className="stack probe-target-cards">
          <h3>{uiConfig.probeUi.protocolViews[2]!.label}</h3>
          {CARRIERS.filter(({ id }) => draft[id].enabled).map((carrier) => <label key={carrier.id} className="probe-target-inputs">
            <span>{carrier.label} · {comparison[carrier.id].proto.toUpperCase()}</span>
            <input aria-label={`${carrier.label} ${comparison[carrier.id].proto}`} value={comparison[carrier.id].host}
              disabled={editingDisabled || scope === "node"} onChange={(event) => setComparison((current) => current && ({
                ...current, [carrier.id]: { ...current[carrier.id], host: event.target.value },
              }))} />
            {comparison[carrier.id].proto === "tcping" && <input aria-label={`${carrier.label} TCPing port`} type="number"
              value={comparison[carrier.id].port} disabled={editingDisabled || scope === "node"}
              onChange={(event) => setComparison((current) => current && ({ ...current,
                [carrier.id]: { ...current[carrier.id], port: event.target.value },
              }))} />}
          </label>)}
        </div>}

        {/* 三网运营商目标卡片 */}
        <div className="stack probe-target-cards" inert={editingDisabled}>
          {CARRIERS.map((c) => {
            const row = draft[c.id]
            const err = validationErrors[c.id]
            return (
              <div
                key={c.id}
                className="subcard stack probe-target-card"
                style={{ "--carrier-color": `var(${c.colorVar})` } as CSSProperties}
              >
                <div className="row between">
                  <label className="row probe-enable-toggle">
                    <input
                      type="checkbox"
                      checked={row.enabled}
                      onChange={(e) =>
                        setDraft((prev) => ({
                          ...prev,
                          [c.id]: { ...prev[c.id], enabled: e.target.checked },
                        }))
                      }
                    />
                    <i className="tri-dot" style={{ "--dot-color": `var(${c.colorVar})` } as CSSProperties} />
                    <strong>
                      {c.short} {c.label}
                    </strong>
                  </label>
                  <GlassSegmented<ProbeProto>
                    aria-label={`${c.label}协议`}
                    value={row.proto}
                    onChange={(proto) => {
                      setDraft((prev) => ({
                        ...prev,
                        [c.id]: { ...prev[c.id], proto },
                      }))
                    }}
                    options={[
                      { value: "tcping", label: "TCPing" },
                      { value: "icmp", label: "ICMP" },
                    ]}
                  />
                </div>
                {row.enabled && (
                  <>
                    <div className="probe-target-inputs">
                      <input
                        type="text"
                        placeholder="纯 IP 或域名（粘贴 IP:端口 自动拆分）"
                        value={row.host}
                        onChange={(e) => handleHostChange(c.id, e.target.value)}
                      />
                      <input
                        type={row.proto === "icmp" ? "text" : "number"}
                        aria-label={`${c.label}目标端口`}
                        min={1}
                        max={65535}
                        disabled={row.proto === "icmp"}
                        placeholder={row.proto === "icmp" ? "无需端口" : "443"}
                        value={row.proto === "icmp" ? "" : row.port}
                        onChange={(e) =>
                          setDraft((prev) => ({
                            ...prev,
                            [c.id]: { ...prev[c.id], port: e.target.value },
                          }))
                        }
                      />
                      <select
                        aria-label="超时毫秒"
                        value={row.timeoutMs}
                        onChange={(e) =>
                          setDraft((prev) => ({
                            ...prev,
                            [c.id]: { ...prev[c.id], timeoutMs: Number(e.target.value) },
                          }))
                        }
                      >
                        {uiConfig.probeUi.timeoutOptionsMs.map((value) =>
                          <option key={value} value={value}>{value}ms</option>)}
                      </select>
                    </div>
                    {err && <p className="probe-inline-err">{err}</p>}
                  </>
                )}
              </div>
            )
          })}
        </div>

        {/* 3 秒即时对比测速结果区 */}
        {(trialResult ? [trialResult] : fleetTrials).map((trialResult) => (
          <div className="subcard stack probe-trial-panel" key={trialResult.nodeId}>
            <div className="row between">
              <strong className="row">
                <Sparkles size={14} />
                {nodes.find((item) => item.id === trialResult.nodeId)?.name} · 即时测速 vs 24h 基线对比
              </strong>
              <GlassPill tone={trialResult.partial ? "warn" : "good"}>
                {trialResult.partial ? "3s 截止 · 部分完成" : `${trialResult.rounds} 轮完成`}
              </GlassPill>
            </div>
            {trialResult.error && <p className="muted" role="status">{trialResult.error}</p>}
            <div className="stack probe-trial-rows">
              {trialResult.rows.map((r) => {
                const meta = recommendationMeta(r.recommendation)
                const deltaSign = r.deltaRttMs == null ? "" : r.deltaRttMs > 0 ? `+${r.deltaRttMs}ms` : `${r.deltaRttMs}ms`
                const deltaTone: Tone =
                  r.deltaRttMs == null
                    ? "neutral"
                    : r.deltaRttMs <= -5
                      ? "good"
                      : r.deltaRttMs >= 5
                        ? "warn"
                        : "neutral"
                return (
                  <div key={r.carrier} className="row between probe-trial-row">
                    <div>
                      <strong>{r.carrier.toUpperCase()}</strong>{" "}
                      <span className="mono">
                        {r.candidate.rttAvg != null ? `${Math.round(r.candidate.rttAvg)}ms` : r.candidate.state}
                      </span>
                      <span className="muted">
                        {" "}
                        · 抖 {r.candidate.jitterMs != null ? `${r.candidate.jitterMs.toFixed(1)}ms` : "—"} · 丢{" "}
                        {r.candidate.lossPct != null ? `${r.candidate.lossPct.toFixed(0)}%` : "—"} ({r.completed}/
                        {trialResult.rounds})
                      </span>
                    </div>
                    <div className="row">
                      {r.baseline?.rttAvg != null && (
                        <span className="muted mono">旧 {Math.round(r.baseline.rttAvg)}ms</span>
                      )}
                      <GlassPill tone={deltaTone}>{uiConfig.probeUi.deltaRtt} {deltaSign || "—"}</GlassPill>
                      <GlassPill>{uiConfig.probeUi.deltaJitter} {r.deltaJitterMs == null ? "—" : r.deltaJitterMs.toFixed(1) + "ms"}</GlassPill>
                      <GlassPill>{uiConfig.probeUi.deltaLoss} {r.deltaLossPp == null ? "—" : r.deltaLossPp.toFixed(1) + "%"}</GlassPill>
                      <GlassPill tone={meta.tone}>{meta.label}</GlassPill>
                    </div>
                  </div>
                )
              })}
            </div>
          </div>
        ))}
      </div>
    </GlassDrawer>
  )
}

// ============================================================================
// 全节点嵌入式 v3 守护原子部署弹窗（并发 4 + SHA-256 核验 + 可最小化浮动胶囊）
// ============================================================================

export function AgentDeployModal({
  open,
  nodes,
  initialNodeIds,
  activeJob,
  onJobChange,
  onMinimize,
  onClose,
  onCompletedRefresh,
}: {
  open: boolean
  nodes: ManagedNode[]
  initialNodeIds?: string[]
  activeJob: DeployJob | null
  onJobChange: (job: DeployJob | null) => void
  onMinimize: () => void
  onClose: () => void
  onCompletedRefresh: () => void
}) {
  const { toast, constants } = useApp()
  const [plan, setPlan] = useState<DeployPlan>()
  const [loadingPlan, setLoadingPlan] = useState(false)
  const [planErr, setPlanErr] = useState("")
  const [selectedIds, setSelectedIds] = useState<string[]>([])
  const [deploying, setDeploying] = useState(false)

  const nameById = useMemo(() => new Map(nodes.map((n) => [n.id, n.name])), [nodes])
  const planGen = useRef(0)
  const initialKey = JSON.stringify(initialNodeIds ?? [])

  async function loadPlan() {
    const gen = ++planGen.current
    setLoadingPlan(true)
    setPlanErr("")
    try {
      const targetIds = initialNodeIds?.length
        ? initialNodeIds
        : nodes.filter((n) => Boolean(n.host)).map((n) => n.id)
      const p = await api.planAgentDeploy({ nodeIds: targetIds, telemetryOnly: true })
      if (gen !== planGen.current) return
      setPlan(p)
      setSelectedIds(p.rows.filter((r) => r.eligible && r.action !== "skip").map((r) => r.nodeId))
    } catch (err) {
      if (gen === planGen.current) setPlanErr(errorMessage(err))
    } finally {
      if (gen === planGen.current) setLoadingPlan(false)
    }
  }

  useEffect(() => {
    if (!open || activeJob) return
    void loadPlan()
    return () => { planGen.current++ }
  }, [open, initialKey])

  // 订阅实时部署进度事件并在终态前同步快照
  useEffect(() => {
    if (!activeJob || !isDesktop || !constants.agentDeployEvent) return
    let stop: (() => void) | undefined
    let mounted = true
    void api
      .onAgentDeployEvent(constants.agentDeployEvent, (ev) => {
        if (!mounted || ev.jobId !== activeJob.jobId) return
        void api
          .getAgentDeployJob({ jobId: activeJob.jobId })
          .then((fresh) => {
            if (mounted) onJobChange(fresh)
          })
          .catch(() => undefined)
      })
      .then((unlisten) => {
        if (mounted) stop = unlisten
        else unlisten()
      })
      .catch(() => undefined)
    return () => {
      mounted = false
      stop?.()
    }
  }, [activeJob?.jobId, constants.agentDeployEvent])

  async function handleStartDeploy() {
    if (!plan || !selectedIds.length) return
    setDeploying(true)
    try {
      const job = await api.deployAgentsV3({
        request: {
          planId: plan.planId,
          planHash: plan.planHash,
          clientRequestId: `deploy-${Date.now()}`,
          nodeIds: selectedIds,
          expectedRevision: "",
          telemetryOnly: true,
        },
      })
      onJobChange(job)
    } catch (err) {
      toast(errorMessage(err), "danger")
    } finally {
      setDeploying(false)
    }
  }

  async function handleRetryNode(nodeId: string) {
    if (!activeJob) return
    try {
      const next = await api.retryAgentDeploy({
        jobId: activeJob.jobId,
        nodeIds: [nodeId],
        clientRequestId: `retry-${Date.now()}`,
      })
      onJobChange(next)
    } catch (err) {
      toast(errorMessage(err), "danger")
    }
  }

  if (!open) return null

  const done = activeJob != null && activeJob.completed >= activeJob.total
  const progressPct = activeJob && activeJob.total > 0 ? (activeJob.completed / activeJob.total) * 100 : 0

  return (
    <GlassModal
      title="嵌入式原子部署 v3 遥测与三网探针守护"
      onClose={activeJob && !done ? onMinimize : onClose}
      footer={
        activeJob ? (
          <div className="row between probe-drawer-footer">
            {!done ? (
              <GlassButton variant="ghost" onClick={onMinimize}>
                <Minimize2 size={14} />
                收起后台运行
              </GlassButton>
            ) : (
              <span className="muted">
                成功 {activeJob.succeeded} · 失败 {activeJob.failed}
              </span>
            )}
            <div className="row">
              {!done && (
                <GlassButton
                  variant="ghost"
                  onClick={() =>
                    void api
                      .cancelAgentDeploy({ jobId: activeJob.jobId })
                      .then(onJobChange)
                      .catch((e) => toast(errorMessage(e), "danger"))
                  }
                >
                  取消排队项
                </GlassButton>
              )}
              {done && (
                <GlassButton
                  variant="primary"
                  onClick={() => {
                    onCompletedRefresh()
                    onJobChange(null)
                    onClose()
                  }}
                >
                  <RefreshCw size={14} />
                  刷新探针数据
                </GlassButton>
              )}
            </div>
          </div>
        ) : (
          <div className="row between probe-drawer-footer">
            <GlassButton variant="ghost" loading={loadingPlan} onClick={() => void loadPlan()}>
              重新预检
            </GlassButton>
            <div className="row">
              <GlassButton onClick={onClose}>取消</GlassButton>
              <GlassButton
                variant="primary"
                disabled={!plan || !selectedIds.length || deploying}
                loading={deploying}
                onClick={() => void handleStartDeploy()}
              >
                经 SSH 原子部署 ({selectedIds.length})
              </GlassButton>
            </div>
          </div>
        )
      }
    >
      <div className="stack deploy-modal-body">
        {!activeJob ? (
          <>
            <p className="muted">
              仅使用随桌面应用编译内嵌的纯净脚本经现有 SSH stdin 原子下发并校验 SHA-256（零公网脚本下载、不修改 sing-box、不覆盖成员账本）。并发上限 4 台。
            </p>
            {planErr && <GlassNoticeBanner message={planErr} onRetry={() => void loadPlan()} />}
            {plan && (
              <div className="subcard row between deploy-sha-bar">
                <span className="row">
                  <ShieldCheck size={15} />
                  内嵌源码 SHA-256 校验摘要
                </span>
                <code className="mono">{plan.assetSha256}</code>
              </div>
            )}
            {loadingPlan ? (
              <div className="row deploy-loading">
                <LoaderCircle size={16} className="spinner" />
                正在逐节点预检服务管理器与当前版本…
              </div>
            ) : (
              <div className="stack deploy-row-list">
                {plan?.rows.map((row) => {
                  const checked = selectedIds.includes(row.nodeId)
                  const badgeTone: Tone =
                    row.action === "skip" ? "good" : row.action === "blocked" ? "danger" : "accent"
                  const badgeText =
                    row.action === "skip"
                      ? "已运行最新 v3"
                      : row.action === "upgrade"
                        ? row.caps.status === "ready"
                          ? "更新 v3 守护"
                          : "v2 → v3 升级"
                        : row.action === "install"
                          ? "新装 v3"
                          : "暂不可部署"
                  return (
                    <label key={row.nodeId} className="subcard row between deploy-plan-row">
                      <div className="row">
                        <input
                          type="checkbox"
                          disabled={!row.eligible}
                          checked={checked}
                          onChange={(e) => {
                            setSelectedIds((prev) =>
                              e.target.checked
                                ? [...prev, row.nodeId]
                                : prev.filter((id) => id !== row.nodeId),
                            )
                          }}
                        />
                        <div>
                          <strong>{nameById.get(row.nodeId) ?? row.nodeId}</strong>
                          <p className="muted">
                            {row.error?.error ?? row.impact[0] ?? `${row.caps.transport} · ${row.caps.supervisor}`}
                          </p>
                        </div>
                      </div>
                      <GlassPill tone={badgeTone}>{badgeText}</GlassPill>
                    </label>
                  )
                })}
              </div>
            )}
          </>
        ) : (
          <>
            <div className="row between">
              <strong>
                部署进度 {activeJob.completed} / {activeJob.total}
              </strong>
              <GlassPill tone={done ? (activeJob.failed ? "warn" : "good") : "accent"}>
                {done ? "执行完成" : `并发 ${activeJob.concurrency} 执行中`}
              </GlassPill>
            </div>
            <GlassProgressBar value={progressPct} tone={activeJob.failed ? "warn" : "accent"} />
            <div className="stack deploy-row-list">
              {activeJob.rows.map((row) => {
                const isOk = row.phase === "ready"
                const isFail = row.phase === "failed"
                return (
                  <div key={row.nodeId} className="subcard row between deploy-plan-row">
                    <div>
                      <strong className="row">
                        {isOk ? (
                          <CheckCircle2 size={15} color="var(--good)" />
                        ) : isFail ? (
                          <XCircle size={15} color="var(--danger)" />
                        ) : (
                          <LoaderCircle size={15} className="spinner" />
                        )}
                        {nameById.get(row.nodeId) ?? row.nodeId}
                      </strong>
                      {row.error && <p className="fleet-err">{row.error.error}</p>}
                    </div>
                    <div className="row">
                      <GlassPill tone={isOk ? "good" : isFail ? "danger" : "neutral"}>
                        {isOk ? "v3 运行中" : isFail ? "失败" : row.phase === "staging" ? "下发校验中" : "排队中"}
                      </GlassPill>
                      {row.retryable && (
                        <GlassButton variant="ghost" onClick={() => void handleRetryNode(row.nodeId)}>
                          重试
                        </GlassButton>
                      )}
                    </div>
                  </div>
                )
              })}
            </div>
          </>
        )}
      </div>
    </GlassModal>
  )
}

export function FloatingDeployPill({
  job,
  onExpand,
}: {
  job: DeployJob
  onExpand: () => void
}) {
  const done = job.completed >= job.total
  return (
    <button type="button" className="glass floating-deploy-pill row" onClick={onExpand}>
      {done ? <CheckCircle2 size={15} color="var(--good)" /> : <LoaderCircle size={15} className="spinner" />}
      <span>
        v3 探针部署 {job.completed}/{job.total} · 查看
      </span>
    </button>
  )
}
