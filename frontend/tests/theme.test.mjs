import assert from "node:assert/strict"
import { globSync, readFileSync } from "node:fs"
import { resolve } from "node:path"
import test from "node:test"
import { fileURLToPath } from "node:url"

const src = fileURLToPath(new URL("../src/", import.meta.url))
const tokens = resolve(src, "styles/tokens.css")
const theme = readFileSync(tokens, "utf8").replace(/\/\*[\s\S]*?\*\//g, "")
const sources = globSync("**/*.{css,tsx,ts}", { cwd: src })
  .map((file) => resolve(src, file))
  .filter((file) => file !== tokens)
  .map((file) => [file, readFileSync(file, "utf8").replace(/\/\*[\s\S]*?\*\//g, "")])

test("palette literals stay in the theme, including inline component styles", () => {
  const literal = /#(?:[\da-f]{3,4}|[\da-f]{6}|[\da-f]{8})\b|\b(?:rgba?|hsla?|hwb|oklch|oklab|lch|lab)\(/i
  for (const [file, source] of sources) {
    assert.doesNotMatch(source, literal, file)
    const named = file.endsWith(".css")
      ? /(?<![\w-])(?:white|black)(?![\w-])/i
      : /(?:color|background|fill|stroke)\s*[:=]\s*["'](?:white|black)["']/i
    assert.doesNotMatch(source, named, file)
  }
})

test("elevation uses shared shadow tokens and blur uses configured lengths", () => {
  for (const [file, source] of sources) {
    if (!file.endsWith(".css")) continue
    for (const [, value] of source.matchAll(/\bbox-shadow\s*:\s*([^;}]+)/g)) {
      // 零偏移、零模糊的焦点环和脉冲描边不产生投影。
      if (/^(?:none\s*$|(?:inset\s+)?0\s+0\s+0\s+)/.test(value)) continue
      const token = value.trim().match(/^var\((--[\w-]+)\)$/)?.[1]
      assert.ok(token && theme.includes(token + ":"), file + " → " + value)
    }
    assert.doesNotMatch(source, /\bblur\(\s*[\d.]/, file)
  }
})

// 汇合所有默认 :root 声明，只跟随单个变量别名。复合背景由桌面演示回归验证。
const light = new Map()
for (const [, block] of theme.matchAll(/^:root\s*\{([^}]*)\}/gm)) {
  for (const [, name, value] of block.matchAll(/--([\w-]+):\s*([^;]+);/g)) light.set(name, value.trim())
}
function token(name, seen = new Set()) {
  assert.ok(light.has(name) && !seen.has(name), "missing or circular theme token: " + name)
  const value = light.get(name)
  const alias = value.match(/^var\(--([\w-]+)\)$/)
  return alias ? token(alias[1], seen.add(name)) : value
}

test("daytime cards, switches and segment thumbs stay flat while overlays keep elevation", () => {
  for (const name of ["card-shadow", "inset-shadow", "soft-shadow", "nav-shadow", "thumb-shadow",
    "switch-shadow", "segmented-shadow", "field-shadow", "card-filter", "inset-border"]) {
    assert.equal(token(name), "none", name)
  }
  assert.notEqual(token("overlay-shadow"), "none")
  assert.equal(token("panel"), token("fixed-white"))
  assert.doesNotMatch(token("glass-edge"), /^(?:transparent|none)$/)
  assert.equal(token("fleet-tile-bg"), "transparent")
  assert.match(token("fleet-tile-border"), /^1px solid /)
  for (const name of ["FleetOverview.css", "glass/Matrices.css"]) {
    const style = readFileSync(resolve(src, "components", name), "utf8")
    assert.match(style, /border:\s*var\(--fleet-tile-border\)/, name)
    assert.match(style, /background:\s*var\(--fleet-tile-bg\)/, name)
  }
})

test("readout drag protection covers fleet and chart surfaces with copyable exceptions", () => {
  const css = readFileSync(resolve(src, "styles/liquid-glass.css"), "utf8")
  const fleet = readFileSync(resolve(src, "components/FleetOverview.tsx"), "utf8")
  const charts = readFileSync(resolve(src, "components/glass/Charts.tsx"), "utf8")
  assert.match(css, /\.glass-readout\s*\{[^}]*user-select:\s*none/)
  assert.match(css, /\.glass-readout [^{]*\[data-copyable\][^{]*\{[^}]*user-select:\s*text/)
  assert.match(fleet, /className=\{"[^"]*glass-readout[^"]*fleet-nodes\b/)
  assert.match(fleet, /className="fleet-node-address" data-copyable/)
  assert.match(fleet, /className="fleet-err" data-copyable/)
  for (const card of ["ring-card", "chart-card", "probe-board"]) {
    const classNames = charts.match(new RegExp('className="(' + card + '[^"]*)"'))?.[1]
    assert.ok(classNames?.split(" ").includes("glass-readout"), card)
  }
})

function luminance(name) {
  const hex = token(name).match(/^(?:light-dark\()?#([a-f\d]{6}|[a-f\d]{3})(?:,|$)/i)?.[1]
  assert.ok(hex, name + " must resolve to an opaque daytime color")
  const rgb = hex.length === 3 ? hex.replace(/./g, "$&$&") : hex
  const [r, g, b] = rgb.match(/../g).map(pair => {
    const value = parseInt(pair, 16) / 255
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4
  })
  return 0.2126 * r + 0.7152 * g + 0.0722 * b
}

test("light theme keeps text and healthy readings legible on their actual surfaces", () => {
  function check(fg, bg, minimum) {
    const a = luminance(fg), b = luminance(bg)
    const ratio = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)
    assert.ok(ratio >= minimum, fg + " on " + bg + " = " + ratio.toFixed(2))
  }
  for (const bg of ["panel", "surface", "base"]) {
    for (const fg of ["ink", "muted", "good-ink", "warn-ink", "danger-ink"]) check(fg, bg, 4.5)
  }
  check("good", "track", 3)
  check("matrix-good", "panel", 3)
  assert.notEqual(token("matrix-empty"), token("matrix-good"))
})
