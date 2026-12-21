import { useState } from "react"
import {
  Building2,
  CalendarClock,
  CircleDollarSign,
  ClipboardPaste,
  CreditCard,
  ExternalLink,
  Layers3,
  Pencil,
  Plus,
  RefreshCw,
  Search,
  Server,
  ShieldCheck,
  Trash2,
  Unplug,
  Zap,
} from "lucide-react"
import { useAction, useApp } from "../context/AppContext"
import { useNodeFrame } from "../context/nodeFrameStore"
import { useCardReorder } from "../hooks/useCardReorder"
import { api } from "../services/api"
import { uiConfig } from "../config/uiConfig"
import type { AppConfig, ManagedNode, ProviderAccountConfig, TcpPingResult } from "../types/ipc"
import { formatBytes, formatDateTime, formatRtt, rttTone } from "../utils/format"
import { assetFacts, assetTcpProbe } from "../utils/assetDetails"
import { moveGroupedFleetId, orderFleetNodes, reorderGroupedFleetIds } from "../utils/fleetPresentation"
import {
  GlassButton,
  GlassCard,
  GlassEmptyState,
  GlassPill,
  GlassProgressBar,
  GlassReorderControls,
  GlassSegmented,
} from "../components/glass"
import AccountEditorModal from "../components/AccountEditorModal"
import MachineEditorModal from "../components/MachineEditorModal"
import "./assets.css"
import { endpointNodeId } from "./exportWorkflow"

const money = (amount: number) =>
  new Intl.NumberFormat("zh-CN", { style: "currency", currency: "CNY", maximumFractionDigits: 2 }).format(amount)
const billing: Record<string, string> = {
  monthly: "月付",
  quarterly: "季付",
  yearly: "年付",
  onetime: "按量 / 不限时",
}
function references(config: AppConfig, id: string) {
  return config.exportPresets
    .filter((preset) =>
      [
        ...preset.nodeKeys,
        ...preset.frontNodeKeys,
        ...preset.appRoutes.flatMap((route) => route.landingKeys),
      ].some((key) => endpointNodeId(key) === id),
    )
    .map((preset) => preset.name || preset.id || "未命名方案")
}

type TimedPing = TcpPingResult & { testedAt: number }

function LastConnection({ id }: { id: string }) {
  const { frameStore } = useApp()
  const { cached } = useNodeFrame(frameStore, id)
  const failed = Boolean(cached?.lastError)
  const stamp = failed ? cached?.lastErrorAtMs : cached?.updatedAtMs
  if (!stamp || (!failed && !cached?.overview)) return <GlassPill>待检测</GlassPill>
  return (
    <GlassPill tone={failed ? "danger" : "good"}>
      {formatDateTime(stamp)} · {failed ? "连接失败" : "SSH 可达"}
    </GlassPill>
  )
}

function LastTcpTest({ node, ping }: { node: ManagedNode; ping?: TimedPing }) {
  if (!ping || ping.host !== node.host || ping.port !== assetTcpProbe(node).port) return null
  return (
    <GlassPill tone={ping.reachable ? rttTone(ping.ms) : "danger"}>
      {formatDateTime(ping.testedAt)} · TCP {ping.port} · {ping.reachable ? formatRtt(ping.ms) : ping.error || "不可达"}
    </GlassPill>
  )
}

function MachineDetails({ node }: { node: ManagedNode }) {
  const facts = assetFacts(node)
  const details = node.assetDetails
  return (
    <div className="assets-machine-details">
      <p className="muted">{node.plan || "未填写套餐"}</p>
      <dl className="assets-machine-specs">
        <div><dt>配置</dt><dd>{facts.hardware || "待核"}</dd></div>
        <div><dt>带宽</dt><dd>{facts.bandwidth}</dd></div>
        <div><dt>流量</dt><dd>{facts.quota}</dd></div>
        <div><dt>计费</dt><dd>{facts.billing}</dd></div>
        <div><dt>地区</dt><dd>{node.region || "待核"}</dd></div>
        {details?.os && <div><dt>系统</dt><dd>{details.os}</dd></div>}
      </dl>
      <div className="assets-machine-network">
        {facts.addresses.map((address) => (
          <span key={address.label}>{address.label} <code>{address.value}</code></span>
        ))}
        <span>{facts.ports}</span>
        {details?.connection && <span>{details.connection}</span>}
      </div>
    </div>
  )
}
export default function AssetsView() {
  const { config, pool, saveConfig, updatePreferences, changePrimary, confirm, meta } = useApp()
  const { busy, run } = useAction()
  const [account, setAccount] = useState<ProviderAccountConfig | null>()
  const [paste, setPaste] = useState(false)
  const [machine, setMachine] = useState<ManagedNode | null>()
  const [role, setRole] = useState<"all" | "vps" | "nat">("all")
  const [grouped, setGrouped] = useState(true)
  const [search, setSearch] = useState("")
  const [pings, setPings] = useState<Record<string, TimedPing>>({})
  const keyword = search.trim().toLocaleLowerCase()
  const nodes = pool.nodes.filter(
    (node) =>
      (role === "all" || node.nodeRole === role) &&
      [node.name, node.host, node.assetDetails?.ipv4 || "", node.providerName, node.region].some((value) =>
        value.toLocaleLowerCase().includes(keyword),
      ),
  )
  const providers = grouped ? [...new Set(nodes.map((node) => node.providerName || "未分组服务商"))] : ["全部机器"]
  const providerGroups = providers.map((provider) => ({
    provider,
    items: nodes.filter((node) => !grouped || (node.providerName || "未分组服务商") === provider),
  }))
  const groupIdMatrix = providerGroups.map((group) => group.items.map((item) => item.id))
  const displayedNodeIds = groupIdMatrix.flat()
  const allNodeIds = pool.nodes.map((item) => item.id)
  const machineReorder = useCardReorder({
    allIds: allNodeIds,
    onCommit: (uiFleetOrder) => updatePreferences({ uiFleetOrder }),
    enabled: displayedNodeIds.length > 1,
    resolveDrop: grouped
      ? (ids, fromId, toId) => reorderGroupedFleetIds(ids, groupIdMatrix, fromId, toId)
      : undefined,
    resolveMove: grouped
      ? (ids, id, delta) => moveGroupedFleetId(ids, groupIdMatrix, id, delta)
      : undefined,
  })
  const accountIds = config.providerAccounts.map((item) => item.id)
  const accountReorder = useCardReorder({
    allIds: accountIds,
    enabled: accountIds.length > 1 && !busy,
    onCommit: (nextIds) => {
      void run("reorder-accounts", async () => {
        await saveConfig((current) => ({
          ...current,
          providerAccounts: orderFleetNodes(current.providerAccounts, nextIds),
        }))
      })
    },
  })
  function openAccount(item: ProviderAccountConfig | null, isPaste = false) {
    setPaste(isPaste)
    setAccount(item)
  }
  async function removeAccount(item: ProviderAccountConfig) {
    const linked = pool.nodes.filter((node) => node.providerProfileId === item.profileId)
    if (
      !(await confirm({
        title: "删除服务商账号？",
        message: linked.length
          ? `关联的 ${linked.length} 台机器会保留，并解除账单账号绑定。`
          : `删除“${item.name}”及其本地流量记录，独立浏览器会话可单独清理。`,
        confirmLabel: "删除账号",
        danger: true,
      }))
    )
      return
    await run(
      "remove-account:" + item.id,
      async () => {
        await saveConfig((current) => ({
          ...current,
          providerAccounts: current.providerAccounts.filter((entry) => entry.id !== item.id),
          providerProfileId: current.providerProfileId === item.profileId ? "" : current.providerProfileId,
          billingIncludedInAccount:
            current.providerProfileId === item.profileId ? false : current.billingIncludedInAccount,
          primaryNodeMetadata:
            current.primaryNodeMetadata?.providerProfileId === item.profileId
              ? { ...current.primaryNodeMetadata, providerProfileId: "", billingIncludedInAccount: false }
              : current.primaryNodeMetadata,
          natNodes: current.natNodes.map((node) =>
            node.providerProfileId === item.profileId
              ? { ...node, providerProfileId: "", billingIncludedInAccount: false }
              : node,
          ),
        }))
      },
      "账号已删除",
    )
  }
  async function removeNode(node: ManagedNode) {
    const refs = references(config, node.id)
    const detail = refs.length
      ? `关联导出方案为 ${refs.join("、")}，操作后需要重新选择节点。`
      : "当前没有关联的导出方案。"
    if (
      !(await confirm({
        title: node.isPrimary ? "解绑主 VPS？" : `删除 ${node.name}？`,
        message:
          detail +
          (node.isPrimary ? "主机将从当前管理配置解除绑定。" : "删除本机登记后，远端服务仍由服务器自行运行。"),
        confirmLabel: node.isPrimary ? "解绑主机" : "删除机器",
        danger: true,
      }))
    )
      return
    await run(
      "remove:" + node.id,
      async () => {
        if (node.isPrimary) await changePrimary(null)
        else
          await saveConfig((current) => ({
            ...current,
            natNodes: current.natNodes.filter((item) => item.id !== node.id),
          }))
      },
      node.isPrimary ? "主机已解绑" : "机器已删除",
    )
  }
  async function promote(node: ManagedNode) {
    if (
      !(await confirm({
        title: `将 ${node.name} 设为主 VPS？`,
        message: "当前主 VPS 将保留为托管机器，主节点身份与关联导出引用由配置服务同步交换。",
        confirmLabel: "设为主 VPS",
      }))
    )
      return
    await run(
      "promote:" + node.id,
      async () => {
        await changePrimary(node.id)
      },
      "主 VPS 已切换",
    )
  }
  const today = new Intl.DateTimeFormat("sv-SE").format(new Date())
  const costs = [
    {
      label: "月均总支出",
      value: pool.cost.monthlyTotal,
      note: `年化 ${money(pool.cost.yearlyTotal)} · 已去重 ${pool.cost.dedupedCount} 项`,
      icon: CircleDollarSign,
    },
    { label: "独享 VPS 月费", value: pool.cost.vpsCost, note: "独立服务器账单", icon: Server },
    { label: "家宽 NAT 月费", value: pool.cost.natCost, note: "托管家宽与转发机器", icon: Layers3 },
    { label: "订阅 / 机场月费", value: pool.cost.airportCost, note: "按账单周期折算", icon: CreditCard },
  ]
  return (
    <div className="stack assets-view">
      <div className="assets-kpis">
        {costs.map(({ label, value, note, icon: Icon }) => (
          <GlassCard key={label} className="assets-kpi">
            <span className="row between">
              <span>{label}</span>
              <Icon size={22} />
            </span>
            <strong>{money(value)}</strong>
            <small className="muted">{note}</small>
          </GlassCard>
        ))}
      </div>
      <div className="section-heading toolbar between">
        <div>
          <h2>服务商与多账号</h2>
          <p className="muted">独立会话、订阅流量与续费管理</p>
        </div>
        <GlassButton variant="primary" onClick={() => openAccount(null)}>
          <Plus size={16} />
          新增账号
        </GlassButton>
      </div>
      <div className="assets-accounts">
        {config.providerAccounts.map((item) => {
          const snapshot = item.trafficSnapshot
          const warn = (snapshot?.percent ?? 0) >= uiConfig.thresholds.trafficWarnPct
          const itemOrder = accountReorder.item(item.id, accountIds)
          return (
            <GlassCard key={item.id} className="assets-account stack" {...itemOrder.cardProps}>
              <div className="row between">
                <span className="assets-avatar" data-swatch={item.accentColor}>
                  <Building2 size={23} />
                </span>
                <div className="row assets-card-tools">
                  <GlassPill>{billing[item.billingCycle] || item.billingCycle}</GlassPill>
                  {accountIds.length > 1 && (
                    <GlassReorderControls
                      itemLabel={item.name}
                      orientation="horizontal"
                      disabled={!!busy}
                      canMovePrev={itemOrder.canMovePrev}
                      canMoveNext={itemOrder.canMoveNext}
                      onMovePrev={itemOrder.movePrev}
                      onMoveNext={itemOrder.moveNext}
                      onHandleDragStart={itemOrder.handleDragStart}
                      onHandleDragEnd={itemOrder.handleDragEnd}
                    />
                  )}
                </div>
              </div>
              <div>
                <h3 className="truncate" title={item.name}>
                  {item.name}
                </h3>
                <p className="muted truncate">{item.accountLabel || item.planName || "未填写套餐"}</p>
              </div>
              <div className="toolbar between">
                <strong>
                  {money(item.priceCny)}
                  <small className="muted"> / 期</small>
                </strong>
                <GlassPill tone={item.expiresAt && item.expiresAt.slice(0, 10) < today ? "danger" : "neutral"}>
                  <CalendarClock size={12} />
                  {item.expiresAt ? item.expiresAt.slice(0, 10) : "未设到期日"}
                </GlassPill>
              </div>
              <div className="stack assets-traffic">
                <div className="row between muted">
                  <span>
                    {snapshot
                      ? formatBytes(snapshot.usedBytes) + " / " + formatBytes(snapshot.totalBytes)
                      : "尚无流量快照"}
                  </span>
                  <b>{snapshot ? snapshot.percent.toFixed(1) + "%" : "—"}</b>
                </div>
                <GlassProgressBar value={snapshot?.percent ?? 0} tone={warn ? "warn" : "accent"} />
              </div>
              <div className="toolbar assets-account-actions">
                <GlassButton
                  disabled={!item.portalUrl || !!busy}
                  title={item.portalUrl ? "打开独立浏览器" : "请先编辑账号并填写控制台网址"}
                  loading={busy === "login:" + item.id}
                  onClick={() =>
                    void run(
                      "login:" + item.id,
                      () => api.openIsolatedBrowser({ profileId: item.profileId, url: item.portalUrl }),
                      meta.demoMode ? "演示模式已模拟独立登录" : "已启动独立浏览器",
                    )
                  }
                >
                  <ExternalLink size={14} />
                  独立登录
                </GlassButton>
                <GlassButton
                  disabled={!!busy}
                  loading={busy === "clear:" + item.id}
                  onClick={() =>
                    void (async () => {
                      if (
                        !(await confirm({
                          title: "清理独立登录会话？",
                          message: `“${item.name}”的独立浏览器登录状态将被清理，下次访问需要重新登录。`,
                          confirmLabel: "清理会话",
                          danger: true,
                        }))
                      )
                        return
                      await run(
                        "clear:" + item.id,
                        () => api.clearIsolatedSession({ profileId: item.profileId }),
                        "会话已清理",
                      )
                    })()
                  }
                >
                  <ShieldCheck size={14} />
                  清理会话
                </GlassButton>
                <GlassButton
                  disabled={!item.subscriptionUrl || !!busy}
                  title={item.subscriptionUrl ? "同步订阅用量" : "请先编辑账号并填写订阅地址"}
                  loading={busy === "sync:" + item.id}
                  onClick={() =>
                    void run(
                      "sync:" + item.id,
                      async () => {
                        const result = await api.fetchSubscriptionSnapshot({
                          subUrl: item.subscriptionUrl,
                          useProxy: false,
                        })
                        await saveConfig((current) => ({
                          ...current,
                          providerAccounts: current.providerAccounts.map((entry) =>
                            entry.id === item.id
                              ? {
                                  ...entry,
                                  trafficSnapshot: result.snapshot,
                                  expiresAt: result.snapshot.expiresAt || entry.expiresAt,
                                }
                              : entry,
                          ),
                        }))
                      },
                      "订阅流量已同步",
                    )
                  }
                >
                  <RefreshCw size={14} />
                  订阅同步
                </GlassButton>
                <GlassButton disabled={!!busy} onClick={() => openAccount(item, true)}>
                  <ClipboardPaste size={14} />
                  粘贴流量
                </GlassButton>
                <GlassButton disabled={!!busy} onClick={() => openAccount(item)}>
                  <Pencil size={14} />
                  编辑
                </GlassButton>
                <GlassButton
                  variant="danger"
                  disabled={!!busy}
                  onClick={() => void removeAccount(item)}
                  aria-label={`删除账号 ${item.name}`}
                >
                  <Trash2 size={14} />
                </GlassButton>
              </div>
            </GlassCard>
          )
        })}
      </div>
      {!config.providerAccounts.length && (
        <GlassCard>
          <GlassEmptyState
            icon={CreditCard}
            title="添加第一个服务商账号"
            description="归集套餐、订阅和续费日期。"
          />
        </GlassCard>
      )}
      <div className="section-heading toolbar between">
        <div>
          <h2>托管服务器与家宽 NAT</h2>
          <p className="muted">{pool.nodes.length} 台机器 · 支持独立管理与主机切换</p>
        </div>
        <GlassButton variant="primary" onClick={() => setMachine(null)}>
          <Plus size={16} />
          新增机器
        </GlassButton>
      </div>
      <GlassCard className="toolbar">
        <GlassSegmented
          value={role}
          onChange={setRole}
          options={[
            { value: "all", label: "全部" },
            { value: "vps", label: "独立 VPS" },
            { value: "nat", label: "家宽 NAT" },
          ]}
        />
        <label className="assets-search">
          <Search size={16} />
          <input
            aria-label="搜索机器"
            placeholder="搜索机器、IP 或厂家"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
        </label>
        <GlassButton onClick={() => setGrouped((value) => !value)}>
          <Layers3 size={15} />
          {grouped ? "切换平铺" : "按厂家分组"}
        </GlassButton>
      </GlassCard>
      {providerGroups.map(({ provider, items }) => (
        <section className="stack" key={provider}>
          {grouped && <h3 className="muted">{provider}</h3>}
          <div className="assets-machines">
            {items.map((node) => {
              const itemOrder = machineReorder.item(node.id, displayedNodeIds)
              return (
                <GlassCard key={node.id} className="assets-machine stack" {...itemOrder.cardProps}>
                  <div className="row between assets-machine-head">
                    <h3 className="assets-machine-name" title={node.name}>
                      {node.name}
                    </h3>
                    <div className="row assets-card-tools">
                      <GlassPill tone={node.isPrimary ? "accent" : "neutral"}>
                        {node.isPrimary ? "主 VPS" : node.nodeRole === "vps" ? "VPS" : "NAT"}
                      </GlassPill>
                      {displayedNodeIds.length > 1 && (
                        <GlassReorderControls
                          itemLabel={node.name}
                          orientation="horizontal"
                          canMovePrev={itemOrder.canMovePrev}
                          canMoveNext={itemOrder.canMoveNext}
                          onMovePrev={itemOrder.movePrev}
                          onMoveNext={itemOrder.moveNext}
                          onHandleDragStart={itemOrder.handleDragStart}
                          onHandleDragEnd={itemOrder.handleDragEnd}
                        />
                      )}
                    </div>
                  </div>
                  <div className="toolbar between">
                    <LastConnection id={node.id} />
                    <GlassPill tone={node.expiry.urgent ? "warn" : "neutral"}>{node.expiry.text}</GlassPill>
                  </div>
                  <MachineDetails node={node} />
                  <LastTcpTest node={node} ping={pings[node.id]} />
                  <div className="toolbar assets-machine-actions">
                    <GlassButton
                      disabled={!!busy || !node.host}
                      loading={busy === "ping:" + node.id}
                      onClick={() =>
                        void run("ping:" + node.id, async () => {
                          const result = await api.tcpPingNode({
                            host: node.host,
                            port: assetTcpProbe(node).port,
                          })
                          const ping = { ...result, testedAt: Date.now() }
                          setPings((previous) => ({ ...previous, [node.id]: ping }))
                          if (!result.reachable) throw new Error(result.error || "TCP 端口不可达")
                        })
                      }
                    >
                      <Zap size={14} />
                      {assetTcpProbe(node).label}
                    </GlassButton>
                    {!node.isPrimary && node.nodeRole === "vps" && (
                      <GlassButton
                        disabled={!!busy}
                        loading={busy === "promote:" + node.id}
                        onClick={() => void promote(node)}
                      >
                        设为主 VPS
                      </GlassButton>
                    )}
                    <GlassButton disabled={!!busy} onClick={() => setMachine(node)}>
                      <Pencil size={14} />
                      编辑
                    </GlassButton>
                    <GlassButton variant="danger" disabled={!!busy} onClick={() => void removeNode(node)}>
                      {node.isPrimary ? <Unplug size={14} /> : <Trash2 size={14} />}
                      {node.isPrimary ? "解绑主机" : "删除"}
                    </GlassButton>
                  </div>
                </GlassCard>
              )
            })}
          </div>
        </section>
      ))}
      {!nodes.length && <GlassEmptyState icon={Server} title="没有匹配的机器" />}
      {account !== undefined && (
        <AccountEditorModal account={account ?? undefined} paste={paste} onClose={() => setAccount(undefined)} />
      )}
      {machine !== undefined && (
        <MachineEditorModal node={machine ?? undefined} onClose={() => setMachine(undefined)} />
      )}
    </div>
  )
}
