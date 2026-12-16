import { useEffect, useRef, useState } from "react"
import { Cable, ListFilter, Radio, ShieldCheck, Unplug } from "lucide-react"
import { uiConfig } from "../config/uiConfig"
import { useApp } from "../context/AppContext"
import { api } from "../services/api"
import type { JsonValue, RemotePanelSnapshot, SingboxRule } from "../types/ipc"
import { errorMessage, formatBytes, formatTime } from "../utils/format"
import { GlassButton, GlassEmptyState, GlassModal, GlassNoticeBanner, GlassPill } from "./glass"
import "./remote-panel.css"

type JsonObject = { [key: string]: JsonValue }
function object(value?: JsonValue): JsonObject {
  return value && typeof value === "object" && !Array.isArray(value) ? value : {}
}
function list(value: JsonValue, key: string) {
  const entries = Array.isArray(value) ? value : object(value)[key]
  return Array.isArray(entries) ? entries.map(object) : []
}
function scalar(...values: (JsonValue | undefined)[]) {
  return String(values.find((value) => typeof value === "number" || (typeof value === "string" && value)) ?? "—")
}
function traffic(value?: JsonValue) {
  return formatBytes(typeof value === "number" ? value : undefined)
}

async function readPanel(nodeId: string) {
  const result: RemotePanelSnapshot = await api.pollRemotePanel({ nodeId, includeRules: true })
  if (!result.ok || result.nodeId !== nodeId) throw new Error("面板未返回当前节点的有效数据")
  const raw = list(result.rules, "rules")
  const descriptions = raw.some((rule) => !rule.type && !rule.payload)
    ? await api.domainDescribeRules({ rules: raw as SingboxRule[] })
    : []
  const rules = raw.map((rule, index) =>
    rule.type || rule.payload
      ? [scalar(rule.type), scalar(rule.payload), scalar(rule.proxy, rule.outbound)]
      : [
          descriptions[index]?.title || "路由",
          descriptions[index]?.detail || "—",
          scalar(rule.action, rule.outbound),
        ],
  )
  return { ...result, rules, rows: list(result.connections, "connections"), updated: Date.now() }
}

// 每次只能打开一个远端面板。旧隧道完全停止后再启动下一次连接。
let panelQueue = Promise.resolve()
function serial(task: () => Promise<void>) {
  const pending = panelQueue.then(task)
  panelQueue = pending.catch(() => undefined)
  return pending
}
export default function RemotePanelModal({ onClose }: { onClose: () => void }) {
  const { node, toast } = useApp()
  const nodeId = node?.id
  const [snapshot, setSnapshot] = useState<Awaited<ReturnType<typeof readPanel>>>()
  const [error, setError] = useState("")
  const [closing, setClosing] = useState(false)
  const [closeError, setCloseError] = useState("")
  const stop = useRef<() => Promise<void>>(async () => {})
  const retry = useRef<() => void>(() => {})
  useEffect(() => {
    if (!nodeId) return
    let ended = false
    let started = false
    let pending = false
    let timer: number | undefined
    function poll() {
      if (ended || pending) return
      clearTimeout(timer)
      pending = true
      setError("")
      void serial(async () => {
        try {
          if (ended) return
          if (!started) {
            await api.startRemotePanel({ nodeId: nodeId! })
            started = true
          }
          if (ended) return
          const result = await readPanel(nodeId!)
          if (!ended) {
            setSnapshot(result)
            timer = window.setTimeout(poll, uiConfig.timing.remotePanelPollMs)
          }
        } catch (reason) {
          if (!ended) setError(errorMessage(reason))
        } finally {
          pending = false
        }
      })
    }
    retry.current = poll
    stop.current = () => {
      ended = true
      clearTimeout(timer)
      return serial(async () => {
        if (started) {
          await api.stopRemotePanel({ nodeId })
          started = false
        }
      })
    }
    poll()
    return () => {
      void stop.current().catch((reason) => toast(errorMessage(reason), "danger"))
    }
  }, [nodeId, toast])
  async function close() {
    if (closing) return
    setClosing(true)
    setCloseError("")
    try {
      await stop.current()
      onClose()
    } catch (reason) {
      setCloseError("关闭隧道失败 · " + errorMessage(reason))
      setClosing(false)
    }
  }
  const totals = object(snapshot?.connections)
  return (
    <GlassModal
      title="加密远端面板"
      className="remote-panel"
      onClose={() => void close()}
      footer={
        <GlassButton loading={closing} onClick={() => void close()}>
          <Unplug size={15} />
          {closeError ? "重试关闭" : "断开并关闭"}
        </GlassButton>
      }
    >
      <div className="stack">
        <div className="toolbar">
          <GlassPill
            tone={error || closeError ? "warn" : snapshot ? "good" : "accent"}
            pulse={!!snapshot && !error && !closing}
          >
            <ShieldCheck size={14} />
            {closing ? "正在断开" : error ? "连接待恢复" : snapshot ? "SSH 加密通道" : "正在连接"}
          </GlassPill>
          <b className="truncate">{node?.name}</b>
          {snapshot && (
            <>
              <code>
                127.0.0.1:{snapshot.localPort} → {snapshot.remotePort}
              </code>
              <GlassPill>{scalar(object(snapshot.version).version, snapshot.version)}</GlassPill>
              <span className="muted">{formatTime(snapshot.updated)} 更新</span>
            </>
          )}
        </div>
        {closeError ? (
          <GlassNoticeBanner message={closeError} />
        ) : (
          error && <GlassNoticeBanner message={error} onRetry={() => retry.current()} />
        )}
        {snapshot && (
          <>
            <div className="section-heading">
              <h3>
                <Radio size={17} />
                活动连接 · {snapshot.rows.length}
              </h3>
              <span className="muted">
                上传 {traffic(totals.uploadTotal)} · 下载 {traffic(totals.downloadTotal)}
              </span>
            </div>
            {snapshot.rows.length ? (
              <div className="remote-table">
                <table>
                  <thead>
                    <tr>
                      {["来源", "目标", "端口", "网络", "上行", "下行", "命中规则 / 出站"].map((label) => (
                        <th key={label}>{label}</th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {snapshot.rows.map((row, index) => {
                      const meta = object(row.metadata)
                      const chains = Array.isArray(row.chains)
                        ? row.chains.filter((value) => typeof value === "string").join(" → ")
                        : ""
                      return (
                        <tr key={scalar(row.id, index)}>
                          <td>{scalar(row.user, meta.inboundUser, meta.sourceIP, row.sourceIP, row.sourceIp)}</td>
                          <td>{scalar(meta.host, row.host, meta.destinationIP, row.destIP, row.destIp)}</td>
                          <td>{scalar(meta.destinationPort, row.port)}</td>
                          <td>{scalar(meta.network, row.network)}</td>
                          <td>{traffic(row.upload)}</td>
                          <td>{traffic(row.download)}</td>
                          <td>{scalar(chains, row.rule, row.inboundTag)}</td>
                        </tr>
                      )
                    })}
                  </tbody>
                </table>
              </div>
            ) : (
              <GlassEmptyState icon={Cable} title="暂无活动连接" />
            )}
            <div className="section-heading">
              <h3>
                <ListFilter size={17} />
                分流规则 · {snapshot.rules.length}
              </h3>
            </div>
            {snapshot.rules.length ? (
              <div className="remote-table">
                <table>
                  <thead>
                    <tr>
                      <th>规则</th>
                      <th>匹配条件</th>
                      <th>处理方式</th>
                    </tr>
                  </thead>
                  <tbody>
                    {snapshot.rules.map((rule, index) => (
                      <tr key={index}>
                        {rule.map((label, i) => (
                          <td key={i}>{label}</td>
                        ))}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            ) : (
              <p className="muted">当前面板未提供分流规则</p>
            )}
          </>
        )}
      </div>
    </GlassModal>
  )
}
