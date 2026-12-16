import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react"
import {
  Activity,
  ArrowDown,
  ArrowUp,
  ArrowUpRight,
  Cable,
  Check,
  ChevronRight,
  CircleUserRound,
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
  Router,
  Server,
  ShieldAlert,
  ShieldCheck,
  Signal,
  Trash2,
  Users,
  Waypoints,
  WandSparkles,
  Zap,
} from "lucide-react"
import {
  GlassButton,
  GlassCard,
  GlassDualAreaChart,
  GlassEmptyState,
  GlassNoticeBanner,
  GlassPill,
  GlassProgressBar,
  GlassRingCard,
  GlassSegmented,
  type Tone,
} from "../components/glass"
import { uiConfig } from "../config/uiConfig"
import { useAction, useApp, useResource } from "../context/AppContext"
import { api } from "../services/api"
import type {
  AuditSnapshot,
  IpCheckResult,
  JsonValue,
  ManagedNode,
  MemberSharingAssessment,
  NatExits,
  NatLatencyResult,
  NodeHistoryResult,
  Overview,
} from "../types/ipc"
import {
  formatBytes,
  formatRate,
  formatRelativeAge,
  formatRtt,
  formatTime,
  metrics,
  rttTone,
  type Sample,
} from "../utils/format"
import "./overview.css"

type OverviewMode = "detail" | "fleet"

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

function riskTone(level?: MemberSharingAssessment["riskLevel"]): Tone {
  if (level === "high" || level === "recent_shared") return "danger"
  if (level === "dual_stack" || level === "roaming") return "warn"
  if (level === "normal") return "good"
  return "neutral"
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

interface Member {
  name: string
  connections: number
  up: number
  down: number
  sourceIps: string[]
  sharing?: MemberSharingAssessment
}

function stringArray(value: JsonValue | undefined): string[] {
  return Array.isArray(value) ? value.filter((item): item is string => typeof item === "string" && !!item) : []
}

function membersOf(live: JsonValue | undefined, audit?: AuditSnapshot): Member[] {
  const members = record(record(live).members)
  const rows = new Map<string, Member>()
  for (const [name, raw] of Object.entries(members)) {
    const item = record(raw)
    rows.set(name, {
      name,
      connections: numeric(item.activeConnections) ?? 0,
      up: numeric(item.upload) ?? 0,
      down: numeric(item.download) ?? 0,
      sourceIps: stringArray(item.sourceIPs),
      sharing: audit?.memberSharing?.[name],
    })
  }
  if (!rows.size && audit) {
    for (const name of audit.configuredUsers ?? [])
      rows.set(name, { name, connections: 0, up: 0, down: 0, sourceIps: [], sharing: audit.memberSharing?.[name] })
    for (const conn of audit.connections) {
      const item = rows.get(conn.user) ?? {
        name: conn.user,
        connections: 0,
        up: 0,
        down: 0,
        sourceIps: [],
        sharing: audit.memberSharing?.[conn.user],
      }
      item.connections++
      item.up += conn.upload
      item.down += conn.download
      if (conn.sourceIp && !item.sourceIps.includes(conn.sourceIp)) item.sourceIps.push(conn.sourceIp)
      rows.set(conn.user, item)
    }
    for (const [name, summary] of Object.entries(audit.userSummary ?? {})) {
      rows.set(name, {
        name,
        connections: summary.activeConnections,
        up: summary.upload,
        down: summary.download,
        sourceIps: summary.sourceIPs ?? [],
        sharing: audit.memberSharing?.[name],
      })
    }
  } else if (audit?.memberSharing) {
    for (const [name, assessment] of Object.entries(audit.memberSharing)) {
      const existing = rows.get(name)
      if (existing) {
        existing.sharing = assessment
        if (!existing.sourceIps.length && assessment.activeIps.length) existing.sourceIps = assessment.activeIps
      }
    }
  }
  return Array.from(rows.values()).sort((a, b) => {
    const riskRank = (m: Member) =>
      m.sharing?.riskLevel === "high" || m.sourceIps.length >= 2
        ? 3
        : m.sharing?.riskLevel === "recent_shared"
          ? 2
          : m.connections > 0
            ? 1
            : 0
    return riskRank(b) - riskRank(a) || b.down + b.up - a.down - a.up
  })
}

function memberBadge(member: Member, subnetThreshold: number): { text: string; tone: Tone; pulse: boolean } {
  if (member.sharing) {
    return {
      text: member.sharing.riskLabel,
      tone: riskTone(member.sharing.riskLevel),
      pulse: member.sharing.riskLevel === "high",
    }
  }
  const uniqueIps = member.sourceIps.length
  if (uniqueIps >= subnetThreshold) {
    return { text: `疑似共用 · ${uniqueIps} IP 并发`, tone: "danger", pulse: true }
  }
  if (uniqueIps === 1 || member.connections > 0) {
    return { text: uniqueIps ? `单点在线 · 1 IP` : `${member.connections} 条连接`, tone: "good", pulse: false }
  }
  return { text: "离线", tone: "neutral", pulse: false }
}

function Members({ data, node }: { data: Overview; node: ManagedNode }) {
  const { navigate, constants } = useApp()
  const audit = useResource(() => api.fetchAudit({ nodeId: node.id }), [node.id], { enabled: !data.memberLive })
  const members = membersOf(data.memberLive, audit.data)
  const total = members.reduce((sum, item) => sum + item.up + item.down, 0)
  const online = members.filter((item) => item.connections || item.sourceIps.length).length
  const flaggedCount =
    data.sharingSummary
      ? data.sharingSummary.highRiskMembers + data.sharingSummary.recentSharedMembers
      : members.filter(
          (m) =>
            m.sharing?.riskLevel === "high" ||
            m.sharing?.riskLevel === "recent_shared" ||
            m.sourceIps.length >= constants.memberSharingSubnetThreshold,
        ).length
  return (
    <GlassCard className="stack">
      <div className="toolbar between">
        <h2 className="row">
          <Users size={18} />
          成员实时流量与防共用
          <GlassPill tone="good">{online} 人在线</GlassPill>
          {flaggedCount > 0 && (
            <GlassPill tone="danger" pulse>
              <ShieldAlert size={12} />
              {flaggedCount} 人疑似共用
            </GlassPill>
          )}
        </h2>
        <GlassButton variant="ghost" onClick={() => navigate("audit")}>
          防共用详情与审计
          <ArrowUpRight size={15} />
        </GlassButton>
      </div>
      {node.topologyRole === "landing" && (
        <p className="muted overview-hint">
          当前为落地节点：经前置中转进入的连接会聚合为中转机 IP，核查终端共用请优先查看前置/直连入口节点。
        </p>
      )}
      {audit.error && <GlassNoticeBanner message={audit.error} onRetry={audit.reload} />}
      {members.length ? (
        <div className="member-grid">
          {members.map((member) => {
            const share = total ? ((member.up + member.down) / total) * 100 : 0
            const badge = memberBadge(member, constants.memberSharingSubnetThreshold)
            const ips = member.sharing?.activeIps.length ? member.sharing.activeIps : member.sourceIps
            return (
              <button
                type="button"
                className={`subcard live-member stack${badge.tone === "danger" ? " is-flagged" : ""}`}
                key={member.name}
                onClick={() => navigate("audit", member.name)}
              >
                <span className="row">
                  <CircleUserRound size={20} />
                  <b className="truncate">{member.name || "未识别成员"}</b>
                  <GlassPill tone={badge.tone} pulse={badge.pulse}>
                    {badge.text}
                  </GlassPill>
                  <ChevronRight size={15} />
                </span>
                <span className="row between">
                  <span className="row">
                    <ArrowDown size={13} />
                    {formatBytes(member.down)}
                    <ArrowUp size={13} />
                    {formatBytes(member.up)}
                  </span>
                  <b>{percentText(share)}</b>
                </span>
                <GlassProgressBar value={share} tone={badge.tone === "danger" ? "danger" : "accent"} />
                <span className="row between live-member-foot muted">
                  <span className="truncate" title={ips.join(", ")}>
                    {ips.length
                      ? `来源 IP: ${ips.slice(0, 2).join(" · ")}${ips.length > 2 ? ` +${ips.length - 2}` : ""}`
                      : `${member.connections} 条连接 · 暂无活跃 IP`}
                  </span>
                  {member.sharing && member.sharing.distinctSubnets24h > 1 && (
                    <span>24h {member.sharing.distinctSubnets24h} 网段</span>
                  )}
                </span>
              </button>
            )
          })}
        </div>
      ) : (
        !audit.error && (
          <GlassEmptyState
            title={
              audit.loading ? "正在读取成员" : audit.data?.enabled === false ? "连接审计未开启" : "暂无成员连接"
            }
            icon={Users}
          />
        )
      )}
    </GlassCard>
  )
}

function FleetOverview({ onSelectDetail }: { onSelectDetail: (nodeId: string) => void }) {
  const { nodes, telemetryCache, applyOverviewScan, clearTelemetryCache, confirm, navigate, selectNode } = useApp()
  const { busy, run } = useAction()
  const [probingNodeId, setProbingNodeId] = useState<string | null>(null)

  async function scanAll() {
    await run(
      "scan-all",
      async () => {
        const rows = await api.scanAllNodesOverview()
        applyOverviewScan(rows)
        const okCount = rows.filter((r) => r.ok).length
        return { ok: true, message: `已完成全节点检测（${okCount}/${rows.length} 在线）` }
      },
      "全部节点检测已更新",
    )
  }

  async function scanOne(target: ManagedNode) {
    setProbingNodeId(target.id)
    try {
      const ov = await api.fetchOverview({ nodeId: target.id })
      applyOverviewScan([
        {
          nodeId: target.id,
          nodeName: target.name,
          nodeRole: target.nodeRole,
          host: target.host,
          isPrimary: target.isPrimary,
          ok: true,
          error: null,
          checkedAtMs: Date.now(),
          overview: ov,
          sharing: ov.sharingSummary ?? null,
          storageHealth: ov.storageHealth ?? null,
        },
      ])
    } catch (reason) {
      applyOverviewScan([
        {
          nodeId: target.id,
          nodeName: target.name,
          nodeRole: target.nodeRole,
          host: target.host,
          isPrimary: target.isPrimary,
          ok: false,
          error: reason instanceof Error ? reason.message : String(reason),
          checkedAtMs: Date.now(),
          overview: null,
          sharing: null,
          storageHealth: null,
        },
      ])
    } finally {
      setProbingNodeId(null)
    }
  }

  async function handleClearCache() {
    const ok = await confirm({
      title: "清空全部本机缓存快照？",
      message: "仅清空本机保存的上次检测快照与本地历史缓存，不影响 VPS 硬盘历史或 config.json 配置。",
      confirmLabel: "清空本机缓存",
      danger: true,
    })
    if (!ok) return
    await run("clear-cache", () => clearTelemetryCache(null), "本机监控缓存已清空")
  }

  const rows = nodes.map((item) => {
    const cached = telemetryCache.nodes[item.id]
    const ov = cached?.overview ?? undefined
    const active = ov?.singbox?.active ?? ov?.service?.status === "active"
    const rtt = ov?.sshLatencyMs ?? ov?.rttMs
    const m = ov ? metrics(ov) : undefined
    const traffic = ov ? totalTraffic(ov, item) : undefined
    const sharing = cached?.sharing ?? ov?.sharingSummary
    const flagged = (sharing?.highRiskMembers ?? 0) + (sharing?.recentSharedMembers ?? 0)
    return { item, cached, ov, active, rtt, m, traffic, sharing, flagged }
  })

  const onlineNodes = rows.filter((r) => r.ov && !r.cached?.lastError).length
  const riskNodes = rows.filter((r) => r.flagged > 0).length
  const storageAlertNodes = rows.filter(
    (r) =>
      r.cached?.storageHealth &&
      ["low_disk_guard", "stale", "near_limit"].includes(r.cached.storageHealth.guardStatus),
  ).length

  return (
    <div className="stack fleet-view">
      <GlassCard className="toolbar between fleet-summary">
        <div className="row fleet-pills">
          <GlassPill tone="accent">共 {nodes.length} 台托管节点</GlassPill>
          <GlassPill tone={onlineNodes ? "good" : "neutral"}>{onlineNodes} 台已有快照</GlassPill>
          {riskNodes > 0 && (
            <GlassPill tone="danger" pulse>
              <ShieldAlert size={12} />
              {riskNodes} 台存在疑似共用
            </GlassPill>
          )}
          {storageAlertNodes > 0 && <GlassPill tone="warn">{storageAlertNodes} 台存储告警</GlassPill>}
          <span className="muted fleet-cache-meta">
            <Database size={13} />
            本机缓存 {formatBytes(telemetryCache.cacheBytes)}
          </span>
        </div>
        <div className="row fleet-actions">
          <GlassButton variant="ghost" disabled={!!busy} onClick={() => void handleClearCache()}>
            <Trash2 size={14} />
            清空缓存
          </GlassButton>
          <GlassButton variant="primary" loading={busy === "scan-all"} disabled={!!busy} onClick={() => void scanAll()}>
            <RefreshCw size={15} />
            立刻全部检测
          </GlassButton>
        </div>
      </GlassCard>

      {rows.length ? (
        <div className="stack fleet-list">
          {rows.map(({ item, cached, ov, active, rtt, m, traffic, sharing, flagged }) => {
            const hasErr = Boolean(cached?.lastError)
            const statusTone: Tone = hasErr ? "danger" : !ov ? "neutral" : active ? "good" : "warn"
            const statusText = hasErr
              ? "连接失败"
              : !ov
                ? "尚未检测"
                : active
                  ? "sing-box 运行中"
                  : "sing-box 未运行"
            return (
              <GlassCard key={item.id} className={`fleet-row${flagged > 0 ? " is-flagged" : ""}`}>
                <div className="fleet-col-main">
                  <div className="row">
                    <Server size={16} />
                    <strong className="truncate" title={item.name}>
                      {item.name}
                    </strong>
                    <GlassPill>{item.isPrimary ? "主 VPS" : item.nodeRole.toUpperCase()}</GlassPill>
                  </div>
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
                  <GlassPill tone={statusTone} pulse={!hasErr && Boolean(active)}>
                    {statusText}
                  </GlassPill>
                  <span className="muted row fleet-age">
                    <Clock3 size={12} />
                    {cached?.updatedAtMs
                      ? `${formatRelativeAge(cached.updatedAtMs)} (${formatTime(cached.updatedAtMs)})`
                      : "暂无快照"}
                  </span>
                </div>

                <div className="fleet-col-metric">
                  <GlassPill tone={rttTone(rtt)}>{formatRtt(rtt)}</GlassPill>
                  <span className="muted">
                    {m
                      ? `CPU ${m.cpu != null ? percentText(m.cpu) : "—"} · 内存 ${m.mem != null ? percentText(m.mem) : "—"}`
                      : "等待指标"}
                  </span>
                </div>

                <div className="fleet-col-traffic">
                  <div className="row between">
                    <span className="muted">{traffic?.title ?? "流量配额"}</span>
                    <b>{traffic?.percent != null ? percentText(traffic.percent) : "—"}</b>
                  </div>
                  <GlassProgressBar
                    value={traffic?.percent ?? 0}
                    tone={
                      (traffic?.percent ?? 0) >= uiConfig.thresholds.trafficWarnPct
                        ? "warn"
                        : "accent"
                    }
                  />
                  <span className="muted truncate">{traffic?.caption ?? "未检测"}</span>
                </div>

                <div className="fleet-col-members">
                  {flagged > 0 ? (
                    <GlassPill tone="danger" pulse>
                      <ShieldAlert size={12} />
                      疑似共用 ({flagged})
                    </GlassPill>
                  ) : sharing ? (
                    <GlassPill tone={sharing.onlineMembers ? "good" : "neutral"}>
                      {sharing.onlineMembers} 人在线
                    </GlassPill>
                  ) : (
                    <GlassPill tone="neutral">成员未采样</GlassPill>
                  )}
                  {cached?.storageHealth && cached.storageHealth.guardStatus !== "ok" && (
                    <span className="muted truncate" title={cached.storageHealth.guardMessage}>
                      {cached.storageHealth.guardStatus === "legacy_v1"
                        ? "账本可升级 v2"
                        : cached.storageHealth.guardStatus === "inactive"
                          ? "离线历史未开"
                          : "存储需关注"}
                    </span>
                  )}
                </div>

                <div className="fleet-col-actions row">
                  <GlassButton
                    variant="ghost"
                    loading={probingNodeId === item.id}
                    disabled={!item.host || !!busy || probingNodeId === item.id}
                    onClick={() => void scanOne(item)}
                  >
                    <RefreshCw size={14} />
                    检测
                  </GlassButton>
                  <GlassButton
                    variant="secondary"
                    onClick={() => {
                      selectNode(item.id)
                      onSelectDetail(item.id)
                    }}
                  >
                    详情
                    <ChevronRight size={14} />
                  </GlassButton>
                </div>
              </GlassCard>
            )
          })}
        </div>
      ) : (
        <GlassEmptyState
          icon={Server}
          title="尚未添加托管节点"
          description="前往资产管理添加机器，即可在此一屏巡检所有节点状态与历史快照。"
        >
          <GlassButton variant="primary" onClick={() => navigate("assets")}>
            管理机器
          </GlassButton>
        </GlassEmptyState>
      )}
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
  const { overview, node, samples, navigate, constants, openEditor, telemetryCache } = useApp()
  const { data, error, loading, reload } = overview
  const { busy, run } = useAction()
  const [mode, setMode] = useState<OverviewMode>("detail")
  const [ip, setIp] = useState<IpCheckResult>()
  const [historyHours, setHistoryHours] = useState<number>(0)
  const [remoteHistory, setRemoteHistory] = useState<NodeHistoryResult>()
  const [loadingHistory, setLoadingHistory] = useState(false)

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
    if (!node?.id || !node.host || historyHours === 0) {
      setRemoteHistory(undefined)
      return
    }
    let cancelled = false
    setLoadingHistory(true)
    api
      .fetchNodeHistory({ nodeId: node.id, hours: historyHours })
      .then((res) => {
        if (!cancelled) setRemoteHistory(res)
      })
      .catch(() => {
        if (!cancelled) setRemoteHistory(undefined)
      })
      .finally(() => {
        if (!cancelled) setLoadingHistory(false)
      })
    return () => {
      cancelled = true
    }
  }, [node?.id, node?.host, historyHours])

  const historyOptions = useMemo(() => {
    const labelFor = (h: number) => (h >= 24 ? (h === 168 ? "7天" : `${h / 24}天`) : `${h}小时`)
    return [
      { value: 0, label: "实时" },
      ...constants.remoteHistoryAllowedHours.map((h) => ({ value: h, label: labelFor(h) })),
    ]
  }, [constants.remoteHistoryAllowedHours])

  const chartSamples: Sample[] = useMemo(() => {
    if (historyHours === 0) return samples
    if (remoteHistory?.samples.length) return remoteHistory.samples
    const cutoff = Date.now() - historyHours * 3_600_000
    return samples.filter((s) => s.time >= cutoff)
  }, [historyHours, remoteHistory, samples])

  const gapBreakMs = useMemo(() => {
    if (historyHours === 0) return constants.telemetryGapBreakMs
    // 远端 1 分钟采样及长窗口降采样：正常步长内保持连续，真正掉线/停采断档明确断开
    return Math.max(constants.telemetryGapBreakMs * 2, Math.round((historyHours * 3_600_000) / 36))
  }, [constants.telemetryGapBreakMs, historyHours])

  const chartSourceBadge = useMemo(() => {
    if (historyHours === 0) {
      const cached = node ? telemetryCache.nodes[node.id] : undefined
      return cached?.updatedAtMs ? (
        <GlassPill tone="neutral">实时 · 缓存 {formatRelativeAge(cached.updatedAtMs)}</GlassPill>
      ) : null
    }
    if (loadingHistory) return <GlassPill tone="neutral">读取 VPS 历史…</GlassPill>
    if (remoteHistory?.source === "remote" || remoteHistory?.source === "merged") {
      return <GlassPill tone="good">VPS 硬盘历史 · {chartSamples.length} 点</GlassPill>
    }
    return <GlassPill tone="warn">仅本机缓存 · 开启 v2 守护可离线记录</GlassPill>
  }, [historyHours, loadingHistory, remoteHistory, chartSamples.length, node, telemetryCache.nodes])

  const storageHealth = data?.storageHealth ?? remoteHistory?.storageHealth ?? (node ? telemetryCache.nodes[node.id]?.storageHealth : undefined)

  if (!node?.host && mode === "detail")
    return (
      <div ref={container} className="stack overview">
        <div className="toolbar between">
          <GlassSegmented<OverviewMode>
            aria-label="总览视图"
            value={mode}
            onChange={setMode}
            options={[
              { value: "detail", label: "单节点详情" },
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
            <GlassButton
              variant="primary"
              loading={busy === "ip"}
              onClick={() =>
                void run(
                  "ip",
                  async () => {
                    setIp(await api.runIpcheck({ nodeId: node.id }))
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
            <GlassButton onClick={() => navigate("audit")}>
              <Activity size={15} />
              流量审计
            </GlassButton>
            <GlassButton onClick={() => navigate("users")}>
              <Users size={15} />
              管理成员
            </GlassButton>
            <GlassButton onClick={() => openEditor("wizard")}>
              <WandSparkles size={15} />
              从零搭建连接
            </GlassButton>
          </div>
        )}
      </div>

      {mode === "fleet" ? (
        <FleetOverview onSelectDetail={() => setMode("detail")} />
      ) : (
        node && (
          <>
            {error && <GlassNoticeBanner message={(data ? "上次采样未更新 · 当前展示本机缓存 · " : "") + error} onRetry={reload} />}
            {storageHealth && storageHealth.guardStatus !== "ok" && (
              <GlassNoticeBanner
                tone={
                  storageHealth.guardStatus === "low_disk_guard" || storageHealth.guardStatus === "stale"
                    ? "danger"
                    : "warn"
                }
                message={`VPS 存储监测：${storageHealth.guardMessage}`}
                actionLabel="前往治理"
                onRetry={() => navigate("audit")}
              />
            )}
            {ip && <IpReport result={ip} />}
            {data ? (
              <>
                <Indicators data={data} node={node} exits={exits.data} />
                <div className="toolbar between history-toolbar">
                  <div className="row">
                    <GlassSegmented<number>
                      aria-label="历史时间窗"
                      value={historyHours}
                      onChange={setHistoryHours}
                      options={historyOptions}
                    />
                    {chartSourceBadge}
                  </div>
                  {historyHours > 0 && (
                    <GlassButton
                      variant="ghost"
                      loading={loadingHistory}
                      onClick={() => {
                        setLoadingHistory(true)
                        api
                          .fetchNodeHistory({ nodeId: node.id, hours: historyHours })
                          .then(setRemoteHistory)
                          .finally(() => setLoadingHistory(false))
                      }}
                    >
                      <RefreshCw size={14} />
                      刷新历史
                    </GlassButton>
                  )}
                </div>
                <div className="overview-pair">
                  <GlassDualAreaChart
                    title="系统资源"
                    icon={Activity}
                    samples={chartSamples}
                    gapBreakMs={gapBreakMs}
                    maximum={100}
                    format={percentText}
                    series={[
                      { key: "cpu", label: "CPU", color: "var(--accent)" },
                      { key: "mem", label: "内存", color: "var(--series-2)" },
                    ]}
                  />
                  <GlassDualAreaChart
                    title="网络吞吐"
                    icon={Signal}
                    samples={chartSamples}
                    gapBreakMs={gapBreakMs}
                    format={formatRate}
                    series={[
                      { key: "rx", label: "下行", color: "var(--accent)" },
                      { key: "tx", label: "上行", color: "var(--aqua)" },
                    ]}
                  />
                </div>
                <Members data={data} node={node} />
              </>
            ) : (
              loading && (
                <GlassCard>
                  <GlassEmptyState icon={Activity} title="正在读取节点指标…" />
                </GlassCard>
              )
            )}
            {showExits && <Exits node={node} resource={exits} />}
            {data && <Telemetry data={data} />}
          </>
        )
      )}
    </div>
  )
}
