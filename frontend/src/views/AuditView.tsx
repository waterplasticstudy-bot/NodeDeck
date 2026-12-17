import { useNodeFrame } from "../context/nodeFrameStore"
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react"
import {
  Activity,
  BookOpen,
  Cable,
  ChevronDown,
  ChevronUp,
  CircleUserRound,
  HardDrive,
  LayoutGrid,
  List,
  Pause,
  Play,
  RefreshCw,
  RotateCw,
  Search,
  ShieldAlert,
  ShieldCheck,
  Trash2,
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
  GlassSkeleton,
  GlassSparkline,
  type Tone,
} from "../components/glass"
import {
  MemberCard,
  MemberCardGrid,
  MemberInspector,
  MemberRow,
  type InspectorTab,
} from "../components/members"
import { LocalCachePanel } from "../components/LocalCachePanel"
import { uiConfig } from "../config/uiConfig"
import { useAction, useApp, useResource } from "../context/AppContext"
import { useRateHistory } from "../hooks/useRateHistory"
import { api } from "../services/api"
import type { FlaggedConnection, OperationResult, PruneRemoteResult, StorageHealth } from "../types/ipc"
import { errorMessage, formatBytes, formatDateTime, formatRate, formatRelativeAge, formatTime } from "../utils/format"
import { buildMemberModels, formatCalmRate, type MemberViewModel } from "../utils/members"
import "./audit.css"

type AuditSection = "members" | "connections" | "maintenance"
type MemberViewMode = "list" | "cards"
type ConnectionFilter = "all" | "active" | "risk"
type ConnectionSort = "recent" | "traffic" | "member"

function storageTone(health?: StorageHealth | null): Tone {
  if (health?.guard === "v3_healthy") return "good"
  if (health?.guard === "v3_zombie") return "warn"
  const status = health?.guardStatus
  if (status === "ok") return "good"
  if (status === "low_disk_guard" || status === "stale") return "danger"
  if (status === "near_limit" || status === "legacy_v1") return "warn"
  return "neutral"
}

function storageLabel(health?: StorageHealth | null): string {
  const labels = { v3_healthy: "v3 守护 · 历史正常", v3_zombie: "v3 守护 · 写入异常", v2_only: "v2 历史 · 可升级 v3", none: "未开历史" }
  if (health?.guard) return labels[health.guard]
  const status = health?.guardStatus
  switch (status) {
    case "ok":
      return "守护正常"
    case "near_limit":
      return "接近配额"
    case "low_disk_guard":
      return "低盘保护"
    case "stale":
      return "写入停滞"
    case "legacy_v1":
      return "v1 可升级"
    default:
      return "未运行"
  }
}

function requireSuccess(result: OperationResult) {
  if (!result.ok) throw new Error(result.message || "操作未完成，请重试")
}

export default function AuditView() {
  const {
    node,
    config,
    constants,
    auditIntent,
    clearAuditIntent,
    updatePreferences,
    confirm,
    frameStore,
    toast,
  } = useApp()
  const nodeId = node?.id ?? ""
  const nodeFrame = useNodeFrame(frameStore, nodeId)
  const [maintenanceHealth, setMaintenanceHealth] = useState<{ nodeId: string; health: StorageHealth }>()
  const [storageResult, setStorageResult] = useState<{ nodeId: string; tone: Tone; message: string }>()

  const [section, setSection] = useState<AuditSection>("members")
  const [memberView, setMemberView] = useState<MemberViewMode>(
    config.uiMemberView === "cards" ? "cards" : "list",
  )
  const [memberSearch, setMemberSearch] = useState("")
  const [showOffline, setShowOffline] = useState(false)
  const [inspectedName, setInspectedName] = useState<string>("")
  const [inspectorTab, setInspectorTab] = useState<InspectorTab>("overview")
  const [hoverFrozen, setHoverFrozen] = useState(false)
  const frozenOrderRef = useRef<string[]>([])

  const [paused, setPaused] = useState(false)
  const [connSearch, setConnSearch] = useState("")
  const [connFilter, setConnFilter] = useState<ConnectionFilter>("all")
  const [connSort, setConnSort] = useState<ConnectionSort>("recent")

  const [drawerMode, setDrawerMode] = useState<"dock" | "modal" | "sheet">("dock")
  const { busy, run } = useAction()
  const { data, loading, error, reload } = useResource(() => api.fetchAudit({ nodeId }), [nodeId], {
    paused,
    enabled: Boolean(nodeId),
  })
  const rateHistory = useRateHistory(nodeId, data, config.pollIntervalSec)
  useEffect(() => { setMaintenanceHealth(undefined) }, [data?.storageHealth])

  // 响应外部深链意图（来自 Overview 成员行 / 舰队风险胶囊 / 存储告警横幅）
  useEffect(() => {
    if (!auditIntent) return
    if (auditIntent.section) setSection(auditIntent.section)
    if (auditIntent.inspect) {
      setSection("members")
      setInspectedName(auditIntent.inspect)
      setInspectorTab(auditIntent.tab ?? "overview")
    }
    if (auditIntent.filter) {
      if (auditIntent.section === "connections") setConnSearch(auditIntent.filter)
      else setMemberSearch(auditIntent.filter)
    }
    clearAuditIntent()
  }, [auditIntent, clearAuditIntent])

  // 仅在节点实际切换时重置抽屉与排序冻结，避免首次挂载覆盖来自外部的 auditIntent 深链
  const prevNodeIdRef = useRef(nodeId)
  useEffect(() => {
    if (prevNodeIdRef.current === nodeId) return
    prevNodeIdRef.current = nodeId
    setInspectedName("")
    frozenOrderRef.current = []
  }, [nodeId])

  // 同步外部配置中的视图偏好
  useEffect(() => {
    setMemberView(config.uiMemberView === "cards" ? "cards" : "list")
  }, [config.uiMemberView])

  // 根据视口宽度自动决定抽屉停靠模式（>=1180px 右侧停靠，<640px 底部 sheet，中间右侧模态）
  useLayoutEffect(() => {
    const sync = () => {
      const w = window.innerWidth
      if (w < uiConfig.breakpoints.mobileMaxPx) setDrawerMode("sheet")
      else if (w >= uiConfig.breakpoints.inspectorDockMinPx) setDrawerMode("dock")
      else setDrawerMode("modal")
    }
    sync()
    window.addEventListener("resize", sync)
    return () => window.removeEventListener("resize", sync)
  }, [])

  const rawMembers = useMemo(() => buildMemberModels(data, config, nodeId), [data, config, nodeId])

  // 当鼠标悬停在成员列表或抽屉打开时冻结排序，杜绝实时轮询导致目标行在指针下跳动
  const sortFrozen = hoverFrozen || Boolean(inspectedName)
  const members = useMemo(() => {
    if (!sortFrozen || frozenOrderRef.current.length === 0) {
      frozenOrderRef.current = rawMembers.map((m) => m.name)
      return rawMembers
    }
    const order = new Map(frozenOrderRef.current.map((name, idx) => [name, idx]))
    return [...rawMembers].sort((a, b) => {
      const ia = order.get(a.name)
      const ib = order.get(b.name)
      if (ia != null && ib != null) return ia - ib
      if (ia != null) return -1
      if (ib != null) return 1
      return 0
    })
  }, [rawMembers, sortFrozen])

  const memberQuery = memberSearch.trim().toLocaleLowerCase()
  const filteredMembers = useMemo(
    () =>
      memberQuery
        ? members.filter(
            (m) =>
              m.name.toLocaleLowerCase().includes(memberQuery) ||
              m.activeIps.some((ip) => ip.toLocaleLowerCase().includes(memberQuery)) ||
              m.risk.label.toLocaleLowerCase().includes(memberQuery),
          )
        : members,
    [members, memberQuery],
  )

  const activeOrNoteworthy = useMemo(
    () =>
      filteredMembers.filter(
        (m) => m.online || m.risk.level === "high" || m.risk.level === "recent_shared" || m.risk.level === "observing",
      ),
    [filteredMembers],
  )
  const quietOffline = useMemo(
    () =>
      filteredMembers.filter(
        (m) => !m.online && m.risk.level !== "high" && m.risk.level !== "recent_shared" && m.risk.level !== "observing",
      ),
    [filteredMembers],
  )
  const shouldFoldOffline = !memberQuery && activeOrNoteworthy.length > 0 && quietOffline.length > 0
  const primaryDisplayMembers = shouldFoldOffline ? activeOrNoteworthy : filteredMembers

  const inspectedMember: MemberViewModel | null = useMemo(
    () => (inspectedName ? members.find((m) => m.name === inspectedName) ?? null : null),
    [inspectedName, members],
  )

  const connQuery = connSearch.trim().toLocaleLowerCase()
  const connections = useMemo(() => {
    const rows = (data?.recent ?? []).filter((connection) => {
      const matchesFilter =
        connFilter === "all" ||
        (connFilter === "active" ? !connection.ended : connection.suspiciousLocation || connection.domesticLeak)
      const matchesSearch =
        !connQuery ||
        [
          connection.user,
          connection.host,
          connection.sourceIp,
          connection.destIp,
          connection.inboundTag,
        ].some((value) => value.toLocaleLowerCase().includes(connQuery))
      return matchesFilter && matchesSearch
    })
    return rows.sort((a, b) => {
      if (connSort === "traffic") return b.upload + b.download - (a.upload + a.download)
      if (connSort === "member") return a.user.localeCompare(b.user, "zh-CN")
      return b.lastSeenMs - a.lastSeenMs
    })
  }, [data, connFilter, connQuery, connSort])

  const ledgerMonthTotal = members.reduce((sum, m) => sum + m.monthBytes, 0)
  const ledgerTodayTotal = members.reduce((sum, m) => sum + m.todayBytes, 0)
  const onlineCount = members.filter((m) => m.online).length
  const highRiskUsers = data?.sharingSummary?.flaggedUsers ?? members.filter((m) => m.risk.isRedAnchor).map((m) => m.name)
  const highRiskCount = highRiskUsers.length
  const ledgerActive = data?.ledger?.active ?? data?.ledger?.enabled ?? false
  const storageHealth = maintenanceHealth?.nodeId === nodeId ? maintenanceHealth.health : data?.storageHealth ?? nodeFrame.storageHealth
  const storageProblems = storageHealth?.problems ?? []
  const needsUpgrade =
    ledgerActive &&
    storageHealth != null &&
    storageHealth.schemaVersion < constants.remoteLedgerSchemaVersion
  const hasMaintenanceAlert =
    storageProblems.length > 0 || (storageHealth != null && storageHealth.guardStatus !== "ok")
  const retentionSeconds = Math.round(constants.auditRecentTtlMs / 1000)

  const totalDownBps = data?.rates?.totalDownBps ?? 0
  const totalUpBps = data?.rates?.totalUpBps ?? 0
  const totalBps = totalDownBps + totalUpBps
  const totalRate = formatCalmRate(
    totalUpBps,
    totalDownBps,
    data?.rates?.rateState ?? (data?.rates?.hasSample ? "ok" : "warming"),
    data?.totalActiveConnections ?? data?.connections.length ?? 0,
  )
  const totalRateHeadline = totalRate.idle ? totalRate.text : formatRate(totalBps)

  const retentionOptions = useMemo(
    () => constants.remoteHistoryAllowedDays.map((d) => ({ value: d, label: `${d} 天` })),
    [constants.remoteHistoryAllowedDays],
  )

  function switchMemberView(next: MemberViewMode) {
    setMemberView(next)
    updatePreferences({ uiMemberView: next })
  }

  function handleSelectMember(member: MemberViewModel, tab: InspectorTab = "overview") {
    if (inspectedName === member.name && drawerMode === "dock") {
      setInspectedName("")
      return
    }
    setInspectedName(member.name)
    setInspectorTab(tab)
  }

  async function toggleAudit() {
    const enable = !data?.enabled
    const accepted = await confirm({
      title: enable ? "开启连接审计" : "关闭连接审计",
      message: enable
        ? `为 ${node?.name ?? "当前节点"} 开启连接采集，应用会更新引擎本地审计配置（仅监听 127.0.0.1，公网零暴露）。`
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
        ? `将在 ${node?.name ?? "当前节点"} 部署 v2 守护进程（每分钟记录资源历史 + 每 10 秒记录成员公网 IP 轨迹，默认保留 7 天、硬上限 2 MB，保留已有流量统计）。`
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
      installing ? "v2 持久化监控守护已启动" : "守护已停用，历史文件已保留",
    )
  }

  async function restartLedger() {
    await run(
      "restart-ledger",
      async () => {
        const result = await api.manageLedger({ nodeId, action: "restart" })
        requireSuccess(result)
        await reload()
        return result
      },
      "已重启远端采集守护",
    )
  }

  async function performStorage(key: string, task: () => Promise<OperationResult | PruneRemoteResult>) {
    const target = nodeId
    setStorageResult({ nodeId: target, tone: "neutral", message: "请求中…" })
    await run(key, async () => {
      try {
        const result = await task()
        if ("ok" in result && result.ok === false) throw new Error(result.message || "存储维护失败")
        const applied = result.applied === true
        const health = result.storageHealth as StorageHealth | null | undefined
        frameStore.invalidate(target, health)
        if (health) setMaintenanceHealth({ nodeId: target, health })
        const bytes = typeof result.bytesFreed === "number" ? result.bytesFreed : undefined
        const reason = typeof result.reason === "string" ? result.reason : undefined
        const message = applied
          ? `守护已确认${bytes != null ? ` · 释放 ${formatBytes(bytes)}` : ""}`
          : `已下发待确认${reason ? ` · ${reason}` : ""}`
        setStorageResult({ nodeId: target, tone: applied ? "good" : "warn", message })
        toast(message, applied ? "good" : "warn")
        await reload()
      } catch (reason) {
        const message = errorMessage(reason)
        setStorageResult({ nodeId: target, tone: "danger", message })
        throw reason
      }
    })
  }

  async function updateRetention(days: number) {
    await performStorage("policy", () => api.manageLedger({ nodeId, action: "set_policy", retentionDays: days }))
  }

  async function runStorageCleanup(scope: "metrics" | "probes" | "all" | "ips") {
    const choices = {
      metrics: ["清理曲线历史", "清空该节点 v3 与 v2 的 CPU、内存和吞吐历史。"],
      probes: ["清理探针历史", "清空该节点三网探针历史，系统资源曲线保留。"],
      all: ["清理全部远端历史", "清空该节点资源曲线、三网探针和成员 IP 轨迹。"],
      ips: ["清理成员 IP 轨迹", "清空已记录的成员来源 IP 与并发共用历史。"],
    } as const
    const [title, effect] = choices[scope]
    if (!(await confirm({ title: `${title}？`, message: `${effect}累计流量账本与节点配置受保护。`, confirmLabel: title, danger: true }))) return
    await performStorage(scope, () => scope === "ips"
      ? api.manageLedger({ nodeId, action: "clear_ip_history" })
      : api.pruneRemoteHistory({ nodeId, scope }))
  }

  async function disconnect(connection: FlaggedConnection) {
    if (
      !(await confirm({
        title: "断开当前连接",
        message: `断开 ${connection.user || "未标注"} 到 ${connection.host || connection.destIp} 的连接，客户端可能自动重连。`,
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

  if (!node) {
    return (
      <GlassEmptyState icon={Cable} title="选择节点以查看流量" description="连接审计与持久账本按节点独立统计。" />
    )
  }

  const usedPct =
    storageHealth && storageHealth.maxBytes > 0
      ? Math.min(100, ((storageHealth.totalBytes ?? storageHealth.usedBytes) / storageHealth.maxBytes) * 100)
      : 0

  return (
    <div className="stack audit-view">
      {error && <GlassNoticeBanner message={error} onRetry={() => void reload()} />}

      {/* 顶部 96px 4 格紧凑状态带：单页至多 1 处珊瑚红风险锚点 */}
      <GlassCard className="audit-strip">
        <div className="audit-strip-cell">
          <div className="audit-strip-label">
            <Activity size={13} />
            实时吞吐
          </div>
          <div className="audit-strip-val-row">
            <strong className={totalRate.idle ? "audit-strip-val is-idle" : "audit-strip-val"}>
              {totalRateHeadline}
            </strong>
            <GlassSparkline
              points={rateHistory.nodeTotal}
              width={64}
              height={18}
              tone="accent"
              idle={totalRate.idle}
              label="节点近期实时吞吐"
            />
          </div>
          <span className="audit-strip-foot truncate" title={data ? `进程累计 ↓${formatBytes(data.downloadTotal)} · ↑${formatBytes(data.uploadTotal)}` : undefined}>
            {!totalRate.idle
              ? `↓${formatRate(totalDownBps)} · ↑${formatRate(totalUpBps)} · 累计 ${formatBytes((data?.downloadTotal ?? 0) + (data?.uploadTotal ?? 0))}`
              : data
                ? `进程累计 ↓${formatBytes(data.downloadTotal)} · ↑${formatBytes(data.uploadTotal)}`
                : "等待连接数据"}
          </span>
        </div>

        <div className="audit-strip-cell">
          <div className="audit-strip-label">
            <BookOpen size={13} />
            本月账本{data?.ledger?.month ? ` · ${data.ledger.month}` : ""}
          </div>
          <div className="audit-strip-val-row">
            <strong className="audit-strip-val">{data ? formatBytes(ledgerMonthTotal) : "—"}</strong>
          </div>
          <span className="audit-strip-foot truncate">
            今日 {data ? formatBytes(ledgerTodayTotal) : "—"} · {members.length} 位记录成员
          </span>
        </div>

        <div className="audit-strip-cell">
          <div className="audit-strip-label">
            <CircleUserRound size={13} />
            成员与防共用
          </div>
          <div className="audit-strip-val-row">
            {highRiskCount > 0 ? (
              <button
                type="button"
                className="audit-risk-anchor"
                onClick={() => {
                  const first = members.find((m) => m.name === highRiskUsers[0])
                  if (first) {
                    setSection("members")
                    handleSelectMember(first, "ips")
                  }
                }}
              >
                <GlassPill tone="danger" dot>
                  <ShieldAlert size={12} />
                  {highRiskCount} 人疑似共用 · 立即核查
                </GlassPill>
              </button>
            ) : (
              <GlassPill tone={onlineCount > 0 ? "good" : "neutral"} pulse={onlineCount > 0} dot={onlineCount === 0}>
                {onlineCount > 0 ? `${onlineCount} 人在线 · 全部正常` : "当前无人在线"}
              </GlassPill>
            )}
          </div>
          <span className="audit-strip-foot truncate">
            活动连接 {(data?.totalActiveConnections ?? data?.connections.length ?? 0).toLocaleString()} 条
            {data?.truncated ? `（仅展示前 ${data.connections.length} 条）` : ""}
          </span>
        </div>

        <button
          type="button"
          className="audit-strip-cell audit-strip-btn"
          onClick={() => setSection("maintenance")}
          aria-label="查看远端持久化守护与存储维护"
        >
          <div className="audit-strip-label">
            <HardDrive size={13} />
            守护与存储
          </div>
          <div className="audit-strip-val-row">
            <GlassPill
              tone={storageTone(storageHealth)}
              pulse={storageHealth?.guardStatus === "ok"}
              dot={storageHealth?.guardStatus !== "ok"}
            >
              {storageLabel(storageHealth)}
            </GlassPill>
          </div>
          <span className="audit-strip-foot truncate">
            {storageHealth
              ? `${formatBytes(storageHealth.usedBytes)} / ${formatBytes(storageHealth.maxBytes)} · 保留 ${storageHealth.retentionDays} 天`
              : "点击管理持久化守护"}
          </span>
        </button>
      </GlassCard>

      {/* 工作区双栏主体：左侧 3 分页内容 + 右侧可停靠 MemberInspector */}
      <div className="audit-workspace">
        <GlassCard className="stack audit-main">
          <div className="toolbar between audit-workspace-bar">
            <GlassSegmented<AuditSection>
              semantics="tabs"
              aria-label="流量审计分页"
              value={section}
              onChange={setSection}
              options={[
                { value: "members", label: `成员 (${members.length})` },
                { value: "connections", label: `连接 (${connections.length})` },
                {
                  value: "maintenance",
                  label: (
                    <>
                      维护
                      {hasMaintenanceAlert && <i className="audit-tab-dot" data-tone="warn" aria-hidden="true" />}
                    </>
                  ),
                },
              ]}
            />

            {section === "members" && (
              <div className="row audit-controls">
                <label className="audit-search">
                  <Search size={15} />
                  <span className="sr-only">搜索成员或来源 IP</span>
                  <input
                    value={memberSearch}
                    onChange={(e) => setMemberSearch(e.target.value)}
                    placeholder="搜索成员名或 IP"
                  />
                </label>
                <GlassSegmented<MemberViewMode>
                  aria-label="成员展示模式"
                  value={memberView}
                  onChange={switchMemberView}
                  options={[
                    {
                      value: "list",
                      label: (
                        <>
                          <List size={13} />
                          列表
                        </>
                      ),
                    },
                    {
                      value: "cards",
                      label: (
                        <>
                          <LayoutGrid size={13} />
                          卡片
                        </>
                      ),
                    },
                  ]}
                />
              </div>
            )}

            {section === "connections" && (
              <div className="row audit-controls">
                <GlassButton
                  variant={data?.enabled ? "secondary" : "primary"}
                  loading={busy === "audit"}
                  disabled={Boolean(busy) || !data}
                  onClick={() => void toggleAudit()}
                >
                  <Cable size={14} />
                  {data?.enabled ? "关闭审计" : "开启审计"}
                </GlassButton>
                <GlassButton variant="ghost" onClick={() => setPaused((p) => !p)}>
                  {paused ? <Play size={14} /> : <Pause size={14} />}
                  {paused ? "恢复刷新" : "暂停刷新"}
                </GlassButton>
              </div>
            )}

            {section === "maintenance" && (
              <div className="row audit-controls">
                {ledgerActive && (
                  <GlassButton
                    variant="ghost"
                    loading={busy === "restart-ledger"}
                    disabled={Boolean(busy) || !data}
                    onClick={() => void restartLedger()}
                  >
                    <RotateCw size={14} />
                    重启守护
                  </GlassButton>
                )}
                {needsUpgrade && (
                  <GlassButton
                    variant="primary"
                    loading={busy === "ledger"}
                    disabled={Boolean(busy) || !data}
                    onClick={() => void toggleLedger(true)}
                  >
                    <ShieldCheck size={14} />
                    升级 v2
                  </GlassButton>
                )}
                <GlassButton
                  variant={ledgerActive ? "secondary" : "primary"}
                  loading={busy === "ledger"}
                  disabled={Boolean(busy) || !data}
                  onClick={() => void toggleLedger(false)}
                >
                  <BookOpen size={14} />
                  {ledgerActive ? "停用守护" : "安装 / 开启守护"}
                </GlassButton>
              </div>
            )}
          </div>

          {section === "members" && (
            <div
              className="stack"
              onMouseEnter={() => setHoverFrozen(true)}
              onMouseLeave={() => setHoverFrozen(false)}
            >
              {node.topologyRole === "landing" && (
                <GlassNoticeBanner
                  tone="warn"
                  message="当前为落地节点：经已纳管前置中转进入的出口已自动排除；核查直连终端多地共用建议查看入口节点。"
                />
              )}

              {!data && loading ? (
                <div className="stack" style={{ gap: 10 }}>
                  <GlassSkeleton height="64px" />
                  <GlassSkeleton height="64px" />
                  <GlassSkeleton height="64px" />
                </div>
              ) : primaryDisplayMembers.length > 0 ? (
                <>
                  {memberView === "list" ? (
                    <div className="member-list">
                      {primaryDisplayMembers.map((member) => (
                        <MemberRow
                          key={member.name}
                          member={member}
                          selected={inspectedName === member.name}
                          sparkline={rateHistory.members[member.name]}
                          onSelect={(m) => handleSelectMember(m)}
                        />
                      ))}
                    </div>
                  ) : (
                    <MemberCardGrid count={primaryDisplayMembers.length}>
                      {primaryDisplayMembers.map((member) => (
                        <MemberCard
                          key={member.name}
                          member={member}
                          selected={inspectedName === member.name}
                          onSelect={(m) => handleSelectMember(m)}
                        />
                      ))}
                    </MemberCardGrid>
                  )}

                  {shouldFoldOffline && (
                    <>
                      <button
                        type="button"
                        className="member-offline-toggle"
                        aria-expanded={showOffline}
                        onClick={() => setShowOffline((v) => !v)}
                      >
                        <span>
                          其余 {quietOffline.length} 位静默离线成员（本月合计{" "}
                          {formatBytes(quietOffline.reduce((s, m) => s + m.monthBytes, 0))}）
                        </span>
                        <span className="row" style={{ gap: 4 }}>
                          {showOffline ? "收起" : "展开查看"}
                          {showOffline ? <ChevronUp size={15} /> : <ChevronDown size={15} />}
                        </span>
                      </button>
                      {showOffline &&
                        (memberView === "list" ? (
                          <div className="member-list">
                            {quietOffline.map((member) => (
                              <MemberRow
                                key={member.name}
                                member={member}
                                selected={inspectedName === member.name}
                                onSelect={(m) => handleSelectMember(m)}
                              />
                            ))}
                          </div>
                        ) : (
                          <MemberCardGrid count={quietOffline.length}>
                            {quietOffline.map((member) => (
                              <MemberCard
                                key={member.name}
                                member={member}
                                selected={inspectedName === member.name}
                                onSelect={(m) => handleSelectMember(m)}
                              />
                            ))}
                          </MemberCardGrid>
                        ))}
                    </>
                  )}
                </>
              ) : (
                <GlassEmptyState
                  icon={CircleUserRound}
                  title={memberQuery ? "没有匹配的成员" : "尚无成员流量记录"}
                  description={
                    memberQuery
                      ? "调整搜索关键词或清空搜索框。"
                      : "成员连接节点后，实时流量、地址池判定与 24h IP 轨迹将自动展示在此。"
                  }
                />
              )}
            </div>
          )}

          {section === "connections" && (
            <div className="stack">
              <div className="toolbar between audit-table-toolbar">
                <label className="audit-search">
                  <Search size={15} />
                  <span className="sr-only">搜索连接明细</span>
                  <input
                    value={connSearch}
                    onChange={(e) => setConnSearch(e.target.value)}
                    placeholder="按成员、域名、来源 IP 或入站标签搜索"
                  />
                </label>
                <div className="row audit-controls">
                  <GlassSegmented<ConnectionFilter>
                    aria-label="连接状态筛选"
                    value={connFilter}
                    onChange={setConnFilter}
                    options={[
                      { value: "all", label: "全部" },
                      { value: "active", label: "活动" },
                      { value: "risk", label: "风险" },
                    ]}
                  />
                  <select
                    aria-label="连接排序方式"
                    value={connSort}
                    onChange={(e) => setConnSort(e.target.value as ConnectionSort)}
                  >
                    <option value="recent">按最近活跃</option>
                    <option value="traffic">按流量降序</option>
                    <option value="member">按成员排序</option>
                  </select>
                </div>
              </div>

              {data?.truncated && (
                <GlassNoticeBanner
                  tone="warn"
                  message={`当前节点共有 ${data.totalActiveConnections} 条活动连接，列表仅展示流量最高的 ${data.connections.length} 条；如需断开某成员的全部连接，请点击该成员打开抽屉使用「断开全部」。`}
                />
              )}

              <p className="muted audit-caption">
                已结束连接保留 {retentionSeconds} 秒（上限 {constants.auditRecentLimit} 条），点击成员名可直接打开检查抽屉。
              </p>

              {connections.length > 0 ? (
                <div className="table-scroll audit-table">
                  <table>
                    <thead>
                      <tr>
                        <th>成员</th>
                        <th>目标域名 / IP</th>
                        <th>来源 IP</th>
                        <th>入站 / 协议</th>
                        <th>下行 / 上行</th>
                        <th>状态</th>
                        <th>操作</th>
                      </tr>
                    </thead>
                    <tbody>
                      {connections.map((conn) => {
                        const rowClass = conn.domesticLeak
                          ? "audit-risk-row"
                          : conn.suspiciousLocation
                            ? "audit-warning-row"
                            : ""
                        return (
                          <tr key={conn.id} className={rowClass}>
                            <td>
                              <button
                                type="button"
                                className="audit-link-btn"
                                onClick={() => {
                                  const target = members.find((m) => m.name === conn.user)
                                  if (target) handleSelectMember(target, "connections")
                                }}
                              >
                                {conn.user || "未标注"}
                              </button>
                            </td>
                            <td>
                              <span className="audit-host truncate" title={`${conn.host || conn.destIp}:${conn.port}`}>
                                {conn.host || conn.destIp}:{conn.port}
                              </span>
                              {(conn.suspiciousLocation || conn.domesticLeak) && (
                                <div className="row" style={{ gap: 5, marginTop: 4 }}>
                                  {conn.suspiciousLocation && <GlassPill tone="warn">定位上报</GlassPill>}
                                  {conn.domesticLeak && <GlassPill tone="danger">国内泄露</GlassPill>}
                                </div>
                              )}
                            </td>
                            <td className="mono">{conn.sourceIp || "—"}</td>
                            <td>
                              <span>{conn.inboundTag || "—"}</span>
                              <small>{conn.network.toUpperCase()}</small>
                            </td>
                            <td className="mono">
                              ↓{formatBytes(conn.download)}
                              <small>↑{formatBytes(conn.upload)}</small>
                            </td>
                            <td>
                              <GlassPill tone={conn.ended ? "neutral" : "good"} dot>
                                {conn.ended ? `已结束 · ${formatTime(conn.lastSeenMs)}` : "活跃"}
                              </GlassPill>
                            </td>
                            <td>
                              <GlassButton
                                variant="ghost"
                                disabled={conn.ended || Boolean(busy)}
                                loading={busy === `connection:${conn.id}`}
                                onClick={() => void disconnect(conn)}
                              >
                                <Unplug size={13} />
                                断开
                              </GlassButton>
                            </td>
                          </tr>
                        )
                      })}
                    </tbody>
                  </table>
                </div>
              ) : (
                <GlassEmptyState
                  icon={Cable}
                  title={
                    data?.enabled === false
                      ? "当前节点尚未开启连接审计"
                      : connQuery || connFilter !== "all"
                        ? "没有符合条件的连接"
                        : "当前无活动或近期连接"
                  }
                  description={
                    data?.enabled === false
                      ? "开启后仅在 VPS 本地 127.0.0.1 监听统计接口，公网零暴露。"
                      : "等待新流量进入或调整上方筛选条件。"
                  }
                >
                  {data?.enabled === false && (
                    <GlassButton variant="primary" loading={busy === "audit"} onClick={() => void toggleAudit()}>
                      开启本地连接审计
                    </GlassButton>
                  )}
                </GlassEmptyState>
              )}
            </div>
          )}

          {section === "maintenance" && (
            <div className="stack storage-maintenance">
              <div className="toolbar between">
                <h3>{node.name} · 存储维护中心</h3>
                <GlassPill tone={storageTone(storageHealth)} aria-label={storageLabel(storageHealth)} dot>
                  {storageLabel(storageHealth)}
                </GlassPill>
              </div>
              {storageResult?.nodeId === nodeId && (
                <GlassNoticeBanner tone={storageResult.tone} message={storageResult.message}
                  actionLabel={storageResult.tone === "good" ? undefined : "刷新状态"}
                  onRetry={() => void reload()} />
              )}
              {storageProblems.map((problem) => (
                <GlassNoticeBanner key={problem.code} tone={problem.severity === "danger" ? "danger" : "warn"} message={problem.message} />
              ))}
              <div className="audit-storage-grid">
                <section className="subcard stack audit-storage-box">
                  {(() => {
                    const v3Metrics = storageHealth?.v3MetricsBytes ?? 0
                    const v3Probes = storageHealth?.v3ProbeBytes ?? 0
                    const v2Metrics =
                      storageHealth?.v2MetricsBytes != null
                        ? storageHealth.v2MetricsBytes
                        : storageHealth?.v3Active
                          ? 0
                          : (storageHealth?.metricsBytes ?? 0)
                    const v2Ledger = storageHealth?.v2LedgerBytes ?? storageHealth?.ledgerBytes ?? 0
                    const showV3 = Boolean(storageHealth?.v3Active || v3Metrics > 0 || v3Probes > 0)
                    const rows = storageHealth
                      ? [
                          ...(showV3
                            ? [
                                { label: "v3 资源曲线", bytes: v3Metrics },
                                { label: "v3 三网探针", bytes: v3Probes },
                              ]
                            : []),
                          ...(v2Metrics > 0 || !showV3
                            ? [{ label: "v2 资源曲线", bytes: v2Metrics }]
                            : []),
                          { label: "累计流量账本", bytes: v2Ledger },
                        ]
                      : []
                    const displayedTotal = storageHealth
                      ? rows.reduce((sum, item) => sum + item.bytes, 0)
                      : undefined
                    const barPct =
                      displayedTotal != null && storageHealth?.maxBytes
                        ? Math.min(100, (displayedTotal / storageHealth.maxBytes) * 100)
                        : usedPct
                    return (
                      <>
                        <div className="row between">
                          <strong>远端历史目录</strong>
                          <span className="mono">
                            {storageHealth && displayedTotal != null
                              ? `${formatBytes(displayedTotal)} / ${formatBytes(storageHealth.maxBytes)}`
                              : "—"}
                          </span>
                        </div>
                        <GlassProgressBar value={barPct} tone={barPct >= uiConfig.thresholds.resourceWarnPct ? "warn" : "accent"} />
                        <dl className="storage-file-list">
                          {rows.length > 0 ? (
                            rows.map((item) => (
                              <div key={item.label}>
                                <dt>{item.label}</dt>
                                <dd>{formatBytes(item.bytes)}</dd>
                              </div>
                            ))
                          ) : (
                            <div><dt>历史明细</dt><dd>—</dd></div>
                          )}
                        </dl>
                      </>
                    )
                  })()}
                  <span className="muted audit-storage-sub">{storageHealth?.sampleCount.toLocaleString() ?? "—"} 个资源采样点</span>
                </section>
                <section className="subcard stack audit-storage-box">
                  <strong>写入与磁盘</strong>
                  <span>最近写入 {storageHealth?.lastWriteAgeSec != null ? `${storageHealth.lastWriteAgeSec} 秒前` : storageHealth?.updatedAt ? formatRelativeAge(storageHealth.updatedAt * 1000) : "—"}</span>
                  <span className="muted audit-storage-sub">{storageHealth?.oldestTs && storageHealth.newestTs
                    ? `${formatDateTime(storageHealth.oldestTs * 1000)} → ${formatDateTime(storageHealth.newestTs * 1000)}` : "尚无资源曲线"}</span>
                  <GlassProgressBar value={storageHealth?.diskUsedPct ?? 0} tone={(storageHealth?.diskUsedPct ?? 0) >= uiConfig.thresholds.resourceWarnPct ? "warn" : "accent"} />
                  <span className="muted audit-storage-sub">{storageHealth?.diskTotalBytes
                    ? `根分区已用 ${storageHealth.diskUsedPct}% · 剩余 ${formatBytes(storageHealth.diskFreeBytes)}` : "等待磁盘信息"}</span>
                  <span className="muted audit-storage-sub">上次清理 {storageHealth?.lastPruneAt ? formatDateTime(storageHealth.lastPruneAt * 1000) : "—"}</span>
                </section>
              </div>
              <section className="subcard stack audit-storage-box">
                <div className="toolbar between">
                  <strong>自动滚动保留上限</strong>
                  <GlassSegmented<number> aria-label="VPS 历史保留天数" value={storageHealth?.retentionDays ?? 7}
                    options={retentionOptions} onChange={(days) => { if (!busy) void updateRetention(days) }} />
                </div>
                <p className="muted audit-storage-sub">保留天数与目录配额共同限制历史范围，守护收到策略后即时裁剪。</p>
                <div className="toolbar audit-controls">
                  <GlassButton variant="ghost" loading={busy === "metrics"} disabled={Boolean(busy) || !storageHealth} onClick={() => void runStorageCleanup("metrics")}><Trash2 size={14} />清理曲线历史</GlassButton>
                  <GlassButton variant="ghost" loading={busy === "probes"} disabled={Boolean(busy) || !storageHealth} onClick={() => void runStorageCleanup("probes")}><Trash2 size={14} />清理探针历史</GlassButton>
                  <GlassButton variant="ghost" loading={busy === "ips"} disabled={Boolean(busy) || !storageHealth} onClick={() => void runStorageCleanup("ips")}><Trash2 size={14} />清理 IP 轨迹</GlassButton>
                  <GlassButton variant="danger" loading={busy === "all"} disabled={Boolean(busy) || !storageHealth} onClick={() => void runStorageCleanup("all")}><Trash2 size={14} />清理全部远端历史</GlassButton>
                  <GlassButton variant="ghost" loading={loading} disabled={Boolean(busy)} onClick={() => void reload()}><RefreshCw size={14} />刷新状态</GlassButton>
                </div>
                <p className="storage-protected"><ShieldCheck size={14} />累计流量账本 traffic_ledger.json 与节点配置 config.json 受保护</p>
              </section>
              <LocalCachePanel />
            </div>
          )}
        </GlassCard>

        <MemberInspector
          open={Boolean(inspectedMember)}
          mode={drawerMode}
          nodeId={nodeId}
          node={node}
          member={inspectedMember}
          initialTab={inspectorTab}
          sparkline={inspectedMember ? rateHistory.members[inspectedMember.name] : undefined}
          truncatedConnections={Boolean(data?.truncated)}
          onClose={() => setInspectedName("")}
          onMutated={() => reload()}
        />
      </div>
    </div>
  )
}
