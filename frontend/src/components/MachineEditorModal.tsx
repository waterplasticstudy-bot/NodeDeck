import { useState } from "react"
import { ScanLine, Save, WandSparkles } from "lucide-react"
import { useAction, useApp } from "../context/AppContext"
import { uiConfig } from "../config/uiConfig"
import { api } from "../services/api"
import type { ManagedNode, NatNodeConfig } from "../types/ipc"
import { GlassButton, GlassModal } from "./glass"

export default function MachineEditorModal({ node, onClose }: { node?: ManagedNode; onClose: () => void }) {
  const { config, constants, saveConfig, toast } = useApp()
  const { busy, run } = useAction()
  const original = node && !node.isPrimary ? config.natNodes.find((item) => item.id === node.id) : undefined
  const defaults = constants.defaultConfig
  const [draft, setDraft] = useState<NatNodeConfig>(() =>
    original
      ? { ...original }
      : {
          ...(node?.isPrimary ? config.primaryNodeMetadata : {}),
          id: node?.id || crypto.randomUUID(),
          name: node?.name || "",
          nodeRole: node?.nodeRole || "vps",
          providerName: node?.providerName || "",
          groupName: node?.groupName || "",
          region: node?.region || "",
          plan: node?.plan || "",
          providerProfileId: node?.providerProfileId || "",
          billingIncludedInAccount: node?.billingIncludedInAccount || false,
          topologyRole: node?.topologyRole || "",
          portalUrl: node?.portalUrl || "",
          publicIp: node?.host || "",
          servicePort: node?.servicePort ?? defaults.servicePort,
          monthlyQuotaGB: node?.monthlyQuotaGb ?? defaults.monthlyQuotaGB,
          trafficBillingMode: node?.trafficBillingMode || "",
          portBandwidthMbps: node?.portBandwidthMbps || 0,
          billingCycle: node?.billingCycle || "monthly",
          priceCny: node?.priceCny || 0,
          expiresAt: node?.expiresAt || "",
          autoRenew: node?.autoRenew || false,
          shareLink: "",
          sshPort: node?.sshPort ?? defaults.sshPort,
          sshUser: node?.sshUser || defaults.user,
          sshKeyPath: node?.sshKeyPath || "",
          singboxConfigPath: node?.engineProfile.configPath || defaults.engineProfile.configPath,
          realityPublicKey: node?.realityPublicKey || "",
          engineProfile: node?.engineProfile || { ...defaults.engineProfile },
          exitAdapter: node?.exitAdapter || {
            adapterType: "none",
            apiBaseUrl: "",
            statusCmd: "",
            switchCmd: "",
            latencyCmd: "",
          },
          notes: node?.notes || "",
          assetDetails: node?.assetDetails || (node?.isPrimary ? config.assetDetails : undefined),
        },
  )
  const [quickText, setQuickText] = useState("")
  const field = <K extends keyof NatNodeConfig>(key: K, value: NatNodeConfig[K]) =>
    setDraft((prev) => ({ ...prev, [key]: value }))
  async function parse() {
    await run("parse", async () => {
      const result = await api.domainParseQuickImport({ text: quickText })
      if (!result.matched) throw new Error("未识别主机或分享链接")
      setDraft((prev) => ({
        ...prev,
        publicIp: result.publicIp || prev.publicIp,
        name: result.name || prev.name,
        sshPort: result.sshPort ?? prev.sshPort,
        sshUser: result.sshUser || prev.sshUser,
        servicePort: result.servicePort ?? prev.servicePort,
        shareLink: result.shareLink || prev.shareLink,
        realityPublicKey: result.realityPublicKey || prev.realityPublicKey,
      }))
      toast(result.summary || "已填入识别字段")
    })
  }
  async function probe() {
    await run("probe", async () => {
      const result = await api.probeSshQuickFill({
        target: {
          nodeId: draft.id,
          host: draft.publicIp,
          sshPort: draft.sshPort,
          user: draft.sshUser,
          keyPath: draft.sshKeyPath || config.keyPath,
        },
      })
      setDraft((prev) => ({
        ...prev,
        sshPort: result.sshPort ?? prev.sshPort,
        servicePort: result.servicePort ?? prev.servicePort,
        realityPublicKey: result.realityPublicKey || prev.realityPublicKey,
        singboxConfigPath: result.singboxConfigPath || prev.singboxConfigPath,
        engineProfile: {
          ...prev.engineProfile,
          configPath: result.singboxConfigPath || prev.engineProfile.configPath,
        },
      }))
      toast(`只读探测完成${result.os ? " · " + result.os : ""}`)
    })
  }
  async function save() {
    await run("save", async () => {
      const next = {
        ...draft,
        name: draft.name.trim(),
        publicIp: draft.publicIp.trim(),
        engineProfile: { ...draft.engineProfile, configPath: draft.singboxConfigPath },
      }
      if (!next.name || !next.publicIp || !next.sshUser.trim())
        throw new Error("请填写机器名称、主机地址和 SSH 用户")
      await saveConfig((current) =>
        node?.isPrimary
          ? {
              ...current,
              name: next.name,
              providerName: next.providerName,
              groupName: next.groupName,
              region: next.region,
              plan: next.plan,
              providerProfileId: next.providerProfileId,
              billingIncludedInAccount: next.billingIncludedInAccount,
              topologyRole: next.topologyRole,
              portalUrl: next.portalUrl,
              host: next.publicIp,
              servicePort: next.servicePort,
              monthlyQuotaGB: next.monthlyQuotaGB,
              trafficBillingMode: next.trafficBillingMode,
              portBandwidthMbps: next.portBandwidthMbps,
              billingCycle: next.billingCycle,
              priceCny: next.priceCny,
              expiresAt: next.expiresAt,
              autoRenew: next.autoRenew,
              sshPort: next.sshPort,
              user: next.sshUser,
              keyPath: next.sshKeyPath,
              realityPublicKey: next.realityPublicKey,
              engineProfile: next.engineProfile,
              notes: next.notes,
              assetDetails: next.assetDetails,
              primaryNodeMetadata: current.primaryNodeMetadata
                ? { ...current.primaryNodeMetadata, ...next }
                : current.primaryNodeMetadata,
            }
          : {
              ...current,
              natNodes: original
                ? current.natNodes.map((item) => (item.id === next.id ? { ...item, ...next } : item))
                : [...current.natNodes, next],
            },
      )
      toast("机器配置已保存")
      onClose()
    })
  }
  return (
    <GlassModal
      title={node ? "编辑机器" : "新增机器"}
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
            form="machine-editor"
            type="submit"
            variant="primary"
            disabled={!!busy}
            loading={busy === "save"}
          >
            <Save size={15} />
            保存机器
          </GlassButton>
        </>
      }
    >
      <form
        id="machine-editor"
        className="form-grid"
        onSubmit={(event) => {
          event.preventDefault()
          void save()
        }}
      >
        <div className="full-span stack">
          <label>
            智能粘贴
            <textarea
              rows={2}
              value={quickText}
              onChange={(e) => setQuickText(e.target.value)}
              placeholder="主机信息、SSH 命令或分享链接"
            />
          </label>
          <GlassButton
            disabled={!quickText.trim() || !!busy}
            onClick={() => void parse()}
            loading={busy === "parse"}
          >
            <WandSparkles size={15} />
            解析填入
          </GlassButton>
        </div>
        <label>
          机器名称
          <input required value={draft.name} onChange={(e) => field("name", e.target.value)} />
        </label>
        <label>
          角色
          <select
            disabled={node?.isPrimary}
            value={draft.nodeRole}
            onChange={(e) => {
              const nodeRole = e.target.value
              setDraft((current) => ({
                ...current,
                nodeRole,
                exitAdapter: {
                  ...current.exitAdapter,
                  adapterType:
                    current.exitAdapter.adapterType === "custom_api"
                      ? "custom_api"
                      : nodeRole === "nat"
                        ? "auto_host_api"
                        : "none",
                },
              }))
            }}
          >
            <option value="vps">独立 VPS</option>
            <option value="nat">家宽 NAT</option>
          </select>
        </label>
        <label>
          主机 IP / 域名
          <input required value={draft.publicIp} onChange={(e) => field("publicIp", e.target.value)} />
        </label>
        <label>
          SSH 端口
          <input
            type="number"
            required
            min="1"
            max={uiConfig.provision.maxPort}
            value={draft.sshPort}
            onChange={(e) => field("sshPort", Number(e.target.value))}
          />
        </label>
        <label>
          SSH 用户
          <input required value={draft.sshUser} onChange={(e) => field("sshUser", e.target.value)} />
        </label>
        <label>
          私钥路径
          <input value={draft.sshKeyPath} onChange={(e) => field("sshKeyPath", e.target.value)} />
        </label>
        <div className="full-span">
          <GlassButton
            disabled={!draft.publicIp || !!busy}
            loading={busy === "probe"}
            onClick={() => void probe()}
          >
            <ScanLine size={15} />
            SSH 只读快填探测
          </GlassButton>
        </div>
        <label>
          服务商
          <input value={draft.providerName} onChange={(e) => field("providerName", e.target.value)} />
        </label>
        <label>
          关联账号
          <select value={draft.providerProfileId} onChange={(e) => field("providerProfileId", e.target.value)}>
            <option value="">未关联</option>
            {config.providerAccounts.map((item) => (
              <option key={item.id} value={item.profileId}>
                {item.name}
              </option>
            ))}
          </select>
        </label>
        <label>
          地区
          <input value={draft.region} onChange={(e) => field("region", e.target.value)} />
        </label>
        <label>
          已核实 IPv4
          <input
            value={draft.assetDetails?.ipv4 || ""}
            onChange={(e) => field("assetDetails", { ...draft.assetDetails, ipv4: e.target.value.trim() })}
          />
        </label>
        <label>
          CPU 核数
          <input
            type="number"
            min="0"
            value={draft.assetDetails?.cpuCores ?? ""}
            onChange={(e) => field("assetDetails", { ...draft.assetDetails, cpuCores: e.target.value ? Number(e.target.value) : undefined })}
          />
        </label>
        <label>
          内存 / MB
          <input
            type="number"
            min="0"
            value={draft.assetDetails?.memoryMB ?? ""}
            onChange={(e) => field("assetDetails", { ...draft.assetDetails, memoryMB: e.target.value ? Number(e.target.value) : undefined })}
          />
        </label>
        <label>
          磁盘 / GB
          <input
            type="number"
            min="0"
            value={draft.assetDetails?.diskGB ?? ""}
            onChange={(e) => field("assetDetails", { ...draft.assetDetails, diskGB: e.target.value ? Number(e.target.value) : undefined })}
          />
        </label>
        <label>
          操作系统
          <input
            value={draft.assetDetails?.os || ""}
            onChange={(e) => field("assetDetails", { ...draft.assetDetails, os: e.target.value })}
          />
        </label>
        <label>
          分组
          <input value={draft.groupName} onChange={(e) => field("groupName", e.target.value)} />
        </label>
        <label>
          拓扑角色
          <select value={draft.topologyRole} onChange={(e) => field("topologyRole", e.target.value)}>
            <option value="">自动</option>
            <option value="front">前置</option>
            <option value="landing">落地</option>
          </select>
        </label>
        <label>
          服务端口
          <input
            type="number"
            min="0"
            max={uiConfig.provision.maxPort}
            value={draft.servicePort}
            onChange={(e) => field("servicePort", Number(e.target.value))}
          />
        </label>
        <label>
          服务传输协议
          <select
            value={draft.assetDetails?.serviceProtocol || ""}
            onChange={(e) => field("assetDetails", { ...draft.assetDetails, serviceProtocol: e.target.value })}
          >
            <option value="">未指定</option>
            <option value="TCP">TCP</option>
            <option value="UDP">UDP</option>
          </select>
        </label>
        <label>
          服务名称
          <input
            value={draft.assetDetails?.serviceName || ""}
            onChange={(e) => field("assetDetails", { ...draft.assetDetails, serviceName: e.target.value })}
          />
        </label>
        <label className="full-span">
          连接关系
          <input
            value={draft.assetDetails?.connection || ""}
            onChange={(e) => field("assetDetails", { ...draft.assetDetails, connection: e.target.value })}
          />
        </label>
        <label>
          端口带宽 / Mbps
          <input
            type="number"
            min="0"
            value={draft.portBandwidthMbps}
            onChange={(e) => field("portBandwidthMbps", Number(e.target.value))}
          />
        </label>
        <label>
          引擎
          <select
            value={draft.engineProfile.engineHint}
            onChange={(e) => field("engineProfile", { ...draft.engineProfile, engineHint: e.target.value })}
          >
            <option value="">自动识别</option>
            <option value="sing-box">sing-box</option>
            <option value="monitor_only">仅监控</option>
          </select>
        </label>
        <label>
          出口适配器
          <select
            value={draft.exitAdapter.adapterType}
            onChange={(e) => field("exitAdapter", { ...draft.exitAdapter, adapterType: e.target.value })}
          >
            <option value="none">无</option>
            <option value="auto_host_api">自动发现宿主机 API</option>
            <option value="custom_api">自定义 API</option>
          </select>
        </label>
        <label>
          出口 API 地址
          <input
            type="url"
            value={draft.exitAdapter.apiBaseUrl}
            onChange={(e) => field("exitAdapter", { ...draft.exitAdapter, apiBaseUrl: e.target.value })}
          />
        </label>
        <label>
          每月流量 / GB
          <input
            type="number"
            min="0"
            value={draft.monthlyQuotaGB}
            onChange={(e) => {
              const monthlyQuotaGB = Number(e.target.value)
              setDraft((current) => ({
                ...current,
                monthlyQuotaGB,
                assetDetails: current.assetDetails ? { ...current.assetDetails, quotaLabel: undefined } : current.assetDetails,
              }))
            }}
          />
        </label>
        <label>
          计费方向
          <select
            value={draft.trafficBillingMode}
            onChange={(e) => setDraft((current) => ({
              ...current,
              trafficBillingMode: e.target.value,
              assetDetails: current.assetDetails ? { ...current.assetDetails, billingLabel: undefined } : current.assetDetails,
            }))}
          >
            <option value="">自动</option>
            <option value="bidirectional">双向</option>
            <option value="unidirectional">仅出站</option>
            <option value="max_direction">入出取大</option>
          </select>
        </label>
        <label>
          每期价格 / CNY
          <input
            type="number"
            min="0"
            step="0.01"
            value={draft.priceCny}
            onChange={(e) => field("priceCny", Number(e.target.value))}
          />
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
          到期日期
          <input
            type="date"
            value={draft.expiresAt.slice(0, 10)}
            onChange={(e) => field("expiresAt", e.target.value)}
          />
        </label>
        <label>
          套餐
          <input value={draft.plan} onChange={(e) => field("plan", e.target.value)} />
        </label>
        <label className="check-row">
          <input
            type="checkbox"
            checked={draft.billingIncludedInAccount}
            onChange={(e) => field("billingIncludedInAccount", e.target.checked)}
          />
          账单已包含在关联账号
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
          <input type="url" value={draft.portalUrl} onChange={(e) => field("portalUrl", e.target.value)} />
        </label>
        <label className="full-span">
          sing-box 配置路径
          <input value={draft.singboxConfigPath} onChange={(e) => field("singboxConfigPath", e.target.value)} />
        </label>
        <label className="full-span">
          Reality 公钥
          <input value={draft.realityPublicKey} onChange={(e) => field("realityPublicKey", e.target.value)} />
        </label>
        <label className="full-span">
          备注
          <textarea rows={2} value={draft.notes} onChange={(e) => field("notes", e.target.value)} />
        </label>
      </form>
    </GlassModal>
  )
}
