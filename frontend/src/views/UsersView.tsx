import { useState } from "react"
import {
  Check,
  CircleUserRound,
  FileCode2,
  Network,
  Pause,
  Play,
  Plus,
  QrCode,
  RefreshCw,
  Search,
  Server,
  ShieldCheck,
  Trash2,
  Users,
} from "lucide-react"
import { useApp, useResource, useAction } from "../context/AppContext"
import {
  GlassButton,
  GlassCard,
  GlassEmptyState,
  GlassNoticeBanner,
  GlassPill,
  GlassSegmented,
} from "../components/glass"
import { api } from "../services/api"
import type { InboundUser, NodeUsersResult, OperationResult, SingboxInbound } from "../types/ipc"
import { errorMessage } from "../utils/format"
import "./engine.css"

type Role = "all" | "vps" | "nat"
const roleOptions: { value: Role; label: string }[] = [
  { value: "all", label: "全部节点" },
  { value: "vps", label: "VPS" },
  { value: "nat", label: "NAT / 转发" },
]

// 与远端探针的独立用户编辑能力一致；传统 Shadowsocks 单密码配置不提供成员新增。
function supportsMembers(inbound: SingboxInbound) {
  return (
    ["vless", "vmess", "trojan", "hysteria2", "tuic", "anytls", "socks", "http", "mixed"].includes(inbound.type) ||
    (inbound.type === "shadowsocks" && !!inbound.method?.startsWith("2022-"))
  )
}

function usesPrimaryMemberApi(row: NodeUsersResult, inbound: SingboxInbound, index: number) {
  return (
    (row.isPrimary || row.nodeRole === "vps") && (inbound.isPrimary ?? index === 0) && inbound.type === "vless"
  )
}

function checked(result: OperationResult) {
  if (!result.ok) throw new Error(result.message || "节点未能完成此操作")
  return result
}

export default function UsersView() {
  const { nodes, confirm, openShare } = useApp()
  const { busy, run } = useAction()
  const { data, error, loading, reload, setData } = useResource(() => api.scanAllNodesUsers(), [], {
    paused: !!busy,
  })
  const [role, setRole] = useState<Role>("all")
  const [search, setSearch] = useState("")
  const [targetKey, setTargetKey] = useState("")
  const [memberName, setMemberName] = useState("")
  const [credential, setCredential] = useState("")
  const rows = data ?? []
  const targets = rows.flatMap((row) =>
    row.ok
      ? row.inbounds.flatMap((inbound, index) =>
          supportsMembers(inbound)
            ? [{ key: JSON.stringify([row.nodeId, inbound.tag]), row, inbound, index }]
            : [],
        )
      : [],
  )
  const selectedTarget = targetKey ? targets.find((target) => target.key === targetKey) : targets[0]
  const query = search.trim().toLocaleLowerCase()
  const filtered = rows.filter((row) => {
    if (role === "vps" && !row.isPrimary && row.nodeRole !== "vps") return false
    if (role === "nat" && (row.isPrimary || row.nodeRole === "vps")) return false
    return (
      !query ||
      `${row.nodeName} ${row.host} ${row.error || ""}`.toLocaleLowerCase().includes(query) ||
      row.inbounds.some((inbound) =>
        `${inbound.tag} ${inbound.type} ${inbound.usersDetail.map((user) => user.name || user.username).join(" ")}`
          .toLocaleLowerCase()
          .includes(query),
      )
    )
  })
  const memberCount = rows.reduce(
    (total, row) => total + row.inbounds.reduce((sum, inbound) => sum + inbound.usersDetail.length, 0),
    0,
  )
  const activeCount = rows.reduce(
    (total, row) =>
      total +
      row.inbounds.reduce(
        (sum, inbound) => sum + inbound.usersDetail.filter((user) => user.enabled !== false).length,
        0,
      ),
    0,
  )

  async function retryNode(row: NodeUsersResult) {
    await run(`retry-${row.nodeId}`, async () => {
      try {
        const config = await api.fetchSingboxConfig({ nodeId: row.nodeId })
        const next = {
          ...row,
          ok: config.installed && config.inbounds.length > 0,
          error: !config.installed
            ? "节点尚未安装 sing-box"
            : config.inbounds.length === 0
              ? "节点尚未配置入站"
              : null,
          inbounds: config.inbounds,
        }
        setData((current) => current?.map((item) => (item.nodeId === row.nodeId ? next : item)))
      } catch (reason) {
        setData((current) =>
          current?.map((item) => (item.nodeId === row.nodeId ? { ...item, error: errorMessage(reason) } : item)),
        )
      }
    })
  }

  async function addMember() {
    const target = selectedTarget
    const name = memberName.trim()
    if (!target || !name) return
    await run(
      "add",
      async () => {
        if (target.inbound.usersDetail.some((user) => user.name === name || user.username === name)) {
          throw new Error("当前入站已存在同名成员")
        }
        const result = usesPrimaryMemberApi(target.row, target.inbound, target.index)
          ? await api.mutateUser({
              nodeId: target.row.nodeId,
              op: "add",
              name,
              ...(credential.trim() ? { uuid: credential.trim() } : {}),
            })
          : await api.mutateInbound({
              nodeId: target.row.nodeId,
              request: {
                op: "upsert_user",
                tag: target.inbound.tag,
                username: name,
                password: credential.trim() || null,
              },
            })
        checked(result)
        setMemberName("")
        setCredential("")
        await reload()
        return result
      },
      "成员已添加",
    )
  }

  async function changeMember(
    row: NodeUsersResult,
    inbound: SingboxInbound,
    index: number,
    user: InboundUser,
    op: "pause" | "resume" | "delete",
  ) {
    const name = user.name || user.username || "未命名成员"
    const verb = op === "delete" ? "删除" : op === "pause" ? "停用" : "启用"
    if (
      op !== "resume" &&
      !(await confirm({
        title: `${verb} ${name}`,
        message:
          op === "delete"
            ? "删除后此成员的连接凭据将失效，操作无法撤销。"
            : "停用后该成员将无法继续使用此节点，之后可以重新启用。",
        confirmLabel: `${verb}成员`,
        danger: op === "delete",
      }))
    )
      return
    await run(
      `${row.nodeId}-${inbound.tag}-${name}-${op}`,
      async () => {
        const result = usesPrimaryMemberApi(row, inbound, index)
          ? await api.mutateUser({ nodeId: row.nodeId, op, name, uuid: user.uuid })
          : await api.mutateInbound({
              nodeId: row.nodeId,
              request: { op: "delete_user", tag: inbound.tag, username: name },
            })
        checked(result)
        await reload()
        return result
      },
      `成员已${verb}`,
    )
  }

  return (
    <div className="stack users-view">
      {error && <GlassNoticeBanner message={error} onRetry={() => void reload()} />}
      <div className="users-overview">
        <GlassCard className="users-stat">
          <Network size={25} />
          <div>
            <strong>{rows.length}</strong>
            <p>托管节点</p>
          </div>
        </GlassCard>
        <GlassCard className="users-stat">
          <Users size={25} />
          <div>
            <strong>{memberCount}</strong>
            <p>协议成员</p>
          </div>
        </GlassCard>
        <GlassCard className="users-stat">
          <ShieldCheck size={25} />
          <div>
            <strong>{activeCount}</strong>
            <p>已启用凭据</p>
          </div>
        </GlassCard>
      </div>

      <GlassCard className="stack">
        <div className="row between">
          <h2>快捷添加成员</h2>
          <Plus size={20} />
        </div>
        <form
          className="users-add-form"
          onFocus={() => {
            if (!targetKey && selectedTarget) setTargetKey(selectedTarget.key)
          }}
          onSubmit={(event) => {
            event.preventDefault()
            void addMember()
          }}
        >
          <label>
            目标节点与入站
            <select
              aria-label="目标节点与入站"
              value={selectedTarget?.key ?? ""}
              disabled={!targets.length || !!busy}
              onChange={(event) => {
                setTargetKey(event.target.value)
                setCredential("")
              }}
            >
              {!selectedTarget && (
                <option value="" disabled>
                  {targets.length ? "请重新选择目标入站" : "等待可用入站"}
                </option>
              )}
              {targets.map((target) => (
                <option key={target.key} value={target.key}>
                  {target.row.nodeName} · {target.inbound.tag}
                </option>
              ))}
            </select>
          </label>
          <label>
            成员名称
            <input
              aria-label="成员名称"
              required
              maxLength={24}
              value={memberName}
              onChange={(event) => setMemberName(event.target.value)}
              placeholder="例如 my-phone"
              autoComplete="off"
              disabled={!!busy}
            />
          </label>
          <label>
            {selectedTarget?.inbound.type === "vless" || selectedTarget?.inbound.type === "vmess"
              ? "UUID（留空自动生成）"
              : "密码（留空自动生成）"}
            <input
              aria-label="可选成员凭据"
              type="password"
              value={credential}
              onChange={(event) => setCredential(event.target.value)}
              placeholder="留空由节点安全生成"
              autoComplete="new-password"
              disabled={!!busy}
            />
          </label>
          <GlassButton
            type="submit"
            variant="primary"
            loading={busy === "add"}
            disabled={!selectedTarget || !memberName.trim() || !!busy}
          >
            <Plus size={16} />
            添加成员
          </GlassButton>
        </form>
      </GlassCard>

      <div className="users-filter">
        <GlassSegmented options={roleOptions} value={role} onChange={setRole} aria-label="节点角色筛选" />
        <label className="users-search">
          <Search size={17} />
          <input
            aria-label="搜索节点或成员"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
            placeholder="搜索节点、协议、成员"
          />
        </label>
        <GlassButton variant="ghost" loading={loading} disabled={!!busy} onClick={() => void reload()}>
          <RefreshCw size={16} />
          扫描全部
        </GlassButton>
      </div>

      {filtered.map((row) => {
        const node = nodes.find((item) => item.id === row.nodeId)
        const matchesNode = !query || `${row.nodeName} ${row.host}`.toLocaleLowerCase().includes(query)
        return (
          <GlassCard key={row.nodeId} className="users-node">
            <div className="users-node-header">
              <div className="row users-heading">
                <Server size={21} />
                <div className="users-heading">
                  <h3 className="truncate" title={row.nodeName}>
                    {row.nodeName}
                  </h3>
                  <p>
                    <span className="truncate">{row.host || "尚未配置主机"}</span>
                    <span>·</span>
                    <span>{row.isPrimary ? "主节点" : row.nodeRole.toUpperCase()}</span>
                  </p>
                </div>
              </div>
              <GlassPill tone={row.ok ? "good" : "danger"}>{row.ok ? "读取成功" : "节点不可用"}</GlassPill>
            </div>
            <div className="users-node-content">
              {!row.ok && (
                <GlassNoticeBanner
                  tone="danger"
                  message={row.error || "未能读取节点成员，请检查 SSH 连接和 sing-box 安装状态。"}
                  onRetry={() => void retryNode(row)}
                />
              )}
              {row.ok &&
                row.inbounds.map((inbound, index) => {
                  const primary = usesPrimaryMemberApi(row, inbound, index)
                  const canDelete = supportsMembers(inbound)
                  const visibleUsers = inbound.usersDetail.filter(
                    (user) =>
                      matchesNode ||
                      `${user.name} ${user.username || ""} ${inbound.tag} ${inbound.type}`
                        .toLocaleLowerCase()
                        .includes(query),
                  )
                  if (!visibleUsers.length && query) return null
                  const enabledCount = inbound.usersDetail.filter((user) => user.enabled !== false).length
                  return (
                    <section key={inbound.tag}>
                      <div className="users-inbound-label">
                        <GlassPill>{inbound.type.toUpperCase()}</GlassPill>
                        <span className="truncate" title={inbound.tag}>
                          {inbound.tag}
                        </span>
                        <span>· {inbound.listenPort ?? "未设端口"}</span>
                        {primary && <GlassPill tone="accent">主入站</GlassPill>}
                      </div>
                      {!visibleUsers.length && <p className="muted">此入站尚无独立成员凭据。</p>}
                      {visibleUsers.map((user, userIndex) => {
                        const name = user.name || user.username || `成员 ${userIndex + 1}`
                        const enabled = user.enabled !== false
                        const key = `${row.nodeId}-${inbound.tag}-${name}`
                        const lastEnabled = enabled && enabledCount <= 1
                        return (
                          <div className="users-member" key={`${name}-${userIndex}`}>
                            <div className="users-member-info">
                              <span className="users-avatar">
                                <CircleUserRound size={21} />
                              </span>
                              <div className="users-member-name">
                                <strong title={name}>{name}</strong>
                                <span>{user.flow || (user.uuid ? "UUID 身份认证" : "独立访问凭据")}</span>
                              </div>
                              <GlassPill tone={enabled ? "good" : "neutral"}>
                                {enabled ? "已启用" : "已停用"}
                              </GlassPill>
                            </div>
                            <div className="users-member-actions">
                              <GlassButton
                                variant="ghost"
                                disabled={!node}
                                onClick={() => node && openShare(node, inbound, user, "qr")}
                              >
                                <QrCode size={14} />
                                二维码
                              </GlassButton>
                              <GlassButton
                                variant="ghost"
                                disabled={!node}
                                onClick={() => node && openShare(node, inbound, user, "yaml")}
                              >
                                <FileCode2 size={14} />
                                YAML
                              </GlassButton>
                              {primary ? (
                                <GlassButton
                                  disabled={!!busy || lastEnabled}
                                  title={lastEnabled ? "至少保留一名启用成员" : `${enabled ? "停用" : "启用"}成员`}
                                  loading={busy === `${key}-${enabled ? "pause" : "resume"}`}
                                  onClick={() =>
                                    void changeMember(row, inbound, index, user, enabled ? "pause" : "resume")
                                  }
                                >
                                  {enabled ? <Pause size={14} /> : <Play size={14} />}
                                  {enabled ? "停用" : "启用"}
                                </GlassButton>
                              ) : (
                                <span className="muted" title="此协议由独立凭据控制访问，当前接口未提供启停操作">
                                  <Check size={14} />
                                </span>
                              )}
                              <GlassButton
                                variant="danger"
                                disabled={!!busy || !canDelete || lastEnabled}
                                title={
                                  lastEnabled
                                    ? "至少保留一名启用成员"
                                    : canDelete
                                      ? "删除成员"
                                      : "此协议不支持独立成员删除"
                                }
                                loading={busy === `${key}-delete`}
                                aria-label={`删除 ${name}`}
                                onClick={() => void changeMember(row, inbound, index, user, "delete")}
                              >
                                <Trash2 size={14} />
                              </GlassButton>
                            </div>
                          </div>
                        )
                      })}
                    </section>
                  )
                })}
            </div>
          </GlassCard>
        )
      })}
      {!loading && !filtered.length && (
        <GlassEmptyState
          icon={Users}
          title={rows.length ? "没有匹配的节点或成员" : "尚未发现托管节点"}
          description={rows.length ? "调整角色筛选或搜索内容。" : "在节点配置完成后重新扫描。"}
        />
      )}
    </div>
  )
}
