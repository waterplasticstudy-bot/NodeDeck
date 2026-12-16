import { useState } from "react"
import { Folder, KeyRound, Network, Palette, Save, Server } from "lucide-react"
import { Appearance, DemoSwitch, intervals } from "../components/Appearance"
import { GlassButton, GlassCard, GlassSegmented } from "../components/glass"
import { uiConfig } from "../config/uiConfig"
import { useAction, useApp } from "../context/AppContext"
import { api } from "../services/api"
import type { AppConfig } from "../types/ipc"
import "./settings.css"

function formFields(config: AppConfig) {
  const { name, host, sshPort, user, keyPath, monthlyQuotaGB, mihomoApiUrl, mihomoSecret, dialerProxy } = config
  return {
    name,
    host,
    sshPort: String(sshPort),
    user,
    keyPath,
    monthlyQuotaGB: String(monthlyQuotaGB),
    mihomoApiUrl,
    mihomoSecret,
    dialerProxy,
  }
}

export default function SettingsView() {
  const { config, meta, constants, saveConfig, updatePreferences, confirm, toast } = useApp()
  const { busy, run } = useAction()
  const [draft, setDraft] = useState(() => formFields(config))
  function field(key: keyof typeof draft) {
    return {
      value: draft[key],
      onChange: (event: React.ChangeEvent<HTMLInputElement>) => {
        const value = event.target.value
        setDraft((previous) => ({ ...previous, [key]: value }))
      },
    }
  }
  const host = draft.host.trim()
  const user = draft.user.trim()
  const sshPort = Number(draft.sshPort)
  const keyPath = draft.keyPath.trim()
  const targetReady =
    !!host && !!user && Number.isInteger(sshPort) && sshPort > 0 && sshPort <= uiConfig.provision.maxPort
  async function setupKey() {
    if (
      !targetReady ||
      !(await confirm({
        title: "配置主 VPS 免密登录？",
        message: `将在本机启动 SSH 密钥向导，为 ${user}@${host} 的 ${sshPort} 端口配置登录。完成后请保存回填的私钥路径。`,
        confirmLabel: "启动向导",
      }))
    )
      return
    await run("key", async () => {
      const result = await api.launchSshKeyWizard({
        target: { nodeId: constants.mainVpsNodeId, host, sshPort, user, keyPath },
      })
      if (!result.ok) throw new Error("SSH 密钥向导未完成")
      setDraft((previous) => ({ ...previous, keyPath: result.keyPath || previous.keyPath }))
      toast("免密向导已完成，请保存私钥路径")
    })
  }
  async function save() {
    if (config.host && !host) {
      toast("请在资产管理中解绑主机，以便检查关联的导出方案", "warn")
      return
    }
    if (host && (!targetReady || !draft.name.trim())) {
      toast("请填写主机名称、SSH 用户与有效端口", "warn")
      return
    }
    if (
      config.host &&
      host !== config.host &&
      !(await confirm({
        title: "更改主 VPS 地址？",
        message: "当前主机的账单、密钥和导出关联将沿用到新地址。如需切换机器，请在资产管理中设为主 VPS。",
        confirmLabel: "更新地址",
      }))
    )
      return
    await run(
      "save",
      async () => {
        const saved = await saveConfig((current) => ({
          ...current,
          ...draft,
          name: draft.name.trim(),
          host,
          user,
          sshPort,
          keyPath,
          monthlyQuotaGB: Number(draft.monthlyQuotaGB),
          mihomoApiUrl: draft.mihomoApiUrl.trim(),
          dialerProxy: draft.dialerProxy.trim(),
        }))
        setDraft(formFields(saved))
      },
      "配置已保存",
    )
  }
  return (
    <div className="stack">
      <div className="settings-grid">
        <GlassCard className="stack settings-appearance">
          <div className="section-heading">
            <h2>
              <Palette size={19} />
              界面与托盘
            </h2>
          </div>
          <Appearance />
          <label className="row between compact-choice">
            关闭时最小化到托盘
            <input
              type="checkbox"
              checked={config.minimizeToTray}
              disabled={!!busy}
              onChange={(event) => {
                const minimizeToTray = event.target.checked
                void run("tray", () => saveConfig((current) => ({ ...current, minimizeToTray })))
              }}
            />
          </label>
          <div className="settings-poll stack">
            <h3>自动轮询</h3>
            <GlassSegmented
              aria-label="自动轮询"
              options={intervals}
              value={config.pollIntervalSec}
              onChange={(pollIntervalSec) => updatePreferences({ pollIntervalSec })}
            />
          </div>
          <DemoSwitch />
          {meta.demoLocked && <p className="muted">本次以离线演示模式启动，修改仅保存在内存中。</p>}
        </GlassCard>
        <form
          className="stack"
          autoComplete="off"
          onSubmit={(event) => {
            event.preventDefault()
            void save()
          }}
        >
          <GlassCard className="stack">
            <div className="section-heading">
              <h2>
                <Server size={19} />主 VPS
              </h2>
              <GlassButton
                loading={busy === "key"}
                disabled={!targetReady || !!busy}
                onClick={() => void setupKey()}
              >
                <KeyRound size={15} />
                一键配置主 VPS 免密
              </GlassButton>
            </div>
            <fieldset className="form-grid" disabled={!!busy}>
              <label>
                主 VPS 名称
                <input {...field("name")} required={!!host} />
              </label>
              <label>
                IP / 域名
                <input {...field("host")} spellCheck={false} />
              </label>
              <label>
                SSH 端口
                <input type="number" required min={1} max={uiConfig.provision.maxPort} {...field("sshPort")} />
              </label>
              <label>
                SSH 用户
                <input required={!!host} {...field("user")} />
              </label>
              <label>
                私钥路径
                <input {...field("keyPath")} spellCheck={false} />
              </label>
              <label>
                月流量配额（GB）
                <input type="number" required min={0} {...field("monthlyQuotaGB")} />
              </label>
            </fieldset>
          </GlassCard>
          <GlassCard className="stack">
            <div className="section-heading">
              <h2>
                <Network size={19} />
                本机 Mihomo API
              </h2>
            </div>
            <fieldset className="form-grid" disabled={!!busy}>
              <label className="full-span">
                API 地址
                <input type="url" {...field("mihomoApiUrl")} spellCheck={false} />
              </label>
              <label>
                API Secret
                <input type="password" autoComplete="new-password" {...field("mihomoSecret")} />
              </label>
              <label>
                默认前置组名
                <input {...field("dialerProxy")} />
              </label>
            </fieldset>
            <div className="toolbar settings-save">
              <GlassButton type="submit" variant="primary" loading={busy === "save"} disabled={!!busy}>
                <Save size={16} />
                保存全部配置
              </GlassButton>
            </div>
          </GlassCard>
        </form>
      </div>
      <p className="row settings-directory muted">
        <Folder size={16} />
        本机数据目录 <code>{meta.dataDir}</code>
      </p>
    </div>
  )
}
