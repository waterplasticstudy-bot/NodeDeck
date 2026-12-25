import { useEffect, useState } from "react"
import {
  ArrowUpRight,
  Box,
  Check,
  FileClock,
  FileCode2,
  Gauge,
  Plus,
  QrCode,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
  ShieldOff,
  Trash2,
  WandSparkles,
} from "lucide-react"
import { useApp, useResource, useAction } from "../context/AppContext"
import {
  GlassButton,
  GlassCard,
  GlassEmptyState,
  GlassModal,
  GlassNoticeBanner,
  GlassPill,
} from "../components/glass"
import { protocolKey, withInbounds } from "../hooks/useProtocolScan"
import { api } from "../services/api"
import { uiConfig } from "../config/uiConfig"
import { errorMessage, usesReality } from "../utils/format"
import type { NodeUsersResult, ServerTuningInspection, ServiceAction, SingboxInbound } from "../types/ipc"
import "./engine.css"

const serviceLabels: Record<ServiceAction, string> = {
  restart: "重启服务",
  reload: "重载配置",
  check: "检查配置",
  ports: "检查端口",
}

export default function SingboxView() {
  const { node, nodes, viewCache, constants, confirm, openShare, openEditor } = useApp()
  const nodeId = node?.id ?? ""
  const bindingKey = JSON.stringify([nodeId, node?.host, node?.sshPort, node?.sshUser, node?.sshKeyPath])
  const { busy, run } = useAction()
  const { data, error, loading, reload, setData } = useResource(
    async () => {
      const config = await api.fetchSingboxConfig({ nodeId })
      const descriptions = await api.domainDescribeRules({ rules: config.rules })
      return { config, descriptions }
    },
    [bindingKey],
    { enabled: !!nodeId, paused: !!busy, localOnly: true, cacheKey: "singbox:" + bindingKey },
  )
  const [backupsOpen, setBackupsOpen] = useState(false)
  const [tuning, setTuning] = useState<ServerTuningInspection | null>(null)
  const [tuningError, setTuningError] = useState("")
  const [enableV6Token, setEnableV6Token] = useState(false)
  const [disableLlV6, setDisableLlV6] = useState(false)
  const [lastBackupPath, setLastBackupPath] = useState("")
  const tuningCopy = uiConfig.serverTuning
  const isTuningEligible = node?.nodeRole === "vps" && node?.engineProfile?.engineHint !== "monitor_only"
  const effectiveTuningRole =
    node?.topologyRole === "front" || node?.topologyRole === "landing" ? node.topologyRole : "standalone"
  useEffect(() => {
    setTuning(null)
    setTuningError("")
    setEnableV6Token(false)
    setDisableLlV6(false)
    setLastBackupPath("")
  }, [bindingKey])

  async function inspectBaseline() {
    if (!nodeId || !isTuningEligible) return
    setTuningError("")
    try {
      await run("tuning-inspect", async () => {
        const result = await api.inspectServerTuning({ nodeId, role: effectiveTuningRole })
        setTuning(result)
        if (result.latestBackupDir) setLastBackupPath(result.latestBackupDir)
        return result
      })
    } catch (reason) {
      setTuningError(errorMessage(reason))
    }
  }

  async function applyBaseline() {
    if (!nodeId || !isTuningEligible || !tuning?.supported) return
    const extras: string[] = []
    if (enableV6Token && tuning.canApplyIpv6PrivacyToken) extras.push("IPv6 隐私令牌")
    if (disableLlV6 && tuning.canDisableLinkLocalIpv6) extras.push("关闭纯 V4 链路本地 IPv6")
    const extraText = extras.length ? `（含可选：${extras.join("、")}）` : ""
    const roleLabel = tuningCopy.roles[effectiveTuningRole] ?? effectiveTuningRole
    if (
      !(await confirm({
        title: tuningCopy.confirmTitle,
        message: tuningCopy.confirmBody(roleLabel, extraText),
        confirmLabel: tuningCopy.confirmLabel,
      }))
    )
      return
    setTuningError("")
    try {
      await run(
        "tuning-apply",
        async () => {
          const result = await api.applyServerTuning({
            nodeId,
            request: {
              role: effectiveTuningRole,
              enableIpv6PrivacyToken: enableV6Token && tuning.canApplyIpv6PrivacyToken,
              disableLinkLocalIpv6: disableLlV6 && tuning.canDisableLinkLocalIpv6,
            },
          })
          setTuning(result.inspection)
          setLastBackupPath(result.restoreScript || result.backupDir)
          await reload()
          return result
        },
        tuningCopy.appliedToast,
      )
    } catch (reason) {
      setTuningError(errorMessage(reason))
    }
  }
  const config = data?.config
  const inventory = protocolKey(nodes)
  useEffect(() => {
    if (!config) return
    const previous = viewCache.get<NodeUsersResult[]>(inventory)
    if (previous.loading) {
      viewCache.invalidatePrefix("protocols:")
      return
    }
    if (!previous.data) return
    viewCache.set(inventory, previous.data.map(row => row.nodeId === nodeId ? withInbounds(row, config) : row))
  }, [config, inventory, nodeId, viewCache])

  async function service(action: ServiceAction) {
    if (
      action === "restart" &&
      !(await confirm({
        title: "重启 sing-box 服务",
        message: "重启期间当前节点的连接会短暂中断。",
        confirmLabel: "重启服务",
        danger: true,
      }))
    )
      return
    await run(
      action,
      async () => {
        const result = await api.serviceAction({ nodeId, action })
        if (!result.ok) throw new Error(result.message || `${serviceLabels[action]}失败`)
        await reload()
        return result
      },
      `${serviceLabels[action]}完成`,
    )
  }

  async function removeInbound(inbound: SingboxInbound) {
    if (
      !(await confirm({
        title: `删除 ${inbound.tag}`,
        message: "此入站的全部成员将无法继续连接，请确认已完成迁移。",
        confirmLabel: "删除入站",
        danger: true,
      }))
    )
      return
    await run(
      `delete-${inbound.tag}`,
      async () => {
        const result = await api.mutateInbound({ nodeId, request: { op: "delete", tag: inbound.tag } })
        if (!result.ok) throw new Error(result.message || "删除入站失败")
        await reload()
        return result
      },
      "入站已删除",
    )
  }

  if (!node)
    return (
      <GlassEmptyState icon={Box} title="选择一个托管节点" description="连接节点后可管理引擎、协议和防护规则。" />
    )
  return (
    <div className="stack engine-view">
      {error && <GlassNoticeBanner message={error} onRetry={() => void reload()} />}
      <GlassCard className="engine-hero">
        <div className="engine-identity">
          <span className="engine-orb">
            <Box size={28} strokeWidth={1.75} />
          </span>
          <div className="stack engine-title">
            <div className="row">
              <h2>sing-box</h2>
              <GlassPill tone={config?.installed ? "good" : "warn"} pulse={config?.installed}>
                {loading && !config ? "连接中" : config?.installed ? "已安装" : "待安装"}
              </GlassPill>
            </div>
            <p className="muted">统一管理节点引擎、入站协议与路由防护</p>
            <div className="row engine-meta">
              <GlassPill>{config?.version || "版本待获取"}</GlassPill>
              <code className="truncate" title={config?.configPath}>
                {config?.configPath || "配置路径待获取"}
              </code>
            </div>
          </div>
        </div>
        <div className="row engine-actions">
          <GlassButton variant="ghost" onClick={() => openEditor("panel")}>
            <ArrowUpRight size={16} />
            加密远端面板
          </GlassButton>
          <GlassButton variant="secondary" onClick={() => openEditor("wizard")}>
            <WandSparkles size={16} />
            从零搭建连接
          </GlassButton>
        </div>
      </GlassCard>

      <div className="engine-controls">
        <GlassCard className="engine-protection">
          <div className="row between">
            <span className="row">
              <ShieldCheck size={22} />
              <strong>{constants.antiLocationDomains.length} 域防定位</strong>
            </span>
            <GlassPill tone={config?.antichina ? "good" : "neutral"}>
              {config?.antichina == null ? "未提供状态" : config.antichina ? "防护生效" : "防护关闭"}
            </GlassPill>
          </div>
          <p className="muted">阻断定位上报域名，开关状态由节点即时返回。</p>
          <div className="row between">
            <span className="muted">路由级域名防护</span>
            <GlassButton
              role="switch"
              aria-label="域名防定位"
              aria-checked={!!config?.antichina}
              variant={config?.antichina ? "secondary" : "primary"}
              disabled={!config?.installed || config.antichina == null || !!busy}
              loading={busy === "protection"}
              onClick={() =>
                void run(
                  "protection",
                  async () => {
                    const result = await api.toggleAntichina({ nodeId, enable: !config?.antichina })
                    if (!result.ok) throw new Error(result.message || "更新防护失败")
                    setData(
                      (current) =>
                        current && { ...current, config: { ...current.config, antichina: result.antichina } },
                    )
                    await reload()
                    return result
                  },
                  "防护状态已同步",
                )
              }
            >
              {config?.antichina ? <ShieldOff size={16} /> : <ShieldCheck size={16} />}
              {config?.antichina ? "关闭防护" : "开启防护"}
            </GlassButton>
          </div>
        </GlassCard>
        <GlassCard className="engine-service stack">
          <div className="row between">
            <h3>配置与服务</h3>
            <FileCode2 size={21} />
          </div>
          <p className="muted">应用配置变更，或检查节点当前运行条件。</p>
          <div className="row engine-actions">
            <GlassButton
              disabled={!config?.installed || !!busy}
              loading={busy === "reload"}
              onClick={() => void service("reload")}
            >
              <RefreshCw size={16} />
              重载
            </GlassButton>
            <GlassButton
              disabled={!config?.installed || !!busy}
              loading={busy === "restart"}
              onClick={() => void service("restart")}
            >
              <RotateCcw size={16} />
              重启
            </GlassButton>
            <GlassButton
              disabled={!config?.installed || !!busy}
              loading={busy === "check"}
              onClick={() => void service("check")}
            >
              <Check size={16} />
              检查配置
            </GlassButton>
            <GlassButton onClick={() => setBackupsOpen(true)}>
              <FileClock size={16} />
              配置备份{config ? ` · ${config.backups.length}` : ""}
            </GlassButton>
          </div>
        </GlassCard>
      </div>

      <GlassCard className="engine-baseline stack">
        <div className="row between engine-baseline-head">
          <div className="stack engine-baseline-title">
            <span className="row">
              <Gauge size={20} />
              <strong>{tuningCopy.title}</strong>
              <GlassPill tone="accent">{tuningCopy.roles[effectiveTuningRole] ?? effectiveTuningRole}</GlassPill>
              {tuning?.supported && (
                <GlassPill tone={tuning.items.every((item) => item.status === "ok" || item.status === "na") ? "good" : "warn"}>
                  {tuning.iface} · {tuning.memTotalMib} MiB ({tuning.memTier})
                </GlassPill>
              )}
            </span>
            <p className="muted">{tuningCopy.subtitle}</p>
          </div>
          <div className="row engine-actions">
            <GlassButton
              disabled={!isTuningEligible || !!busy}
              loading={busy === "tuning-inspect"}
              onClick={() => void inspectBaseline()}
            >
              <RefreshCw size={15} />
              {tuning ? tuningCopy.recheck : tuningCopy.inspect}
            </GlassButton>
            <GlassButton
              variant="primary"
              disabled={!isTuningEligible || !tuning?.supported || !!busy}
              loading={busy === "tuning-apply"}
              onClick={() => void applyBaseline()}
            >
              <ShieldCheck size={15} />
              {tuningCopy.apply}
            </GlassButton>
          </div>
        </div>
        {tuningError && <GlassNoticeBanner message={tuningError} onRetry={() => void inspectBaseline()} />}
        {!isTuningEligible ? (
          <p className="muted">{tuningCopy.unsupportedHint}</p>
        ) : tuning && !tuning.supported ? (
          <GlassNoticeBanner tone="warn" message={tuning.unsupportedReason || tuningCopy.unsupportedHint} />
        ) : tuning ? (
          <>
            <div className="engine-baseline-grid">
              {tuning.items.map((item) => {
                const tone = item.status === "ok" ? "good" : item.status === "na" ? "neutral" : "warn"
                return (
                  <div key={item.id} className="engine-baseline-item">
                    <div className="row between">
                      <strong>{item.label}</strong>
                      <GlassPill tone={tone}>{tuningCopy.status[item.status] ?? item.status}</GlassPill>
                    </div>
                    <p className="muted">{item.detail}</p>
                  </div>
                )
              })}
            </div>
            {(tuning.canApplyIpv6PrivacyToken || tuning.canDisableLinkLocalIpv6) && (
              <div className="row engine-baseline-opts">
                {tuning.canApplyIpv6PrivacyToken && (
                  <label className="check-row">
                    <input
                      type="checkbox"
                      checked={enableV6Token}
                      onChange={(event) => setEnableV6Token(event.target.checked)}
                    />
                    {tuningCopy.optIpv6Token}
                  </label>
                )}
                {tuning.canDisableLinkLocalIpv6 && (
                  <label className="check-row">
                    <input
                      type="checkbox"
                      checked={disableLlV6}
                      onChange={(event) => setDisableLlV6(event.target.checked)}
                    />
                    {tuningCopy.optDisableLinkLocal}
                  </label>
                )}
              </div>
            )}
            {lastBackupPath && (
              <p className="muted engine-backup-name">
                {tuningCopy.backupPrefix}
                <code>{lastBackupPath}</code>
              </p>
            )}
          </>
        ) : (
          <p className="muted">{tuningCopy.idleHint}</p>
        )}
      </GlassCard>

      <section className="stack">
        <div className="row between">
          <div>
            <h2>入站协议</h2>
            <p className="muted">{config?.inbounds.length ?? 0} 个入站 · 独立分享与访问凭据</p>
          </div>
          <GlassButton variant="primary" onClick={() => openEditor("inbound")}>
            <Plus size={17} />
            新增协议入站
          </GlassButton>
        </div>
        <div className="engine-inbound-grid">
          {config?.inbounds.map((inbound, index) => {
            const primary = inbound.isPrimary ?? index === 0
            const protocol = constants.protocols.find((item) => item.id === inbound.type)
            return (
              <GlassCard key={inbound.tag} className="engine-inbound stack">
                <div className="row between">
                  <span className="engine-protocol">{protocol?.shortLabel || inbound.type.toUpperCase()}</span>
                  <GlassPill tone={primary ? "accent" : "neutral"}>
                    {primary ? "主入站" : `${inbound.usersDetail.length} 位成员`}
                  </GlassPill>
                </div>
                <h3 className="truncate" title={inbound.tag}>
                  {inbound.tag}
                </h3>
                <div className="engine-facts">
                  <div>
                    <span>监听端口</span>
                    <strong>{inbound.listenPort ?? "—"}</strong>
                  </div>
                  <div>
                    <span>传输</span>
                    <strong>
                      {(inbound.transport || protocol?.transport || "—").toUpperCase().replace("_", " / ")}
                    </strong>
                  </div>
                  <div>
                    <span>加密</span>
                    <strong>
                      {usesReality(inbound) ? "Reality" : inbound.sni || protocol?.needsTls ? "TLS" : "协议内置"}
                    </strong>
                  </div>
                </div>
                {inbound.sni && (
                  <p className="muted truncate" title={inbound.sni}>
                    {inbound.sni}
                  </p>
                )}
                <div className="row engine-inbound-footer">
                  <GlassButton
                    onClick={() =>
                      openShare(
                        node,
                        inbound,
                        inbound.usersDetail.find((user) => user.enabled !== false),
                        "qr",
                      )
                    }
                  >
                    <QrCode size={15} />
                    二维码
                  </GlassButton>
                  <GlassButton
                    onClick={() =>
                      openShare(
                        node,
                        inbound,
                        inbound.usersDetail.find((user) => user.enabled !== false),
                        "yaml",
                      )
                    }
                  >
                    <FileCode2 size={15} />
                    YAML
                  </GlassButton>
                  <GlassButton
                    variant="danger"
                    disabled={primary || !!busy}
                    title={primary ? "主入站受保护" : "删除入站"}
                    aria-label={`删除 ${inbound.tag}`}
                    loading={busy === `delete-${inbound.tag}`}
                    onClick={() => void removeInbound(inbound)}
                  >
                    <Trash2 size={15} />
                  </GlassButton>
                </div>
              </GlassCard>
            )
          })}
        </div>
        {!loading && !config?.inbounds.length && (
          <GlassEmptyState
            icon={Box}
            title="尚无入站协议"
            description="使用安装向导完成引擎设置，或添加一个入站协议。"
          />
        )}
      </section>

      <GlassCard className="stack">
        <div className="row between">
          <h2>路由与防护规则</h2>
          <GlassPill>{data?.descriptions.length ?? 0} 条</GlassPill>
        </div>
        <div className="engine-rule-list">
          {data?.descriptions.map((rule, index) => (
            <div className="engine-rule" key={`${index}-${rule.title}`}>
              <span
                className={`engine-rule-dot ${rule.tone === "danger" || rule.tone === "red" ? "danger" : ""}`}
              />
              <div>
                <strong>{rule.title}</strong>
                <p className="muted">{rule.detail}</p>
              </div>
            </div>
          ))}
        </div>
        {!loading && !data?.descriptions.length && <p className="muted">当前节点没有可展示的路由规则。</p>}
      </GlassCard>

      {backupsOpen && (
        <GlassModal title="配置备份与回滚" onClose={() => setBackupsOpen(false)}>
          <div className="stack">
            <GlassNoticeBanner tone="warn" message="当前桌面接口可以列出备份，恢复命令尚未开放。" />
            {config?.backups.length ? (
              config.backups.map((backup) => (
                <div key={backup} className="subcard row">
                  <FileClock size={18} />
                  <code className="engine-backup-name">{backup}</code>
                </div>
              ))
            ) : (
              <GlassEmptyState icon={FileClock} title="暂无配置备份" />
            )}
          </div>
        </GlassModal>
      )}
    </div>
  )
}
