import { useApp, useResource } from "../context/AppContext"
import { api } from "../services/api"
import { uiConfig } from "../config/uiConfig"
import { errorMessage } from "../utils/format"
import type { ManagedNode, NodeUsersResult, SingboxConfig } from "../types/ipc"

export function protocolKey(nodes: ManagedNode[]) {
  return "protocols:" + JSON.stringify(nodes.map(({ id, host, sshPort, sshUser, sshKeyPath }) =>
    [id, host, sshPort, sshUser, sshKeyPath]))
}

export function withInbounds(row: NodeUsersResult, config: SingboxConfig): NodeUsersResult {
  const inbounds = config.installed ? config.inbounds : []
  return {
    ...row, inbounds, ok: !!inbounds.length, installed: config.installed,
    error: !config.installed ? uiConfig.exporter.text.noEngine : inbounds.length ? null : uiConfig.exporter.text.noInbound,
  }
}

/** Shared, session-local protocol inventory for members and exports. */
export function useProtocolScan(paused = false) {
  const { nodes, viewCache } = useApp()
  const key = protocolKey(nodes)
  const scan = useResource(() => api.scanAllNodesUsers(), [key], {
    paused, localOnly: true, cacheKey: key, staleMs: uiConfig.monitoring.remoteSyncMs,
  })
  async function reloadNode(row: NodeUsersResult) {
    await viewCache.refresh(key, async () => {
      let next: NodeUsersResult
      try {
        const config = await api.fetchSingboxConfig({ nodeId: row.nodeId, includeRaw: false })
        next = withInbounds(row, config)
      } catch (reason) {
        next = { ...row, ok: false, installed: undefined, error: errorMessage(reason), inbounds: [] }
      }
      const rows = viewCache.get<NodeUsersResult[]>(key).data ?? []
      return rows.map(item => item.nodeId === row.nodeId ? next : item)
    }, true)
  }
  return { ...scan, reloadNode }
}
