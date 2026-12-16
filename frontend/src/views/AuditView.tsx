import { useEffect, useMemo, useState } from "react"
import {
  Activity,
  ArrowDownLeft,
  ArrowRight,
  ArrowUpRight,
  BookOpen,
  Cable,
  Check,
  CircleUserRound,
  Clock3,
  Database,
  Filter,
  Globe,
  HardDrive,
  Pause,
  Play,
  Radar,
  RefreshCw,
  Search,
  ShieldAlert,
  ShieldCheck,
  Trash2,
  Unplug,
  Users,
} from "lucide-react"
import {
  GlassButton,
  GlassCard,
  GlassEmptyState,
  GlassNoticeBanner,
  GlassPill,
  GlassProgressBar,
  GlassSegmented,
  type Tone,
} from "../components/glass"
import { useAction, useApp, useResource } from "../context/AppContext"
import { uiConfig } from "../config/uiConfig"
import { api } from "../services/api"
import type {
  AuditSnapshot,
  FlaggedConnection,
  HopLatency,
  MemberSharingAssessment,
  OperationResult,
  StorageHealth,
} from "../types/ipc"
import {
  formatBytes,
  formatDateTime,
  formatRate,
  formatRelativeAge,
  formatRtt,
  formatTime,
  rttTone,
} from "../utils/format"
import "./audit.css"

type ConnectionFilter = "all" | "active" | "risk"
type ConnectionSort = "recent" | "traffic" | "member"
interface MemberTraffic {
  name: string
  upload: number
  download: number
  todayUp: number
  todayDown: number
  recorded: boolean
  connections: number
  upBps: number
  downBps: number
  sharing?: MemberSharingAssessment
}

// Python/POSIX 账本保存 monthUp/monthDown，内存演示及旧版本保存 upload/download。
function ledgerBytes(value: unknown, current: string, legacy: string): number {
  if (!value || typeof value !== "object") return 0
  const fields = value as Record<string, unknown>
  const number = fields[current] ?? fields[legacy]
  return typeof number === "number" && Number.isFinite(number) ? Math.max(0, number) : 0
}

function sharingTone(level?: MemberSharingAssessment["riskLevel"]): Tone {
  if (level === "high" || level === "recent_shared") return "danger"
  if (level === "dual_stack" || level === "roaming") return "warn"
  if (level === "normal") return "good"
  return "neutral"
}

function storageTone(status?: StorageHealth["guardStatus"]): Tone {
  if (status === "ok") return "good"
  if (status === "low_disk_guard" || status === "stale") return "danger"
  if (status === "near_limit" || status === "legacy_v1") return "warn"
  return "neutral"
}

function storageLabel(status?: StorageHealth["guardStatus"]): string {
  switch (status) {
    case "ok":
      return "守护与存储正常"
    case "near_limit":
      return "接近容量上限"
    case "low_disk_guard":
      return "低盘保护已触发"
    case "stale":
      return "守护写入停滞"
    case "legacy_v1":
      return "旧版 v1 · 建议升级"
    default:
      return "未运行"
  }
}

function memberTraffic(data: AuditSnapshot | undefined): MemberTraffic[] {
  if (!data) return []
  const names = new Set([
    ...(data.configuredUsers ?? []),
    ...Object.keys(data.ledger?.users ?? {}),
    ...Object.keys(data.userSummary ?? {}),
    ...Object.keys(data.memberSharing ?? {}),
    ...data.connections.map((connection) => connection.user),
  ])
  return Array.from(names, (name) => {
    const ledger = data.ledger?.users?.[name]
    const summary = data.userSummary?.[name]
    const rate = data.rates.users?.[name]
    const connections = data.connections.filter((connection) => connection.user === name)
    return {
      name,
      upload: ledger
        ? ledgerBytes(ledger, "monthUp", "upload")
        : (summary?.upload ?? connections.reduce((total, connection) => total + connection.upload, 0)),
      download: ledger
        ? ledgerBytes(ledger, "monthDown", "download")
        : (summary?.download ?? connections.reduce((total, connection) => total + connection.download, 0)),
      todayUp: ledger ? ledgerBytes(ledger, "todayUp", "todayUp") : 0,
      todayDown: ledger ? ledgerBytes(ledger, "todayDown", "todayDown") : 0,
      recorded: Boolean(ledger),
      connections: summary?.activeConnections ?? connections.length,
      upBps: rate?.upBps ?? 0,
      downBps: rate?.downBps ?? 0,
      sharing: data.memberSharing?.[name],
    }
  }).sort((a, b) => {
    const rank = (m: MemberTraffic) => {
      const lv = m.sharing?.riskLevel
      if (lv === "high") return 4
      if (lv === "recent_shared") return 3
      if (lv === "dual_stack" || lv === "roaming") return 2
      if (m.connections > 0 || (m.sharing?.activeIps.length ?? 0) > 0) return 1
      return 0
    }
    return rank(b) - rank(a) || b.upload + b.download - (a.upload + a.download)
  })
}

function requireSuccess(result: OperationResult) {
  if (!result.ok) throw new Error(result.message || "操作未完成，请重试")
}

export default function AuditView() {
  const {
    node,
    nodes,
    config,
    constants,
    auditFilterPrefill,
    confirm,
    navigate,
    telemetryCache,
    clearTelemetryCache,
  } = useApp()
  const nodeId = node?.id ?? ""
  const [paused, setPaused] = useState(false)
  const [search, setSearch] = useState(auditFilterPrefill)
  const [filter, setFilter] = useState<ConnectionFilter>("all")
  const [sort, setSort] = useState<ConnectionSort>("recent")
  const [inspectMember, setInspectMember] = useState<string>("")
  const [fromId, setFromId] = useState(
    node && (node.isPrimary || node.nodeRole === "vps")
      ? nodeId
      : (nodes.find((candidate) => candidate.isPrimary || candidate.nodeRole === "vps")?.id ?? ""),
  )
  const [toId, setToId] = useState(nodes.find((candidate) => candidate.id !== fromId)?.id ?? "")
  const [hop, setHop] = useState<HopLatency>()
  const { busy, run } = useAction()
  const { data, loading, error, reload } = useResource(() => api.fetchAudit({ nodeId }), [nodeId], {
    paused,
    enabled: Boolean(nodeId),
  })

  useEffect(() => {
    setSearch(auditFilterPrefill)
  }, [auditFilterPrefill])

  const members = useMemo(() => memberTraffic(data), [data])
  const accountedBytes = members.reduce((sum, member) => sum + member.download + member.upload, 0)
  const keyword = search.trim().toLocaleLowerCase()
  const connections = useMemo(() => {
    const rows = (data?.recent ?? []).filter((connection) => {
      const matchesFilter =
        filter === "all" ||
        (filter === "active" ? !connection.ended : connection.suspiciousLocation || connection.domesticLeak)
      const matchesSearch = [
        connection.user,
        connection.host,
        connection.sourceIp,
        connection.destIp,
        connection.inboundTag,
      ].some((value) => value.toLocaleLowerCase().includes(keyword))
      return matchesFilter && matchesSearch
    })
    return rows.sort((a, b) => {
      if (sort === "traffic") return b.upload + b.download - (a.upload + a.download)
      if (sort === "member") return a.user.localeCompare(b.user, "zh-CN")
      return b.lastSeenMs - a.lastSeenMs
    })
  }, [data, filter, keyword, sort])
  const shownMembers = members.filter((member) => member.name.toLocaleLowerCase().includes(keyword))
  const inspected = useMemo(
    () => (inspectMember ? members.find((m) => m.name === inspectMember) : undefined),
    [inspectMember, members],
  )
  const ledgerActive = data?.ledger?.active ?? data?.ledger?.enabled ?? false
  const storageHealth = data?.storageHealth
  const needsUpgrade =
    ledgerActive &&
    storageHealth != null &&
    storageHealth.schemaVersion < constants.remoteLedgerSchemaVersion
  const retentionSeconds = Math.round(constants.auditRecentTtlMs / 1000)
  const flaggedCount =
    (data?.sharingSummary?.highRiskMembers ?? 0) + (data?.sharingSummary?.recentSharedMembers ?? 0)

  const retentionOptions = useMemo(
    () => constants.remoteHistoryAllowedDays.map((d) => ({ value: d, label: `${d} 天` })),
    [constants.remoteHistoryAllowedDays],
  )

  async function toggleAudit() {
    const enable = !data?.enabled
    const accepted = await confirm({
      title: enable ? "开启连接审计" : "关闭连接审计",
      message: enable
        ? `为 ${node?.name ?? "当前节点"} 开启连接采集，应用会更新引擎审计配置。`
        : "关闭后将停止采集新的实时连接明细。",
      confirmLabel: enable ? "开启审计" : "关闭审计",
      danger: !enable,
    })
    if (!accepted) return
    await run(
      "audit",
      async () => {
        const result = await api.configureAudit({ nodeId, enable })
        requireSuccess(result)
        await reload()
        return result
      },
      enable ? "已开启连接审计" : "已关闭连接审计",
    )
  }

  async function toggleLedger(forceInstall = false) {
    const installing = forceInstall || !ledgerActive
    const accepted = await confirm({
      title: forceInstall
        ? "升级 v2 持久化采集与防共用守护"
        : installing
          ? "开启 v2 持久化监控守护"
          : "停用持久化监控守护",
      message: installing
        ? `将在 ${node?.name ?? "当前节点"} 部署 v2 守护进程（每分钟记录资源历史 + 每 10 秒记录成员来源 IP 并发，默认保留 7 天、硬上限 2 MB，保留已有流量统计）。`
        : "停用后暂停累计新流量与离线历史，已有统计与曲线文件会保留。",
      confirmLabel: forceInstall ? "立即升级 v2" : installing ? "开启守护" : "停用守护",
      danger: !installing,
    })
    if (!accepted) return
    await run(
      "ledger",
      async () => {
        const result = await api.manageLedger({ nodeId, action: installing ? "install" : "disable" })
        requireSuccess(result)
        await reload()
        return result
      },
      installing ? "v2 持久化监控与防共用守护已启动" : "守护已停用，历史文件已保留",
    )
  }

  async function updateRetention(days: number) {
    await run(
      "policy",
      async () => {
        const result = await api.manageLedger({ nodeId, action: "set_policy", retentionDays: days })
        requireSuccess(result)
        await reload()
        return result
      },
      `已更新 VPS 历史保留策略为 ${days} 天并完成滚动清理`,
    )
  }

  async function runStorageCleanup(action: "prune_metrics" | "clear_ip_history" | "purge_history") {
    const meta =
      action === "prune_metrics"
        ? {
            title: "清理 VPS 历史资源曲线？",
            message: "将清空该节点硬盘中的 CPU/内存/吞吐历史曲线（成员月度流量账本会完整保留）。",
            confirmLabel: "清理曲线",
            done: "已清空 VPS 历史资源曲线",
          }
        : action === "clear_ip_history"
          ? {
              title: "清理成员来源 IP 与共用轨迹？",
              message: "将清空该节点已记录的 24h 来源 IP 历史与并发共用事件（成员流量账本与资源曲线均保留）。",
              confirmLabel: "清理 IP 轨迹",
              done: "已清空成员来源 IP 轨迹",
            }
          : {
              title: "一键清空远端历史与 IP 轨迹？",
              message: "将同时清空 VPS 硬盘历史曲线与成员来源 IP 轨迹（累计流量账本保留，不影响 sing-box 运行）。",
              confirmLabel: "确认清空",
              done: "已清空全部远端历史与 IP 轨迹",
            }
    if (!(await confirm({ ...meta, danger: true }))) return
    await run(
      action,
      async () => {
        const result = await api.manageLedger({ nodeId, action })
        requireSuccess(result)
        await reload()
        return result
      },
      meta.done,
    )
  }

  async function clearLocalNodeCache() {
    if (
      !(await confirm({
        title: "清空当前节点的本机缓存？",
        message: "仅清空本机磁盘保存的上次快照与本地曲线缓存，不影响 VPS 硬盘数据与配置。",
        confirmLabel: "清空本机缓存",
        danger: true,
      }))
    )
      return
    await run("clear-local", () => clearTelemetryCache(nodeId), "已清空当前节点本机缓存")
  }

  async function disconnect(connection: FlaggedConnection) {
    if (
      !(await confirm({
        title: "断开当前连接",
        message: `断开 ${connection.user || "未识别成员"} 到 ${connection.host || connection.destIp} 的连接，客户端可能自动重新连接。`,
        confirmLabel: "断开连接",
        danger: true,
      }))
    )
      return
    await run(
      `connection:${connection.id}`,
      async () => {
        const result = await api.killAuditConnection({ nodeId, connId: connection.id })
        requireSuccess(result)
        await reload()
        return result
      },
      "连接已断开",
    )
  }

  async function probeHop() {
    setHop(undefined)
    await run("hop", async () => {
      const result = await api.probeTcpHop({ fromNodeId: fromId, toNodeId: toId })
      setHop(result)
      if (!result.ok) throw new Error(result.error || "TCP 链路探测失败")
      return result
    })
  }

  if (!node)
    return (
      <GlassEmptyState icon={Cable} title="选择节点以查看流量" description="连接审计与持久账本按节点独立统计。" />
    )

  const usedPct =
    storageHealth && storageHealth.maxBytes > 0
      ? Math.min(100, (storageHealth.usedBytes / storageHealth.maxBytes) * 100)
      : 0

  return (
    <div className="stack audit-view">
      {error && <GlassNoticeBanner message={error} onRetry={() => void reload()} />}
      <div className="audit-kpis">
        <GlassCard className="audit-kpi">
          <div className="row between">
            <span className="audit-kpi-icon">
              <ArrowDownLeft size={21} strokeWidth={1.75} />
            </span>
            <GlassPill tone="accent">下载</GlassPill>
          </div>
          <span className="muted">引擎累计下行</span>
          <strong>{data ? formatBytes(data.downloadTotal) : "—"}</strong>
          <span className="audit-kpi-foot">
            <Activity size={14} strokeWidth={1.75} />
            {data?.rates.hasSample ? formatRate(data.rates.totalDownBps) : "等待速率采样"}
          </span>
        </GlassCard>
        <GlassCard className="audit-kpi">
          <div className="row between">
            <span className="audit-kpi-icon audit-upload">
              <ArrowUpRight size={21} strokeWidth={1.75} />
            </span>
            <GlassPill tone="neutral">上传</GlassPill>
          </div>
          <span className="muted">引擎累计上行</span>
          <strong>{data ? formatBytes(data.uploadTotal) : "—"}</strong>
          <span className="audit-kpi-foot">
            <Activity size={14} strokeWidth={1.75} />
            {data?.rates.hasSample ? formatRate(data.rates.totalUpBps) : "等待速率采样"}
          </span>
        </GlassCard>
        <GlassCard className="audit-kpi">
          <div className="row between">
            <span className="audit-kpi-icon audit-live">
              <Cable size={21} strokeWidth={1.75} />
            </span>
            {flaggedCount > 0 ? (
              <GlassPill tone="danger" pulse>
                <ShieldAlert size={12} />
                {flaggedCount} 人疑似共用
              </GlassPill>
            ) : (
              <GlassPill tone={data?.enabled ? "good" : "neutral"} pulse={Boolean(data?.enabled)}>
                {data?.enabled ? "采集中" : "未开启"}
              </GlassPill>
            )}
          </div>
          <span className="muted">当前活动连接</span>
          <strong>
            {data ? data.connections.length.toLocaleString() : "—"}
            <small>条</small>
          </strong>
          <span className="audit-kpi-foot">
            <CircleUserRound size={14} strokeWidth={1.75} />
            {members.filter((member) => member.connections > 0 || (member.sharing?.activeIps.length ?? 0) > 0).length}{" "}
            位在线成员
          </span>
        </GlassCard>
      </div>

      <GlassCard className="stack audit-ledger">
        <div className="row between audit-section-heading">
          <div className="row">
            <span className="audit-section-icon">
              <BookOpen size={20} strokeWidth={1.75} />
            </span>
            <div>
              <h2 className="row">
                成员防共用监控与流量账本
                {flaggedCount > 0 && (
                  <GlassPill tone="danger" pulse>
                    <ShieldAlert size={12} />
                    发现 {flaggedCount} 个异常共用账号
                  </GlassPill>
                )}
              </h2>
              <p className="muted">
                {data?.ledger?.month ? `${data.ledger.month} · ` : ""}
                按公网 IPv4 /24 与 IPv6 /64 网段实时检测并发共用（已自动排除单人 1v4+1v6 双栈误报）
              </p>
            </div>
          </div>
          <div className="row audit-controls">
            <GlassPill tone={ledgerActive ? "good" : "neutral"} pulse={ledgerActive}>
              {ledgerActive ? `v${storageHealth?.schemaVersion || 1} 守护运行中` : "守护未运行"}
            </GlassPill>
            {needsUpgrade && (
              <GlassButton
                variant="primary"
                loading={busy === "ledger"}
                disabled={Boolean(busy) || !data}
                onClick={() => void toggleLedger(true)}
              >
                <ShieldCheck size={15} strokeWidth={1.75} />
                升级 v2 守护
              </GlassButton>
            )}
            <GlassButton
              variant="secondary"
              loading={busy === "ledger"}
              disabled={Boolean(busy) || !data}
              onClick={() => void toggleLedger(false)}
            >
              <BookOpen size={15} strokeWidth={1.75} />
              {ledgerActive ? "停用守护" : "安装 / 开启"}
            </GlassButton>
          </div>
        </div>

        {node.topologyRole === "landing" && (
          <GlassNoticeBanner
            tone="warn"
            message="当前节点标记为落地机：若成员经前置中转机连接至此，来源 IP 将显示为中转机 IP；核查真实客户端多地共用请优先查看入口/直连节点。"
          />
        )}

        {shownMembers.length ? (
          <div className="audit-member-grid">
            {shownMembers.map((member) => {
              const quotaGb =
                config.memberQuotasGb[`${nodeId}:${member.name}`] ?? config.memberQuotasGb[member.name]
              const used = member.upload + member.download
              const quotaBytes = quotaGb && quotaGb > 0 ? quotaGb * 1024 ** 3 : 0
              const percent = (used / (quotaBytes || accountedBytes || 1)) * 100
              const overWarning = quotaBytes > 0 && percent >= uiConfig.thresholds.trafficWarnPct
              const sh = member.sharing
              const tone = sharingTone(sh?.riskLevel)
              const isHigh = sh?.riskLevel === "high" || sh?.riskLevel === "recent_shared"
              const ipPreview = sh?.activeIps.length
                ? sh.activeIps
                : (sh?.recentIps.slice(0, 2).map((item) => item.ip) ?? [])
              return (
                <div
                  className={`subcard audit-member${search === member.name ? " is-selected" : ""}${isHigh ? " is-risk" : ""}`}
                  key={member.name}
                >
                  <div className="row between">
                    <button
                      type="button"
                      className="row audit-member-title-btn"
                      onClick={() => setSearch((current) => (current === member.name ? "" : member.name))}
                      title={`点击按 ${member.name} 筛选下方连接明细`}
                    >
                      <span className="audit-avatar">
                        <CircleUserRound size={21} strokeWidth={1.75} />
                      </span>
                      <strong className="truncate">{member.name || "未识别成员"}</strong>
                    </button>
                    <GlassPill tone={tone} pulse={sh?.riskLevel === "high"}>
                      {isHigh && <ShieldAlert size={11} />}
                      {sh?.riskLabel ?? (member.connections ? `${member.connections} 在线` : "离线")}
                    </GlassPill>
                  </div>

                  <div className="row between audit-member-valrow">
                    <span className="audit-member-total">{formatBytes(used)}</span>
                    {(member.downBps > 0 || member.upBps > 0) && (
                      <span className="audit-member-speed">
                        ↓{formatRate(member.downBps)} · ↑{formatRate(member.upBps)}
                      </span>
                    )}
                  </div>

                  <div className="row between audit-member-meta">
                    <span>
                      {member.recorded
                        ? `本月累计${member.todayDown + member.todayUp > 0 ? ` · 今日 ${formatBytes(member.todayDown + member.todayUp)}` : ""}`
                        : "当前连接采样"}
                    </span>
                    <span>
                      {quotaBytes
                        ? `${Math.round(percent)}% · ${formatBytes(quotaBytes)}`
                        : `占比 ${Math.round(percent)}%`}
                    </span>
                  </div>
                  <GlassProgressBar value={percent} tone={isHigh ? "danger" : overWarning ? "warn" : "accent"} />

                  <div className="audit-ip-strip">
                    <span className="row muted">
                      <Globe size={12} />
                      {sh?.activeIps.length
                        ? `在线 ${sh.activeIps.length} IP / ${sh.activeSubnets.length} 网段`
                        : sh?.distinctIps24h
                          ? `24h 出现 ${sh.distinctIps24h} IP / ${sh.distinctSubnets24h} 网段`
                          : "24h 无公网 IP 记录"}
                    </span>
                    {ipPreview.length > 0 && (
                      <div className="row audit-ip-chips">
                        {ipPreview.slice(0, 2).map((ip) => (
                          <code key={ip}>{ip}</code>
                        ))}
                        {ipPreview.length > 2 && <span className="muted">+{ipPreview.length - 2}</span>}
                      </div>
                    )}
                  </div>

                  <div className="row between audit-member-actions">
                    <GlassButton
                      variant="ghost"
                      onClick={() => setInspectMember((cur) => (cur === member.name ? "" : member.name))}
                    >
                      <Clock3 size={13} />
                      {inspectMember === member.name
                        ? "收起轨迹"
                        : `IP 轨迹 (${sh?.recentIps.length ?? 0})`}
                    </GlassButton>
                    <div className="row">
                      <GlassButton
                        variant="ghost"
                        onClick={() => setSearch((current) => (current === member.name ? "" : member.name))}
                      >
                        <Filter size={13} />
                        {search === member.name ? "取消筛选" : `连接 (${member.connections})`}
                      </GlassButton>
                      {isHigh && (
                        <GlassButton variant="danger" onClick={() => navigate("users")}>
                          <Users size={13} />
                          门禁处置
                        </GlassButton>
                      )}
                    </div>
                  </div>
                </div>
              )
            })}
          </div>
        ) : (
          <GlassEmptyState
            icon={CircleUserRound}
            title={keyword ? "没有匹配的成员" : loading ? "正在读取成员账本" : "尚无成员流量记录"}
            description={
              keyword ? "调整搜索词以查看其他成员。" : "成员连接节点后，实时流量、来源 IP 与共用判定将在这里显示。"
            }
          />
        )}

        {inspected?.sharing && (
          <div className="subcard stack audit-timeline">
            <div className="row between">
              <div className="row">
                <Globe size={16} />
                <strong>{inspected.name} · 近 24 小时来源 IP 与网段轨迹</strong>
                <GlassPill tone={sharingTone(inspected.sharing.riskLevel)}>
                  {inspected.sharing.riskLabel}
                </GlassPill>
              </div>
              <GlassButton variant="ghost" onClick={() => setInspectMember("")}>
                收起
              </GlassButton>
            </div>
            {inspected.sharing.lastConcurrentAt > 0 && inspected.sharing.lastConcurrentIps.length >= 2 && (
              <GlassNoticeBanner
                tone="danger"
                message={`最近一次多网段并发发生在 ${formatDateTime(inspected.sharing.lastConcurrentAt * 1000)}（${formatRelativeAge(inspected.sharing.lastConcurrentAt * 1000)}），同时活跃 IP：${inspected.sharing.lastConcurrentIps.join("、")}`}
              />
            )}
            {inspected.sharing.recentIps.length ? (
              <div className="table-scroll audit-ip-table">
                <table>
                  <thead>
                    <tr>
                      <th>状态</th>
                      <th>来源公网 IP</th>
                      <th>归属网段</th>
                      <th>协议族</th>
                      <th>首次发现</th>
                      <th>最近活跃</th>
                      <th>采样命中</th>
                    </tr>
                  </thead>
                  <tbody>
                    {inspected.sharing.recentIps.map((entry) => (
                      <tr key={entry.ip}>
                        <td>
                          <GlassPill tone={entry.active ? "good" : "neutral"} pulse={entry.active}>
                            {entry.active ? "在线" : "历史"}
                          </GlassPill>
                        </td>
                        <td className="audit-mono">{entry.ip}</td>
                        <td className="audit-mono">{entry.subnet}</td>
                        <td>
                          <GlassPill>{entry.isIpv6 ? "IPv6" : "IPv4"}</GlassPill>
                        </td>
                        <td className="audit-mono">
                          {entry.firstSeen ? formatDateTime(entry.firstSeen * 1000) : "—"}
                        </td>
                        <td className="audit-mono">
                          {entry.lastSeen ? `${formatDateTime(entry.lastSeen * 1000)} (${formatRelativeAge(entry.lastSeen * 1000)})` : "—"}
                        </td>
                        <td className="audit-mono">{entry.hits} 次</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            ) : (
              <p className="muted">暂无近 24 小时来源 IP 记录（请确认连接审计与 v2 持久化守护均已开启）。</p>
            )}
          </div>
        )}
      </GlassCard>

      <GlassCard className="stack audit-storage">
        <div className="row between audit-section-heading">
          <div className="row">
            <span className="audit-section-icon">
              <HardDrive size={20} strokeWidth={1.75} />
            </span>
            <div>
              <h2>VPS 硬盘历史存储 · 自动清理与健康监测</h2>
              <p className="muted">
                {storageHealth?.guardMessage ?? "读取远端存储状态后将展示容量配额、自动清理策略与守护心跳监测"}
              </p>
            </div>
          </div>
          <GlassPill
            tone={storageTone(storageHealth?.guardStatus)}
            pulse={storageHealth?.guardStatus === "low_disk_guard" || storageHealth?.guardStatus === "stale"}
          >
            {storageLabel(storageHealth?.guardStatus)}
          </GlassPill>
        </div>

        <div className="audit-storage-grid">
          <div className="subcard stack audit-storage-box">
            <div className="row between">
              <span className="muted">VPS 历史目录占用</span>
              <strong>
                {storageHealth
                  ? `${formatBytes(storageHealth.usedBytes)} / ${formatBytes(storageHealth.maxBytes)}`
                  : "—"}
              </strong>
            </div>
            <GlassProgressBar
              value={usedPct}
              tone={usedPct >= 85 ? "danger" : usedPct >= 65 ? "warn" : "accent"}
            />
            <span className="muted audit-storage-sub">
              曲线 {storageHealth ? formatBytes(storageHealth.metricsBytes) : "—"} · 账本{" "}
              {storageHealth ? formatBytes(storageHealth.ledgerBytes) : "—"} · 已存{" "}
              {storageHealth ? `${storageHealth.sampleCount.toLocaleString()} 点` : "—"}
            </span>
          </div>

          <div className="subcard stack audit-storage-box">
            <div className="row between">
              <span className="muted">VPS 根分区磁盘监测</span>
              <strong>
                {storageHealth?.diskTotalBytes
                  ? `剩余 ${formatBytes(storageHealth.diskFreeBytes)} (${storageHealth.diskUsedPct}%)`
                  : "—"}
              </strong>
            </div>
            <GlassProgressBar
              value={storageHealth?.diskUsedPct ?? 0}
              tone={(storageHealth?.diskUsedPct ?? 0) >= 90 ? "danger" : (storageHealth?.diskUsedPct ?? 0) >= 80 ? "warn" : "accent"}
            />
            <span className="muted audit-storage-sub">
              低于 512 MB 或占用 ≥ 92% 自动触发低盘裁剪，绝不撑爆硬盘
            </span>
          </div>

          <div className="subcard stack audit-storage-box">
            <div className="row between">
              <span className="muted">守护心跳与本机缓存</span>
              <strong>
                {storageHealth?.updatedAt
                  ? formatRelativeAge(storageHealth.updatedAt * 1000)
                  : "未记录"}
              </strong>
            </div>
            <span className="muted audit-storage-sub">
              历史跨度：
              {storageHealth?.oldestTs && storageHealth?.newestTs
                ? `${formatDateTime(storageHealth.oldestTs * 1000)} → ${formatDateTime(storageHealth.newestTs * 1000)}`
                : "尚无持久化曲线"}
            </span>
            <span className="muted audit-storage-sub">
              上次清理：{storageHealth?.lastPruneAt ? formatDateTime(storageHealth.lastPruneAt * 1000) : "—"} · 本机缓存{" "}
              {formatBytes(telemetryCache.cacheBytes)}
            </span>
          </div>
        </div>

        <div className="toolbar between audit-storage-controls">
          <div className="row audit-policy-row">
            <span className="muted">自动滚动保留天数</span>
            <GlassSegmented<number>
              aria-label="VPS 历史保留天数"
              value={storageHealth?.retentionDays ?? 7}
              options={retentionOptions}
              onChange={(days) => void updateRetention(days)}
            />
          </div>
          <div className="row audit-controls">
            <GlassButton
              variant="ghost"
              loading={busy === "prune_metrics"}
              disabled={Boolean(busy) || !data}
              onClick={() => void runStorageCleanup("prune_metrics")}
            >
              <Trash2 size={14} />
              清理历史曲线
            </GlassButton>
            <GlassButton
              variant="ghost"
              loading={busy === "clear_ip_history"}
              disabled={Boolean(busy) || !data}
              onClick={() => void runStorageCleanup("clear_ip_history")}
            >
              <Trash2 size={14} />
              清理 IP 轨迹
            </GlassButton>
            <GlassButton
              variant="danger"
              loading={busy === "purge_history"}
              disabled={Boolean(busy) || !data}
              onClick={() => void runStorageCleanup("purge_history")}
            >
              <Trash2 size={14} />
              清空全部远端历史
            </GlassButton>
            <GlassButton
              variant="ghost"
              loading={busy === "clear-local"}
              disabled={Boolean(busy)}
              onClick={() => void clearLocalNodeCache()}
            >
              <Database size={14} />
              清本机缓存
            </GlassButton>
          </div>
        </div>
      </GlassCard>

      <GlassCard className="audit-hop">
        <div className="row">
          <span className="audit-section-icon">
            <Radar size={21} strokeWidth={1.75} />
          </span>
          <div>
            <h2>双机链路探测</h2>
            <p className="muted">从源节点建立 TCP 三次握手，测量实际链路延迟</p>
          </div>
        </div>
        <div className="row audit-hop-controls">
          <label>
            <span className="audit-sr-only">源节点</span>
            <select
              value={fromId}
              onChange={(event) => {
                const sourceId = event.target.value
                setFromId(sourceId)
                if (toId === sourceId) setToId(nodes.find((candidate) => candidate.id !== sourceId)?.id ?? "")
                setHop(undefined)
              }}
              disabled={busy === "hop"}
            >
              {!fromId && <option value="">需要一个 VPS 源节点</option>}
              {nodes
                .filter((candidate) => candidate.isPrimary || candidate.nodeRole === "vps")
                .map((candidate) => (
                  <option key={candidate.id} value={candidate.id}>
                    {candidate.name}
                  </option>
                ))}
            </select>
          </label>
          <ArrowRight size={18} strokeWidth={1.75} className="muted" />
          <label>
            <span className="audit-sr-only">目标节点</span>
            <select
              value={toId}
              onChange={(event) => {
                setToId(event.target.value)
                setHop(undefined)
              }}
              disabled={busy === "hop"}
            >
              <option value="">选择目标节点</option>
              {nodes
                .filter((candidate) => candidate.id !== fromId)
                .map((candidate) => (
                  <option key={candidate.id} value={candidate.id}>
                    {candidate.name}
                  </option>
                ))}
            </select>
          </label>
          <GlassButton
            variant="primary"
            loading={busy === "hop"}
            disabled={
              Boolean(busy) ||
              !fromId ||
              !toId ||
              fromId === toId ||
              !nodes.some(
                (candidate) => candidate.id === fromId && (candidate.isPrimary || candidate.nodeRole === "vps"),
              )
            }
            onClick={() => void probeHop()}
          >
            <Radar size={15} strokeWidth={1.75} />
            探测链路
          </GlassButton>
        </div>
        {hop && (
          <div className="audit-hop-result row">
            <GlassPill tone={hop.ok ? rttTone(hop.avgMs) : "danger"}>
              {hop.ok ? formatRtt(hop.avgMs) : "探测失败"}
            </GlassPill>
            <span className="muted">丢包 {hop.lossPct}%</span>
            <span className="audit-samples">
              {hop.samplesMs.map((sample, index) => (
                <span key={index} title={`第 ${index + 1} 次 TCP 握手`}>
                  {formatRtt(sample)}
                </span>
              ))}
            </span>
            {hop.error && <span className="audit-hop-error">{hop.error}</span>}
          </div>
        )}
        {nodes.length < 2 && <p className="muted">添加第二个受管节点后可执行双机探测。</p>}
      </GlassCard>

      <GlassCard className="stack audit-connections">
        <div className="row between audit-section-heading">
          <div className="row">
            <span className="audit-section-icon">
              <Activity size={20} strokeWidth={1.75} />
            </span>
            <div>
              <h2>连接明细</h2>
              <p className="muted">
                最近 {retentionSeconds} 秒 · {connections.length} 条记录{paused ? " · 已暂停采集" : ""}
              </p>
            </div>
          </div>
          <div className="row audit-controls">
            <GlassButton
              variant="ghost"
              loading={busy === "audit"}
              disabled={Boolean(busy) || !data}
              onClick={() => void toggleAudit()}
            >
              {data?.enabled ? <Check size={15} strokeWidth={1.75} /> : <Activity size={15} strokeWidth={1.75} />}
              {data?.enabled ? "审计已开启" : "开启审计"}
            </GlassButton>
            <GlassButton variant="secondary" onClick={() => setPaused((current) => !current)}>
              {paused ? <Play size={15} strokeWidth={1.75} /> : <Pause size={15} strokeWidth={1.75} />}
              {paused ? "继续" : "暂停"}
            </GlassButton>
            <GlassButton variant="ghost" loading={loading} onClick={() => void reload()} aria-label="刷新审计">
              <RefreshCw size={16} strokeWidth={1.75} />
            </GlassButton>
          </div>
        </div>
        <div className="toolbar audit-table-toolbar">
          <GlassSegmented<ConnectionFilter>
            value={filter}
            onChange={setFilter}
            aria-label="连接状态筛选"
            options={[
              { value: "all", label: "全部" },
              { value: "active", label: "活动连接" },
              { value: "risk", label: "风险命中" },
            ]}
          />
          <label className="audit-search">
            <Search size={16} strokeWidth={1.75} />
            <span className="audit-sr-only">搜索成员、域名或 IP</span>
            <input
              placeholder="搜索成员、域名或 IP"
              value={search}
              onChange={(event) => setSearch(event.target.value)}
            />
          </label>
          <label className="row audit-sort">
            <Filter size={15} strokeWidth={1.75} />
            <span className="audit-sr-only">排序方式</span>
            <select value={sort} onChange={(event) => setSort(event.target.value as ConnectionSort)}>
              <option value="recent">最近活动</option>
              <option value="traffic">流量优先</option>
              <option value="member">成员名称</option>
            </select>
          </label>
        </div>
        {!data?.enabled && data && (
          <GlassNoticeBanner tone="warn" message="连接审计尚未开启，开启后可采集实时连接与风险域名命中。" />
        )}
        {connections.length ? (
          <div className="table-scroll audit-table">
            <table>
              <thead>
                <tr>
                  <th>状态</th>
                  <th>成员 / 入站</th>
                  <th>目标地址</th>
                  <th>来源</th>
                  <th>流量</th>
                  <th>最近活动</th>
                  <th>操作</th>
                </tr>
              </thead>
              <tbody>
                {connections.map((connection) => (
                  <tr
                    key={connection.id}
                    className={
                      connection.suspiciousLocation
                        ? "audit-risk-row"
                        : connection.domesticLeak
                          ? "audit-warning-row"
                          : undefined
                    }
                  >
                    <td>
                      <div className="stack audit-cell-badges">
                        <GlassPill tone={connection.ended ? "neutral" : "good"} pulse={!connection.ended}>
                          {connection.ended ? "已结束" : "活动"}
                        </GlassPill>
                        {connection.suspiciousLocation && (
                          <GlassPill tone="danger">
                            <ShieldAlert size={12} strokeWidth={1.75} />
                            定位上报
                          </GlassPill>
                        )}
                        {connection.domesticLeak && <GlassPill tone="warn">国内绕流</GlassPill>}
                      </div>
                    </td>
                    <td>
                      <strong>{connection.user || "未识别"}</strong>
                      <small>{connection.inboundTag || connection.network.toUpperCase()}</small>
                    </td>
                    <td>
                      <span className="audit-host" title={connection.host || connection.destIp}>
                        {connection.host || connection.destIp || "—"}
                      </span>
                      <small>
                        {connection.destIp || "未知目标 IP"}
                        {connection.port ? ` : ${connection.port}` : ""} · {connection.network.toUpperCase()}
                      </small>
                    </td>
                    <td className="audit-mono">{connection.sourceIp || "—"}</td>
                    <td className="audit-mono">
                      <span>
                        <ArrowDownLeft size={12} /> {formatBytes(connection.download)}
                      </span>
                      <small>
                        <ArrowUpRight size={12} /> {formatBytes(connection.upload)}
                      </small>
                    </td>
                    <td className="audit-mono">
                      <span className="row">
                        <Clock3 size={12} strokeWidth={1.75} />
                        {formatTime(connection.lastSeenMs)}
                      </span>
                    </td>
                    <td>
                      <GlassButton
                        variant="ghost"
                        loading={busy === `connection:${connection.id}`}
                        disabled={connection.ended || Boolean(busy)}
                        onClick={() => void disconnect(connection)}
                        aria-label={`断开 ${connection.user || "未识别成员"} 到 ${connection.host || connection.destIp} 的连接`}
                      >
                        <Unplug size={14} strokeWidth={1.75} />
                        断开
                      </GlassButton>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : (
          <GlassEmptyState
            icon={Activity}
            title={loading ? "正在读取连接" : keyword || filter !== "all" ? "没有匹配的连接" : "当前没有连接记录"}
            description={
              keyword || filter !== "all"
                ? "调整搜索词或筛选条件。"
                : "客户端产生流量后，连接会保留在最近活动列表中。"
            }
          />
        )}
      </GlassCard>
    </div>
  )
}
