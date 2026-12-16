import { useState } from "react"
import { Check, Copy, Download, LoaderCircle } from "lucide-react"
import { GlassButton, GlassModal, GlassNoticeBanner, GlassSegmented, QrCodeCanvas } from "./glass"
import type { DomainConstants } from "../types/ipc"
import { buildShare, inboundPublicKey, type ShareRequest } from "../utils/share"
import { uiConfig } from "../config/uiConfig"
import { api } from "../services/api"
import { useResource } from "../context/resources"
import { errorMessage, usesReality } from "../utils/format"

export function ShareModal({
  request,
  constants,
  onClose,
}: {
  request: ShareRequest
  constants: DomainConstants
  onClose: () => void
}) {
  const [tab, setTab] = useState(request.tab)
  const [memberIndex, setMemberIndex] = useState(
    request.user ? request.inbound.usersDetail.indexOf(request.user) : -1,
  )
  const user = request.inbound.usersDetail[memberIndex]
  const [feedback, setFeedback] = useState("")
  const [actionError, setActionError] = useState("")
  const [busy, setBusy] = useState(false)
  const savedKey = inboundPublicKey(request.node, request.inbound)
  const needsKey = usesReality(request.inbound) && !savedKey
  const [customKey, setCustomKey] = useState("")
  const [confirmedKey, setConfirmedKey] = useState("")
  const publicKey = needsKey ? confirmedKey : savedKey
  const { data, loading, error, reload } = useResource(
    () => buildShare({ ...request, user, tab }, constants, publicKey),
    [tab, memberIndex, publicKey],
    { localOnly: true, enabled: !needsKey || !!publicKey },
  )
  function clearFeedback() {
    setFeedback("")
    setActionError("")
  }
  async function output(save: boolean) {
    if (!data || busy) return
    clearFeedback()
    setBusy(true)
    try {
      if (save) {
        const path = await api.saveExportAs({ filename: uiConfig.exporter.baseName + ".yaml", content: data.text })
        if (path) setFeedback("YAML 已保存")
      } else {
        await navigator.clipboard.writeText(data.text)
        setFeedback(tab === "qr" ? "分享链接已复制" : "YAML 已复制")
      }
    } catch (reason) {
      setActionError(errorMessage(reason))
    } finally {
      setBusy(false)
    }
  }
  return (
    <GlassModal
      title={request.node.name + " · " + request.inbound.tag}
      onClose={onClose}
      footer={
        <>
          {feedback && (
            <span className="row output-feedback">
              <Check size={15} />
              {feedback}
            </span>
          )}
          {tab === "yaml" && (
            <GlassButton disabled={!data || busy} onClick={() => void output(true)}>
              <Download size={16} />
              另存为
            </GlassButton>
          )}
          <GlassButton variant="primary" disabled={!data || busy} onClick={() => void output(false)}>
            <Copy size={16} />
            {tab === "qr" ? "复制链接" : "复制 YAML"}
          </GlassButton>
        </>
      }
    >
      <div className="stack">
        <div className="toolbar between">
          <GlassSegmented<ShareRequest["tab"]>
            options={[
              { value: "qr", label: "二维码" },
              { value: "yaml", label: "YAML" },
            ]}
            value={tab}
            onChange={(value) => {
              clearFeedback()
              setTab(value)
            }}
            aria-label="分享格式"
            disabled={busy}
          />
          {request.inbound.usersDetail.length > 0 && (
            <select
              aria-label="分享成员"
              disabled={busy}
              value={memberIndex}
              onChange={(event) => {
                clearFeedback()
                setMemberIndex(Number(event.target.value))
              }}
            >
              {memberIndex === -1 && <option value={-1}>请选择成员</option>}
              {request.inbound.usersDetail.map((member, index) => (
                <option key={index} value={index}>
                  {member.name || member.username || "匿名成员"}
                  {member.enabled === false ? "（已停用）" : ""}
                </option>
              ))}
            </select>
          )}
        </div>
        {needsKey && (
          <form
            className="toolbar"
            onSubmit={(event) => {
              event.preventDefault()
              setConfirmedKey(customKey.trim())
            }}
          >
            <label>
              当前入站的 Reality 公钥
              <input
                required
                autoComplete="off"
                value={customKey}
                onChange={(event) => {
                  setCustomKey(event.target.value)
                  setConfirmedKey("")
                  clearFeedback()
                }}
              />
            </label>
            <GlassButton type="submit" disabled={!customKey.trim() || busy}>
              生成
            </GlassButton>
          </form>
        )}
        {loading && <LoaderCircle className="spinner" />}
        {error && <GlassNoticeBanner message={error} onRetry={reload} />}
        {actionError && <GlassNoticeBanner message={actionError} />}
        {data?.warnings.map((warning) => <GlassNoticeBanner key={warning} tone="warn" message={warning} />)}
        {data?.qr && <QrCodeCanvas matrix={data.qr} />}
        {data && !data.qr && (
          <textarea readOnly aria-label="YAML 配置" className="yaml-output" value={data.text} />
        )}
      </div>
    </GlassModal>
  )
}
