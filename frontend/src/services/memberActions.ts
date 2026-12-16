import { api } from "../services/api"
import type { InboundUser, OperationResult, SingboxInbound } from "../types/ipc"

/** 与远端探针的独立用户编辑能力一致；传统 Shadowsocks 单密码配置不提供成员新增。 */
export function supportsMembers(inbound: SingboxInbound): boolean {
  return (
    ["vless", "vmess", "trojan", "hysteria2", "tuic", "anytls", "socks", "http", "mixed"].includes(inbound.type) ||
    (inbound.type === "shadowsocks" && !!inbound.method?.startsWith("2022-"))
  )
}

/** 仅 VPS 主 VLESS 入站具备独立的 pause/resume/edit 生命周期 API。 */
export function usesPrimaryMemberApi(
  nodeRole: string,
  isPrimary: boolean,
  inbound: SingboxInbound,
  index: number,
): boolean {
  return (isPrimary || nodeRole === "vps") && (inbound.isPrimary ?? index === 0) && inbound.type === "vless"
}

export function assertOperationOk(result: OperationResult): OperationResult {
  if (!result.ok) throw new Error(result.message || "节点未能完成此操作")
  return result
}

export interface MemberLifecycleTarget {
  nodeId: string
  nodeRole: string
  isPrimary: boolean
  inbound: SingboxInbound
  inboundIndex: number
  user: InboundUser
}

/**
 * 统一的成员门禁生命周期执行器（UsersView 与 MemberInspector 唯一共用）。
 * 严禁在不支持停用/启用的协议上静默降级为删除操作。
 */
export async function mutateMemberLifecycle(
  target: MemberLifecycleTarget,
  op: "pause" | "resume" | "delete",
): Promise<OperationResult> {
  const { nodeId, nodeRole, isPrimary, inbound, inboundIndex, user } = target
  const name = user.name || user.username || ""
  if (!name) throw new Error("成员名称为空，无法执行操作")

  const primary = usesPrimaryMemberApi(nodeRole, isPrimary, inbound, inboundIndex)
  if (op === "pause" || op === "resume") {
    if (!primary) {
      throw new Error("当前入站协议仅支持独立删除，暂不支持停用或重新启用")
    }
    const result = await api.mutateUser({ nodeId, op, name, uuid: user.uuid })
    return assertOperationOk(result)
  }

  if (!supportsMembers(inbound)) {
    throw new Error("当前协议不支持独立成员删除")
  }
  const result = primary
    ? await api.mutateUser({ nodeId, op: "delete", name, uuid: user.uuid })
    : await api.mutateInbound({
        nodeId,
        request: { op: "delete_user", tag: inbound.tag, username: name },
      })
  return assertOperationOk(result)
}
