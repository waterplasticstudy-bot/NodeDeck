import type { DomainConstants, ExportNodeCtx, InboundUser, ManagedNode, SingboxInbound } from "../types/ipc"
import { api } from "../services/api"
import { usesReality } from "./format"

export interface ShareRequest {
  node: ManagedNode
  inbound: SingboxInbound
  user?: InboundUser
  tab: "qr" | "yaml"
}

export function inboundPublicKey(node: ManagedNode, inbound: SingboxInbound) {
  const primary = inbound.isPrimary ?? (inbound.index ?? 0) === 0
  return usesReality(inbound) && primary ? node.realityPublicKey : ""
}

// 分享、向导和批量导出共用同一套凭据映射，最终协议编码和 YAML 均由 Rust 负责。
export function exportNode(
  { node, inbound, user }: Omit<ShareRequest, "tab">,
  publicKey = inboundPublicKey(node, inbound),
): ExportNodeCtx {
  const proto = inbound.type
  const port = inbound.listenPort
  const uuid = user?.uuid ?? ""
  const password = user?.password || user?.userPassword || inbound.password || ""
  const reality = usesReality(inbound)
  if (!port || !node.host) throw new Error("此入站缺少有效的主机或监听端口")
  if (user?.enabled === false) throw new Error("该成员已停用，请选择已启用成员")
  if (!user && inbound.usersDetail.length) throw new Error("请先选择已启用的成员")
  const needsUuid = ["vless", "vmess", "tuic"].includes(proto)
  if (needsUuid && !uuid.trim()) throw new Error("当前成员缺少 UUID")
  if (!["vless", "vmess"].includes(proto) && !password.trim()) throw new Error("缺少客户端凭据，无法生成有效配置")
  if (proto === "wireguard") throw new Error("当前入站缺少 WireGuard 客户端密钥和地址")
  if (reality && !publicKey.trim()) throw new Error("缺少当前入站的 Reality 公钥")
  return {
    nodeId: node.id,
    nodeName: node.name,
    landingName: node.name,
    host: node.host,
    proto,
    port,
    username: user?.username || user?.name || "",
    credential: needsUuid ? uuid : password,
    password,
    flow: user?.flow ?? "",
    sni: inbound.sni ?? "",
    shortId: reality ? (inbound.shortId ?? "") : "",
    method: inbound.method ?? "",
    transport: inbound.transport ?? "",
    wsPath: inbound.wsPath ?? "",
    wsHost: inbound.wsHost ?? "",
    publicKey: reality ? publicKey.trim() : "",
    clientIp: "",
    dialerProxy: "",
    directLanding: true,
  }
}

export async function buildShare(request: ShareRequest, constants: DomainConstants, publicKey: string) {
  const { inbound, user, tab } = request
  const item = exportNode(request, publicKey)
  if (tab === "qr") {
    const { proto, host, port, nodeName, username, password, sni, shortId, method, transport, wsPath, wsHost } =
      item
    const result = await api.domainBuildShareLinkAndQr({
      input: {
        proto,
        host,
        port,
        nodeName,
        username,
        password,
        sni,
        shortId,
        method,
        transport,
        wsPath,
        wsHost,
        flow: user?.flow,
        uuid: user?.uuid,
        tag: inbound.tag,
        reality: usesReality(inbound),
        publicKey: item.publicKey,
      },
    })
    return { text: result.link, qr: result.qr, warnings: [] }
  }
  const preview = await api.domainBuildExportPreview({
    nodes: [item],
    options: { ...constants.defaultExportOptions, format: "standalone_yaml" },
  })
  const problems = [...preview.validation.errors, ...(preview.lint?.errors ?? [])]
  if (problems.length || !preview.validation.ok || !preview.lint?.ok || !preview.content.trim())
    throw new Error(problems.join(" · ") || "未生成可用的 YAML")
  return {
    text: preview.content,
    qr: undefined,
    warnings: [...preview.validation.warnings, ...(preview.lint?.warnings ?? [])],
  }
}
