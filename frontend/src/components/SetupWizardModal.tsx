import { useRef, useState } from "react"
import { ArrowLeft, ArrowRight, Check, Copy, Download, Globe2, Radar, Rocket, ShieldCheck } from "lucide-react"
import { GlassButton, GlassEmptyState, GlassModal, GlassNoticeBanner, GlassPill, QrCodeCanvas } from "./glass"
import ProtocolFields, {
  newProtocolDraft,
  protocolRequest,
  suggestAvailable,
  validateProtocol,
} from "./ProtocolFields"
import { useApp } from "../context/AppContext"
import { uiConfig } from "../config/uiConfig"
import { api } from "../services/api"
import { errorMessage, usesReality } from "../utils/format"
import { buildShare } from "../utils/share"
import type { DnsVerifyReport, InstallReport, PreflightReport, SingboxInbound } from "../types/ipc"
import "./provision.css"

const steps = [
  { title: "机器预检", icon: Radar },
  { title: "域名校验", icon: Globe2 },
  { title: "协议与安装", icon: Rocket },
  { title: "连接与分享", icon: ShieldCheck },
]

export default function SetupWizardModal({ onClose }: { onClose: () => void }) {
  const { node, meta, constants, reloadConfig, refresh, openExporter, confirm, toast, viewCache } = useApp()
  const protocols = constants.protocols.filter((item) => item.id !== "wireguard")
  const [draft, setDraft] = useState(() => newProtocolDraft(protocols[0]!))
  const protocol = protocols.find((item) => item.id === draft.proto)!
  const [step, setStep] = useState(0)
  const [preflight, setPreflight] = useState<PreflightReport>()
  const [dns, setDns] = useState<DnsVerifyReport>()
  const [expectedIp, setExpectedIp] = useState(node?.host ?? "")
  const [verifiedDomain, setVerifiedDomain] = useState("")
  const [install, setInstall] = useState<InstallReport>()
  const [upgrade, setUpgrade] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState("")
  const [created, setCreated] = useState<SingboxInbound>()
  const [share, setShare] = useState<Awaited<ReturnType<typeof buildShare>>>()
  const applied = useRef(false)
  const installDone = useRef(false)
  const lastAttempt = useRef<{ tag: string; proto: string; port: number }>(undefined)
  const generatedKey = useRef("")
  const [manualKey, setManualKey] = useState("")

  async function act(task: () => Promise<void>) {
    if (busy) return
    setBusy(true)
    setError("")
    try {
      await task()
    } catch (reason) {
      setError(errorMessage(reason))
    } finally {
      setBusy(false)
    }
  }

  async function inspect() {
    if (!node) return
    setPreflight(undefined)
    const report = await api.preflightMachine({ nodeId: node.id })
    if (report.os !== "Linux" || !["amd64", "arm64"].includes(report.arch)) {
      setPreflight(report)
      throw new Error("官方安装器仅支持 Linux amd64 / arm64，请更换目标机器")
    }
    const current = report.configExists ? await api.fetchSingboxConfig({ nodeId: node.id }) : undefined
    setDraft((previous) => suggestAvailable(previous, current?.inbounds ?? [], report.sshPorts))
    setPreflight(report)
  }

  async function verifyDomain() {
    if (!node) return
    if (!draft.domain.trim()) throw new Error("请输入域名后再校验")
    if (!expectedIp.trim()) throw new Error("请填写当前服务器的公网 IP")
    setDns(undefined)
    const report = await api.verifyDomainDns({
      domain: draft.domain.trim(),
      expectedIp: expectedIp.trim(),
      requireGrayCloud: protocol.wizardCategory !== "cdn",
      checkPorts: [uiConfig.provision.acmeHttpPort, uiConfig.provision.standardTlsPort],
    })
    setDns(report)
    setVerifiedDomain(draft.domain.trim())
    if (!report.matches) throw new Error("域名解析未指向当前节点，请更正 DNS 后重试")
    if (report.cloudflare && protocol.wizardCategory !== "cdn")
      throw new Error("当前协议需要直连解析，请关闭 CDN 代理后重新校验")
  }

  async function readCreated() {
    if (!node) return
    const updated = await api.fetchSingboxConfig({ nodeId: node.id })
    const inbound = updated.inbounds.find(
      (item) =>
        item.tag === draft.tag.trim() && item.type === draft.proto && item.listenPort === Number(draft.port),
    )
    if (!inbound) throw new Error("入站已提交，暂未读到匹配的配置，请重试读取")
    applied.current = true
    setCreated(inbound)
    viewCache.invalidatePrefix("protocols:")
    const saved = await reloadConfig()
    const pool = await api.domainNormalizePool({ config: saved })
    const latestNode = pool.nodes.find((item) => item.id === node.id) ?? node
    const key = generatedKey.current || manualKey.trim() || latestNode.realityPublicKey
    const result = await buildShare(
      { node: latestNode, inbound, user: inbound.usersDetail.find((user) => user.enabled !== false), tab: "qr" },
      constants,
      key,
    )
    if (usesReality(inbound)) generatedKey.current = key
    setShare(result)
    setStep(3)
    await refresh()
  }

  async function apply() {
    if (!node || !preflight) return
    if (applied.current) return readCreated()
    const invalid = validateProtocol(draft, protocol)
    if (invalid) throw new Error(invalid)
    if (!dnsReady) {
      setStep(1)
      throw new Error("域名已变更或尚未通过校验，请先完成 DNS 校验")
    }
    if (preflight.sshPorts.includes(Number(draft.port))) throw new Error("监听端口与 SSH 服务冲突")
    async function checkAvailable(nodeId: string) {
      const current = await api.fetchSingboxConfig({ nodeId })
      const existing = current.inbounds.find((item) => item.tag === draft.tag.trim())
      if (existing) {
        const attempted = lastAttempt.current
        if (
          attempted &&
          existing.tag === attempted.tag &&
          existing.type === attempted.proto &&
          existing.listenPort === attempted.port
        ) {
          applied.current = true
          await readCreated()
          return false
        }
        throw new Error("当前标签已存在，请修改入站标签后再创建")
      }
      if (current.inbounds.some((item) => item.listenPort === Number(draft.port)))
        throw new Error("当前监听端口已被占用，请修改端口")
      return true
    }
    if ((preflight.configExists || installDone.current) && !(await checkAvailable(node.id))) return
    const accepted = await confirm({
      title: "安装并创建协议入站",
      message: `将在 ${node.name} 上${upgrade ? "更新" : "检查或安装"}官方 sing-box，并创建 ${draft.tag}。应用配置期间连接可能短暂中断。`,
      confirmLabel: "开始配置",
    })
    if (!accepted) return
    if (!installDone.current) {
      const report = await api.installSingboxOfficial({ nodeId: node.id, request: { upgrade } })
      setInstall(report)
      installDone.current = true
      if (!(await checkAvailable(node.id))) return
    }
    const request = protocolRequest(draft, protocol, meta.demoMode, true)
    lastAttempt.current = { tag: draft.tag.trim(), proto: draft.proto, port: Number(draft.port) }
    const result = await api.mutateInbound({ nodeId: node.id, request })
    if (!result.ok) {
      lastAttempt.current = undefined
      throw new Error(result.message || "入站创建未完成")
    }
    applied.current = true
    if (typeof result.publicKey === "string") generatedKey.current = result.publicKey
    await readCreated()
  }

  const preflightReady = preflight?.os === "Linux" && ["amd64", "arm64"].includes(preflight.arch)
  const dnsReady =
    !protocol.needsTls ||
    (dns?.matches &&
      verifiedDomain === draft.domain.trim() &&
      (!dns.cloudflare || protocol.wizardCategory === "cdn"))
  return (
    <GlassModal
      title="从零搭建连接"
      className="editor-modal"
      onClose={() => {
        if (!busy) onClose()
      }}
      footer={
        <>
          {step > 0 && step < 3 && !applied.current && (
            <GlassButton
              disabled={busy}
              onClick={() => {
                setStep((value) => value - 1)
                setError("")
              }}
            >
              <ArrowLeft size={15} />
              上一步
            </GlassButton>
          )}
          {step === 0 && (
            <GlassButton
              variant="primary"
              disabled={!preflightReady || busy}
              onClick={() => {
                setStep(1)
                setError("")
              }}
            >
              下一步
              <ArrowRight size={15} />
            </GlassButton>
          )}
          {step === 1 && (
            <GlassButton
              variant="primary"
              disabled={!dnsReady || busy}
              onClick={() => {
                setStep(2)
                setError("")
              }}
            >
              {protocol.needsTls ? "下一步" : "跳过域名校验"}
              <ArrowRight size={15} />
            </GlassButton>
          )}
          {step === 2 && (
            <GlassButton variant="primary" loading={busy} onClick={() => void act(apply)}>
              <Rocket size={15} />
              {applied.current ? "读取连接配置" : installDone.current ? "继续创建入站" : "安装并创建入站"}
            </GlassButton>
          )}
          {step === 3 && (
            <>
              <GlassButton
                disabled={!share}
                onClick={() =>
                  void act(async () => {
                    if (share) {
                      await navigator.clipboard.writeText(share.text)
                      toast("分享链接已复制")
                    }
                  })
                }
              >
                <Copy size={15} />
                复制链接
              </GlassButton>
              <GlassButton
                variant="primary"
                disabled={!created || busy}
                onClick={() => {
                  if (created && node) {
                    openExporter(node.id, created.tag, generatedKey.current || undefined)
                    onClose()
                  }
                }}
              >
                <Download size={15} />
                前往离线导出
              </GlassButton>
            </>
          )}
        </>
      }
    >
      {!node ? (
        <GlassEmptyState title="请先添加并选择一台机器" />
      ) : (
        <div className="stack">
          <div className="provision-steps">
            {steps.map(({ title, icon: Icon }, index) => (
              <div key={title} className="provision-step" aria-current={step === index ? "step" : undefined}>
                {index < step ? <Check size={16} /> : <Icon size={16} />}
                <span>{title}</span>
              </div>
            ))}
          </div>
          <p className="muted">
            {node.name} · {node.host}
          </p>
          {error && <GlassNoticeBanner message={error} />}
          {step === 0 && (
            <>
              <div className="form-grid">
                <label className="full-span">
                  准备安装的协议
                  <select
                    disabled={busy || installDone.current}
                    value={draft.proto}
                    onChange={(event) => {
                      setDraft(newProtocolDraft(protocols.find((item) => item.id === event.target.value)!))
                      setDns(undefined)
                      setVerifiedDomain("")
                      setPreflight(undefined)
                      setError("")
                    }}
                  >
                    {protocols.map((item) => (
                      <option key={item.id} value={item.id}>
                        {item.label}
                      </option>
                    ))}
                  </select>
                </label>
              </div>
              <GlassButton loading={busy} onClick={() => void act(inspect)}>
                <Radar size={16} />
                {preflight ? "重新预检" : "开始只读预检"}
              </GlassButton>
              {preflight && (
                <>
                  <dl className="provision-facts">
                    <div>
                      <dt>系统与架构</dt>
                      <dd>
                        {preflight.os} · {preflight.distro} · {preflight.arch}
                      </dd>
                    </div>
                    <div>
                      <dt>服务管理</dt>
                      <dd>{preflight.init}</dd>
                    </div>
                    <div>
                      <dt>当前 sing-box</dt>
                      <dd>{preflight.singboxVersion || "尚未安装"}</dd>
                    </div>
                    <div>
                      <dt>配置路径</dt>
                      <dd>{preflight.configPath || "尚未配置"}</dd>
                    </div>
                  </dl>
                  <div className="provision-list">
                    <GlassPill tone={preflightReady ? "good" : "danger"}>
                      {preflightReady ? "安装条件满足" : "安装条件不满足"}
                    </GlassPill>
                    <GlassPill>SSH {preflight.sshPorts.join(" / ") || "未探测"}</GlassPill>
                    <GlassPill>UFW {preflight.ufwStatus || "未知"}</GlassPill>
                  </div>
                  {preflight.listeners.length > 0 && (
                    <details>
                      <summary>当前监听端口</summary>
                      <pre>{preflight.listeners.join("\n")}</pre>
                    </details>
                  )}
                </>
              )}
            </>
          )}
          {step === 1 && (
            <>
              {!protocol.needsTls ? (
                <GlassNoticeBanner tone="neutral" message="当前协议无需自有证书域名，可以直接进入协议配置。" />
              ) : (
                <>
                  <div className="form-grid">
                    <label>
                      服务器公网 IP
                      <input
                        disabled={busy}
                        value={expectedIp}
                        onChange={(event) => {
                          setExpectedIp(event.target.value)
                          setDns(undefined)
                        }}
                      />
                    </label>
                    <label>
                      证书域名
                      <input
                        disabled={busy}
                        value={draft.domain}
                        onChange={(event) => {
                          setDraft({ ...draft, domain: event.target.value })
                          setDns(undefined)
                        }}
                        placeholder="node.example.com"
                      />
                    </label>
                  </div>
                  <GlassButton loading={busy} onClick={() => void act(verifyDomain)}>
                    <Globe2 size={16} />
                    DoH 校验域名
                  </GlassButton>
                  {dns && (
                    <>
                      <div className="provision-list">
                        <GlassPill tone={dns.matches ? "good" : "danger"}>
                          {dns.matches ? "解析匹配" : "解析不匹配"}
                        </GlassPill>
                        <GlassPill tone={dns.cloudflare && protocol.wizardCategory !== "cdn" ? "warn" : "neutral"}>
                          {dns.cloudflare ? "检测到 CDN 代理" : "直连 DNS"}
                        </GlassPill>
                        {dns.ips.map((ip) => (
                          <GlassPill key={ip}>{ip}</GlassPill>
                        ))}
                      </div>
                      {dns.warning && <GlassNoticeBanner tone="warn" message={dns.warning} />}
                      <div className="provision-list">
                        {dns.ports.map((port) => (
                          <GlassPill key={port.port} tone={port.reachable ? "good" : "neutral"}>
                            {port.port} · {port.reachable ? "可达" : "未响应"}
                          </GlassPill>
                        ))}
                      </div>
                    </>
                  )}
                </>
              )}
            </>
          )}
          {step === 2 && (
            <>
              {install && <GlassNoticeBanner tone="good" message={`${install.message} · ${install.version}`} />}
              {created && usesReality(created) && !generatedKey.current && (
                <label className="form-field">
                  当前入站的 Reality 公钥
                  <input value={manualKey} onChange={(event) => setManualKey(event.target.value)} />
                </label>
              )}
              <ProtocolFields
                draft={draft}
                protocols={protocols}
                onChange={setDraft}
                disabled={busy || applied.current}
                hideProtocol
              />
              <label className="check-row">
                <input
                  type="checkbox"
                  checked={upgrade}
                  disabled={busy || installDone.current}
                  onChange={(event) => setUpgrade(event.target.checked)}
                />
                更新已安装的 sing-box
              </label>
            </>
          )}
          {step === 3 && (
            <div className="provision-share">
              <GlassPill tone="good">
                <Check size={14} />
                连接配置已就绪
              </GlassPill>
              {share?.qr && <QrCodeCanvas matrix={share.qr} />}
              {share && <code>{share.text}</code>}
              {share?.warnings.map((message) => <GlassNoticeBanner key={message} tone="warn" message={message} />)}
            </div>
          )}
        </div>
      )}
    </GlassModal>
  )
}
