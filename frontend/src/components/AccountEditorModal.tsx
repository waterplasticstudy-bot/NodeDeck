import { useEffect, useRef, useState } from "react"
import { ClipboardPaste, Save } from "lucide-react"
import { useAction, useApp } from "../context/AppContext"
import { api } from "../services/api"
import type { ProviderAccountConfig } from "../types/ipc"
import { GlassButton, GlassModal, GlassNoticeBanner } from "./glass"
import { accents, uiConfig } from "../config/uiConfig"

export default function AccountEditorModal({
  account,
  onClose,
  paste = false,
}: {
  account?: ProviderAccountConfig
  onClose: () => void
  paste?: boolean
}) {
  const { saveConfig, toast } = useApp()
  const { busy, run } = useAction()
  const [draft, setDraft] = useState<ProviderAccountConfig>(() =>
    account
      ? { ...account }
      : {
          id: crypto.randomUUID(),
          profileId: crypto.randomUUID(),
          name: "",
          category: "airport",
          accentColor: "blue",
          accountLabel: "",
          portalUrl: "",
          renewUrl: "",
          subscriptionUrl: "",
          planName: "",
          billingCycle: "monthly",
          priceCny: 0,
          expiresAt: "",
          autoRenew: false,
          notes: "",
        },
  )
  const [text, setText] = useState(typeof account?.trafficPasteText === "string" ? account.trafficPasteText : "")
  const [showPaste, setShowPaste] = useState(paste)
  const pasteBox = useRef<HTMLTextAreaElement>(null)
  useEffect(() => {
    if (showPaste) pasteBox.current?.focus()
  }, [showPaste])
  const field = <K extends keyof ProviderAccountConfig>(key: K, value: ProviderAccountConfig[K]) =>
    setDraft((previous) => ({ ...previous, [key]: value }))
  async function parse() {
    await run("parse", async () => {
      const snapshot = await api.domainParseTrafficText({ text })
      if (!snapshot) throw new Error("未识别流量，请粘贴包含已用量、总量或到期日的文本")
      setDraft((previous) => ({
        ...previous,
        trafficSnapshot: snapshot,
        expiresAt: snapshot.expiresAt || previous.expiresAt,
      }))
      toast("流量已解析填入，保存后生效")
    })
  }
  async function save() {
    await run("save", async () => {
      const next = { ...draft, name: draft.name.trim(), profileId: draft.profileId.trim(), trafficPasteText: text }
      if (!next.name) throw new Error("请填写账号名称")
      if (!/^[a-zA-Z0-9_-]+$/.test(next.profileId) || next.profileId.length > uiConfig.assets.profileIdMaxLength)
        throw new Error("独立浏览器标识仅支持字母、数字、下划线和短横线")
      await saveConfig((current) => {
        if (account && !current.providerAccounts.some((item) => item.id === account.id))
          throw new Error("此账号已被删除，请重新打开编辑器")
        if (current.providerAccounts.some((item) => item.id !== next.id && item.profileId === next.profileId))
          throw new Error("独立浏览器配置标识已被其他账号使用")
        const oldProfile = account?.profileId
        return {
          ...current,
          providerAccounts: account
            ? current.providerAccounts.map((item) => (item.id === account.id ? { ...item, ...next } : item))
            : [...current.providerAccounts, next],
          providerProfileId:
            oldProfile && current.providerProfileId === oldProfile ? next.profileId : current.providerProfileId,
          primaryNodeMetadata:
            oldProfile && current.primaryNodeMetadata?.providerProfileId === oldProfile
              ? { ...current.primaryNodeMetadata, providerProfileId: next.profileId }
              : current.primaryNodeMetadata,
          natNodes: oldProfile
            ? current.natNodes.map((item) =>
                item.providerProfileId === oldProfile ? { ...item, providerProfileId: next.profileId } : item,
              )
            : current.natNodes,
        }
      })
      toast("服务商账号已保存")
      onClose()
    })
  }
  return (
    <GlassModal
      title={account ? "编辑服务商账号" : "新增服务商账号"}
      onClose={() => {
        if (!busy) onClose()
      }}
      className="editor-modal"
      footer={
        <>
          <GlassButton disabled={!!busy} onClick={onClose}>
            取消
          </GlassButton>
          <GlassButton
            form="account-editor"
            type="submit"
            variant="primary"
            loading={busy === "save"}
            disabled={!!busy}
          >
            <Save size={16} />
            保存账号
          </GlassButton>
        </>
      }
    >
      <form
        id="account-editor"
        className="form-grid"
        onSubmit={(event) => {
          event.preventDefault()
          void save()
        }}
      >
        <label>
          显示名称
          <input required value={draft.name} onChange={(e) => field("name", e.target.value)} />
        </label>
        <label>
          账号标记
          <input value={draft.accountLabel} onChange={(e) => field("accountLabel", e.target.value)} />
        </label>
        <label>
          服务类别
          <select value={draft.category} onChange={(e) => field("category", e.target.value)}>
            <option value="airport">订阅 / 机场</option>
            <option value="vps">服务器</option>
            <option value="nat">家宽 NAT</option>
            <option value="other">其他</option>
          </select>
        </label>
        <label>
          套餐名称
          <input value={draft.planName} onChange={(e) => field("planName", e.target.value)} />
        </label>
        <label>
          账单周期
          <select value={draft.billingCycle} onChange={(e) => field("billingCycle", e.target.value)}>
            <option value="monthly">月付</option>
            <option value="quarterly">季付</option>
            <option value="yearly">年付</option>
            <option value="onetime">按量 / 不限时</option>
          </select>
        </label>
        <label>
          每期价格 / CNY
          <input
            type="number"
            min="0"
            step="0.01"
            required
            value={draft.priceCny}
            onChange={(e) => field("priceCny", Number(e.target.value))}
          />
        </label>
        <label>
          到期日期
          <input
            type="date"
            value={draft.expiresAt.slice(0, 10)}
            onChange={(e) => field("expiresAt", e.target.value)}
          />
        </label>
        <label className="check-row">
          <input
            type="checkbox"
            checked={draft.autoRenew}
            onChange={(e) => field("autoRenew", e.target.checked)}
          />
          自动续费
        </label>
        <label className="full-span">
          控制台网址
          <input
            type="url"
            value={draft.portalUrl}
            onChange={(e) => field("portalUrl", e.target.value)}
            placeholder="https://example.com"
          />
        </label>
        <label className="full-span">
          续费网址
          <input type="url" value={draft.renewUrl} onChange={(e) => field("renewUrl", e.target.value)} />
        </label>
        <label className="full-span">
          订阅地址
          <input
            type="url"
            value={draft.subscriptionUrl}
            onChange={(e) => field("subscriptionUrl", e.target.value)}
            autoComplete="off"
          />
        </label>
        <label>
          独立浏览器配置标识
          <input
            required
            maxLength={uiConfig.assets.profileIdMaxLength}
            value={draft.profileId}
            onChange={(e) => field("profileId", e.target.value)}
          />
        </label>
        <label>
          强调色
          <select value={draft.accentColor} onChange={(e) => field("accentColor", e.target.value)}>
            {Object.entries(accents).map(([color, label]) => (
              <option key={color} value={color}>
                {label}
              </option>
            ))}
          </select>
        </label>
        <label className="full-span">
          备注
          <textarea rows={2} value={draft.notes} onChange={(e) => field("notes", e.target.value)} />
        </label>
        <div className="full-span stack">
          <GlassButton onClick={() => setShowPaste((value) => !value)}>
            <ClipboardPaste size={15} />
            粘贴流量
          </GlassButton>
          {showPaste && (
            <>
              <textarea
                ref={pasteBox}
                aria-label="流量原始文本"
                rows={4}
                value={text}
                onChange={(e) => setText(e.target.value)}
                placeholder="粘贴流量和到期文本，点击解析填入后更新字段"
              />
              <GlassButton
                disabled={!text.trim() || !!busy}
                loading={busy === "parse"}
                onClick={() => void parse()}
              >
                解析填入
              </GlassButton>
            </>
          )}
          {draft.trafficSnapshot && (
            <GlassNoticeBanner
              tone="neutral"
              message={`已用 ${draft.trafficSnapshot.usedText} / ${draft.trafficSnapshot.totalText} · ${draft.trafficSnapshot.percent}%`}
            />
          )}
        </div>
      </form>
    </GlassModal>
  )
}
