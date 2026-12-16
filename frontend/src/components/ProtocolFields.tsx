import { ShieldCheck } from "lucide-react"
import { GlassNoticeBanner, GlassPill } from "./glass"
import { uiConfig } from "../config/uiConfig"
import type { InboundMutateInput, ProtocolSpec, SingboxInbound } from "../types/ipc"

export interface ProtocolDraft {
  proto: string
  tag: string
  port: string
  username: string
  password: string
  sni: string
  method: string
  certMode: string
  domain: string
  email: string
  provider: string
  certificatePath: string
  keyPath: string
  certificatePem: string
  keyPem: string
  wsPath: string
  wsHost: string
  skipUfw: boolean
}

export function newProtocolDraft(protocol: ProtocolSpec): ProtocolDraft {
  return {
    proto: protocol.id,
    tag: protocol.defaultTag,
    port: String(protocol.defaultPort),
    username: uiConfig.provision.defaultUsername,
    password: "",
    sni: protocol.defaultSni,
    method: uiConfig.provision.defaultMethod,
    certMode: uiConfig.provision.defaultCertMode,
    domain: "",
    email: "",
    provider: uiConfig.provision.defaultProvider,
    certificatePath: "",
    keyPath: "",
    certificatePem: "",
    keyPem: "",
    wsPath: uiConfig.provision.defaultWsPath,
    wsHost: "",
    skipUfw: false,
  }
}

export function suggestAvailable(draft: ProtocolDraft, inbounds: SingboxInbound[], reservedPorts: number[] = []) {
  let tag = draft.tag
  let index = 2
  while (inbounds.some((item) => item.tag === tag)) tag = draft.tag + "-" + index++
  const occupied = new Set([...reservedPorts, ...inbounds.map((item) => item.listenPort)])
  let port = Number(draft.port)
  if (occupied.has(port)) {
    port = uiConfig.provision.alternatePort
    while (occupied.has(port) && port < uiConfig.provision.maxPort) port++
  }
  return { ...draft, tag, port: String(port) }
}

export function validateProtocol(draft: ProtocolDraft, protocol: ProtocolSpec): string {
  const port = Number(draft.port)
  if (
    !Number.isInteger(port) ||
    (port !== uiConfig.provision.standardTlsPort && port < uiConfig.provision.minPort) ||
    port > uiConfig.provision.maxPort
  ) {
    return `监听端口须为 ${uiConfig.provision.standardTlsPort} 或 ${uiConfig.provision.minPort}–${uiConfig.provision.maxPort}`
  }
  const { tagMinLength, tagMaxLength } = uiConfig.provision
  const tag = draft.tag.trim()
  if (!/^[A-Za-z0-9_-]+$/.test(tag) || tag.length < tagMinLength || tag.length > tagMaxLength)
    return `入站标签须为 ${tagMinLength}–${tagMaxLength} 位英文字母、数字、下划线或短横线`
  if (draft.proto === "vless" && !draft.sni.trim()) return "请填写 Reality 握手域名"
  if (!draft.username.trim()) return "请填写初始成员名称"
  if (protocol.needsTls && !draft.domain.trim()) return "请填写证书域名"
  if (protocol.needsTls && draft.certMode === "acme_native" && !draft.email.trim()) return "ACME 需要联系邮箱"
  if (
    protocol.needsTls &&
    draft.certMode === "existing_files" &&
    (!draft.certificatePath.trim() || !draft.keyPath.trim())
  )
    return "请填写远端证书与私钥的绝对路径"
  if (
    protocol.needsTls &&
    ["origin_pem", "self_pem"].includes(draft.certMode) &&
    (!draft.certificatePem.trim() || !draft.keyPem.trim())
  )
    return "请填写完整的证书与私钥 PEM"
  if (
    ["vless", "vmess"].includes(draft.proto) &&
    draft.password &&
    !/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(draft.password.trim())
  )
    return "请输入有效 UUID，或留空由节点生成"
  return ""
}

export function protocolRequest(
  draft: ProtocolDraft,
  protocol: ProtocolSpec,
  demo: boolean,
  setup = false,
): InboundMutateInput {
  const trim = (text: string) => text.trim() || undefined
  let password = trim(draft.password)
  // 离线演示的内存节点只签发 UUID，口令类协议在创建时写入随机凭据供节点和客户端共用。
  if (demo && !password && !["vless", "vmess"].includes(draft.proto)) {
    const bytes = crypto.getRandomValues(
      new Uint8Array(draft.proto === "shadowsocks" && draft.method.includes("128") ? 16 : 32),
    )
    password = btoa(String.fromCharCode(...bytes))
  }
  return {
    op: "add",
    setup,
    proto: draft.proto,
    tag: draft.tag.trim(),
    port: Number(draft.port),
    username: draft.username.trim(),
    password,
    skipUfw: draft.skipUfw,
    sni: protocol.needsTls ? trim(draft.domain) : trim(draft.sni),
    method: draft.proto === "shadowsocks" ? draft.method : undefined,
    ...(protocol.needsTls
      ? {
          certMode: draft.certMode === "self_pem" ? "origin_pem" : draft.certMode,
          domain: draft.domain.trim(),
          email: trim(draft.email),
          provider: draft.provider,
          certificatePath: trim(draft.certificatePath),
          keyPath: trim(draft.keyPath),
          certificatePem: trim(draft.certificatePem)?.replace(/\r\n/g, "\n"),
          keyPem: trim(draft.keyPem)?.replace(/\r\n/g, "\n"),
        }
      : {}),
    ...(draft.proto === "vmess" ? { wsPath: trim(draft.wsPath), wsHost: trim(draft.wsHost) } : {}),
  }
}

export default function ProtocolFields({
  draft,
  protocols,
  onChange,
  disabled,
  hideProtocol = false,
  reuseVless = false,
}: {
  draft: ProtocolDraft
  protocols: ProtocolSpec[]
  onChange: (draft: ProtocolDraft) => void
  disabled?: boolean
  hideProtocol?: boolean
  reuseVless?: boolean
}) {
  const protocol = protocols.find((item) => item.id === draft.proto) ?? protocols[0]!
  function change<K extends keyof ProtocolDraft>(key: K, value: ProtocolDraft[K]) {
    onChange({ ...draft, [key]: value })
  }
  return (
    <fieldset disabled={disabled} className="provision-fields">
      <div className="form-grid">
        {!hideProtocol && (
          <label className="full-span">
            入站协议
            <select
              value={draft.proto}
              onChange={(event) => {
                const next = protocols.find((item) => item.id === event.target.value)!
                onChange({
                  ...newProtocolDraft(next),
                  username: draft.username,
                  domain: draft.domain,
                  email: draft.email,
                })
              }}
            >
              {protocols.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.label}
                </option>
              ))}
            </select>
          </label>
        )}
        <label>
          入站标签
          <input
            value={draft.tag}
            maxLength={uiConfig.provision.tagMaxLength}
            onChange={(event) => change("tag", event.target.value)}
            required
            autoComplete="off"
          />
        </label>
        <label>
          监听端口
          <input
            type="number"
            value={draft.port}
            min={1}
            max={uiConfig.provision.maxPort}
            onChange={(event) => change("port", event.target.value)}
            required
          />
        </label>
        {reuseVless ? (
          <div className="full-span">
            <GlassNoticeBanner
              tone="neutral"
              message="已有 VLESS 入站时，新增端口继承现有 VLESS 成员与 Reality 密钥。"
            />
          </div>
        ) : (
          <>
            <label>
              初始成员
              <input
                value={draft.username}
                onChange={(event) => change("username", event.target.value)}
                required
                autoComplete="off"
              />
            </label>
            <label>
              {["vless", "vmess"].includes(draft.proto) ? "UUID（可留空）" : "密码（可留空）"}
              <input
                type="password"
                value={draft.password}
                onChange={(event) => change("password", event.target.value)}
                autoComplete="new-password"
                placeholder="留空由节点生成"
              />
            </label>
          </>
        )}
        {draft.proto === "vless" && (
          <>
            <label className="full-span">
              Reality 握手域名
              <input value={draft.sni} onChange={(event) => change("sni", event.target.value)} required />
            </label>
            <div className="full-span row">
              <ShieldCheck size={16} />
              <GlassPill tone="accent">TLS + Reality</GlassPill>
              <span className="muted">节点生成密钥与 Short ID</span>
            </div>
          </>
        )}
        {draft.proto === "shadowsocks" && (
          <label className="full-span">
            加密方法
            <select value={draft.method} onChange={(event) => change("method", event.target.value)}>
              <option>2022-blake3-aes-128-gcm</option>
              <option>2022-blake3-aes-256-gcm</option>
              <option>2022-blake3-chacha20-poly1305</option>
              <option>aes-128-gcm</option>
              <option>aes-256-gcm</option>
              <option>chacha20-ietf-poly1305</option>
            </select>
          </label>
        )}
        {protocol.needsTls && (
          <>
            <label>
              证书域名
              <input
                value={draft.domain}
                onChange={(event) => change("domain", event.target.value)}
                required
                placeholder="node.example.com"
              />
            </label>
            <label>
              证书配置
              <select value={draft.certMode} onChange={(event) => change("certMode", event.target.value)}>
                <option value="acme_native">ACME 自动签发</option>
                <option value="existing_files">使用远端证书文件</option>
                <option value="origin_pem">上传证书 PEM</option>
                <option value="self_pem">自签证书 PEM</option>
              </select>
            </label>
            {draft.certMode === "acme_native" && (
              <>
                <label>
                  ACME 联系邮箱
                  <input
                    type="email"
                    value={draft.email}
                    onChange={(event) => change("email", event.target.value)}
                    required
                  />
                </label>
                <label>
                  签发服务商
                  <select value={draft.provider} onChange={(event) => change("provider", event.target.value)}>
                    <option value="letsencrypt">Let's Encrypt</option>
                    <option value="zerossl">ZeroSSL</option>
                  </select>
                </label>
                <div className="full-span">
                  <GlassNoticeBanner
                    tone="neutral"
                    message="域名需解析到当前主机，ACME 校验会使用标准 HTTP/HTTPS 端口。"
                  />
                </div>
              </>
            )}
            {draft.certMode === "existing_files" && (
              <>
                <label>
                  远端证书路径
                  <input
                    value={draft.certificatePath}
                    onChange={(event) => change("certificatePath", event.target.value)}
                    placeholder="/etc/sing-box/certs/node.crt"
                    required
                  />
                </label>
                <label>
                  远端私钥路径
                  <input
                    value={draft.keyPath}
                    onChange={(event) => change("keyPath", event.target.value)}
                    placeholder="/etc/sing-box/certs/node.key"
                    required
                  />
                </label>
              </>
            )}
            {["origin_pem", "self_pem"].includes(draft.certMode) && (
              <>
                <label className="full-span">
                  证书 PEM
                  <textarea
                    rows={5}
                    spellCheck={false}
                    value={draft.certificatePem}
                    onChange={(event) => change("certificatePem", event.target.value)}
                    required
                  />
                </label>
                <label className="full-span">
                  私钥 PEM
                  <textarea
                    rows={5}
                    spellCheck={false}
                    value={draft.keyPem}
                    onChange={(event) => change("keyPem", event.target.value)}
                    required
                  />
                </label>
              </>
            )}
            {draft.certMode === "self_pem" && (
              <div className="full-span">
                <GlassNoticeBanner
                  tone="warn"
                  message="请提供已生成的自签证书与配套私钥。客户端需要单独信任该证书。"
                />
              </div>
            )}
          </>
        )}
        {draft.proto === "vmess" && (
          <>
            <label>
              WebSocket 路径
              <input value={draft.wsPath} onChange={(event) => change("wsPath", event.target.value)} required />
            </label>
            <label>
              WebSocket Host
              <input
                value={draft.wsHost}
                onChange={(event) => change("wsHost", event.target.value)}
                placeholder="留空使用证书域名"
              />
            </label>
          </>
        )}
        <label className="check-row full-span">
          <input
            type="checkbox"
            checked={draft.skipUfw}
            onChange={(event) => change("skipUfw", event.target.checked)}
          />
          由我自行管理防火墙，跳过自动放行
        </label>
      </div>
    </fieldset>
  )
}
