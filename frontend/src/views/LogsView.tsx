import { useLayoutEffect, useRef, useState } from "react"
import { ArrowDownToLine, Copy, Logs, RefreshCw, RotateCw, Search } from "lucide-react"
import {
  GlassButton,
  GlassCard,
  GlassEmptyState,
  GlassNoticeBanner,
  GlassPill,
  GlassSegmented,
} from "../components/glass"
import { useAction, useApp, useResource } from "../context/AppContext"
import { uiConfig } from "../config/uiConfig"
import { api } from "../services/api"
import "./logs.css"

const options = uiConfig.logs.lineOptions.map((value) => ({ value, label: value + " 行" }))
function severity(line: string) {
  if (/\b(error|err|fatal|panic)\b/i.test(line)) return "danger"
  if (/\bwarn(ing)?\b/i.test(line)) return "warn"
  if (/\binfo\b/i.test(line)) return "accent"
}

export default function LogsView() {
  const { node, confirm, navigate, refresh } = useApp()
  const { run, busy } = useAction()
  const [lines, setLines] = useState(options[uiConfig.logs.defaultIndex]!.value)
  const [keyword, setKeyword] = useState("")
  const scroll = useRef<HTMLDivElement>(null)
  const follow = useRef(true)
  const { data, loading, error, reload } = useResource(
    () => api.fetchLogs({ nodeId: node!.id, lines }),
    [node?.id, lines],
    { enabled: !!node?.host },
  )
  const search = keyword.trim().toLocaleLowerCase()
  const rows = data?.logs
    ? data.logs
        .trimEnd()
        .split(/\r?\n/)
        .filter((line) => line.toLocaleLowerCase().includes(search))
    : []
  function bottom() {
    if (scroll.current) scroll.current.scrollTop = scroll.current.scrollHeight
    follow.current = true
  }
  useLayoutEffect(bottom, [search, lines])
  useLayoutEffect(() => {
    if (follow.current) bottom()
  }, [data])
  async function restart() {
    if (
      !node ||
      !(await confirm({
        title: "重启 sing-box？",
        message: `将重启 ${node.name} 的服务，现有连接会短暂中断。`,
        confirmLabel: "重启服务",
        danger: true,
      }))
    )
      return
    await run(
      "restart",
      async () => {
        const result = await api.serviceAction({ nodeId: node.id, action: "restart" })
        if (!result.ok) throw result
        await refresh()
      },
      "服务已重启",
    )
  }
  if (!node?.host)
    return (
      <GlassCard>
        <GlassEmptyState icon={Logs} title="请选择已配置的节点">
          <GlassButton onClick={() => navigate("assets")}>管理机器</GlassButton>
        </GlassEmptyState>
      </GlassCard>
    )
  return (
    <div className="fill-view logs-view">
      <GlassCard className="toolbar">
        <GlassButton variant="primary" loading={loading} onClick={() => void reload()}>
          <RefreshCw size={15} />
          拉取最新日志
        </GlassButton>
        <GlassSegmented aria-label="日志行数" options={options} value={lines} onChange={setLines} />
        <label className="row log-search">
          <Search size={16} />
          <input
            type="search"
            aria-label="筛选日志"
            placeholder="筛选关键字"
            value={keyword}
            onChange={(event) => setKeyword(event.target.value)}
          />
        </label>
        <GlassButton
          disabled={!rows.length || !!busy}
          onClick={() => void run("copy", () => navigator.clipboard.writeText(rows.join("\n")), "已复制当前日志")}
        >
          <Copy size={15} />
          复制日志
        </GlassButton>
        <GlassButton
          variant="danger"
          loading={busy === "restart"}
          disabled={!!busy || data?.installed === false}
          onClick={() => void restart()}
        >
          <RotateCw size={15} />
          重启服务
        </GlassButton>
      </GlassCard>
      {error && <GlassNoticeBanner message={error} onRetry={() => void reload()} />}
      <GlassCard className="stack log-card">
        <div className="section-heading">
          <h2>
            <Logs size={18} />
            <span className="truncate">{data?.source || "sing-box"}</span>
          </h2>
          <div className="toolbar">
            <GlassPill tone="accent">{rows.length} 行</GlassPill>
            <GlassButton variant="ghost" disabled={!rows.length} onClick={bottom}>
              <ArrowDownToLine size={15} />
              滚到底部
            </GlassButton>
          </div>
        </div>
        <div
          className="log-lines"
          tabIndex={0}
          aria-label="日志内容"
          ref={scroll}
          onScroll={(event) => {
            const box = event.currentTarget
            follow.current = Math.ceil(box.scrollTop + box.clientHeight) >= box.scrollHeight
          }}
        >
          {rows.length ? (
            rows.map((line, index) => (
              <div key={index} data-tone={severity(line)}>
                {line || "\u00a0"}
              </div>
            ))
          ) : (
            <GlassEmptyState
              icon={Logs}
              title={
                loading
                  ? "正在读取日志"
                  : data?.installed === false
                    ? "尚未安装 sing-box"
                    : search
                      ? "没有匹配的日志"
                      : "当前无日志"
              }
            />
          )}
        </div>
      </GlassCard>
    </div>
  )
}
