import { useEffect, useMemo, useState } from "react"
import {
  ArrowUpRight,
  Check,
  FileCode2,
  Globe,
  Pause,
  Play,
  Plus,
  QrCode,
  RotateCcw,
  ShieldCheck,
  Trash2,
  Unplug,
  X,
} from "lucide-react"
import { useAction, useApp } from "../../context/AppContext"
import { api } from "../../services/api"
import { mutateMemberLifecycle, supportsMembers, usesPrimaryMemberApi } from "../../services/memberActions"
import type {
  InboundUser,
  ManagedNode,
  SingboxConfig,
  SingboxInbound,
  TrustedCidrEntry,
} from "../../types/ipc"
import { errorMessage, formatBytes, formatDateTime } from "../../utils/format"
import { formatCalmRate, type MemberViewModel } from "../../utils/members"
import {
  GlassButton,
  GlassDrawer,
  GlassEmptyState,
  GlassPill,
  GlassProgressBar,
  GlassSegmented,
  GlassSkeleton,
  GlassSparkline,
} from "../glass"
import "./members.css"

export type InspectorTab = "overview" | "connections" | "ips" | "access"

const TAB_OPTIONS: { value: InspectorTab; label: string }[] = [
  { value: "overview", label: "概览" },
  { value: "connections", label: "连接" },
  { value: "ips", label: "IP 轨迹" },
  { value: "access", label: "门禁" },
]

interface MemberInspectorProps {
  open: boolean
  mode: "dock" | "modal" | "sheet"
  nodeId: string
  node?: ManagedNode
  member: MemberViewModel | null
  initialTab?: InspectorTab
  sparkline?: number[]
  truncatedConnections?: boolean
  onClose: () => void
  onMutated: () => Promise<void> | void
}

interface MatchedInboundUser {
  inbound: SingboxInbound
  index: number
  user: InboundUser
  primary: boolean
  canDelete: boolean
  lastEnabled: boolean
}

export function MemberInspector({
  open,
  mode,
  nodeId,
  node,
  member,
  initialTab = "overview",
  sparkline = [],
  truncatedConnections = false,
  onClose,
  onMutated,
}: MemberInspectorProps) {
  const { setConfig, confirm, notify, openShare, openUsersWithSearch } = useApp()
  const { busy, run } = useAction()
  const [tab, setTab] = useState<InspectorTab>(initialTab)
  const [editingQuota, setEditingQuota] = useState(false)
  const [quotaDraft, setQuotaDraft] = useState("")
  const [newCidr, setNewCidr] = useState("")
  const [newCidrNote, setNewCidrNote] = useState("")
  const [sbConfig, setSbConfig] = useState<SingboxConfig | null>(null)
  const [sbNodeId, setSbNodeId] = useState<string>("")
  const [sbLoading, setSbLoading] = useState(false)
  const [sbError, setSbError] = useState<string | null>(null)

  useEffect(() => {
    setTab(initialTab)
  }, [initialTab, member?.name])

  useEffect(() => {
    setEditingQuota(false)
    setQuotaDraft(member?.quotaGb ? String(member.quotaGb) : "")
  }, [member?.name, member?.quotaGb])

  // 切换到新节点或重新打开时按需拉取一次节点入站清单（用于快捷停用/分享与「门禁」页签）
  useEffect(() => {
    if (!open || !nodeId) return
    if (sbNodeId === nodeId && sbConfig) return
    let cancelled = false
    setSbLoading(true)
    setSbError(null)
    api
      .fetchSingboxConfig({ nodeId })
      .then((res) => {
        if (!cancelled) {
          setSbConfig(res)
          setSbNodeId(nodeId)
        }
      })
      .catch((err) => {
        if (!cancelled) setSbError(errorMessage(err))
      })
      .finally(() => {
        if (!cancelled) setSbLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [open, nodeId, sbNodeId, sbConfig])

  const matchedInbounds: MatchedInboundUser[] = useMemo(() => {
    if (!member || !sbConfig?.installed) return []
    const out: MatchedInboundUser[] = []
    sbConfig.inbounds.forEach((inbound, index) => {
      const enabledCount = inbound.usersDetail.filter((u) => u.enabled !== false).length
      const user = inbound.usersDetail.find((u) => (u.name || u.username) === member.name)
      if (!user) return
      const primary = usesPrimaryMemberApi(node?.nodeRole ?? "vps", Boolean(node?.isPrimary), inbound, index)
      const enabled = user.enabled !== false
      out.push({
        inbound,
        index,
        user,
        primary,
        canDelete: supportsMembers(inbound),
        lastEnabled: enabled && enabledCount <= 1,
      })
    })
    return out
  }, [member, sbConfig, node])

  const primaryAccess = matchedInbounds.find((item) => item.primary) ?? null
  const firstShareable = matchedInbounds[0] ?? null

  async function refreshSingbox() {
    if (!nodeId) return
    try {
      const res = await api.fetchSingboxConfig({ nodeId })
      setSbConfig(res)
      setSbNodeId(nodeId)
      setSbError(null)
    } catch (err) {
      setSbError(errorMessage(err))
    }
  }

  async function handleSaveQuota(unlimited: boolean) {
    if (!member) return
    const parsed = unlimited ? null : Number(quotaDraft.trim())
    if (!unlimited && (!Number.isFinite(parsed) || (parsed ?? 0) <= 0)) {
      notify("请输入大于 0 的配额数值（单位 GB）", "warn")
      return
    }
    await run(
      "save-quota",
      async () => {
        const nextCfg = await api.saveMemberQuota({
          nodeId,
          member: member.name,
          quotaGb: parsed,
          unlimited,
        })
        setConfig(nextCfg)
        setEditingQuota(false)
      },
      unlimited ? `已将「${member.name}」设为不限配额` : `已更新「${member.name}」月度配额为 ${parsed} GB`,
    )
  }

  async function handleResetMonth() {
    if (!member) return
    const ok = await confirm({
      title: `重置「${member.name}」本月流量`,
      message: "仅将当前成员的本月累计流量清零；今日统计、历史总流量与 24h IP 轨迹均会保留。",
      confirmLabel: "仅重置本月",
      danger: true,
    })
    if (!ok) return
    await run(
      "reset-month",
      async () => {
        const res = await api.manageLedger({
          nodeId,
          action: "reset_member_month",
          username: member.name,
        })
        if (!res.ok) throw new Error(res.message || "重置本月流量失败")
        await onMutated()
      },
      `已重置「${member.name}」本月流量`,
    )
  }

  async function handleDisconnectOne(connId: string) {
    if (!member) return
    await run(
      `kill-conn-${connId}`,
      async () => {
        await api.killAuditConnection({ nodeId, connId })
        await onMutated()
      },
      "连接已断开",
    )
  }

  async function handleDisconnectAll() {
    if (!member) return
    const count = member.activeConns || member.connections.length
    const ok = await confirm({
      title: `断开「${member.name}」全部活动连接`,
      message: `将在服务端全量定位并逐条断开「${member.name}」当前的 ${count} 条活动连接，不影响节点上其他成员。`,
      confirmLabel: `断开全部 ${count} 条`,
      danger: true,
    })
    if (!ok) return
    await run(
      "kill-all-member",
      async () => {
        const res = await api.killMemberConnections({ nodeId, member: member.name })
        if (!res.ok && res.failed > 0) {
          throw new Error(res.message || `部分连接断开失败（失败 ${res.failed} 条）`)
        }
        await onMutated()
        return res
      },
      `已断开「${member.name}」活动连接`,
    )
  }

  async function persistPolicy(trustMultiExit: boolean, trustedCidrs: TrustedCidrEntry[], okMsg: string) {
    if (!member) return
    await run(
      "save-policy",
      async () => {
        const nextCfg = await api.saveMemberPolicy({
          nodeId,
          member: member.name,
          trustMultiExit,
          trustedCidrs,
        })
        setConfig(nextCfg)
        await onMutated()
      },
      okMsg,
    )
  }

  async function handleTogglePoolTrust(poolCidr: string, currentlyTrusted: boolean) {
    if (!member) return
    const existing = member.policy?.trustedCidrs ?? []
    const next = currentlyTrusted
      ? existing.filter((e) => e.network !== poolCidr)
      : [...existing, { network: poolCidr, note: "地址池白名单" }]
    await persistPolicy(
      Boolean(member.policy?.trustMultiExit),
      next,
      currentlyTrusted ? `已移除信任网段 ${poolCidr}` : `已将 ${poolCidr} 加入「${member.name}」信任网段`,
    )
  }

  async function handleAddCustomCidr() {
    if (!member) return
    const net = newCidr.trim()
    if (!net) return
    const existing = member.policy?.trustedCidrs ?? []
    await persistPolicy(
      Boolean(member.policy?.trustMultiExit),
      [...existing, { network: net, note: newCidrNote.trim() || "手动添加" }],
      `已添加信任网段 ${net}`,
    )
    setNewCidr("")
    setNewCidrNote("")
  }

  async function handleRemoveCidr(network: string) {
    if (!member) return
    const existing = member.policy?.trustedCidrs ?? []
    await persistPolicy(
      Boolean(member.policy?.trustMultiExit),
      existing.filter((item) => item.network !== network),
      `已移除信任网段 ${network}`,
    )
  }

  async function handleLifecycle(match: MatchedInboundUser, op: "pause" | "resume" | "delete") {
    const uname = match.user.name || match.user.username || member?.name || "成员"
    const verb = op === "delete" ? "删除" : op === "pause" ? "停用" : "启用"
    if (op !== "resume") {
      const ok = await confirm({
        title: `${verb}「${uname}」`,
        message:
          op === "delete"
            ? `将从入站 ${match.inbound.tag} 中永久删除此成员凭据，操作不可撤销。`
            : `停用后「${uname}」将无法继续连接入站 ${match.inbound.tag}，随时可以重新启用。`,
        confirmLabel: `${verb}成员`,
        danger: op === "delete",
      })
      if (!ok) return
    }
    await run(
      `access-${match.inbound.tag}-${op}`,
      async () => {
        await mutateMemberLifecycle(
          {
            nodeId,
            nodeRole: node?.nodeRole ?? "vps",
            isPrimary: Boolean(node?.isPrimary),
            inbound: match.inbound,
            inboundIndex: match.index,
            user: match.user,
          },
          op,
        )
        await refreshSingbox()
        await onMutated()
      },
      `成员「${uname}」已${verb}`,
    )
  }

  if (!member) {
    return (
      <GlassDrawer open={false} mode={mode} title="" onClose={onClose}>
        {null}
      </GlassDrawer>
    )
  }

  const rate = formatCalmRate(member.upBps, member.downBps, member.rateState, member.activeConns)
  const nowSec = Math.floor(Date.now() / 1000)
  const windowStartSec = nowSec - 86_400
  const trustedEntries = member.policy?.trustedCidrs ?? []
  const trustMultiExit = Boolean(member.policy?.trustMultiExit)

  return (
    <GlassDrawer
      open={open}
      mode={mode}
      title={member.name}
      badge={
        <GlassPill
          tone={member.risk.tone}
          pulse={member.online && member.risk.tone === "good"}
          dot={!member.online || member.risk.tone !== "good"}
        >
          {member.assessment.riskLabel || member.risk.label}
        </GlassPill>
      }
      subtitle={
        member.online
          ? `${member.activeConns} 条连接 · ${member.activeIps.length || 1} IP / ${Math.max(1, member.activePools.length)} 地址池`
          : `当前离线 · 24h 出现 ${member.assessment.distinctIps24h} 个公网 IP`
      }
      onClose={onClose}
    >
      {/* 顶部快捷操作条 */}
      <div className="inspector-quickbar">
        {primaryAccess && (
          <GlassButton
            disabled={!!busy || (primaryAccess.user.enabled !== false && primaryAccess.lastEnabled)}
            loading={busy === `access-${primaryAccess.inbound.tag}-${primaryAccess.user.enabled !== false ? "pause" : "resume"}`}
            title={primaryAccess.lastEnabled ? "至少保留一名启用成员" : undefined}
            onClick={() =>
              void handleLifecycle(primaryAccess, primaryAccess.user.enabled !== false ? "pause" : "resume")
            }
          >
            {primaryAccess.user.enabled !== false ? <Pause size={14} /> : <Play size={14} />}
            {primaryAccess.user.enabled !== false ? "停用" : "启用"}
          </GlassButton>
        )}
        <GlassButton disabled={!!busy} loading={busy === "reset-month"} onClick={() => void handleResetMonth()}>
          <RotateCcw size={14} />
          重置本月
        </GlassButton>
        {node && firstShareable && (
          <GlassButton
            variant="ghost"
            onClick={() => openShare(node, firstShareable.inbound, firstShareable.user, "qr")}
          >
            <QrCode size={14} />
            分享
          </GlassButton>
        )}
      </div>

      <GlassSegmented
        className="inspector-tabs"
        semantics="tabs"
        aria-label="成员详情分页"
        options={TAB_OPTIONS}
        value={tab}
        onChange={setTab}
      />

      {tab === "overview" && (
        <>
          <div className="inspector-kpi-grid">
            <div className="inspector-tile">
              <span className="inspector-tile-label">本月累计</span>
              <span className="inspector-tile-val">{formatBytes(member.monthBytes)}</span>
              <span className="inspector-tile-sub">
                ↓ {formatBytes(member.monthDown)} · ↑ {formatBytes(member.monthUp)}
              </span>
            </div>
            <div className="inspector-tile">
              <span className="inspector-tile-label">今日累计</span>
              <span className="inspector-tile-val">{formatBytes(member.todayBytes)}</span>
              <span className="inspector-tile-sub">全节点占比 {member.sharePct}%</span>
            </div>
            <div className="inspector-tile">
              <span className="inspector-tile-label">实时速率</span>
              <span className="inspector-tile-val" style={{ fontSize: "var(--fs-body)" }}>
                {rate.text}
              </span>
              <GlassSparkline
                points={sparkline}
                width={120}
                height={20}
                tone={member.risk.isRedAnchor ? "danger" : "accent"}
                idle={rate.idle}
                label={`${member.name} 10 分钟吞吐趋势`}
              />
            </div>
            <div className="inspector-tile">
              <span className="inspector-tile-label">活动连接</span>
              <span className="inspector-tile-val">{member.activeConns} 条</span>
              <span className="inspector-tile-sub">
                24h 峰值并发 {member.assessment.peakConcurrentSubnets24h} 段
              </span>
            </div>
          </div>

          {/* 内联月度配额设置 */}
          <div className="inspector-section">
            <div className="inspector-section-head">
              <h3>月度配额提醒</h3>
              {!editingQuota && (
                <GlassButton variant="ghost" onClick={() => setEditingQuota(true)}>
                  {member.quotaGb != null ? `${member.quotaGb} GB · 编辑` : "不限 · 设置"}
                </GlassButton>
              )}
            </div>
            {member.quotaGb != null && (
              <>
                <GlassProgressBar value={member.quotaPct ?? 0} tone={member.quotaTone} />
                <span className="inspector-tile-sub">
                  已使用 {formatBytes(member.monthBytes)} / {member.quotaGb} GB（{Math.round(member.quotaPct ?? 0)}%）
                </span>
              </>
            )}
            {editingQuota && (
              <div className="inspector-quota-form">
                <input
                  type="number"
                  min={1}
                  max={1000000}
                  step="any"
                  aria-label="月度配额 GB"
                  placeholder="例如 200"
                  value={quotaDraft}
                  onChange={(e) => setQuotaDraft(e.target.value)}
                />
                <span className="muted">GB</span>
                <GlassButton
                  variant="primary"
                  loading={busy === "save-quota"}
                  disabled={!!busy}
                  onClick={() => void handleSaveQuota(false)}
                >
                  <Check size={14} />
                  保存
                </GlassButton>
                <GlassButton disabled={!!busy} onClick={() => void handleSaveQuota(true)}>
                  设为不限
                </GlassButton>
                <GlassButton variant="ghost" onClick={() => setEditingQuota(false)}>
                  取消
                </GlassButton>
              </div>
            )}
          </div>

          {/* 风险判定与依据说明 */}
          <div className="inspector-section">
            <div className="inspector-section-head">
              <h3>防共用判定依据</h3>
              <GlassPill tone={member.risk.tone} dot>
                {member.risk.label}
              </GlassPill>
            </div>
            <p className="muted">{member.risk.description}</p>
            {(member.assessment.excludedRelayIps?.length ?? 0) > 0 && (
              <p className="inspector-tile-sub">
                已自动排除纳管中转出口：{member.assessment.excludedRelayIps?.join(", ")}
              </p>
            )}
            {member.risk.level === "same_pool" && member.activePools.length > 0 && (
              <div className="row" style={{ flexWrap: "wrap" }}>
                <GlassButton
                  variant="pill"
                  disabled={!!busy}
                  loading={busy === "save-policy"}
                  onClick={() => void handleTogglePoolTrust(member.activePools[0]!, false)}
                >
                  <ShieldCheck size={14} />
                  信任当前运营商池 {member.activePools[0]}
                </GlassButton>
              </div>
            )}
          </div>
        </>
      )}

      {tab === "connections" && (
        <>
          <div className="row between">
            <span className="muted">
              当前展示 {member.connections.length} 条
              {truncatedConnections ? `（成员总计 ${member.activeConns} 条，断开全部将服务端全量执行）` : ""}
            </span>
            <GlassButton
              variant="danger"
              disabled={!!busy || (member.activeConns === 0 && member.connections.length === 0)}
              loading={busy === "kill-all-member"}
              onClick={() => void handleDisconnectAll()}
            >
              <Unplug size={14} />
              断开全部 {member.activeConns || member.connections.length} 条
            </GlassButton>
          </div>

          {member.connections.length === 0 ? (
            <GlassEmptyState
              icon={Unplug}
              title="当前无活动连接"
              description="该成员目前没有正在传输的活跃会话。"
            />
          ) : (
            <div className="inspector-conn-list">
              {member.connections.map((conn) => (
                <div key={conn.id} className="inspector-conn-item">
                  <div className="inspector-conn-main">
                    <span className="inspector-conn-host truncate" title={`${conn.host}:${conn.port}`}>
                      {conn.host || conn.destIp}:{conn.port}
                    </span>
                    <div className="inspector-conn-meta">
                      <span className="mono">{conn.sourceIp || "—"}</span>
                      {conn.inboundTag && <span>· {conn.inboundTag}</span>}
                      <span>· {conn.network.toUpperCase()}</span>
                      <span>
                        · ↓{formatBytes(conn.download)} ↑{formatBytes(conn.upload)}
                      </span>
                      {conn.suspiciousLocation && <GlassPill tone="warn">定位上报</GlassPill>}
                      {conn.domesticLeak && <GlassPill tone="danger">国内泄露</GlassPill>}
                    </div>
                  </div>
                  <GlassButton
                    variant="ghost"
                    className="icon-button"
                    aria-label={`断开连接 ${conn.host}`}
                    disabled={!!busy}
                    loading={busy === `kill-conn-${conn.id}`}
                    onClick={() => void handleDisconnectOne(conn.id)}
                  >
                    <X size={15} />
                  </GlassButton>
                </div>
              ))}
            </div>
          )}
        </>
      )}

      {tab === "ips" && (
        <>
          {/* 24 小时 IP 地址池时间泳道 */}
          {member.poolGroups.length > 0 && (
            <div className="inspector-section">
              <div className="inspector-section-head">
                <h3>24 小时地址池泳道</h3>
                <span className="inspector-tile-sub">{member.poolGroups.length} 个地址池</span>
              </div>
              <div className="inspector-swimlane">
                {member.poolGroups.slice(0, 6).map((group) => (
                  <div key={group.poolPrefix} className="swimlane-row">
                    <span className="mono truncate" title={group.poolPrefix}>
                      {group.poolPrefix}
                    </span>
                    <div className="swimlane-track" data-tone={group.activeCount > 0 ? "accent" : "neutral"}>
                      {group.entries.map((entry) => {
                        const startPct = Math.max(
                          0,
                          Math.min(96, ((entry.firstSeen - windowStartSec) / 86_400) * 100),
                        )
                        const endPct = Math.max(
                          startPct + 2,
                          Math.min(100, ((entry.lastSeen - windowStartSec) / 86_400) * 100),
                        )
                        return (
                          <span
                            key={entry.ip}
                            className="swimlane-seg"
                            title={`${entry.ip} · ${formatDateTime(entry.firstSeen * 1000)} ~ ${formatDateTime(entry.lastSeen * 1000)}`}
                            style={{ left: `${startPct}%`, width: `${Math.max(2.5, endPct - startPct)}%` }}
                          />
                        )
                      })}
                    </div>
                  </div>
                ))}
                <div className="swimlane-axis">
                  <span>-24h</span>
                  <span>-12h</span>
                  <span>现在</span>
                </div>
              </div>
            </div>
          )}

          {/* 按 /16 & /48 地址池分组的 IP 清单 */}
          {member.poolGroups.length === 0 ? (
            <GlassEmptyState
              icon={Globe}
              title="暂无 24h 公网 IP 轨迹"
              description="开启远端 v2 持久化守护后，离线期间的公网出口轨迹也会自动留存。"
            />
          ) : (
            <div className="inspector-pool-list">
              {member.poolGroups.map((group) => (
                <div key={group.poolPrefix} className="inspector-pool-card">
                  <div className="row between">
                    <div className="row" style={{ gap: 6 }}>
                      <span className="mono" style={{ fontWeight: 600, fontSize: "var(--fs-sm)" }}>
                        {group.poolPrefix}
                      </span>
                      {group.activeCount > 0 && (
                        <GlassPill tone="good" pulse>
                          在线 {group.activeCount}
                        </GlassPill>
                      )}
                      {group.trusted && <GlassPill tone="accent">已信任</GlassPill>}
                    </div>
                    <GlassButton
                      variant="ghost"
                      disabled={!!busy}
                      onClick={() => void handleTogglePoolTrust(group.poolPrefix, group.trusted)}
                    >
                      {group.trusted ? "取消信任" : "信任此池"}
                    </GlassButton>
                  </div>
                  {group.entries.map((entry) => (
                    <div key={entry.ip} className="inspector-ip-row">
                      <span className="mono">{entry.ip}</span>
                      <span className="inspector-tile-sub">
                        {entry.active ? "当前在线" : formatDateTime(entry.lastSeen * 1000)} · {entry.hits} 次
                      </span>
                    </div>
                  ))}
                </div>
              ))}
            </div>
          )}

          {/* 成员级信任策略与 CIDR 白名单 */}
          <div className="inspector-section">
            <div className="inspector-section-head">
              <h3>信任策略与白名单</h3>
              <ShieldCheck size={16} />
            </div>
            <label className="check-row">
              <input
                type="checkbox"
                checked={trustMultiExit}
                disabled={!!busy}
                onChange={(e) =>
                  void persistPolicy(
                    e.target.checked,
                    trustedEntries,
                    e.target.checked ? `已信任「${member.name}」多出口访问` : `已恢复「${member.name}」多出口监测`,
                  )
                }
              />
              <span>信任此成员多出口（本人多设备/多宽带免报共用）</span>
            </label>
            {trustedEntries.length > 0 && (
              <div className="stack" style={{ gap: 6 }}>
                {trustedEntries.map((entry) => (
                  <div key={entry.network} className="inspector-cidr-chip">
                    <span className="mono">
                      {entry.network}
                      {entry.note ? ` · ${entry.note}` : ""}
                    </span>
                    <GlassButton
                      variant="ghost"
                      className="icon-button"
                      aria-label={`移除信任网段 ${entry.network}`}
                      disabled={!!busy}
                      onClick={() => void handleRemoveCidr(entry.network)}
                    >
                      <X size={14} />
                    </GlassButton>
                  </div>
                ))}
              </div>
            )}
            <form
              className="inspector-cidr-form"
              onSubmit={(e) => {
                e.preventDefault()
                void handleAddCustomCidr()
              }}
            >
              <input
                aria-label="新增信任网段 CIDR"
                placeholder="如 198.18.0.0/16"
                value={newCidr}
                onChange={(e) => setNewCidr(e.target.value)}
                disabled={!!busy}
              />
              <input
                aria-label="信任网段备注"
                placeholder="备注（可选）"
                value={newCidrNote}
                onChange={(e) => setNewCidrNote(e.target.value)}
                disabled={!!busy}
              />
              <GlassButton type="submit" disabled={!!busy || !newCidr.trim()}>
                <Plus size={14} />
                添加
              </GlassButton>
            </form>
          </div>
        </>
      )}

      {tab === "access" && (
        <>
          {sbLoading && (
            <div className="stack" style={{ gap: 8 }}>
              <GlassSkeleton height="54px" />
              <GlassSkeleton height="54px" />
            </div>
          )}
          {!sbLoading && sbError && <p className="muted">读取节点入站失败：{sbError}</p>}
          {!sbLoading && !sbError && matchedInbounds.length === 0 && (
            <GlassEmptyState
              icon={ShieldCheck}
              title="当前节点未找到同名入站凭据"
              description="该成员可能仅存在于历史流量账本中，或已从入站配置移除。"
            />
          )}
          {!sbLoading && matchedInbounds.length > 0 && (
            <div className="inspector-inbound-list">
              {matchedInbounds.map((match) => {
                const enabled = match.user.enabled !== false
                return (
                  <div key={match.inbound.tag} className="inspector-pool-card">
                    <div className="row between">
                      <div className="row" style={{ gap: 6 }}>
                        <GlassPill>{match.inbound.type.toUpperCase()}</GlassPill>
                        <strong className="truncate">{match.inbound.tag}</strong>
                        <span className="inspector-tile-sub">:{match.inbound.listenPort ?? "—"}</span>
                      </div>
                      <GlassPill tone={enabled ? "good" : "neutral"} dot>
                        {enabled ? "已启用" : "已停用"}
                      </GlassPill>
                    </div>
                    <div className="inspector-quickbar">
                      {node && (
                        <>
                          <GlassButton
                            variant="ghost"
                            onClick={() => openShare(node, match.inbound, match.user, "qr")}
                          >
                            <QrCode size={14} />
                            二维码
                          </GlassButton>
                          <GlassButton
                            variant="ghost"
                            onClick={() => openShare(node, match.inbound, match.user, "yaml")}
                          >
                            <FileCode2 size={14} />
                            YAML
                          </GlassButton>
                        </>
                      )}
                      {match.primary && (
                        <GlassButton
                          disabled={!!busy || match.lastEnabled}
                          title={match.lastEnabled ? "至少保留一名启用成员" : undefined}
                          onClick={() => void handleLifecycle(match, enabled ? "pause" : "resume")}
                        >
                          {enabled ? <Pause size={14} /> : <Play size={14} />}
                          {enabled ? "停用" : "启用"}
                        </GlassButton>
                      )}
                      {match.canDelete && (
                        <GlassButton
                          variant="danger"
                          disabled={!!busy || match.lastEnabled}
                          title={match.lastEnabled ? "至少保留一名启用成员" : "删除凭据"}
                          onClick={() => void handleLifecycle(match, "delete")}
                        >
                          <Trash2 size={14} />
                          删除
                        </GlassButton>
                      )}
                    </div>
                  </div>
                )
              })}
            </div>
          )}
          <GlassButton
            variant="ghost"
            onClick={() => {
              onClose()
              openUsersWithSearch(member.name)
            }}
          >
            在「用户与门禁」中管理全部节点凭据
            <ArrowUpRight size={14} />
          </GlassButton>
        </>
      )}
    </GlassDrawer>
  )
}
