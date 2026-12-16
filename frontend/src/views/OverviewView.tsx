import { useLayoutEffect, useRef, useState, type ReactNode } from "react"
import {
  Activity,
  ArrowDown,
  ArrowUp,
  ArrowUpRight,
  Cable,
  Check,
  ChevronRight,
  CircleUserRound,
  Cpu,
  Gauge,
  Globe2,
  HardDrive,
  MemoryStick,
  Network,
  Radar,
  Router,
  Server,
  ShieldCheck,
  Signal,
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
  NatExits,
  NatLatencyResult,
  Overview,
} from "../types/ipc"
import { formatBytes, formatRate, formatRtt, metrics, rttTone } from "../utils/format"
import "./overview.css"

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
    })
  }
  if (!rows.size && audit) {
    for (const name of audit.configuredUsers ?? []) rows.set(name, { name, connections: 0, up: 0, down: 0 })
    for (const conn of audit.connections) {
      const item = rows.get(conn.user) ?? { name: conn.user, connections: 0, up: 0, down: 0 }
      item.connections++
      item.up += conn.upload
      item.down += conn.download
      rows.set(conn.user, item)
    }
    for (const [name, summary] of Object.entries(audit.userSummary ?? {})) {
      rows.set(name, { name, connections: summary.activeConnections, up: summary.upload, down: summary.download })
    }
  }
  return Array.from(rows.values()).sort((a, b) => b.down + b.up - a.down - a.up)
}

function Members({ data, node }: { data: Overview; node: ManagedNode }) {
  const { navigate } = useApp()
  const audit = useResource(() => api.fetchAudit({ nodeId: node.id }), [node.id], { enabled: !data.memberLive })
  const members = membersOf(data.memberLive, audit.data)
  const total = members.reduce((sum, item) => sum + item.up + item.down, 0)
  const online = members.filter((item) => item.connections).length
  return (
    <GlassCard className="stack">
      <div className="toolbar between">
        <h2 className="row">
          <Users size={18} />
          成员实时流量<GlassPill tone="good">{online} 人在线</GlassPill>
        </h2>
        <GlassButton variant="ghost" onClick={() => navigate("audit")}>
          全部审计
          <ArrowUpRight size={15} />
        </GlassButton>
      </div>
      {audit.error && <GlassNoticeBanner message={audit.error} onRetry={audit.reload} />}
      {members.length ? (
        <div className="member-grid">
          {members.map((member) => {
            const share = total ? ((member.up + member.down) / total) * 100 : 0
            return (
              <button
                type="button"
                className="subcard live-member stack"
                key={member.name}
                onClick={() => navigate("audit", member.name)}
              >
                <span className="row">
                  <CircleUserRound size={20} />
                  <b className="truncate">{member.name || "未识别成员"}</b>
                  <span className="muted">{member.connections} 条连接</span>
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
                <GlassProgressBar value={share} />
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
          <Fact name="TCP 已建立">{network.tcpStates?.ESTABLISHED ?? "—"}</Fact>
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
  const { overview, node, samples, navigate, constants, openEditor } = useApp()
  const { data, error, loading, reload } = overview
  const { busy, run } = useAction()
  const [ip, setIp] = useState<IpCheckResult>()
  const showExits = node?.nodeRole === "nat" && node.exitAdapter?.adapterType !== "none"
  const exits = useResource(() => api.fetchNatExits({ nodeId: node!.id }), [node?.id], {
    enabled: showExits,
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
  if (!node?.host)
    return (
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
    )
  const selected = node
  return (
    <div ref={container} className="stack overview">
      <div className="toolbar quick-actions">
        <GlassButton
          variant="primary"
          loading={busy === "ip"}
          onClick={() =>
            void run(
              "ip",
              async () => {
                setIp(await api.runIpcheck({ nodeId: selected.id }))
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
      {error && <GlassNoticeBanner message={(data ? "上次采样未更新 · " : "") + error} onRetry={reload} />}
      {ip && <IpReport result={ip} />}
      {data ? (
        <>
          <Indicators data={data} node={node} exits={exits.data} />
          <div className="overview-pair">
            <GlassDualAreaChart
              title="系统资源"
              icon={Activity}
              samples={samples}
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
              samples={samples}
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
    </div>
  )
}
