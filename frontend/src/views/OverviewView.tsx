import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react"
import {
  Activity,
  ArrowRight,
  ArrowUpRight,
  Cable,
  Check,
  ChevronRight,
  Clock3,
  Cpu,
  Database,
  Gauge,
  Globe2,
  HardDrive,
  LayoutGrid,
  MemoryStick,
  Network,
  Radar,
  RefreshCw,
  Rocket,
  Router,
  Server,
  ShieldAlert,
  ShieldCheck,
  Signal,
  SlidersHorizontal,
  Users,
  Waypoints,
  WandSparkles,
  Zap,
} from "lucide-react"
import {
  GlassButton,
  GlassCard,
  GlassDrawer,
  GlassEmptyState,
  GlassModal,
  GlassNoticeBanner,
  GlassPill,
  GlassProbeChart,
  GlassProgressBar,
  GlassRingCard,
  GlassSegmented,
  GlassTelemetryChart,
  GlassTriCarrierPill,
  gapReasonLabel,
  type Tone,
} from "../components/glass"
import { LocalCachePanel } from "../components/LocalCachePanel"
import { FleetLive, LinkPill, StorageBadge } from "../components/MonitorStatus"
import { MemberRow } from "../components/members"
import { AgentDeployModal, FloatingDeployPill, GlassProbeTargetDrawer } from "../components/ProbeOverlays"
import { uiConfig } from "../config/uiConfig"
import { useAction, useApp, useOverview, useResource } from "../context/AppContext"
import { useNodeFrame, useTelemetryCache } from "../context/nodeFrameStore"
import { api } from "../services/api"
import type {
  Carrier,
  DeployJob,
  HopLatency,
  IpCheckResult,
  JsonValue,
  ManagedNode,
  NatExits,
  NatLatencyResult,
  Overview,
  WindowId,
} from "../types/ipc"
import {
  clampPct,
  errorMessage,
  formatBytes,
  formatRate,
  formatRelativeAge,
  formatRtt,
  formatTime,
  metrics,
  rttTone,
} from "../utils/format"
import { buildMemberModels } from "../utils/members"
import { summarizeNodeRisk } from "../utils/sharing"
import "./overview.css"

type OverviewMode = "detail" | "probe" | "fleet"

const WINDOW_LABELS: Record<WindowId, string> = {
  "15m": "实时",
  "1h": "1小时",
  "6h": "6小时",
  "1d": "1天",
  "7d": "7天",
}

function record(value: JsonValue | undefined): Record<string, JsonValue> {
  return value && typeof value === "object" && !Array.isArray(value) ? value : {}
}
const numeric = (value: JsonValue | undefined) => (typeof value === "number" ? value : undefined)
const label = (value: JsonValue | undefined) =>
  typeof value === "string" || typeof value === "number" ? String(value) : "—"
const percentText = (value: number) => Number(value.toFixed(1)) + "%"
const enabledText = (value: JsonValue | undefined) => (value == null ? "未知" : value ? "已开启" : "未开启")

function totalTraffic(data: Overview, node: ManagedNode, exits?: NatExits) {
  const month = record(data.network.monthlyBilled)
  const billed = typeof month.rxBytes === "number" && typeof month.txBytes === "number"
  const rx = numeric(month.rxBytes) ?? data.network.rxBytes
  const tx = numeric(month.txBytes) ?? data.network.txBytes
  const outbound = (data.trafficBillingMode || node.trafficBillingMode) === "unidirectional"
  const used = exits?.usedBytes ?? (outbound ? tx : rx + tx)
  const quota = exits?.totalBytes || (data.monthlyQuotaGB ?? node.monthlyQuotaGb) * 1024 ** 3
  return {
    title: billed || exits?.usedBytes != null ? "本月流量" : "网卡累计",
    percent: quota ? (used / quota) * 100 : undefined,
    caption: formatBytes(used) + (quota ? " / " + formatBytes(quota) : " · 未设配额"),
  }
}

function health(value?: number, traffic = false): { status: string; tone: Tone } {
  if (value == null) return { status: "暂无数据", tone: "neutral" }
  if (value > 100 && traffic) return { status: "已超额", tone: "warn" }
  if (value >= 100) return { status: "已达上限", tone: "danger" }
  const threshold = traffic ? uiConfig.thresholds.trafficWarnPct : uiConfig.thresholds.resourceWarnPct
  if (value >= threshold) return { status: traffic ? "接近配额" : "偏高", tone: "warn" }
  return { status: "正常", tone: "good" }
}

function ringColor(tone: Tone) {
  if (tone === "danger") return "var(--danger)"
  if (tone === "warn") return "var(--warn)"
  return "var(--accent)"
}

function Indicators({ data, node, exits }: { data: Overview; node: ManagedNode; exits?: NatExits }) {
  const { cpu, mem, memTotal, memUsed, disk } = metrics(data)
  const traffic = totalTraffic(data, node, exits)
  const load = data.cpu?.load?.join(" · ") || data.system?.loadAvg || data.load
  const cpuHealth = health(cpu)
  const memHealth = health(mem)
  const diskHealth = health(disk)
  const trafficHealth = health(traffic.percent, true)
  return (
    <div className="overview-rings">
      <GlassRingCard
        title="CPU 占用"
        percent={cpu}
        color={ringColor(cpuHealth.tone)}
        icon={Cpu}
        {...cpuHealth}
        caption={load ? "负载 " + load : data.os || data.system?.os || "处理器"}
      />
      <GlassRingCard
        title="内存占用"
        percent={mem}
        color={ringColor(memHealth.tone)}
        icon={MemoryStick}
        {...memHealth}
        caption={formatBytes(memUsed) + " / " + formatBytes(memTotal)}
      />
      <GlassRingCard
        title="磁盘占用"
        percent={disk}
        color={ringColor(diskHealth.tone)}
        icon={HardDrive}
        {...diskHealth}
        caption={
          data.disk
            ? formatBytes(data.disk.used) + " / " + formatBytes(data.disk.total)
            : data.system?.os.split(" (")[0] || "文件系统"
        }
      />
      <GlassRingCard {...traffic} color={ringColor(trafficHealth.tone)} icon={Gauge} {...trafficHealth} />
    </div>
  )
}

function MembersPreview({ data, node }: { data: Overview; node: ManagedNode }) {
  const { config, openAudit } = useApp()
  const audit = useResource(() => api.fetchAudit({ nodeId: node.id }), [node.id], { enabled: Boolean(node.host) })
  const models = useMemo(() => buildMemberModels(audit.data, config, node.id), [audit.data, config, node.id])
  const preview = models.slice(0, 3)
  const risk = summarizeNodeRisk(audit.data?.sharingSummary ?? data.sharingSummary)

  return (
    <GlassCard className="stack">
      <div className="toolbar between">
        <h2 className="row">
          <Users size={18} />
          成员在线与防共用
          <GlassPill tone={risk.tone} pulse={risk.pulse} dot={!risk.pulse}>
            {risk.tone === "danger" && <ShieldAlert size={12} />}
            {risk.label}
          </GlassPill>
        </h2>
        <GlassButton variant="ghost" onClick={() => openAudit({ section: "members" })}>
          {models.length > 0 ? `全部 ${models.length} 位成员` : "流量审计"}
          <ArrowUpRight size={15} />
        </GlassButton>
      </div>
      {node.topologyRole === "landing" && (
        <p className="muted overview-hint">
          当前为落地节点：经已纳管前置中转进入的出口已自动排除，核查终端共用建议查看入口节点。
        </p>
      )}
      {audit.error && <GlassNoticeBanner message={audit.error} onRetry={audit.reload} />}
      {preview.length > 0 ? (
        <div className="member-list">
          {preview.map((member) => (
            <MemberRow
              key={member.name}
              density="compact"
              member={member}
              onSelect={(m) => openAudit({ inspect: m.name, tab: m.risk.isRedAnchor ? "ips" : "overview" })}
            />
          ))}
        </div>
      ) : (
        !audit.error && (
          <GlassEmptyState
            title={
              audit.loading ? "正在读取成员" : audit.data?.enabled === false ? "连接审计未开启" : "暂无成员活动"
            }
            icon={Users}
          />
        )
      )}
    </GlassCard>
  )
}

function HopProbeModal({ onClose }: { onClose: () => void }) {
  const { nodes, node } = useApp()
  const { busy, run } = useAction()
  const [fromId, setFromId] = useState(
    node && (node.isPrimary || node.nodeRole === "vps")
      ? node.id
      : (nodes.find((candidate) => candidate.isPrimary || candidate.nodeRole === "vps")?.id ?? nodes[0]?.id ?? ""),
  )
  const [toId, setToId] = useState(nodes.find((candidate) => candidate.id !== fromId)?.id ?? "")
  const [hop, setHop] = useState<HopLatency>()

  async function probe() {
    setHop(undefined)
    await run("hop", async () => {
      const result = await api.probeTcpHop({ fromNodeId: fromId, toNodeId: toId })
      setHop(result)
      if (!result.ok) throw new Error(result.error || "TCP 链路探测失败")
      return result
    })
  }

  return (
    <GlassModal title="双机 TCP 链路探测" onClose={onClose}>
      <div className="stack">
        <p className="muted">从源节点向目标节点服务端口发起三次 TCP 握手测速，评估前置到落地的中转延迟与丢包。</p>
        <div className="form-grid">
          <label>
            发起节点
            <select value={fromId} onChange={(e) => setFromId(e.target.value)} disabled={!!busy}>
              {nodes.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name} ({item.host || "未设主机"})
                </option>
              ))}
            </select>
          </label>
          <label>
            目标节点
            <select value={toId} onChange={(e) => setToId(e.target.value)} disabled={!!busy}>
              {nodes.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name} ({item.host || "未设主机"})
                </option>
              ))}
            </select>
          </label>
        </div>
        <div className="row between">
          <span className="muted">
            {fromId === toId ? "请选择两台不同节点进行链路探测" : "探测仅发起轻量化 TCP 握手，不产生额外流量"}
          </span>
          <GlassButton
            variant="primary"
            loading={busy === "hop"}
            disabled={!fromId || !toId || fromId === toId || !!busy}
            onClick={() => void probe()}
          >
            <Radar size={15} />
            开始探测
          </GlassButton>
        </div>
        {hop && (
          <div className="subcard stack hop-result">
            <div className="row between">
              <span className="mono">
                {hop.host}:{hop.port}
              </span>
              <div className="row">
                <GlassPill tone={rttTone(hop.avgMs)}>平均 {formatRtt(hop.avgMs)}</GlassPill>
                <GlassPill tone={hop.lossPct > 0 ? "warn" : "good"}>丢包 {hop.lossPct}%</GlassPill>
              </div>
            </div>
            {hop.samplesMs.length > 0 && (
              <div className="hop-samples">
                {hop.samplesMs.map((ms, idx) => (
                  <span key={idx} className="mono">
                    #{idx + 1} {ms == null ? "超时" : `${Math.round(ms)} ms`}
                  </span>
                ))}
              </div>
            )}
            {hop.error && <p className="fleet-err">{hop.error}</p>}
          </div>
        )}
      </div>
    </GlassModal>
  )
}

const FleetRow = memo(function FleetRow({ item, busy }: { item: ManagedNode; busy: boolean }) {
  const { frameStore, selectNode, openAudit, setOverviewMode, automatic, monitoring } = useApp()
  const frame = useNodeFrame(frameStore, item.id)
  const { cached } = frame
  const ov = cached?.overview
  const active = ov?.singbox?.active ?? ov?.service?.status === "active"
  const rtt = ov?.rpcMs ?? ov?.sshLatencyMs ?? ov?.rttMs
  const m = ov ? metrics(ov) : undefined
  const traffic = ov ? totalTraffic(ov, item) : undefined
  const risk = summarizeNodeRisk(cached?.sharing ?? ov?.sharingSummary)
  const pill = frame.pill ?? cached?.probeSummary ?? null
  const [checking, setChecking] = useState(false)
  async function scanOne() {
    setChecking(true)
    try {
      await frameStore.poll(item.id, false, true)
    } finally {
      setChecking(false)
    }
  }
  const hasErr = Boolean(cached?.lastError)
  const statusTone: Tone = hasErr ? "danger" : !ov ? "neutral" : active ? "good" : "warn"
  const statusText = hasErr
    ? frame.failures >= uiConfig.monitoring.retrySec.length ? "重连中" : "连接失败"
    : !ov
      ? "尚未检测"
      : active
        ? "sing-box 运行中"
        : "sing-box 未运行"
  return (
    <GlassCard
      key={item.id}
      className="fleet-row row-hit"
      data-risk={risk.tone === "danger" ? "high" : undefined}
    >
      <div className="fleet-col-main">
        <button
          type="button"
          className="row row-hit-btn fleet-primary-hit"
          onClick={() => {
            selectNode(item.id)
            setOverviewMode("detail")
          }}
        >
          <Server size={16} />
          <strong className="truncate" title={item.name}>
            {item.name}
          </strong>
          <GlassPill>{item.isPrimary ? "主 VPS" : item.nodeRole.toUpperCase()}</GlassPill>
        </button>
        <p className="muted truncate">
          {item.host || "未配置主机"}
          {item.providerName ? ` · ${item.providerName}` : ""}
        </p>
        {cached?.lastError && (
          <p className="fleet-err truncate" title={cached.lastError}>
            上次错误：{cached.lastError}
          </p>
        )}
      </div>

      <div className="fleet-col-metric">
        <GlassPill tone={statusTone} pulse={!hasErr && Boolean(active)} dot={hasErr || !active}>
          {statusText}
        </GlassPill>
        <span className="muted row fleet-age">
          <Clock3 size={12} />
          {cached?.updatedAtMs
            ? `${formatRelativeAge(cached.updatedAtMs)} (${formatTime(cached.updatedAtMs)})`
            : "暂无快照"}
        </span>
      </div>

      <div className="fleet-col-probe row-hit-top">
        <GlassTriCarrierPill
          pill={pill}
          compact
          onClick={() => {
            selectNode(item.id)
            setOverviewMode("probe")
          }}
        />
        <span className="muted truncate">
          {m
            ? `CPU ${m.cpu != null ? percentText(m.cpu) : "—"} · 内存 ${m.mem != null ? percentText(m.mem) : "—"} · 采集 ${formatRtt(rtt)}`
            : "等待指标"}
        </span>
      </div>

      <div className="fleet-col-traffic">
        <div className="row between">
          <span className="muted">{traffic?.title ?? "流量配额"}</span>
          <b className={(traffic?.percent ?? 0) > 100 ? "fleet-over-quota" : undefined}>
            {traffic?.percent != null
              ? traffic.percent > 100
                ? `已超额 · ${percentText(traffic.percent)}`
                : percentText(traffic.percent)
              : "—"}
          </b>
        </div>
        <GlassProgressBar
          size="hair"
          value={clampPct(traffic?.percent ?? 0)}
          tone={(traffic?.percent ?? 0) >= uiConfig.thresholds.trafficWarnPct ? "warn" : "accent"}
        />
        <span className="muted truncate">{traffic?.caption ?? "未检测"}</span>
      </div>

      <div className="fleet-col-members">
        <button
          type="button"
          className="fleet-risk-btn row-hit-top"
          onClick={() =>
            openAudit(
              risk.firstUser
                ? { inspect: risk.firstUser, section: "members", tab: "ips" }
                : { section: "members" },
              item.id,
            )
          }
        >
          <GlassPill tone={risk.tone} pulse={risk.pulse} dot={!risk.pulse}>
            {risk.tone === "danger" && <ShieldAlert size={12} />}
            {risk.label}
          </GlassPill>
        </button>
        <StorageBadge health={frame.storageHealth} manage={() => openAudit({ section: "maintenance" }, item.id)} />
      </div>

      <FleetLive samples={cached?.samples ?? []} overview={ov} paused={!automatic || hasErr}
        sparkline={monitoring.fleetSparklineEnabled} />

      <div className="fleet-col-actions row row-hit-top">
        <GlassButton
          variant="ghost"
          loading={checking}
          disabled={!item.host || !!busy || checking}
          onClick={() => void scanOne()}
        >
          <RefreshCw size={14} />
          检测
        </GlassButton>
        <span className="member-chevron" aria-hidden="true">
          <ChevronRight size={16} />
        </span>
      </div>
    </GlassCard>
  )
})

function FleetOverview({
  onOpenDeploy,
  onRefreshFleetProbes,
}: {
  onOpenDeploy: (nodeIds?: string[]) => void
  onRefreshFleetProbes: () => Promise<void>
}) {
  const { nodes, frameStore, navigate, monitoring, setMonitoring, automatic, idleInterval, activeInterval } = useApp()
  const [cacheOpen, setCacheOpen] = useState(false)
  const running = automatic && monitoring.backgroundEnabled
  const monitored = nodes.filter((item) => item.host).length
  const telemetryCache = useTelemetryCache(frameStore)
  const { busy, run } = useAction()
  const [showHopModal, setShowHopModal] = useState(false)
  async function scanAll() {
    await run("scan-all", async () => {
      await Promise.all([frameStore.scan(nodes.map((item) => item.id)), onRefreshFleetProbes()])
      await frameStore.reload()
    }, "全部节点检测与三网摘要已更新")
  }

  const rows = nodes.map((item) => {
    const cached = telemetryCache.nodes[item.id]
    const ov = cached?.overview
    const risk = summarizeNodeRisk(cached?.sharing ?? ov?.sharingSummary)
    const pill = frameStore.get(item.id).pill ?? cached?.probeSummary
    return { item, cached, ov, risk, pill }
  })
  const onlineNodes = rows.filter((r) => r.ov && !r.cached?.lastError).length
  const riskNodes = rows.filter((r) => r.risk.tone === "danger").length
  const storageAlertNodes = rows.filter(
    (r) =>
      r.cached?.storageHealth &&
      ["low_disk_guard", "stale", "near_limit"].includes(r.cached.storageHealth.guardStatus),
  ).length
  const upgradableIds = rows
    .filter((r) => Boolean(r.item.host) && (r.pill?.caps.status !== "ready" || r.pill.caps.updateAvailable))
    .map((r) => r.item.id)

  return (
    <div className="stack fleet-view" style={{ "--spark-hover": uiConfig.monitoring.sparklineHoverMs + "ms" } as React.CSSProperties}>
      <GlassCard className="toolbar between fleet-summary">
        <div className="row fleet-pills">
          <GlassPill tone="accent">共 {nodes.length} 台托管节点</GlassPill>
          <GlassPill tone={onlineNodes ? "good" : "neutral"} dot>
            {onlineNodes} 台已有快照
          </GlassPill>
          {riskNodes > 0 && (
            <GlassPill tone="danger" dot>
              <ShieldAlert size={12} />
              {riskNodes} 台存在疑似共用
            </GlassPill>
          )}
          {storageAlertNodes > 0 && (
            <GlassPill tone="warn" dot>
              {storageAlertNodes} 台存储需关注
            </GlassPill>
          )}
          <button type="button" className="fleet-cache-meta" onClick={() => {
            setCacheOpen(true)
            void frameStore.reload().catch(() => undefined)
          }}>
            <GlassPill><Database size={13} /> 本机缓存 {formatBytes(telemetryCache.cacheBytes)}</GlassPill>
          </button>
          <button type="button" className="monitor-switch" role="switch" aria-checked={monitoring.backgroundEnabled}
            disabled={busy !== null}
            title={automatic ? "当前节点每 " + activeInterval + " 秒完整采集，其他节点每 " + idleInterval + " 秒轻量采集。关闭后仅在全部节点页轻采。" : "手动模式或窗口隐藏时暂停轮询"}
            onClick={() => void run("monitor", () => setMonitoring({ backgroundEnabled: !monitoring.backgroundEnabled }))}>
            <GlassPill tone={running ? "good" : "neutral"} pulse={running} dot={!running}>
              {running ? "多节点监测中 · 每 " + idleInterval + " 秒 · " + monitored + " 台" : "多节点监测已暂停"}
            </GlassPill>
          </button>
        </div>
        <div className="row fleet-actions">
          {nodes.some((n) => Boolean(n.host)) && (
            <GlassButton
              variant={upgradableIds.length > 0 ? "pill" : "ghost"}
              disabled={!!busy}
              onClick={() => onOpenDeploy(upgradableIds.length ? upgradableIds : undefined)}
            >
              <Rocket size={14} />
              {upgradableIds.length > 0 ? `升级 v3 探针守护 (${upgradableIds.length})` : "v3 探针守护管理"}
            </GlassButton>
          )}
          {nodes.length >= 2 && (
            <GlassButton variant="ghost" onClick={() => setShowHopModal(true)}>
              <ArrowRight size={14} />
              链路探测
            </GlassButton>
          )}
          <GlassButton variant="primary" loading={busy === "scan-all"} disabled={!!busy} onClick={() => void scanAll()}>
            <RefreshCw size={15} />
            立刻全部检测
          </GlassButton>
        </div>
      </GlassCard>

      {rows.length ? (
        <div className="stack fleet-list">
          {nodes.map((item) => <FleetRow key={item.id} item={item} busy={Boolean(busy)} />)}
        </div>
      ) : (
        <GlassEmptyState
          icon={Server}
          title="尚未添加托管节点"
          description="前往资产管理添加机器，即可在此一屏巡检所有节点状态与三网质量。"
        >
          <GlassButton variant="primary" onClick={() => navigate("assets")}>
            管理机器
          </GlassButton>
        </GlassEmptyState>
      )}
      <GlassDrawer open={cacheOpen} title="本机缓存" mode="modal" onClose={() => setCacheOpen(false)}>
        <LocalCachePanel />
      </GlassDrawer>
      {showHopModal && <HopProbeModal onClose={() => setShowHopModal(false)} />}
    </div>
  )
}

function Exits({ node, resource }: { node: ManagedNode; resource: ReturnType<typeof useResource<NatExits>> }) {
  const { data, error, loading, reload, setData } = resource
  const [tests, setTests] = useState<NatLatencyResult>()
  const { run, busy } = useAction()
  async function testAll() {
    const result = await api.testNatExitLatency({ nodeId: node.id })
    setTests(result)
    return result
  }
  return (
    <GlassCard className="stack">
      <div className="toolbar between">
        <h2 className="row">
          <Waypoints size={18} />
          NAT 多出口
        </h2>
        <GlassButton
          variant="pill"
          disabled={!data?.exits.length || !!busy}
          loading={busy === "test"}
          onClick={() => void run("test", testAll, "全出口测速完成")}
        >
          <Zap size={15} />
          全出口测速
        </GlassButton>
      </div>
      {error && <GlassNoticeBanner message={error} onRetry={reload} />}
      {data?.plan && (
        <p className="muted">{[data.plan, data.cycle, data.remainText].filter(Boolean).join(" · ")}</p>
      )}
      <div className="exit-grid">
        {data?.exits.map((exit) => {
          const selected =
            exit.code === (data.currentExitCode ?? data.current) || exit.active || exit.label === data.currentExit
          const test = tests?.items.find((item) => item.code === exit.code)
          const ms = test ? test.ms : exit.latencyMs
          return (
            <GlassButton
              key={exit.code}
              className="exit-choice"
              aria-pressed={!!selected}
              disabled={!!selected || !!busy || loading}
              loading={busy === exit.code}
              onClick={() => {
                void run(
                  exit.code,
                  async () => {
                    const result = await api.switchNatExit({ nodeId: node.id, code: exit.code })
                    if (result.ok === false) throw new Error("出口未切换，请刷新后重试")
                    setData(result)
                  },
                  "出口已切换",
                )
              }}
            >
              {selected ? <Check size={15} /> : <Router size={15} />}
              <span className="truncate" title={exit.label}>
                {exit.label}
              </span>
              <GlassPill tone={test && !test.reachable ? "danger" : rttTone(ms)}>
                {test && !test.reachable ? "超时" : formatRtt(ms)}
              </GlassPill>
            </GlassButton>
          )
        })}
      </div>
      {!error && !data?.exits.length && (
        <p className="muted">{loading ? "正在发现可用出口…" : "当前节点未返回可切换出口"}</p>
      )}
    </GlassCard>
  )
}

function Fact({ name, children }: { name: string; children: ReactNode }) {
  return (
    <div className="fact">
      <dt>{name}</dt>
      <dd>{children}</dd>
    </div>
  )
}

function Telemetry({ data }: { data: Overview }) {
  const { network } = data
  const wg = record(data.wgTunnel ?? network.wireguard)
  const peer = record(Array.isArray(wg.peers) ? wg.peers[0] : undefined)
  const sec = record(data.security)
  const handshake = numeric(wg.handshakeAgeSec ?? peer.latestHandshakeSec)
  const retransmit = numeric(record(network.tcpRetrans).deltaPct)
  const rules = Array.isArray(sec.ufwRules) ? sec.ufwRules.filter((item) => typeof item === "string") : []
  return (
    <div className="overview-pair">
      <GlassCard className="stack">
        <h2 className="row">
          <Network size={18} />
          网络与隧道<GlassPill>{network.iface || "网卡"}</GlassPill>
        </h2>
        <dl className="facts">
          <Fact name="接收 / 发送">
            {formatBytes(network.rxBytes)} / {formatBytes(network.txBytes)}
          </Fact>
          <Fact name="TCP 已建立">{network.tcpStates?.ESTABLISHED ?? network.tcpStates?.established ?? "—"}</Fact>
          <Fact name="丢包 / 重传">
            {network.rxDropPct == null ? "—" : percentText(network.rxDropPct)} /{" "}
            {retransmit == null ? "—" : percentText(retransmit)}
          </Fact>
        </dl>
        <h3 className="row">
          <Cable size={17} />
          WireGuard{" "}
          <GlassPill tone={wg.interface ? "accent" : "neutral"}>
            {wg.interface ? label(wg.interface) : "无隧道数据"}
          </GlassPill>
        </h3>
        {wg.interface && (
          <dl className="facts">
            <Fact name="对端">{label(wg.endpoint || peer.endpoint)}</Fact>
            <Fact name="上次握手">{handshake == null ? "—" : handshake + " 秒前"}</Fact>
            <Fact name="接收 / 发送">
              {formatBytes(numeric(wg.rxBytes ?? peer.rxBytes))} /{" "}
              {formatBytes(numeric(wg.txBytes ?? peer.txBytes))}
            </Fact>
            {wg.rxBps != null && (
              <Fact name="下行 / 上行">
                {formatRate(numeric(wg.rxBps))} / {formatRate(numeric(wg.txBps))}
              </Fact>
            )}
          </dl>
        )}
      </GlassCard>
      <GlassCard className="stack">
        <h2 className="row">
          <ShieldCheck size={18} />
          安全与防火墙
        </h2>
        <dl className="facts">
          <Fact name="防火墙 UFW">{enabledText(sec.ufwActive)}</Fact>
          <Fact name="防入侵 Fail2ban">{enabledText(sec.fail2banActive)}</Fact>
          <Fact name="当前封禁">{label(sec.fail2banCurrent ?? sec.bannedCount)}</Fact>
          <Fact name="24 小时 SSH 失败">{label(sec.failedSsh24h)}</Fact>
          <Fact name="SSH 密码登录">
            {sec.sshPasswordAuth === "no"
              ? "已禁用"
              : sec.sshPasswordAuth === "yes"
                ? "已允许"
                : label(sec.sshPasswordAuth)}
          </Fact>
        </dl>
        <h3 className="row">
          <Signal size={16} />
          防火墙规则
        </h3>
        <div className="toolbar firewall-rules">
          {rules.length ? (
            rules.map((rule, i) => <GlassPill key={i}>{rule}</GlassPill>)
          ) : (
            <p className="muted">未采集到规则</p>
          )}
        </div>
      </GlassCard>
    </div>
  )
}

function WaitingChart({ automatic }: { automatic: boolean }) {
  return (
    <GlassCard className="waiting-chart">
      <span role="status">{automatic ? "本机缓存已清空 · 等待下一采集周期（≤10 秒）" : "本机缓存已清空 · 等待手动刷新"}</span>
    </GlassCard>
  )
}

function IpReport({ result }: { result: IpCheckResult }) {
  const fields = [
    ["托管网络", result.hosting],
    ["代理网络", result.proxy],
    ["移动网络", result.mobile],
  ] as const
  return (
    <GlassCard className="stack">
      <div className="toolbar between">
        <h2 className="row">
          <Globe2 size={18} />
          出口 IP 体检
        </h2>
        <code>{result.ip}</code>
      </div>
      <div className="toolbar between">
        <span>
          {[result.country, result.region, result.city, result.org || result.isp, result.timezone]
            .filter(Boolean)
            .join(" · ")}
        </span>
        <div className="toolbar">
          {fields.map(([name, value]) => (
            <GlassPill key={name} tone={value ? "accent" : "neutral"}>
              {name} · {value == null ? "未知" : value ? "是" : "否"}
            </GlassPill>
          ))}
        </div>
      </div>
    </GlassCard>
  )
}

export default function OverviewView() {
  const {
    node,
    nodes,
    frameStore,
    overviewMode: mode,
    setOverviewMode: setMode,
    automatic,
    windowVisible,
    monitoredIds,
    activeInterval,
    reloadTelemetryCache,
    reloadConfig,
    toast,
    navigate,
    openAudit,
    constants,
    openEditor,
  } = useApp()
  const { data, error, loading, reload } = useOverview()
  const frame = useNodeFrame(frameStore, node?.id)
  const { telemetryTick } = frame
  const [clock, setClock] = useState(Date.now)
  useEffect(() => {
    if (!automatic || mode === "fleet") return
    const timer = window.setInterval(() => setClock(Date.now()), activeInterval * 1000)
    return () => window.clearInterval(timer)
  }, [automatic, activeInterval, mode])
  const staleAgeSec = Math.max(0, Math.floor((clock - (frame.cached?.updatedAtMs || clock)) / 1000))
  const interrupted = automatic && staleAgeSec > activeInterval * uiConfig.monitoring.interruptedPeriods
  const staleBadge = automatic && staleAgeSec > activeInterval * uiConfig.monitoring.stalePeriods && (
    <GlassPill tone="warn" role="status">
      {interrupted ? "同步中断 · 重试中" : "数据滞后 " + staleAgeSec + " 秒"}
    </GlassPill>
  )
  const { busy, run } = useAction()
  const [windowId, setWindowId] = useState<WindowId>("15m")
  const [ip, setIp] = useState<{ nodeId: string; result: IpCheckResult }>()
  const stitchedFrame = frame.telemetry[windowId]?.frame
  const probeFrame = frame.probe[windowId]?.frame
  const syncingHistory = frame.syncing?.includes("telemetry" + windowId)
  const syncingProbe = frame.syncing?.includes("probe" + windowId)
  const [probeFocus, setProbeFocus] = useState<Carrier | null>(null)

  const [targetDrawerOpen, setTargetDrawerOpen] = useState(false)
  const [deployOpen, setDeployOpen] = useState(false)
  const [deployMinimized, setDeployMinimized] = useState(false)
  const [deployInitialIds, setDeployInitialIds] = useState<string[] | undefined>(undefined)
  const [deployJob, setDeployJob] = useState<DeployJob | null>(null)

  const plotWidthRef = useRef<number>(480)
  const probePlotWidthRef = useRef<number>(720)
  const probeFollowupTimersRef = useRef<number[]>([])

  const showExits = node?.nodeRole === "nat" && node.exitAdapter?.adapterType !== "none"
  const exits = useResource(() => api.fetchNatExits({ nodeId: node!.id }), [node?.id], {
    enabled: showExits && mode === "detail",
    minIntervalMs: constants.natMinPollMs,
  })

  const container = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const element = container.current
    if (!element) return
    const observer = new ResizeObserver(([entry]) => {
      if (!entry) return
      element.toggleAttribute("data-four", entry.contentRect.width >= uiConfig.breakpoints.kpiRowMinPx)
      element.toggleAttribute("data-pair", entry.contentRect.width >= uiConfig.breakpoints.chartRowMinPx)
    })
    observer.observe(element)
    return () => observer.disconnect()
  }, [])

  useEffect(() => {
    setIp(undefined)
    setProbeFocus(null)
    setTargetDrawerOpen(false)
    probeFollowupTimersRef.current.forEach((id) => window.clearTimeout(id))
  }, [node?.id])

  const probeIds = [node?.host ? node.id : "", ...monitoredIds].filter(Boolean)
  const probeIdsKey = JSON.stringify(probeIds)
  const refreshFleetProbes = useCallback(async (syncNow = true) => {
    if (windowVisible) await frameStore.fleet(probeIds, syncNow ? "sync" : "cacheOnly")
  }, [frameStore, probeIdsKey, windowVisible])

  useEffect(() => {
    if (!windowVisible) return
    const timer = window.setTimeout(() => {
      if (mode === "probe" && node?.host) {
        void frameStore.fleet([node.id], "sync")
      } else {
        void refreshFleetProbes(automatic && mode === "fleet")
      }
    }, uiConfig.monitoring.switchDebounceMs)
    const interval = automatic && mode === "fleet" ? window.setInterval(() => {
      void refreshFleetProbes(true)
    }, uiConfig.monitoring.probeSyncMs) : undefined
    return () => { window.clearTimeout(timer); window.clearInterval(interval) }
  }, [refreshFleetProbes, automatic, mode, windowVisible, frameStore, node?.id, node?.host])

  const syncStitchedHistory = useCallback((id: string, win: WindowId, request: "cacheOnly" | "sync") =>
    frameStore.history(id, win, "telemetry", request, plotWidthRef.current), [frameStore])
  const syncProbeHistory = useCallback((id: string, win: WindowId, request: "cacheOnly" | "sync") =>
    frameStore.history(id, win, "probe", request, probePlotWidthRef.current), [frameStore])

  useEffect(() => {
    if (!node?.host || !windowVisible || mode === "fleet" || frame.awaitingFirstSample) return
    const id = node.id
    const kind = mode === "probe" ? "probe" : "telemetry"
    const refresh = mode === "probe" ? syncProbeHistory : syncStitchedHistory
    const warm = frameStore.get(id)[kind][windowId]
    if (!warm) void refresh(id, windowId, "cacheOnly")
    const timer = window.setTimeout(() => {
      const latest = frameStore.get(id)[kind][windowId]
      const interval = kind === "probe" ? uiConfig.monitoring.probeSyncMs : uiConfig.monitoring.remoteSyncMs
      const justSynced = latest && latest.syncedAt > (warm?.syncedAt ?? 0)
      const recent = kind === "probe" && latest && Date.now() - latest.syncedAt < interval
      if (!justSynced && (automatic || !warm)) void refresh(id, windowId, recent ? "cacheOnly" : "sync")
    }, uiConfig.monitoring.switchDebounceMs)
    return () => window.clearTimeout(timer)
  }, [node?.id, node?.host, mode, windowId, frame.awaitingFirstSample, automatic, windowVisible, frameStore,
      syncStitchedHistory, syncProbeHistory])

  useEffect(() => {
    if (!node?.host || mode === "fleet" || !windowVisible || frame.awaitingFirstSample) return
    const id = node.id
    if (!telemetryTick && !frame.localLinkLatency) return
    const timer = window.setTimeout(() => void frameStore.link(id), uiConfig.monitoring.switchDebounceMs)
    const interval = automatic ? window.setInterval(() => void frameStore.link(id), uiConfig.monitoring.remoteSyncMs) : undefined
    return () => { window.clearTimeout(timer); window.clearInterval(interval) }
  }, [node?.id, node?.host, mode, frameStore, automatic, windowVisible, frame.awaitingFirstSample, Boolean(telemetryTick)])

  useEffect(() => {
    if (!telemetryTick || !node?.host || !windowVisible || mode === "fleet" || frame.awaitingFirstSample) return
    const id = node.id
    const current = frameStore.get(id)
    if (mode === "detail") {
      const age = Date.now() - (current.telemetry[windowId]?.syncedAt ?? 0)
      if (!current.syncing?.includes("telemetry" + windowId)) void syncStitchedHistory(id, windowId, automatic && age >= uiConfig.monitoring.remoteSyncMs ? "sync" : "cacheOnly")
    } else if (automatic && !current.syncing?.includes("probe" + windowId) && Date.now() - (current.probe[windowId]?.syncedAt ?? 0) >= uiConfig.monitoring.probeSyncMs) {
      void syncProbeHistory(id, windowId, "sync")
    }
  }, [telemetryTick, node?.id, windowId, mode, windowVisible, automatic, frameStore, syncProbeHistory, syncStitchedHistory])

  const scheduleProbeFollowup = useCallback(
    (targetNodeId: string, win: WindowId) => {
      probeFollowupTimersRef.current.forEach((id) => window.clearTimeout(id))
      probeFollowupTimersRef.current = [2500, 6500].map((delay) =>
        window.setTimeout(() => {
          void syncProbeHistory(targetNodeId, win, "sync")
          void refreshFleetProbes(true)
        }, delay),
      )
    },
    [syncProbeHistory, refreshFleetProbes],
  )

  useEffect(
    () => () => {
      probeFollowupTimersRef.current.forEach((id) => window.clearTimeout(id))
    },
    [],
  )

  const handleTelemetryPlotWidth = useCallback((width: number) => {
    const changed = Math.abs(width - plotWidthRef.current) >= 24
    plotWidthRef.current = width
    if (changed && node) void frameStore.history(node.id, windowId, "telemetry", "reproject", width)
  }, [node?.id, windowId, frameStore])
  const handleProbePlotWidth = useCallback((width: number) => {
    const changed = Math.abs(width - probePlotWidthRef.current) >= 24
    probePlotWidthRef.current = width
    if (changed && node) void frameStore.history(node.id, windowId, "probe", "reproject", width)
  }, [node?.id, windowId, frameStore])

  const openDeployModal = useCallback((ids?: string[]) => {
    setDeployInitialIds(ids)
    setDeployMinimized(false)
    setDeployOpen(true)
  }, [])

  const windowOptions = useMemo(
    () =>
      (constants.telemetryWindows?.length ? constants.telemetryWindows : (["15m", "1h", "6h", "1d", "7d"] as WindowId[])).map(
        (w) => ({
          value: w,
          label: WINDOW_LABELS[w] ?? w,
        }),
      ),
    [constants.telemetryWindows],
  )

  const nodePill = frame.pill ?? frame.cached?.probeSummary ?? null
  const nodeCaps = nodePill?.caps ?? frame.cached?.agentCaps ?? null
  const nodeNeedsV3 = Boolean(node?.host) && nodeCaps != null && nodeCaps.status !== "ready"

  const liveMetrics = useMemo(() => (data ? metrics(data) : null), [data])

  const resourceSeries = useMemo(
    () =>
      (stitchedFrame?.series ?? [])
        .filter((s) => s.id === "cpu" || s.id === "mem")
        .map((s) => {
          if (windowId !== "15m" || !liveMetrics) return s
          const latest = s.id === "cpu" ? liveMetrics.cpu : liveMetrics.mem
          return latest != null ? { ...s, current: latest } : s
        }),
    [stitchedFrame, windowId, liveMetrics],
  )
  const networkSeries = useMemo(
    () =>
      (stitchedFrame?.series ?? [])
        .filter((s) => s.id === "rx" || s.id === "tx")
        .map((s) => {
          if (windowId !== "15m" || !liveMetrics) return s
          const latest = s.id === "rx" ? liveMetrics.rx : liveMetrics.tx
          return latest != null ? { ...s, current: latest } : s
        }),
    [stitchedFrame, windowId, liveMetrics],
  )

  const chartSourceBadge = useMemo(() => {
    if (!stitchedFrame && syncingHistory) return <GlassPill tone="neutral">同步 VPS 历史…</GlassPill>
    if (!stitchedFrame) return null
    const { source, stale, coveragePct, gaps, windowMs, bucketMs } = stitchedFrame
    const label = source === "demo" ? "v3 演示连续采集"
      : source === "local" ? "仅本机缓存" : stale ? "远端未更新 · 展示缓存" : "VPS 硬盘无缝缝合"
    const missing = coveragePct == null ? 0 : Math.round((1 - coveragePct / 100) * windowMs / bucketMs)
    const badge = <GlassPill tone={stale || source === "local" ? "warn" : "good"}>
      {label}{coveragePct != null && " · 覆盖 " + Math.round(coveragePct) + "%"}{missing > 0 && " · 缺 " + missing + " 槽"}
    </GlassPill>
    if (!gaps.length) return badge
    return (
      <details className="coverage-gaps">
        <summary>{badge}</summary>
        <ul>{gaps.map((gap, index) => (
          <li key={index}>{formatTime(gap.from)} – {formatTime(gap.to)} · {gapReasonLabel(gap.reason)}</li>
        ))}</ul>
      </details>
    )
  }, [syncingHistory, stitchedFrame])

  const storageHealth =
    frame.storageHealth ?? data?.storageHealth

  // 三网探针状态判定（就绪 / 全部不可达 / 预热中 / 未部署）
  const probeHasSamples = useMemo(() => {
    if (!probeFrame) return false
    return (
      probeFrame.carriers.ct.sample != null ||
      probeFrame.carriers.cu.sample != null ||
      probeFrame.carriers.cm.sample != null ||
      probeFrame.buckets.some((b) => b.ct || b.cu || b.cm)
    )
  }, [probeFrame])

  const probeAllUnreachable = useMemo(() => {
    if (!probeFrame || !probeHasSamples) return false
    const samples = [probeFrame.carriers.ct.sample, probeFrame.carriers.cu.sample, probeFrame.carriers.cm.sample].filter(
      Boolean,
    )
    if (!samples.length) return false
    return samples.every((s) => s!.rttAvg == null && ["timeout", "refused", "unreachable", "dnsError"].includes(s!.state))
  }, [probeFrame, probeHasSamples])

  if (!node?.host && mode !== "fleet")
    return (
      <div ref={container} className="stack overview">
        <div className="toolbar between">
          <GlassSegmented<OverviewMode>
            aria-label="总览视图"
            value={mode}
            onChange={setMode}
            options={[
              { value: "detail", label: "单节点详情" },
              { value: "probe", label: "三网探针" },
              { value: "fleet", label: "全部节点一览" },
            ]}
          />
        </div>
        <GlassCard>
          <GlassEmptyState
            icon={Server}
            title="请选择已配置主机的节点"
            description="先添加托管机器，或从导航栏进入演示模式。"
          >
            <GlassButton variant="primary" onClick={() => navigate("assets")}>
              <Server size={16} />
              管理机器
            </GlassButton>
          </GlassEmptyState>
        </GlassCard>
      </div>
    )

  return (
    <div ref={container} className="stack overview">
      <div className="toolbar between overview-mode-bar">
        <GlassSegmented<OverviewMode>
          aria-label="总览视图"
          value={mode}
          onChange={setMode}
          options={[
            {
              value: "detail",
              label: (
                <>
                  <Activity size={14} />
                  单节点详情
                </>
              ),
            },
            {
              value: "probe",
              label: (
                <>
                  <Radar size={14} />
                  三网探针
                </>
              ),
            },
            {
              value: "fleet",
              label: (
                <>
                  <LayoutGrid size={14} />
                  全部节点一览
                </>
              ),
            },
          ]}
        />

        {mode === "detail" && node && (
          <div className="toolbar quick-actions">
            <LinkPill link={frame.localLinkLatency} name={node.name} />
            <GlassButton
              variant="primary"
              loading={busy === "ip"}
              onClick={() =>
                void run(
                  "ip",
                  async () => {
                    setIp({ nodeId: node.id, result: await api.runIpcheck({ nodeId: node.id }) })
                  },
                  "已更新出口 IP 体检结果",
                )
              }
            >
              <Radar size={16} />
              出口 IP 体检
            </GlassButton>
            <GlassButton onClick={() => navigate("singbox")}>
              <Server size={15} />
              管理引擎
            </GlassButton>
            <GlassButton onClick={() => openEditor("wizard")}>
              <WandSparkles size={15} />
              从零搭建连接
            </GlassButton>
          </div>
        )}

        {mode === "probe" && node && (
          <div className="toolbar quick-actions">
            <GlassButton
              variant={nodeNeedsV3 ? "primary" : "ghost"}
              onClick={() => openDeployModal([node.id])}
            >
              <Rocket size={15} />
              {nodeNeedsV3 ? "部署 v3 探针守护" : "更新 / 管理 v3"}
            </GlassButton>
            <GlassButton onClick={() => setTargetDrawerOpen(true)}>
              <SlidersHorizontal size={15} />
              目标设置与测速
            </GlassButton>
            <GlassButton
              variant="ghost"
              loading={syncingProbe}
              onClick={() => void syncProbeHistory(node.id, windowId, "sync")}
            >
              <RefreshCw size={14} />
              刷新探针
            </GlassButton>
          </div>
        )}
      </div>

      {mode === "fleet" ? (
        <FleetOverview
          onOpenDeploy={openDeployModal}
          onRefreshFleetProbes={() => refreshFleetProbes(true)}
        />
      ) : mode === "probe" && node ? (
        <div className={interrupted ? "stack probe-tab stale-chart" : "stack probe-tab"}>
          {nodeCaps?.status === "ready" && nodeCaps.updateAvailable && (
            <GlassNoticeBanner
              tone="warn"
              message="检测到该节点仍运行旧版 v3 守护（可能导致周期重启与抖动无法计算），建议一键原地升级"
              actionLabel="一键升级"
              onRetry={() => openDeployModal([node.id])}
            />
          )}
          <div className="toolbar between history-toolbar">
            <div className="row">
              <GlassSegmented<WindowId>
                aria-label="三网探针时间窗"
                value={windowId}
                onChange={setWindowId}
                options={windowOptions}
              />
              {staleBadge}
              {syncingProbe && !probeFrame ? (
                <GlassPill tone="neutral">读取三网历史…</GlassPill>
              ) : probeFrame ? (
                <GlassPill tone={probeFrame.stale ? "warn" : "good"}>
                  {probeFrame.source === "demo"
                    ? "v3 演示三网数据"
                    : probeFrame.stale
                      ? "展示本机缓存"
                      : `三网探针 · 覆盖 ${Math.round(probeFrame.coveragePct ?? 0)}%`}
                </GlassPill>
              ) : null}
            </div>
            <LinkPill link={frame.localLinkLatency} name={node.name} />
            {nodeCaps && (
              <span className="muted probe-caps-meta">
                守护状态：{nodeCaps.status === "ready" ? "v3 运行中" : nodeCaps.status === "legacy" ? "v2 兼容（待升 v3）" : "未安装 v3"}
                {nodeCaps.supervisor && nodeCaps.supervisor !== "none" ? ` · ${nodeCaps.supervisor}` : ""}
              </span>
            )}
          </div>

          {storageHealth && (
            <GlassCard className="toolbar between probe-storage-strip">
              <span className="row probe-storage-items">
                <Database size={14} /> v3 探针存储 {formatBytes(storageHealth.v3ProbeBytes)}
                <span>保留 {storageHealth.retentionDays} 天</span>
                <span>最近写入 {storageHealth.v3ProbeLastWriteSec
                  ? formatRelativeAge(storageHealth.v3ProbeLastWriteSec * 1000)
                  : storageHealth.lastWriteAgeSec != null ? storageHealth.lastWriteAgeSec + " 秒前" : "—"}</span>
                {probeFrame?.storage && <span>本月探针流量 {formatBytes(probeFrame.storage.budget.usedBytes)} / {formatBytes(probeFrame.storage.budget.limitBytes)}</span>}
              </span>
              <GlassButton variant="ghost" onClick={() => openAudit({ section: "maintenance" }, node.id)}>
                管理 <ArrowRight size={14} />
              </GlassButton>
            </GlassCard>
          )}
          {probeAllUnreachable && (
            <GlassNoticeBanner
              tone="warn"
              message="当前三网探针目标全部不可达（可能为目标端禁 Ping、防火墙拦截或端口未开放），建议切换目标并运行 3 秒对比测速。"
              actionLabel="目标设置与测速"
              onRetry={() => setTargetDrawerOpen(true)}
            />
          )}

          {frame.awaitingFirstSample ? <WaitingChart automatic={automatic} /> : !probeHasSamples && nodeNeedsV3 ? (
            <GlassCard>
              <GlassEmptyState
                icon={Radar}
                title={nodeCaps?.status === "legacy" ? "升级 v3 独立守护以启用三网质量探针" : "尚未部署 v3 遥测与三网探针守护"}
                description="v3 守护独立于 sing-box 与成员账本运行，30 秒无缝采集 CPU/内存/吞吐/内核 TCP 重传，并自动控制月探针流量 < 20 MB、VPS 硬盘占用 ≤ 4 MiB。"
              >
                <div className="row">
                  <GlassButton variant="primary" onClick={() => openDeployModal([node.id])}>
                    <Rocket size={15} />
                    一键经 SSH 原子部署 v3 守护
                  </GlassButton>
                  <GlassButton onClick={() => setTargetDrawerOpen(true)}>
                    <SlidersHorizontal size={15} />
                    预先编辑三网目标
                  </GlassButton>
                </div>
              </GlassEmptyState>
            </GlassCard>
          ) : probeFrame && (probeHasSamples || nodeCaps?.status === "ready") ? (
            <>
              <GlassProbeChart
                frame={probeFrame}
                focus={probeFocus}
                onFocusChange={setProbeFocus}
                onPlotWidthChange={handleProbePlotWidth}
              />
            </>
          ) : (
            <GlassCard>
              <GlassEmptyState
                icon={Radar}
                title={syncingProbe ? "正在读取三网质量探针数据…" : "v3 探针已就绪，等待首轮采样（≤ 60s）"}
                description="你可以直接打开目标抽屉运行 3 秒即时对比测速，或稍后刷新。"
              >
                <GlassButton variant="primary" onClick={() => setTargetDrawerOpen(true)}>
                  <SlidersHorizontal size={15} />
                  打开目标设置与 3 秒测速
                </GlassButton>
              </GlassEmptyState>
            </GlassCard>
          )}
        </div>
      ) : (
        node && (
          <>
            {error && (
              <GlassNoticeBanner
                message={(data ? "上次采样未更新 · 当前展示本机缓存 · " : "") + error}
                onRetry={reload}
              />
            )}
            {storageHealth && storageHealth.guardStatus !== "ok" && (
              <GlassNoticeBanner
                tone={
                  storageHealth.guardStatus === "low_disk_guard" || storageHealth.guardStatus === "stale"
                    ? "danger"
                    : "warn"
                }
                message={`VPS 存储监测：${storageHealth.guardMessage}`}
                actionLabel="前往治理"
                onRetry={() => openAudit({ section: "maintenance" })}
              />
            )}
            {ip?.nodeId === node.id && <IpReport result={ip.result} />}
            {frame.awaitingFirstSample ? (
              <div className="overview-pair">
                <WaitingChart automatic={automatic} />
                <WaitingChart automatic={automatic} />
              </div>
            ) : data ? (
              <>
                <Indicators data={data} node={node} exits={exits.data} />
                <div className="toolbar between history-toolbar">
                  <div className="row">
                    <GlassSegmented<WindowId>
                      aria-label="历史时间窗"
                      value={windowId}
                      onChange={setWindowId}
                      options={windowOptions}
                    />
                    {chartSourceBadge}
                    {staleBadge}
                  </div>
                  <div className="row history-toolbar-right">
                    <GlassTriCarrierPill pill={nodePill} compact onClick={() => setMode("probe")} />
                    {nodeNeedsV3 && (
                      <GlassButton variant="ghost" onClick={() => openDeployModal([node.id])}>
                        <Rocket size={14} />
                        升级 v3 守护
                      </GlassButton>
                    )}
                    <GlassButton
                      variant="ghost"
                      loading={syncingHistory}
                      onClick={() => void syncStitchedHistory(node.id, windowId, "sync")}
                    >
                      <RefreshCw size={14} />
                      刷新历史
                    </GlassButton>
                  </div>
                </div>
                <div className={interrupted ? "overview-pair stale-chart" : "overview-pair"}>
                  <GlassTelemetryChart
                    title="系统资源"
                    icon={Activity}
                    mode="area"
                    series={resourceSeries}
                    startMs={stitchedFrame?.startMs ?? Date.now() - 15 * 60_000}
                    endMs={stitchedFrame?.endMs ?? Date.now()}
                    bucketMs={stitchedFrame?.bucketMs ?? 30_000}
                    gaps={stitchedFrame?.gaps ?? []}
                    sources={stitchedFrame?.sources}
                    maximum={100}
                    valueFormat={percentText}
                    ariaLabel="系统资源趋势图：CPU 与内存占用百分比"
                    onPlotWidthChange={handleTelemetryPlotWidth}
                  />
                  <GlassTelemetryChart
                    title="网络吞吐"
                    icon={Signal}
                    mode="mirror"
                    defaultShowPeak
                    series={networkSeries}
                    startMs={stitchedFrame?.startMs ?? Date.now() - 15 * 60_000}
                    endMs={stitchedFrame?.endMs ?? Date.now()}
                    bucketMs={stitchedFrame?.bucketMs ?? 30_000}
                    gaps={stitchedFrame?.gaps ?? []}
                    sources={stitchedFrame?.sources}
                    summary={stitchedFrame?.summary}
                    valueFormat={formatRate}
                    ariaLabel="网络吞吐双向镜面趋势图：下行向上，上行向下"
                    onPlotWidthChange={handleTelemetryPlotWidth}
                  />
                </div>
                <MembersPreview data={data} node={node} />
              </>
            ) : (
              (loading || !error) && (
                <GlassCard className="waiting-chart">
                  <span role="status">正在读取节点指标…</span>
                </GlassCard>
              )
            )}
            {showExits && <Exits node={node} resource={exits} />}
            {data && <Telemetry data={data} />}
          </>
        )
      )}

      {node && (
        <GlassProbeTargetDrawer
          key={node.id}
          open={targetDrawerOpen}
          node={node}
          onClose={() => setTargetDrawerOpen(false)}
          onSaved={() => {
            void reloadConfig().catch((error) => toast(errorMessage(error), "warn"))
            void syncProbeHistory(node.id, windowId, "sync")
            void refreshFleetProbes(true)
            scheduleProbeFollowup(node.id, windowId)
          }}
          onOpenDeploy={() => openDeployModal([node.id])}
        />
      )}

      <AgentDeployModal
        open={deployOpen && !deployMinimized}
        nodes={nodes}
        initialNodeIds={deployInitialIds}
        activeJob={deployJob}
        onJobChange={setDeployJob}
        onMinimize={() => setDeployMinimized(true)}
        onClose={() => {
          setDeployOpen(false)
          setDeployMinimized(false)
        }}
        onCompletedRefresh={() => {
          void reloadTelemetryCache()
          void refreshFleetProbes(true)
          if (node?.id) {
            void syncStitchedHistory(node.id, windowId, "sync")
            void syncProbeHistory(node.id, windowId, "sync")
            scheduleProbeFollowup(node.id, windowId)
          }
        }}
      />

      {deployMinimized && deployJob && (
        <FloatingDeployPill
          job={deployJob}
          onExpand={() => {
            setDeployMinimized(false)
            setDeployOpen(true)
          }}
        />
      )}
    </div>
  )
}
