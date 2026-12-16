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
  Filter,
  Pause,
  Play,
  Radar,
  RefreshCw,
  Search,
  ShieldAlert,
  Unplug,
} from "lucide-react"
import {
  GlassButton,
  GlassCard,
  GlassEmptyState,
  GlassNoticeBanner,
  GlassPill,
  GlassProgressBar,
  GlassSegmented,
} from "../components/glass"
import { useAction, useApp, useResource } from "../context/AppContext"
import { uiConfig } from "../config/uiConfig"
import { api } from "../services/api"
import type { AuditSnapshot, FlaggedConnection, HopLatency, OperationResult } from "../types/ipc"
import { formatBytes, formatRate, formatRtt, formatTime, rttTone } from "../utils/format"
import "./audit.css"

type ConnectionFilter = "all" | "active" | "risk"
type ConnectionSort = "recent" | "traffic" | "member"
interface MemberTraffic {
  name: string
  upload: number
  download: number
  recorded: boolean
  connections: number
}

// Python/POSIX 账本保存 monthUp/monthDown，内存演示及旧版本保存 upload/download。
function ledgerBytes(value: unknown, current: string, legacy: string): number {
  if (!value || typeof value !== "object") return 0
  const fields = value as Record<string, unknown>
  const number = fields[current] ?? fields[legacy]
  return typeof number === "number" && Number.isFinite(number) ? Math.max(0, number) : 0
}

function memberTraffic(data: AuditSnapshot | undefined): MemberTraffic[] {
  if (!data) return []
  const names = new Set([
    ...(data.configuredUsers ?? []),
    ...Object.keys(data.ledger?.users ?? {}),
    ...Object.keys(data.userSummary ?? {}),
    ...data.connections.map((connection) => connection.user),
  ])
  return Array.from(names, (name) => {
    const ledger = data.ledger?.users?.[name]
    const summary = data.userSummary?.[name]
    const connections = data.connections.filter((connection) => connection.user === name)
    return {
      name,
      upload: ledger
        ? ledgerBytes(ledger, "monthUp", "upload")
        : (summary?.upload ?? connections.reduce((total, connection) => total + connection.upload, 0)),
      download: ledger
        ? ledgerBytes(ledger, "monthDown", "download")
        : (summary?.download ?? connections.reduce((total, connection) => total + connection.download, 0)),
      recorded: Boolean(ledger),
      connections: summary?.activeConnections ?? connections.length,
    }
  }).sort((a, b) => b.upload + b.download - (a.upload + a.download))
}

function requireSuccess(result: OperationResult) {
  if (!result.ok) throw new Error(result.message || "操作未完成，请重试")
}

export default function AuditView() {
  const { node, nodes, config, constants, auditFilterPrefill, confirm } = useApp()
  const nodeId = node?.id ?? ""
  const [paused, setPaused] = useState(false)
  const [search, setSearch] = useState(auditFilterPrefill)
  const [filter, setFilter] = useState<ConnectionFilter>("all")
  const [sort, setSort] = useState<ConnectionSort>("recent")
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
  const ledgerActive = data?.ledger?.active ?? data?.ledger?.enabled ?? false
  const retentionSeconds = Math.round(constants.auditRecentTtlMs / 1000)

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

  async function toggleLedger() {
    const accepted = await confirm({
      title: ledgerActive ? "停用持久流量账本" : "开启持久流量账本",
      message: ledgerActive
        ? "停用后暂停累计新流量，已记录的历史统计会保留。"
        : `将在 ${node?.name ?? "当前节点"} 安装或启动账本服务，按成员持续记录流量。`,
      confirmLabel: ledgerActive ? "停用账本" : "开启账本",
      danger: ledgerActive,
    })
    if (!accepted) return
    await run(
      "ledger",
      async () => {
        const result = await api.manageLedger({ nodeId, action: ledgerActive ? "disable" : "install" })
        requireSuccess(result)
        await reload()
        return result
      },
      ledgerActive ? "账本已停用，历史统计已保留" : "持久流量账本已开启",
    )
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
            <GlassPill tone={data?.enabled ? "good" : "neutral"} pulse={Boolean(data?.enabled)}>
              {data?.enabled ? "采集中" : "未开启"}
            </GlassPill>
          </div>
          <span className="muted">当前活动连接</span>
          <strong>
            {data ? data.connections.length.toLocaleString() : "—"}
            <small>条</small>
          </strong>
          <span className="audit-kpi-foot">
            <CircleUserRound size={14} strokeWidth={1.75} />
            {members.filter((member) => member.connections > 0).length} 位在线成员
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
              <h2>成员流量账本</h2>
              <p className="muted">{data?.ledger?.month ? `${data.ledger.month} · ` : ""}持久累计与实时在线状态</p>
            </div>
          </div>
          <div className="row audit-controls">
            <GlassPill tone={ledgerActive ? "good" : "neutral"} pulse={ledgerActive}>
              {ledgerActive ? "账本运行中" : "账本未运行"}
            </GlassPill>
            <GlassButton
              variant="secondary"
              loading={busy === "ledger"}
              disabled={Boolean(busy) || !data}
              onClick={() => void toggleLedger()}
            >
              <BookOpen size={15} strokeWidth={1.75} />
              {ledgerActive ? "停用账本" : "安装 / 开启"}
            </GlassButton>
          </div>
        </div>
        {shownMembers.length ? (
          <div className="audit-member-grid">
            {shownMembers.map((member) => {
              const quotaGb =
                config.memberQuotasGb[`${nodeId}:${member.name}`] ?? config.memberQuotasGb[member.name]
              const used = member.upload + member.download
              const quotaBytes = quotaGb && quotaGb > 0 ? quotaGb * 1024 ** 3 : 0
              const percent = (used / (quotaBytes || accountedBytes || 1)) * 100
              const overWarning = quotaBytes > 0 && percent >= uiConfig.thresholds.trafficWarnPct
              return (
                <button
                  type="button"
                  className={`subcard audit-member${search === member.name ? " is-selected" : ""}`}
                  key={member.name}
                  onClick={() => setSearch((current) => (current === member.name ? "" : member.name))}
                  aria-pressed={search === member.name}
                  title={`筛选 ${member.name} 的连接`}
                >
                  <span className="row between">
                    <span className="row audit-member-name">
                      <span className="audit-avatar">
                        <CircleUserRound size={21} strokeWidth={1.75} />
                      </span>
                      <strong className="truncate">{member.name || "未识别成员"}</strong>
                    </span>
                    <GlassPill tone={member.connections ? "good" : "neutral"}>
                      {member.connections ? `${member.connections} 在线` : "离线"}
                    </GlassPill>
                  </span>
                  <span className="audit-member-total">{formatBytes(used)}</span>
                  <span className="row between audit-member-meta">
                    <span>{member.recorded ? "本月持久累计" : "当前连接采样"}</span>
                    <span>
                      {quotaBytes
                        ? `${Math.round(percent)}% · ${formatBytes(quotaBytes)}`
                        : `流量占比 ${Math.round(percent)}%`}
                    </span>
                  </span>
                  <GlassProgressBar value={percent} tone={overWarning ? "warn" : "accent"} />
                  <span className="row between audit-member-meta">
                    <span className="row">
                      <ArrowDownLeft size={13} />
                      {formatBytes(member.download)}
                    </span>
                    <span className="row">
                      <ArrowUpRight size={13} />
                      {formatBytes(member.upload)}
                    </span>
                  </span>
                </button>
              )
            })}
          </div>
        ) : (
          <GlassEmptyState
            icon={CircleUserRound}
            title={keyword ? "没有匹配的成员" : loading ? "正在读取成员账本" : "尚无成员流量记录"}
            description={
              keyword ? "调整搜索词以查看其他成员。" : "成员连接节点后，实时流量与账本记录将在这里显示。"
            }
          />
        )}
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
