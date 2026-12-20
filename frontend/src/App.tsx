import { lazy, Suspense, useEffect, useRef, useState } from "react"
import {
  Activity,
  Box,
  Boxes,
  ChevronDown,
  CircleEllipsis,
  Clock3,
  FileOutput,
  GitBranch,
  LayoutDashboard,
  LockKeyhole,
  Logs,
  Maximize2,
  Minimize2,
  Minus,
  Moon,
  Network,
  Palette,
  RefreshCw,
  Server,
  Settings2,
  Signal,
  SquareTerminal,
  Sun,
  Timer,
  Users,
  X,
  type LucideIcon,
} from "lucide-react"
import { isDesktop, windowControls } from "./services/api"
import { AppProvider, useApp, useOverview, type Page } from "./context/AppContext"
import { GlassButton, GlassModal, GlassPill, GlassSegmented } from "./components/glass"
import { Appearance, DemoSwitch, intervals } from "./components/Appearance"
import { uiConfig } from "./config/uiConfig"
import { errorMessage, formatRtt, formatTime, formatUptime, rttTone } from "./utils/format"
import OverviewView from "./views/OverviewView"
import { isWireguardGateway, wireguardSummary } from "./utils/fleetPresentation"
import MihomoView from "./views/MihomoView"
import SingboxView from "./views/SingboxView"
import AuditView from "./views/AuditView"
import UsersView from "./views/UsersView"
import AssetsView from "./views/AssetsView"
import ExporterView from "./views/ExporterView"
import LogsView from "./views/LogsView"
import SettingsView from "./views/SettingsView"
const TerminalView = lazy(() => import("./views/TerminalView"))

const pages: Record<Page, { title: string; short: string; icon: LucideIcon }> = {
  overview: { title: "节点总览", short: "总览", icon: LayoutDashboard },
  mihomo: { title: "本机 Mihomo", short: "分流", icon: GitBranch },
  singbox: { title: "节点引擎", short: "引擎", icon: Box },
  audit: { title: "流量与审计", short: "审计", icon: Activity },
  users: { title: "用户与门禁", short: "成员", icon: Users },
  assets: { title: "资产管理", short: "资产", icon: Boxes },
  exporter: { title: "配置导出", short: "导出", icon: FileOutput },
  terminal: { title: "远程终端", short: "终端", icon: SquareTerminal },
  logs: { title: "运行日志", short: "日志", icon: Logs },
  settings: { title: "系统设置", short: "设置", icon: Settings2 },
}
const groups: { name: string; ids: Page[] }[] = [
  { name: "节点控制面板", ids: ["overview", "mihomo", "singbox", "audit", "users"] },
  { name: "资产与工具", ids: ["assets", "exporter", "terminal"] },
  { name: "系统", ids: ["logs", "settings"] },
]
const core = groups[0]!.ids
const views = {
  overview: OverviewView,
  mihomo: MihomoView,
  singbox: SingboxView,
  audit: AuditView,
  users: UsersView,
  assets: AssetsView,
  exporter: ExporterView,
  logs: LogsView,
  settings: SettingsView,
}

function NodeSelect() {
  const { node, nodes, selectNode } = useApp()
  return (
    <label className="node-picker row" title={node?.name || "选择托管节点"}>
      <Server size={17} />
      <span className="truncate">{node?.name || "选择托管节点"}</span>
      <ChevronDown size={14} />
      <select aria-label="托管节点" value={node?.id ?? ""} onChange={(event) => selectNode(event.target.value)}>
        {!nodes.length && <option value="">暂无托管节点</option>}
        {nodes.map((item) => (
          <option value={item.id} key={item.id}>
            {item.name} · {item.host || "未配置主机"}
          </option>
        ))}
      </select>
    </label>
  )
}

function Navigation({ onMenu }: { onMenu: () => void }) {
  const { node, page, meta, navigate, config, updatePreferences } = useApp()
  const overview = useOverview()
  const [tip, setTip] = useState<{ title: string; top: number }>()
  const active = overview.data?.singbox?.active ?? overview.data?.service?.status === "active"
  const gateway = Boolean(node && isWireguardGateway(node, overview.data))
  function entry(id: Page, dock = false) {
    const { title, short, icon: Icon } = pages[id]
    function showTip(button: HTMLButtonElement) {
      if (document.documentElement.dataset.layout !== "compact") return
      const box = button.getBoundingClientRect()
      setTip({ title, top: box.top + box.height / 2 })
    }
    return (
      <button
        key={id}
        type="button"
        aria-current={id === page ? "page" : undefined}
        aria-label={title}
        className="nav-item row"
        onMouseEnter={(event) => showTip(event.currentTarget)}
        onMouseLeave={() => setTip(undefined)}
        onFocus={(event) => showTip(event.currentTarget)}
        onBlur={() => setTip(undefined)}
        onClick={() => {
          setTip(undefined)
          navigate(id)
        }}
      >
        <Icon size={dock ? 20 : 18} />
        <span>{dock ? short : title}</span>
        {!dock && id === "singbox" && overview.data && !gateway && (
          <i className="nav-status" data-tone={active && !overview.error ? "good" : "warn"} />
        )}
        {!dock && id === "overview" && (overview.error || overview.data) && (
          <i
            className="nav-status"
            data-tone={overview.error ? "danger" : rttTone(overview.data?.rttMs ?? overview.data?.sshLatencyMs)}
          />
        )}
      </button>
    )
  }
  return (
    <>
      <aside className="glass sidebar">
        <div className="brand row">
          <img src="/app-icon.png" alt="" />
          <div className="brand-text">
            <div className="row">
              <strong>NodeDeck</strong>
              <span className="version">v{meta.version}</span>
            </div>
            <p className="truncate">
              {node?.host || "未配置主机"} · {meta.demoMode ? "演示" : "本机"}
            </p>
          </div>
        </div>
        <NodeSelect />
        <nav className="nav-groups" aria-label="主导航" onScroll={() => setTip(undefined)}>
          {groups.map((group) => (
            <div className="nav-group" key={group.name}>
              <h2>{group.name}</h2>
              {group.ids.map((id) => entry(id))}
            </div>
          ))}
        </nav>
        <div className="sidebar-end">
          <DemoSwitch />
          <div className="desktop-theme row">
            <GlassSegmented
              aria-label="主题"
              value={config.uiTheme}
              onChange={(uiTheme) => updatePreferences({ uiTheme })}
              options={[
                {
                  value: "light",
                  label: (
                    <>
                      <Sun size={14} />
                      浅色
                    </>
                  ),
                },
                {
                  value: "dark",
                  label: (
                    <>
                      <Moon size={14} />
                      深色
                    </>
                  ),
                },
              ]}
            />
            <GlassButton className="icon-button" title="外观与强调色" aria-label="外观与强调色" onClick={onMenu}>
              <Palette size={16} />
            </GlassButton>
          </div>
          <button className="rail-menu" onClick={onMenu} title="节点与外观" aria-label="节点与外观">
            <Palette size={18} />
          </button>
          <span className="trust row">
            <LockKeyhole size={12} />
            零遥测 · 本地运行
          </span>
        </div>
      </aside>
      {tip && (
        <span className="glass rail-tip" role="tooltip" style={{ top: tip.top }}>
          {tip.title}
        </span>
      )}
      <nav className="glass dock" aria-label="底部导航">
        {core.map((id) => entry(id, true))}
        <button className="nav-item row" aria-current={!core.includes(page) ? "page" : undefined} onClick={onMenu}>
          <CircleEllipsis size={20} />
          <span>更多</span>
        </button>
      </nav>
    </>
  )
}

function MoreMenu({ close }: { close: () => void }) {
  const { navigate, page, config, updatePreferences } = useApp()
  return (
    <GlassModal title="节点与外观" onClose={close} className="more-menu">
      <div className="stack">
        <div className="mobile-links">
          {groups
            .slice(1)
            .flatMap((group) => group.ids)
            .map((id) => {
              const { icon: Icon, title } = pages[id]
              return (
                <GlassButton
                  key={id}
                  variant={page === id ? "primary" : "secondary"}
                  onClick={() => {
                    navigate(id)
                    close()
                  }}
                >
                  <Icon size={16} />
                  {title}
                </GlassButton>
              )
            })}
        </div>
        <NodeSelect />
        <div className="mobile-poll">
          <GlassSegmented
            aria-label="轮询间隔"
            value={config.pollIntervalSec}
            onChange={(pollIntervalSec) => updatePreferences({ pollIntervalSec })}
            options={intervals}
          />
        </div>
        <Appearance />
        <DemoSwitch />
      </div>
    </GlassModal>
  )
}

function Clock() {
  const [time, setTime] = useState(Date.now)
  useEffect(() => {
    const timer = window.setInterval(() => setTime(Date.now()), uiConfig.timing.clockMs)
    return () => window.clearInterval(timer)
  }, [])
  return (
    <span className="row local-clock">
      <Clock3 size={14} />
      <time>{formatTime(time)}</time>
    </span>
  )
}

function TitleBar() {
  const { toast } = useApp()
  const [maximized, setMaximized] = useState(false)
  useEffect(() => {
    if (!isDesktop) return
    let active = true
    const syncMaximized = () => {
      void windowControls
        .isMaximized()
        .then((next) => {
          if (!active) return
          setMaximized(next)
          document.documentElement.toggleAttribute("data-maximized", next)
        })
        .catch(() => undefined)
    }
    syncMaximized()
    window.addEventListener("resize", syncMaximized)
    return () => {
      active = false
      window.removeEventListener("resize", syncMaximized)
      document.documentElement.removeAttribute("data-maximized")
    }
  }, [])
  if (!isDesktop) return null
  const controls = [
    ["minimize", "最小化", Minus],
    ["toggleMaximize", maximized ? "还原窗口" : "最大化窗口", maximized ? Minimize2 : Maximize2],
    ["close", "关闭", X],
  ] as const
  function perform(action: "minimize" | "toggleMaximize" | "close" | "startDragging") {
    void windowControls[action]()
      .then(() => {
        if (action === "toggleMaximize") {
          return windowControls.isMaximized().then((next) => {
            setMaximized(next)
            document.documentElement.toggleAttribute("data-maximized", next)
          })
        }
        return undefined
      })
      .catch((reason) => toast(errorMessage(reason), "danger"))
  }
  return (
    <div className="title-row row">
      <div
        className="drag-region"
        data-tauri-drag-region=""
        onDoubleClick={(event) => {
          event.stopPropagation()
          perform("toggleMaximize")
        }}
        onMouseDown={(event) => {
          if (event.button !== 0 || event.detail !== 1) return
          event.stopPropagation()
          perform("startDragging")
        }}
      />
      <div className="glass window-controls row">
        {controls.map(([action, label, Icon]) => (
          <button key={action} type="button" aria-label={label} title={label} onClick={() => perform(action)}>
            <Icon size={14} />
          </button>
        ))}
      </div>
    </div>
  )
}

function Header() {
  const { page, node, config, updatePreferences, refresh, refreshing } = useApp()
  const overview = useOverview()
  const data = overview.data
  const active = data?.singbox?.active ?? data?.service?.status === "active"
  const gateway = Boolean(node && isWireguardGateway(node, data))
  const gatewayUp = gateway && wireguardSummary(data).present
  const rtt = data?.rpcMs ?? data?.sshLatencyMs ?? data?.rttMs
  return (
    <header className="page-head">
      <div className="heading-row toolbar between">
        <h1>{pages[page].title}</h1>
        <div className="row poll-tools">
          <GlassSegmented
            aria-label="轮询间隔"
            value={config.pollIntervalSec}
            options={intervals}
            onChange={(pollIntervalSec) => updatePreferences({ pollIntervalSec })}
          />
          <GlassButton
            className="refresh-btn"
            variant="pill"
            loading={refreshing}
            onClick={() => void refresh()}
            title="刷新 (Ctrl+R)"
            aria-label="刷新"
          >
            <RefreshCw size={15} />
            <span>刷新</span>
          </GlassButton>
        </div>
      </div>
      <div className="glass status-capsule row">
        <span className="row current-node" title={node?.name}>
          <Network size={15} />
          <b className="truncate">{node?.name || "待选择节点"}</b>
        </span>
        <GlassPill
          tone={overview.error ? "warn" : !data ? "neutral" : active || gatewayUp ? "good" : gateway ? "warn" : "danger"}
          pulse={!!(active || gatewayUp) && !overview.error}
        >
          {overview.error
            ? "状态待更新"
            : !data
              ? overview.loading
                ? "正在连接"
                : "未连接"
              : gateway
                ? gatewayUp
                  ? uiConfig.fleet.labels.gateway
                  : uiConfig.fleet.labels.gatewayOffline
                : active
                  ? "sing-box 运行中"
                  : "sing-box 已停止"}
        </GlassPill>
        <span className="row status-rtt" data-tone={rttTone(rtt)}>
          <Signal size={15} />
          采集 {formatRtt(rtt)}
        </span>
        <span className="row uptime">
          <Timer size={15} />
          {formatUptime(data?.uptimeSec ?? data?.system?.uptimeSec)}
        </span>
        <Clock />
      </div>
    </header>
  )
}

function Shell() {
  const { page, node } = useApp()
  const [menu, setMenu] = useState(false)
  const scroll = useRef<HTMLElement>(null)
  useEffect(() => {
    scroll.current?.scrollTo(0, 0)
  }, [page, node?.id])
  const [terminalOpened, setTerminalOpened] = useState(false)
  useEffect(() => {
    if (page === "terminal") setTerminalOpened(true)
  }, [page])
  const View = page === "terminal" ? null : views[page]
  const scoped = page === "logs" || page === "audit" || page === "singbox"
  const routeKey = scoped ? JSON.stringify([page, node?.id, node?.host]) : page
  return (
    <div className="app-shell">
      <Navigation onMenu={() => setMenu(true)} />
      <div className="workspace">
        <TitleBar />
        <main ref={scroll}>
          <Header />
          {View && <View key={routeKey} />}
          {(terminalOpened || page === "terminal") && (
            <div className="terminal-outlet" hidden={page !== "terminal"}>
              <Suspense fallback={<p role="status">正在加载终端…</p>}>
                <TerminalView />
              </Suspense>
            </div>
          )}
        </main>
      </div>
      {menu && <MoreMenu close={() => setMenu(false)} />}
    </div>
  )
}

export default function App() {
  return (
    <AppProvider>
      <Shell />
    </AppProvider>
  )
}
