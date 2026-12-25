import { useContext, useEffect, useMemo, useState } from "react"
import {
  Braces,
  CheckCheck,
  Copy,
  Download,
  FileCode2,
  FolderOpen,
  Layers3,
  RefreshCw,
  Save,
  ShieldCheck,
  SlidersHorizontal,
} from "lucide-react"
import { GlassButton, GlassCard, GlassDrawer, GlassEmptyState, GlassNoticeBanner, GlassPill } from "../components/glass"
import { useAction, useApp } from "../context/AppContext"
import { ViewCacheContext } from "../context/resources"
import { uiConfig } from "../config/uiConfig"
import type { ExportOptions, ManagedNode, ScenarioTemplate } from "../types/ipc"
import { api } from "../services/api"
import { usesReality } from "../utils/format"
import { inboundPublicKey } from "../utils/share"
import {
  createDraft,
  initialChoice,
  memberId,
  ready,
  usePreview,
  useProtocols,
  type Endpoint,
  type Picked,
  type Selection,
} from "./exportDraft"
import {
  alignMember, changeExportFilename, dualStackLayout, dualStackSuffix, isDualStackTun,
  moveSelection, optionsFromPreset, presetFromDraft, selectionFromPreset, validExportFilename,
} from "./exportWorkflow"
import "./exporter.css"

const text = uiConfig.exporter.text

function suffix(format: ExportOptions["format"]) {
  return format === "bettbox_js" ? ".js" : ".yaml"
}

function EndpointPicker({
  entry,
  choice,
  change,
  move,
  directOnly,
}: {
  entry: Endpoint
  choice?: Picked
  change: (value?: Picked) => void
  move: (direction: number) => void
  directOnly: boolean
}) {
  const { node, inbound, label } = entry
  const keyRequired = usesReality(inbound) && !inboundPublicKey(node, inbound)
  return (
    <div className="export-entry subcard" data-selected={!!choice}>
      <strong>{label}</strong>
      <div className="toolbar">
        {(["landing", "front"] as const).map((role) => (
          <label key={role} className="check-row">
            <input
              type="checkbox"
              disabled={directOnly && role === "front" && choice?.role !== "front"}
              checked={choice?.role === role}
              aria-label={(role === "landing" ? "落地 " : "直连前置 ") + label}
              onChange={(event) =>
                change(event.target.checked ? { ...(choice ?? initialChoice(entry)), role } : undefined)
              }
            />
            {role === "landing" ? "落地" : "直连前置"}
          </label>
        ))}
        {choice && !!inbound.usersDetail.length && (
          <select
            aria-label={label + " 的成员"}
            value={choice.member}
            onChange={(event) => change({ ...choice, member: event.target.value })}
          >
            {!inbound.usersDetail.some((user) => memberId(user) === choice.member) && (
              <option value={choice.member}>重新选择成员</option>
            )}
            {inbound.usersDetail.map((user, index) => (
              <option key={index} disabled={user.enabled === false} value={memberId(user)}>
                {memberId(user) || "默认成员"}
                {user.enabled === false ? " · 已停用" : ""}
              </option>
            ))}
          </select>
        )}
      </div>
      {choice && <div className="toolbar">
        {choice.role === "landing" && (
          <select
            aria-label={label + text.access}
            value={choice.access ?? "inherit"}
            onChange={event => change({
              ...choice,
              access: event.target.value === "inherit" ? undefined : event.target.value as "direct" | "chained",
            })}
          >
            <option value="inherit">{text.inheritAccess}</option>
            <option value="direct">{text.direct}</option>
            <option value="chained" disabled={directOnly}>{text.chained}</option>
          </select>
        )}
        <GlassButton aria-label={label + " " + text.up} onClick={() => move(-1)}>{text.up}</GlassButton>
        <GlassButton aria-label={label + " " + text.down} onClick={() => move(1)}>{text.down}</GlassButton>
        {choice.member && !inbound.usersDetail.some(user => memberId(user) === choice.member && user.enabled !== false) && <span className="warning">{text.missingMember}{choice.member}</span>}
      </div>}
      {choice && keyRequired && (
        <label className="form-field">
          当前入站的 Reality 公钥
          <input
            autoComplete="off"
            spellCheck={false}
            value={choice.publicKey ?? ""}
            onChange={(event) => change({ ...choice, publicKey: event.target.value })}
          />
        </label>
      )}
    </div>
  )
}

export default function ExporterView() {
  const { nodes } = useApp()
  const sources = useMemo(
    () => Array.from(new Map(nodes.filter((node) => node.host).map((node) => [node.id, node])).values()),
    [nodes],
  )
  return (
    <ExportWorkspace
      key={JSON.stringify(
        sources.map((item) => [item.id, item.host, item.sshPort, item.sshUser, item.sshKeyPath]),
      )}
      sources={sources}
    />
  )
}

function ExportWorkspace({ sources }: { sources: ManagedNode[] }) {
  const { node, constants, config, exportTarget, clearExportTarget, navigate, toast, meta, reloadConfig } = useApp()
  const { busy, run } = useAction()
  const { results, syncing, refreshing, sync } = useProtocols(sources)
  const viewCache = useContext(ViewCacheContext)
  const remembered = viewCache?.get<{ options: ExportOptions; filename: string; selected?: Selection }>("export-draft").data
  const [options, setOptions] = useState(remembered?.options ?? constants.defaultExportOptions)
  const [filename, setFilename] = useState(remembered?.filename ?? uiConfig.exporter.baseName + suffix(options.format))
  const [selected, setSelected] = useState<Selection | undefined>(remembered?.selected)
  useEffect(() => { viewCache?.set("export-draft", { options, filename, selected }) }, [viewCache, options, filename, selected])
  const [presetId, setPresetId] = useState("")
  const [presetName, setPresetName] = useState("")
  const [batchOpen, setBatchOpen] = useState(false)
  const [batchMembers, setBatchMembers] = useState<string[]>([])
  const [batchTemplate, setBatchTemplate] = useState(uiConfig.exporter.batchFilename)
  const [batchResults, setBatchResults] = useState<{ filename: string; path?: string; error?: string }[]>([])
  const [initialNode] = useState(node?.id)
  const entries = useMemo(() => sources.flatMap((item) => results.get(item.id)?.entries ?? []), [results, sources])
  useEffect(() => {
    if (!exportTarget) return
    const matched = entries.find((entry) => entry.node.id === exportTarget.nodeId && entry.inbound.tag === exportTarget.tag)
    if (!matched) return
    setSelected({ [matched.id]: { ...initialChoice(matched), publicKey: exportTarget.publicKey } })
    clearExportTarget()
  }, [exportTarget, entries, clearExportTarget])
  const failures = Array.from(results.values()).flatMap((item) => (item.error ? [item.error] : []))
  const choices = useMemo<Selection>(() => {
    if (selected) return selected
    const first = exportTarget
      ? entries.find((entry) => entry.node.id === exportTarget.nodeId && entry.inbound.tag === exportTarget.tag)
      : (entries.find((entry) => entry.node.id === initialNode && ready(entry)) ?? entries.find(ready))
    return first ? { [first.id]: { ...initialChoice(first), publicKey: exportTarget?.publicKey } } : {}
  }, [selected, entries, initialNode, exportTarget])
  const stale = syncing ? [] : Object.keys(choices).filter((id) => !entries.some((entry) => entry.id === id))
  const draft = useMemo(
    () =>
      syncing
        ? {}
        : createDraft(
            entries,
            choices,
            options,
            sources.map((item) => item.host),
          ),
    [syncing, entries, choices, options, sources],
  )
  const { preview, previousPreview, error, retry } = usePreview(draft)
  const { format } = options
  const standalone = format === "standalone_yaml"
  const experiment = isDualStackTun(options)
  const displayedPreview = preview ?? (experiment ? undefined : previousPreview)
  const hybrid = format === "all_platform_yaml"
  const subscriptions = config.providerAccounts.filter((item) => item.subscriptionUrl)
  const validFilename = validExportFilename(filename, suffix(format))
  const warnings = preview ? [...preview.validation.warnings, ...(preview.lint?.warnings ?? [])] : []
  const members = [...new Set(entries.flatMap(entry => entry.inbound.usersDetail.filter(user => user.enabled !== false).map(memberId)).filter(Boolean))]
  const gateways = Array.from(results.values()).flatMap(item => item.gateway ? [item.gateway] : [])
  async function savePreset(remove = false) {
    if (!remove && !presetName.trim()) return
    const id = presetId || crypto.randomUUID()
    const presets = config.exportPresets.filter(item => item.id !== id)
    if (!remove) presets.push({ ...config.exportPresets.find(item => item.id === id), ...presetFromDraft(id, presetName.trim(), filename, options, choices) })
    await api.saveExportPresets({ presets })
    await reloadConfig()
    setPresetId(remove ? "" : id)
    if (remove) setPresetName("")
    toast(remove ? text.planDeleted : text.planSaved)
  }
  async function exportBatch() {
    const invalid: typeof batchResults = []
    const items = batchMembers.flatMap(member => {
      const current = createDraft(entries, alignMember(choices, member), options, sources.map(item => item.host))
      const stem = batchTemplate.replaceAll("{member}", member).replaceAll("{device}", options.devicePreset)
      const name = stem + (experiment ? dualStackSuffix : "") + suffix(format)
      if (!current.request || !validExportFilename(name, suffix(format))) {
        invalid.push({ filename: name, error: current.problem || text.invalidTemplate })
        return []
      }
      return [{ filename: name, ...current.request }]
    })
    if (new Set(items.map(item => item.filename.toLowerCase())).size !== items.length) throw new Error(text.duplicateNames)
    setBatchResults([...invalid, ...await api.saveExportBatch({ items })])
  }

  function update(patch: Partial<ExportOptions>) {
    const next = { ...options, ...patch }
    if (isDualStackTun(next) !== experiment) {
      setPresetId("")
      setPresetName("")
      if (isDualStackTun(next)) next.landingAccessMode = "direct"
    }
    if (next.format !== format || isDualStackTun(next) !== experiment)
      setFilename(previous => changeExportFilename(previous, options, next, uiConfig.exporter.baseName))
    setOptions(next)
  }
  function template({
    format,
    standaloneLayout,
    landingAccessMode,
    defaultOutboundMode,
    allowGroupAirportSelect,
  }: ScenarioTemplate) {
    update({ format, standaloneLayout, landingAccessMode, defaultOutboundMode, allowGroupAirportSelect })
  }
  function toggle(
    key:
      | "includeCnFallbackDirect"
      | "includeOpsChannel"
      | "includeAllManagedIps"
      | "excludeHighMult"
      | "preferApac"
      | "allowGroupAirportSelect"
      | "routeMediaToBackup",
    label: string,
  ) {
    return (
      <label className="check-row">
        <input
          type="checkbox"
          checked={!!options[key]}
          onChange={(event) => update({ [key]: event.target.checked })}
        />
        {label}
      </label>
    )
  }
  function changeEntry(id: string, choice?: Picked) {
    const next = { ...choices }
    if (choice) next[id] = choice
    else delete next[id]
    setSelected(next)
  }
  function output(action: "copy" | "save" | "saveAs") {
    const request = draft.request
    if (!preview || !request || (action !== "copy" && !validFilename)) return
    void run(action, async () => {
      const content = experiment
        ? await api.domainRenderExportItem({
            item: { ...request, filename: action === "copy" ? uiConfig.exporter.baseName + dualStackSuffix + ".yaml" : filename },
          })
        : preview.content
      if (action === "copy") {
        await navigator.clipboard.writeText(content)
        toast("成品已复制")
        return
      }
      const path =
        action === "save"
          ? await api.saveExportFile({ filename, content })
          : await api.saveExportAs({ filename, content })
      if (path) toast(meta.demoMode ? "演示成品已保存到内存" : "已保存至 " + path)
    })
  }
  return (
    <div className="fill-view exporter">
      <div className="toolbar export-presets">
        <label>{text.savedPlans}<select value={presetId} onChange={event => {
          const preset = config.exportPresets.find(item => item.id === event.target.value)
          setPresetId(event.target.value)
          if (preset) { setPresetName(preset.name); setFilename(preset.filename); setOptions(optionsFromPreset(preset, constants.defaultExportOptions)); setSelected(selectionFromPreset(preset, entries)) }
        }}><option value="">{text.newPlan}</option>{config.exportPresets.map(preset => <option key={preset.id} value={preset.id}>{preset.name}</option>)}</select></label>
        <label>{text.planName}<input value={presetName} onChange={event => setPresetName(event.target.value)} /></label>
        <GlassButton disabled={!presetName.trim() || !!busy} onClick={() => void run("preset", () => savePreset())}>{presetId ? text.updatePlan : text.savePlan}</GlassButton>
        <GlassButton disabled={!presetId || !!busy} onClick={() => void run("preset", () => savePreset(true))}>{text.deletePlan}</GlassButton>
      </div>
      <div className="toolbar export-templates">
        <GlassButton
          variant="primary"
          loading={refreshing}
          disabled={!sources.length}
          onClick={() => {
            setSelected(choices)
            void sync()
          }}
        >
          <RefreshCw size={15} />
          同步全部节点协议
        </GlassButton>
        {constants.exportTemplates.map((item) => (
          <GlassButton
            key={item.id}
            variant="pill"
            aria-pressed={
              item.format === format &&
              item.standaloneLayout === options.standaloneLayout &&
              item.landingAccessMode === options.landingAccessMode &&
              item.defaultOutboundMode === options.defaultOutboundMode &&
              item.allowGroupAirportSelect === options.allowGroupAirportSelect
            }
            onClick={() => template(item)}
          >
            {item.label}
          </GlassButton>
        ))}
      </div>
      {!syncing && failures.length > 0 && (
        <GlassNoticeBanner message={"部分节点未就绪 · " + failures.join("；")} onRetry={() => void sync()} />
      )}
      <div className="export-columns">
        <GlassCard className="stack export-options">
          <div className="section-heading">
            <h2>
              <SlidersHorizontal size={18} />
              导出方案
            </h2>
            <GlassPill tone="accent">{entries.length} 个入站</GlassPill>
          </div>
          <div className="form-grid">
            <label className="full-span">
              配置形态
              <select
                value={format}
                onChange={(event) => update({ format: event.target.value as ExportOptions["format"] })}
              >
                <option value="standalone_yaml">纯自建 · .yaml</option>
                <option value="all_platform_yaml">全平台含订阅 · .yaml</option>
                <option value="bettbox_js">Bettbox 覆写 · .js</option>
              </select>
            </label>
            <label>{text.device}<select value={options.devicePreset} onChange={event => update({ devicePreset: event.target.value })}>{uiConfig.exporter.devicePresets.map(preset => <option key={preset.id} value={preset.id}>{preset.label}</option>)}</select></label>
            {standalone ? (
              <label>
                布局
                <select
                  value={options.standaloneLayout}
                  onChange={(event) => update({ standaloneLayout: event.target.value })}
                >
                  <option value="minimal">极简</option>
                  <option value="standard">标准</option>
                  <option value="dual_landing">双落地分流</option>
                  <option value={dualStackLayout}>双栈入口 + TUN 极限防漏（实验）</option>
                </select>
              </label>
            ) : null}
              <label>
                落地接入
                <select
                  value={options.landingAccessMode}
                  disabled={experiment}
                  onChange={(event) => update({ landingAccessMode: event.target.value })}
                >
                  <option value="direct">{text.direct}</option>
                  <option value="chained">{text.chained}</option>
                  <option value="direct_with_chain_backup">直连 + 链式备用</option>
                </select>
              </label>
            <label>
              规则集镜像
              <select
                value={options.mrsMirrorId}
                onChange={(event) => update({ mrsMirrorId: event.target.value })}
              >
                {constants.mrsMirrors.map(([id, name, url]) => (
                  <option key={id} value={id} title={url}>
                    {name}
                  </option>
                ))}
              </select>
            </label>
            {!standalone && (
              <label className="full-span">
                默认出口
                <select
                  value={options.defaultOutboundMode}
                  onChange={(event) => update({ defaultOutboundMode: event.target.value })}
                >
                  <option value="landing">自建落地</option>
                  <option value="airport">前置 / 机场</option>
                </select>
              </label>
            )}
            {hybrid && (
              <>
                {!!subscriptions.length && (
                  <label className="full-span">
                    从服务商账号填入
                    <select
                      value={subscriptions.find((item) => item.subscriptionUrl === options.frontSubUrl)?.id ?? ""}
                      onChange={(event) =>
                        update({
                          frontSubUrl:
                            subscriptions.find((item) => item.id === event.target.value)?.subscriptionUrl ?? "",
                        })
                      }
                    >
                      <option value="">自行填写</option>
                      {subscriptions.map((item) => (
                        <option key={item.id} value={item.id}>
                          {item.name} · {item.accountLabel || item.planName}
                        </option>
                      ))}
                    </select>
                  </label>
                )}
                <label className="full-span">
                  前置订阅地址
                  <input
                    type="password"
                    autoComplete="off"
                    placeholder="https://"
                    value={options.frontSubUrl}
                    onChange={(event) => update({ frontSubUrl: event.target.value })}
                  />
                </label>
              </>
            )}
          </div>
          <div className="toolbar export-switches">
            {toggle("includeCnFallbackDirect", "国内兜底直连")}
            {experiment && toggle("routeMediaToBackup", text.dualStackMediaBackup)}
            {!experiment && format !== "bettbox_js" && toggle("includeOpsChannel", "运维通道")}
            {!experiment && (options.includeOpsChannel || format === "bettbox_js") &&
              toggle("includeAllManagedIps", "包含全部托管 IP")}
            {hybrid && (
              <>
                {toggle("preferApac", "优先亚太")}
                {toggle("allowGroupAirportSelect", "组内可选机场")}
                {toggle("excludeHighMult", "排除高倍率")}
              </>
            )}
          </div>
          {experiment && <GlassNoticeBanner message={text.dualStackGuide} />}
          <div className="section-heading">
            <h3>
              <Layers3 size={17} />
              落地与直连前置
            </h3>
            <span className="muted">已选 {Object.keys(choices).length}</span>
          </div>
          {!sources.length && (
            <GlassEmptyState title="请先配置托管机器">
              <GlassButton onClick={() => navigate("assets")}>管理机器</GlassButton>
            </GlassEmptyState>
          )}
          {!!stale.length && (
            <GlassButton
              onClick={() =>
                setSelected(Object.fromEntries(Object.entries(choices).filter(([id]) => !stale.includes(id))))
              }
            >
              移除失效项
            </GlassButton>
          )}
          <label>{text.alignMember}<select value="" onChange={event => { if (event.target.value) setSelected(alignMember(choices, event.target.value)) }}><option value="">{text.chooseMember}</option>{members.map(member => <option key={member}>{member}</option>)}</select></label>
          {!!gateways.length && <details><summary>{text.gateways} · {gateways.length}</summary>{gateways.join(" · ")}</details>}
          <div className="export-list">
            {[...Object.keys(choices).flatMap(id => entries.find(entry => entry.id === id) ?? []), ...entries.filter(entry => !choices[entry.id])].map((entry) => (
              <EndpointPicker
                key={entry.id}
                entry={entry}
                directOnly={experiment}
                choice={choices[entry.id]}
                change={(value) => changeEntry(entry.id, value)}
                move={direction => setSelected(moveSelection(choices, entry.id, direction))}
              />
            ))}
          </div>
          <details className="export-advanced">
            <summary>测速与分流细节</summary>
            <div className="stack">
              <label className="form-field">
                测速地址
                <input
                  type="url"
                  placeholder={constants.mihomoDelayUrl}
                  value={options.testUrl}
                  onChange={(event) => update({ testUrl: event.target.value })}
                />
              </label>
              {hybrid && (
                <label className="form-field">
                  排除节点正则（RE2）
                  <input
                    value={options.customExclude}
                    onChange={(event) => update({ customExclude: event.target.value })}
                  />
                </label>
              )}
              {(
                [
                  ["customExitDomains", "落地"],
                  ["customDirectDomains", "直连"],
                  ["customRejectDomains", "拒绝"],
                ] as const
              ).map(([key, label]) => (
                <label className="form-field" key={key}>
                  {label}域名（每行一个）
                  <textarea
                    rows={2}
                    spellCheck={false}
                    value={options[key]}
                    onChange={(event) => update({ [key]: event.target.value })}
                  />
                </label>
              ))}
            </div>
          </details>
        </GlassCard>
        <GlassCard className="stack export-preview">
          <div className="section-heading">
            <h2>
              <FileCode2 size={18} />
              离线成品
            </h2>
            <GlassPill tone={preview ? "good" : error ? "warn" : "accent"} pulse={!!preview}>
              <ShieldCheck size={14} />
              {preview
                ? "护栏通过 · " + (preview.sizeBytes / 1024).toFixed(1) + " KB"
                : error
                  ? "护栏拦截"
                  : syncing
                    ? "同步协议中"
                    : "正在生成"}
            </GlassPill>
          </div>
          <label className="form-field">
            文件名
            <input value={filename} spellCheck={false} onChange={(event) => setFilename(event.target.value)} />
          </label>
          {!validFilename && (
            <GlassNoticeBanner
              tone="warn"
              message={text.invalidFilename + suffix(format) + " 结尾"}
            />
          )}
          <div className="toolbar export-actions">
            <GlassButton disabled={!Object.keys(choices).length} onClick={() => { setBatchOpen(true); setBatchResults([]) }}>{text.batch}</GlassButton>
            <GlassButton
              variant="primary"
              disabled={!preview || !!busy}
              loading={busy === "copy"}
              onClick={() => output("copy")}
            >
              <Copy size={15} />
              复制成品
            </GlassButton>
            <GlassButton
              disabled={!preview || !validFilename || !!busy}
              loading={busy === "save"}
              onClick={() => output("save")}
            >
              <Save size={15} />
              保存到 exports/
            </GlassButton>
            <GlassButton
              disabled={!preview || !validFilename || !!busy}
              loading={busy === "saveAs"}
              onClick={() => output("saveAs")}
            >
              <Download size={15} />
              另存为…
            </GlassButton>
            <GlassButton
              variant="ghost"
              disabled={!!busy}
              loading={busy === "open"}
              onClick={() =>
                void run("open", () => api.openExportsDir(), meta.demoMode ? "演示导出保存在内存中" : undefined)
              }
            >
              <FolderOpen size={15} />
              打开导出目录
            </GlassButton>
          </div>
          {error && <GlassNoticeBanner message={error} onRetry={retry} tone={retry ? "danger" : "warn"} />}
          {warnings.map((warning) => (
            <GlassNoticeBanner key={warning} message={warning} tone="warn" />
          ))}
          {displayedPreview ? (
            <textarea
              className="export-code"
              aria-label="成品预览"
              spellCheck={false}
              readOnly
              wrap="off"
              value={displayedPreview.content}
            />
          ) : (
            <div className="export-code export-idle">
              <GlassEmptyState
                icon={error ? Braces : CheckCheck}
                title={syncing ? "读取节点协议" : error ? "等待配置就绪" : "正在校验成品"}
              />
            </div>
          )}
        </GlassCard>
      </div>
      <GlassDrawer mode="sheet" open={batchOpen} title={text.batch} onClose={() => setBatchOpen(false)}>
        <div className="stack">
          <label>{text.filenameTemplate}<input value={batchTemplate} onChange={event => setBatchTemplate(event.target.value)} /><span className="muted">{text.templateHelp}</span></label>
          <label>{text.device}<select value={options.devicePreset} onChange={event => update({ devicePreset: event.target.value })}>{uiConfig.exporter.devicePresets.map(preset => <option key={preset.id} value={preset.id}>{preset.label}</option>)}</select></label>
          {members.map(member => <label className="check-row" key={member}><input type="checkbox" checked={batchMembers.includes(member)} onChange={event => setBatchMembers(previous => event.target.checked ? [...previous, member] : previous.filter(item => item !== member))} />{member}</label>)}
          <GlassButton disabled={!batchMembers.length || !!busy} loading={busy === "batch"} onClick={() => void run("batch", exportBatch)}>{text.generateSave}</GlassButton>
          {batchResults.map((result, index) => <GlassNoticeBanner key={`${result.filename}-${index}`} tone={result.error ? "danger" : "good"} message={result.filename + " · " + (result.error || text.saved)} />)}
        </div>
      </GlassDrawer>
    </div>
  )
}
