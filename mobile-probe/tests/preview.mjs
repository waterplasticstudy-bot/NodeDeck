/** Generate a self-contained, synthetic preview. Nothing here is shipped as a Worker asset. */
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { now, sample, sandbox } from "./support.mjs";

const { send, read, sql } = sandbox();
const start = performance.now();
for (let m = 1439; m >= 0; m--) {
  const at = now - m * 60000;
  for (const source of ["entry_a", "entry_b", "exit"]) {
    if (source === "exit" && m % 2) continue;
    const item = sample(source, at);
    const wave = Math.sin(m * .67) + Math.cos(m * .34);
    item.host.rxMbps = Math.round((source === "exit" ? 38 : 23) + wave * 7);
    item.host.txMbps = Math.round((source === "exit" ? 27 : 10) + 4 * Math.sin(m * .87));
    item.host.cpuPct = source === "entry_a" ? 3.5 : Math.round(17 + 4 * wave);
    item.host.memoryPct = {entry_a:21, entry_b:47, exit:32}[source];
    item.host.diskPct = {entry_a:32, entry_b:56, exit:19}[source];
    if (item.carriers) {
      item.carriers.forEach((row, i) => {
        const base = source === "entry_a" ? [136,137,130] : [182,151,163];
        row.p95Ms = base[i] + Math.round((wave - 1) * 8 + 4 * Math.sin(m * (i + 1)));
        row.success = row.tested - Number(source === "entry_b" && i === 0 && m % 60 >= 6 && m % 60 < 21);
      });
    }
    // First release observes the host locally. Do not invent independent path checks.
    delete item.path;
    if (source === "exit") { delete item.dns; delete item.outlet; }
    const response = await send(source, item, at);
    if (!response.ok) throw new Error("fixture rejected");
  }
}
const frames = {};
for (const key of ["15m", "1h", "24h"]) {
  const before = performance.now();
  frames[key] = await read(now, key);
  console.log(key, frames[key].sources.map(row => row.history.length), Buffer.byteLength(JSON.stringify(frames[key])), "bytes", Math.round(performance.now()-before), "ms");
}
sql.close();
const asset = file => readFileSync(new URL("../public/" + file, import.meta.url), "utf8");
const root = new URL("../../target/mobile-probe/", import.meta.url);
mkdirSync(root, {recursive:true});
const demo = String.raw`
const frames = FRAMES;
const scene = document.querySelector("#scene");
function previewData(key) {
  const snap = structuredClone(frames[key]);
  const [, entryB, exit] = snap.sources;
  if (scene.value === "busy") {
    for (const row of [entryB, exit]) {
      for (const p of row.history) {
        const age = (Date.parse(snap.generatedAt) - p.time) / 60000;
        if (age < 9) {
          p.rxMbps = Math.round(417 + 40 * Math.sin(age));
          p.txMbps = Math.round(301 + 25 * Math.cos(age));
        }
      }
      const last = row.history.at(-1);
      row.data.host.rxMbps = last.rxMbps;
      row.data.host.txMbps = last.txMbps;
      row.data.host.cpuPct = 46;
    }
  } else if (scene.value === "stale") {
    entryB.stale = true;
    entryB.ageSeconds = 360;
    entryB.observedAt = entryB.receivedAt = entryB.data.observedAt = new Date(Date.parse(snap.generatedAt)-360000).toISOString();
    for (const item of entryB.data.carriers) item.lastAt = item.lastSuccessAt = entryB.observedAt;
    entryB.history = entryB.history.filter(p => p.time <= Date.parse(entryB.observedAt));
  }
  return snap;
}
const fetch = async url => ({ok:true, status:200, json:async () => previewData(url.split("=")[1])});
scene.addEventListener("change", () => load());
`.replace("FRAMES", () => JSON.stringify(frames));
const script = asset("status.js").replace(/^export /gm, "") + demo + asset("app.js")
  .replace(/^import .*$/m, "")
  .replace(/try \{ viewer = sessionStorage.*$/m, 'viewer = "preview";')
  .replace("saveViewer(viewer);", "")
  .replace('$("#logout").addEventListener("click", () => lock("已退出查看。"));', "");
if (script.includes("sessionStorage.getItem") || !script.includes('viewer = "preview"')) throw new Error("preview isolation failed");
const page = asset("index.html")
  .replace('<link rel="stylesheet" href="/app.css">', () => "<style>" + asset("app.css") + ".scenario{font-size:var(--sm);color:var(--secondary);display:flex;align-items:center;justify-content:space-between;margin-top:12px}select{font-size:var(--label);color:var(--ink);min-height:38px}</style>")
  .replace('<script type="module" src="/app.js"></script>', '<meta http-equiv="Content-Security-Policy" content="default-src &#39;none&#39;; style-src &#39;unsafe-inline&#39;; script-src &#39;unsafe-inline&#39;; connect-src &#39;none&#39;; form-action &#39;none&#39;">')
  .replace("手机探针 · 只读", "离线预览 · 全部为模拟数据")
  .replace('</header>', '</header><label class="scenario">模拟场景<select id="scene"><option value="normal">日常运行</option><option value="busy">下载高峰</option><option value="stale">Entry B 停报 6 分钟</option></select></label>')
  .replace('id="logout"', 'id="logout" hidden')
  .replace("</body>", () => '<script type="module">' + script + '</script></body>');
const file = new URL("preview.html", root);
writeFileSync(file, page);
console.log("3,600 synthetic reports, total", Math.round(performance.now() - start), "ms. Preview", fileURLToPath(file));
