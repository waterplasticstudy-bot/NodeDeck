import { useEffect, useMemo, useState } from "react"
import {
  Activity,
  ArrowDownUp,
  Check,
  CircleDot,
  GitBranch,
  Network,
  Pause,
  Play,
  Radio,
  Search,
  ShieldCheck,
  Unplug,
  Zap,
} from "lucide-react"
import {
  GlassButton,
  GlassCard,
  GlassEmptyState,
  GlassNoticeBanner,
  GlassPill,
  GlassSegmented,
} from "../components/glass"
import { useAction, useApp, useResource } from "../context/AppContext"
import { api } from "../services/api"
import type { ConnectivityProbe, MihomoGroup, MihomoMode, MihomoProxy, OperationResult } from "../types/ipc"
import { formatBytes, formatRtt, rttTone } from "../utils/format"
import "./mihomo.css"

type Tab = "groups" | "connections" | "rules"
type Density = "standard" | "compact" | "comfortable"
type Sort = "original" | "delay" | "name"

function requireSuccess(result: OperationResult) {
  if (!result.ok) throw new Error(result.message || "操作未完成，请重试")
}

export default function MihomoView() {
  const { constants, meta, confirm } = useApp()
  const [tab, setTab] = useState<Tab>("groups")
  const [paused, setPaused] = useState(false)
  const { busy, run } = useAction()
  const { data, loading, error, reload } = useResource(() => api.fetchMihomoStatus(), [meta.demoMode], {
    paused: !!busy || (tab === "connections" && paused),
  })
  const [query, setQuery] = useState("")
  const [sort, setSort] = useState<Sort>("original")
  const [connectionSort, setConnectionSort] = useState("traffic")
  const [density, setDensity] = useState<Density>("standard")
  const [hideTimeout, setHideTimeout] = useState(false)
  const [testUrl, setTestUrl] = useState("")
  const [timeoutMs, setTimeoutMs] = useState("")
  const [delays, setDelays] = useState<Record<string, number | null>>({})
  const [probes, setProbes] = useState<ConnectivityProbe[]>([])
  useEffect(() => {
    setTestUrl(constants.mihomoDelayUrl)
    setTimeoutMs(String(constants.mihomoDelayMs))
    setDelays({})
    setProbes([])
  }, [constants.mihomoDelayUrl, constants.mihomoDelayMs, meta.demoMode])

  const search = query.trim().toLocaleLowerCase()
  const delayOf = (node: MihomoProxy) =>
    Object.hasOwn(delays, node.name) ? (delays[node.name] ?? null) : node.delay
  const groups = (data?.groups ?? [])
    .map((group) => {
      const nodes = group.nodes.filter(
        (node) =>
          (!hideTimeout || (delayOf(node) ?? 0) > 0) &&
          `${group.name} ${node.name} ${node.type}`.toLocaleLowerCase().includes(search),
      )
      if (sort === "delay") nodes.sort((a, b) => (delayOf(a) || Infinity) - (delayOf(b) || Infinity))
      if (sort === "name") nodes.sort((a, b) => a.name.localeCompare(b.name, "zh-CN"))
      return { ...group, nodes }
    })
    .filter((group) => group.nodes.length > 0)
  const connections = useMemo(() => {
    const result = (data?.connections ?? []).filter((connection) =>
      `${connection.host} ${connection.process} ${connection.rule} ${connection.chains.join(" ")}`
        .toLocaleLowerCase()
        .includes(search),
    )
    return result.sort(
      connectionSort === "host"
        ? (a, b) => a.host.localeCompare(b.host)
        : (a, b) => b.upload + b.download - a.upload - a.download,
    )
  }, [data?.connections, search, connectionSort])
  const matchedRules = useMemo(() => {
    const rules = new Map<string, { type: string; payload: string; target: string; count: number }>()
    for (const connection of data?.connections ?? []) {
      const target = connection.chains.join(" → ") || "—"
      const key = `${connection.rule}\0${connection.rulePayload}\0${target}`
      const current = rules.get(key)
      rules.set(key, {
        type: connection.rule || "未知规则",
        payload: connection.rulePayload || "—",
        target,
        count: (current?.count ?? 0) + 1,
      })
    }
    return [...rules.values()].filter((rule) =>
      `${rule.type} ${rule.payload} ${rule.target}`.toLocaleLowerCase().includes(search),
    )
  }, [data?.connections, search])

  function testParams() {
    const url = new URL(testUrl)
    if (!["http:", "https:"].includes(url.protocol)) throw new Error("测速地址需要使用 HTTP 或 HTTPS")
    const timeout = Number(timeoutMs)
    if (!Number.isSafeInteger(timeout) || timeout <= 0) throw new Error("请输入有效的正整数超时毫秒数")
    return { testUrl: url.href, timeoutMs: timeout }
  }

  async function testNode(node: MihomoProxy) {
    const result = await api.mihomoTestDelay({ node: node.name, ...testParams() })
    setDelays((current) => ({ ...current, [node.name]: result.ok ? result.delay : null }))
    if (!result.ok || !result.delay) throw new Error(`${node.name} 测速超时或不可达`)
  }

  async function testGroup(group: MihomoGroup) {
    const result = await api.mihomoTestGroupDelay({ group: group.name, ...testParams() })
    if (!result.ok) throw new Error(`${group.name} 测速失败`)
    const allNodes = data?.groups.find((item) => item.name === group.name)?.nodes ?? group.nodes
    const measured = Object.fromEntries(allNodes.map((node) => [node.name, result.delays[node.name] ?? null]))
    setDelays((current) => ({ ...current, ...measured }))
  }

  async function closeConnection(id: string) {
    if (
      id === "__ALL__" &&
      !(await confirm({
        title: "断开全部活动连接？",
        message: "当前下载和会话可能中断。应用后续请求会重新建立连接。",
        confirmLabel: "断开全部",
        danger: true,
      }))
    )
      return
    requireSuccess(await api.mihomoCloseConnection({ connId: id }))
    await reload()
  }

  const connected = data?.connected === true
  const mode = data?.mode === "global" || data?.mode === "direct" ? data.mode : "rule"
  return (
    <div className="stack mihomo-view">
      <GlassCard className="mihomo-header">
        <div className="row between mihomo-wrap">
          <div className="row mihomo-wrap">
            <div className="mihomo-emblem">
              <GitBranch size={23} strokeWidth={1.75} />
            </div>
            <div>
              <h2>本机 Mihomo</h2>
              <p className="muted">代理链路与应用分流</p>
            </div>
            <GlassPill tone={connected ? "good" : "warn"} pulse={connected}>
              {connected ? "内核在线" : loading ? "正在连接" : "内核离线"}
            </GlassPill>
            {data?.version && <GlassPill>{data.version}</GlassPill>}
          </div>
          <GlassSegmented<MihomoMode>
            disabled={!connected || !!busy}
            value={mode}
            aria-label="Mihomo 运行模式"
            options={[
              { value: "rule", label: "规则" },
              { value: "global", label: "全局" },
              { value: "direct", label: "直连" },
            ]}
            onChange={(value) => {
              if (busy || !connected) return
              void run(
                "mode",
                async () => {
                  requireSuccess(await api.mihomoSetMode({ mode: value }))
                  await reload()
                },
                "运行模式已更新",
              )
            }}
          />
        </div>
        {data?.chainSummary?.chainDetected && (
          <div className="mihomo-chain subcard">
            <Network size={17} strokeWidth={1.75} />
            <span className="muted">当前代理链</span>
            <strong>{data.chainSummary.primaryNow || data.chainSummary.primaryName}</strong>
            <ArrowDownUp size={15} strokeWidth={1.75} />
            <strong>{data.chainSummary.secondaryNow || data.chainSummary.secondaryName}</strong>
            {data.chainSummary.fallback && <GlassPill>{data.chainSummary.fallback}</GlassPill>}
          </div>
        )}
        <div className="row between mihomo-wrap mihomo-tabs-row">
          <GlassSegmented<Tab>
            value={tab}
            options={[
              { value: "groups", label: "策略组" },
              { value: "connections", label: "活动连接" },
              { value: "rules", label: "分流规则" },
            ]}
            onChange={setTab}
            aria-label="Mihomo 页面"
          />
          <div className="row mihomo-wrap">
            <span className="muted">{data?.groups.length ?? 0} 个策略组</span>
            <GlassPill>{data?.totalConnections ?? data?.connections.length ?? 0} 条连接</GlassPill>
          </div>
        </div>
      </GlassCard>

      {(error || (!loading && data && !connected)) && (
        <GlassNoticeBanner
          message={error || data?.error || "无法连接本机 Mihomo，请检查内核是否运行及控制器配置。"}
          onRetry={() => void reload()}
          tone="warn"
        />
      )}

      <GlassCard className="mihomo-tools">
        <div className="toolbar">
          <label className="mihomo-search">
            <Search size={17} strokeWidth={1.75} />
            <input
              aria-label="搜索节点、连接或规则"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder={
                tab === "groups"
                  ? "搜索策略组或节点…"
                  : tab === "connections"
                    ? "搜索域名、进程或链路…"
                    : "搜索已匹配规则…"
              }
            />
          </label>
          {tab === "groups" ? (
            <>
              <select aria-label="节点排序" value={sort} onChange={(event) => setSort(event.target.value as Sort)}>
                <option value="original">原始排序</option>
                <option value="delay">延迟优先</option>
                <option value="name">名称排序</option>
              </select>
              <label className="mihomo-check">
                <input
                  type="checkbox"
                  checked={hideTimeout}
                  onChange={(event) => setHideTimeout(event.target.checked)}
                />
                隐藏超时
              </label>
              <GlassSegmented<Density>
                value={density}
                aria-label="节点卡片密度"
                options={[
                  { value: "compact", label: "紧凑" },
                  { value: "standard", label: "标准" },
                  { value: "comfortable", label: "宽松" },
                ]}
                onChange={setDensity}
              />
            </>
          ) : (
            <>
              {tab === "connections" && (
                <select
                  aria-label="连接排序"
                  value={connectionSort}
                  onChange={(event) => setConnectionSort(event.target.value)}
                >
                  <option value="traffic">流量优先</option>
                  <option value="host">域名排序</option>
                </select>
              )}
              {tab === "connections" && (
                <>
                  <GlassButton variant="pill" onClick={() => setPaused((value) => !value)}>
                    {paused ? <Play size={15} strokeWidth={1.75} /> : <Pause size={15} strokeWidth={1.75} />}
                    {paused ? "继续刷新" : "暂停刷新"}
                  </GlassButton>
                  <GlassButton
                    variant="danger"
                    disabled={!connected || !data?.connections.length || busy !== null}
                    loading={busy === "close-all"}
                    onClick={() => void run("close-all", () => closeConnection("__ALL__"))}
                  >
                    <Unplug size={15} strokeWidth={1.75} />
                    断开全部
                  </GlassButton>
                </>
              )}
            </>
          )}
        </div>
        {tab === "groups" && (
          <div className="mihomo-test-options">
            <label>
              <span>测速 URL</span>
              <input
                type="url"
                aria-label="测速 URL"
                value={testUrl}
                onChange={(event) => setTestUrl(event.target.value)}
              />
            </label>
            <label>
              <span>超时 / ms</span>
              <input
                type="number"
                min="1"
                step="1"
                aria-label="测速超时毫秒"
                value={timeoutMs}
                onChange={(event) => setTimeoutMs(event.target.value)}
              />
            </label>
          </div>
        )}
      </GlassCard>

      {tab === "groups" && (
        <div className="stack" data-density={density}>
          {groups.map((group) => (
            <GlassCard key={group.name} className="mihomo-group">
              <div className="row between mihomo-wrap mihomo-group-heading">
                <div className="mihomo-group-title">
                  <CircleDot size={19} strokeWidth={1.75} />
                  <h3>{group.name}</h3>
                  <GlassPill>{group.type}</GlassPill>
                  <span className="muted">{group.nodes.length} 个节点</span>
                </div>
                <GlassButton
                  variant="pill"
                  disabled={!connected || busy !== null}
                  loading={busy === `group:${group.name}`}
                  onClick={() => void run(`group:${group.name}`, () => testGroup(group), "整组测速已完成")}
                >
                  <Zap size={15} strokeWidth={1.75} />
                  整组测速
                </GlassButton>
              </div>
              <div className="mihomo-node-grid">
                {group.nodes.map((node) => {
                  const selected = group.now === node.name
                  const selectable = group.type.toLocaleLowerCase() === "selector"
                  const delay = delayOf(node)
                  const timedOut = Object.hasOwn(delays, node.name) && !delay
                  return (
                    <div className={`mihomo-node subcard ${selected ? "is-selected" : ""}`} key={node.name}>
                      <div className="row between">
                        <GlassPill tone={timedOut ? "danger" : rttTone(delay)}>
                          {timedOut ? "超时" : formatRtt(delay)}
                        </GlassPill>
                        {selected && (
                          <Check size={16} strokeWidth={1.75} className="mihomo-selected" aria-label="当前节点" />
                        )}
                      </div>
                      <div className="mihomo-node-copy">
                        <strong>{node.name}</strong>
                        <span className="muted">{node.type || "代理节点"}</span>
                      </div>
                      <div className="mihomo-node-actions">
                        <GlassButton
                          variant={selected ? "primary" : "secondary"}
                          disabled={!connected || !selectable || selected || busy !== null}
                          loading={busy === `switch:${group.name}:${node.name}`}
                          title={!selectable ? "此策略组由内核自动选择" : undefined}
                          onClick={() =>
                            void run(
                              `switch:${group.name}:${node.name}`,
                              async () => {
                                requireSuccess(await api.mihomoSwitchProxy({ group: group.name, node: node.name }))
                                await reload()
                              },
                              "代理节点已切换",
                            )
                          }
                        >
                          {selected ? "使用中" : selectable ? "选用" : "自动选择"}
                        </GlassButton>
                        <GlassButton
                          variant="ghost"
                          disabled={!connected || busy !== null}
                          loading={busy === `node:${node.name}`}
                          aria-label={`测速 ${node.name}`}
                          title="单节点测速"
                          onClick={() => void run(`node:${node.name}`, () => testNode(node))}
                        >
                          <Zap size={15} strokeWidth={1.75} />
                        </GlassButton>
                      </div>
                    </div>
                  )
                })}
              </div>
            </GlassCard>
          ))}
          {groups.length === 0 && (
            <GlassEmptyState
              icon={Network}
              title={loading ? "正在读取策略组" : search || hideTimeout ? "没有符合条件的节点" : "暂无策略组"}
              description={
                search || hideTimeout
                  ? "调整搜索词或关闭超时过滤后重试。"
                  : "连接本机 Mihomo 后，策略组与完整节点列表会显示在这里。"
              }
            />
          )}
        </div>
      )}

      {tab === "connections" && (
        <GlassCard className="mihomo-table-card">
          <div className="row between mihomo-wrap">
            <h3>活动连接</h3>
            <GlassPill tone={paused ? "warn" : "good"} pulse={!paused && connected}>
              {paused ? "已暂停刷新" : "实时更新"}
            </GlassPill>
          </div>
          {connections.length ? (
            <div className="table-scroll mihomo-table">
              <table>
                <thead>
                  <tr>
                    <th>目标 / 进程</th>
                    <th>匹配规则</th>
                    <th>代理链路</th>
                    <th>上传</th>
                    <th>下载</th>
                    <th>操作</th>
                  </tr>
                </thead>
                <tbody>
                  {connections.map((connection) => (
                    <tr key={connection.id}>
                      <td>
                        <strong>
                          {connection.host || "未知目标"}
                          {connection.port ? `:${connection.port}` : ""}
                        </strong>
                        <small>
                          {connection.process || "未知进程"} · {connection.network || "TCP"}
                        </small>
                      </td>
                      <td>
                        {connection.rule || "—"}
                        <small>{connection.rulePayload}</small>
                      </td>
                      <td>{connection.chains.join(" → ") || "—"}</td>
                      <td className="mihomo-number">{formatBytes(connection.upload)}</td>
                      <td className="mihomo-number">{formatBytes(connection.download)}</td>
                      <td>
                        <GlassButton
                          variant="ghost"
                          disabled={busy !== null}
                          loading={busy === `close:${connection.id}`}
                          onClick={() => void run(`close:${connection.id}`, () => closeConnection(connection.id))}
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
              title="暂无活动连接"
              description={search ? "没有匹配搜索条件的连接。" : "经过 Mihomo 的应用连接将在这里显示。"}
            />
          )}
        </GlassCard>
      )}

      {tab === "rules" && (
        <GlassCard className="mihomo-table-card">
          <div className="row between mihomo-wrap">
            <h3>活动连接的规则命中</h3>
            <GlassPill>{matchedRules.length} 种匹配</GlassPill>
          </div>
          <GlassNoticeBanner
            message="当前桌面接口提供连接的规则命中信息。完整分流规则与规则集尚未通过此接口开放。"
            tone="neutral"
          />
          {matchedRules.length ? (
            <div className="table-scroll mihomo-table">
              <table>
                <thead>
                  <tr>
                    <th>规则类型</th>
                    <th>匹配内容</th>
                    <th>实际代理链</th>
                    <th>连接数</th>
                  </tr>
                </thead>
                <tbody>
                  {matchedRules.map((rule, index) => (
                    <tr key={`${rule.type}:${rule.payload}:${index}`}>
                      <td>
                        <GlassPill>{rule.type}</GlassPill>
                      </td>
                      <td>{rule.payload}</td>
                      <td>{rule.target}</td>
                      <td className="mihomo-number">{rule.count}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ) : (
            <GlassEmptyState
              icon={ShieldCheck}
              title="暂无规则命中记录"
              description="建立代理连接后，可在这里查看实际匹配规则与链路。"
            />
          )}
        </GlassCard>
      )}

      <GlassCard className="mihomo-probes">
        <div className="row between mihomo-wrap">
          <div className="row">
            <Radio size={19} strokeWidth={1.75} />
            <h3>AI 与全球连通性</h3>
          </div>
          <GlassButton
            variant="pill"
            disabled={busy !== null}
            loading={busy === "probes"}
            onClick={() =>
              void run("probes", async () => {
                const result = await api.mihomoRunProbes()
                setProbes(result.results)
                if (!result.ok) throw new Error("部分目标不可达，请查看探测结果")
              })
            }
          >
            <Zap size={15} strokeWidth={1.75} />
            并发探测
          </GlassButton>
        </div>
        {probes.length ? (
          <div className="mihomo-probe-grid">
            {probes.map((probe) => (
              <div key={probe.id} className="subcard mihomo-probe">
                <span className="row">
                  <span className={`mihomo-dot ${probe.ok ? "is-good" : "is-failed"}`} />
                  <strong>{probe.name}</strong>
                </span>
                <GlassPill tone={probe.ok ? rttTone(probe.ms) : "danger"}>
                  {probe.ok ? formatRtt(probe.ms) : "不可达"}
                </GlassPill>
                {!probe.ok && <small className="muted">{probe.error || `HTTP ${probe.status}`}</small>}
              </div>
            ))}
          </div>
        ) : (
          <p className="muted">点击并发探测，检查后端预设的 5 个目标，并显示实际延迟与失败原因。</p>
        )}
      </GlassCard>
    </div>
  )
}
