import { useState } from "react"
import { Plus } from "lucide-react"
import { GlassButton, GlassEmptyState, GlassModal, GlassNoticeBanner } from "./glass"
import ProtocolFields, {
  newProtocolDraft,
  protocolRequest,
  suggestAvailable,
  validateProtocol,
} from "./ProtocolFields"
import { useApp, useResource } from "../context/AppContext"
import { api } from "../services/api"
import { errorMessage } from "../utils/format"
import "./provision.css"

export default function InboundEditorModal({ onClose }: { onClose: () => void }) {
  const { node, meta, constants, refresh, reloadConfig, toast, viewCache } = useApp()
  const protocols = constants.protocols.filter((item) => item.id !== "wireguard")
  const [input, setDraft] = useState(() => newProtocolDraft(protocols[0]!))
  const [edited, setEdited] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState("")
  const [created, setCreated] = useState(false)
  const existing = useResource(() => api.fetchSingboxConfig({ nodeId: node!.id }), [node?.id], {
    enabled: !!node,
    localOnly: true,
  })
  const draft = edited ? input : suggestAvailable(input, existing.data?.inbounds ?? [])
  const reuseVless =
    draft.proto === "vless" &&
    node?.nodeRole === "vps" &&
    !!existing.data?.inbounds.some((item) => item.type === "vless")
  async function submit() {
    if (!node || busy) return
    const protocol = protocols.find((item) => item.id === draft.proto)!
    const invalid = validateProtocol(draft, protocol)
    if (invalid) {
      setError(invalid)
      return
    }
    setBusy(true)
    setError("")
    try {
      if (!created) {
        const before = await api.fetchSingboxConfig({ nodeId: node.id })
        if (before.inbounds.some((item) => item.tag === draft.tag.trim()))
          throw new Error("已存在相同标签的入站，请修改标签")
        if (before.inbounds.some((item) => item.listenPort === Number(draft.port)))
          throw new Error("该端口已被现有入站使用")
        const result = await api.mutateInbound({
          nodeId: node.id,
          request: protocolRequest(draft, protocol, meta.demoMode),
        })
        if (!result.ok) throw new Error(result.message || "新增入站未完成")
        setCreated(true)
      }
      viewCache.invalidatePrefix("protocols:")
      await reloadConfig()
      await refresh()
      toast("入站已创建")
      onClose()
    } catch (reason) {
      setError(errorMessage(reason))
    } finally {
      setBusy(false)
    }
  }
  return (
    <GlassModal
      title="新增协议入站"
      className="editor-modal"
      onClose={() => {
        if (!busy) onClose()
      }}
      footer={
        <>
          <GlassButton disabled={busy} onClick={onClose}>
            取消
          </GlassButton>
          <GlassButton
            variant="primary"
            loading={busy}
            disabled={!node || existing.loading}
            onClick={() => void submit()}
          >
            <Plus size={16} />
            {created ? "刷新已创建入站" : "创建入站"}
          </GlassButton>
        </>
      }
    >
      {!node ? (
        <GlassEmptyState title="请先选择托管节点" />
      ) : (
        <div className="stack">
          <p className="muted">
            {node.name} · {node.host}
          </p>
          {existing.error && <GlassNoticeBanner message={existing.error} onRetry={existing.reload} />}
          {error && <GlassNoticeBanner message={error} />}
          <ProtocolFields
            draft={draft}
            protocols={protocols}
            onChange={(value) => {
              setEdited(value.proto === draft.proto)
              setDraft(value)
              setError("")
            }}
            disabled={busy || created || existing.loading}
            reuseVless={reuseVless}
          />
        </div>
      )}
    </GlassModal>
  )
}
