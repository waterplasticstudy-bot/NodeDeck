import { Check, FlaskConical, LockKeyhole, Moon, Sun } from "lucide-react"
import { useApp } from "../context/AppContext"
import { accents, uiConfig } from "../config/uiConfig"
import { GlassSegmented } from "./glass"

export const intervals = uiConfig.timing.pollIntervalOptionsSec.map((value) => ({
  value,
  label: value ? value + "秒" : "手动",
}))

export function Appearance() {
  const { config, updatePreferences } = useApp()
  return (
    <div className="appearance stack">
      <GlassSegmented
        aria-label="外观模式"
        value={config.uiTheme}
        onChange={(uiTheme) => updatePreferences({ uiTheme })}
        options={[
          {
            value: "light",
            label: (
              <>
                <Sun size={15} />
                浅色
              </>
            ),
          },
          {
            value: "dark",
            label: (
              <>
                <Moon size={15} />
                深色
              </>
            ),
          },
        ]}
      />
      <div className="row between swatches">
        {Object.entries(accents).map(([id, name]) => (
          <button
            type="button"
            key={id}
            data-swatch={id}
            title={name}
            aria-label={name}
            aria-pressed={config.uiAccent === id}
            onClick={() => updatePreferences({ uiAccent: id })}
          >
            {config.uiAccent === id && <Check size={13} />}
          </button>
        ))}
      </div>
      <label className="row between compact-choice">
        紧凑布局
        <input
          type="checkbox"
          checked={config.uiCompact}
          onChange={(event) => updatePreferences({ uiCompact: event.target.checked })}
        />
      </label>
    </div>
  )
}

export function DemoSwitch() {
  const { meta, toggleDemo, switching } = useApp()
  return (
    <button
      type="button"
      role="switch"
      aria-checked={meta.demoMode}
      aria-label="演示模式"
      title={meta.demoLocked ? "本次以 --demo 启动，演示模式已锁定" : "演示模式"}
      disabled={meta.demoLocked || switching}
      onClick={() => void toggleDemo()}
      className="demo-switch row"
    >
      <FlaskConical size={17} />
      <span>演示模式</span>
      {meta.demoLocked ? <LockKeyhole size={14} /> : <i className="switch-track" />}
    </button>
  )
}
