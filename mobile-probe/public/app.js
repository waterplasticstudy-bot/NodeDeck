import { active, badge, botStatus, carriers, checkText, currentCarrier, diagnosis, display, exitEvidence, familyText, formatRate, heat, historySlots, measurement, names, pathText, recent, reportColors, reportLabels, resourceFields, roles, segmentCount, visiblePeak, windows } from "./status.js";

const SESSION_KEY = "nodedeck_probe_viewer";
const $ = selector => document.querySelector(selector);
const auth = $("#auth"), input = $("#viewer-token"), cards = $("#cards"), ranges = $("#ranges");
const refresh = $("#refresh"), notice = $("#notice"), footer = $("footer");
const clock = (value, seconds = false) => new Date(value).toLocaleTimeString("zh-CN", {
  hour: "2-digit", minute: "2-digit", ...(seconds ? { second: "2-digit" } : {}), hour12: false,
});
const prettyTime = (value, now) => {
  const date = new Date(value);
  return (date.toDateString() === new Date(now).toDateString() ? "" : (date.getMonth() + 1) + "/" + date.getDate() + " ") + clock(value, true);
};
const metric = (value, unit = "", digits = 1) => Number.isFinite(value) ? Number(value.toFixed(digits)) + unit : "—";
const check = value => checkText[value] || "未核验";
const outcome = state => state === true ? "成功" : state === false ? "失败" : "未测";
const node = (name, text, cls) => {
  const el = document.createElement(name);
  if (text !== undefined) el.textContent = text;
  if (cls) el.className = cls;
  return el;
};
function tone(label, color) {
  const tag = node("span", label, "badge");
  tag.dataset.tone = color;
  return tag;
}
function grid(parent, pairs, columns = 2) {
  const dl = node("dl", undefined, columns === 3 ? "grid three" : "grid");
  for (const [label, value, alert] of pairs) {
    const item = node("div"), dd = node("dd", value);
    if (alert) dd.dataset.tone = "bad";
    item.append(node("dt", label), dd);
    dl.append(item);
  }
  parent.append(dl);
}
function details(parent, title, id) {
  const fold = node("details");
  fold.dataset.fold = id;
  fold.append(node("summary", title));
  parent.append(fold);
  return fold;
}
function svgElement(tag, props) {
  const el = document.createElementNS("http://www.w3.org/2000/svg", tag);
  for (const [name, value] of Object.entries(props)) el.setAttribute(name, value);
  return el;
}

// Use actual sample times on a common axis. Never connect across missing reports.
function graph(parent, entry, snap, series, unit) {
  const box = node("div", undefined, "graph"), legend = node("div", undefined, "legend");
  const end = Date.parse(snap.generatedAt), duration = end - snap.since;
  const chart = svgElement("svg", { viewBox:"0 0 300 66", preserveAspectRatio:"none", "aria-hidden":"true" });
  const rows = series.map(([label, read, color]) => {
    legend.append(node("span", label, "key " + color));
    const values = new Map();
    for (const p of entry.history || []) {
      const [time, value] = read(p);
      if (time > snap.since && time <= end && Number.isFinite(value)) values.set(time, value);
    }
    return [Array.from(values).sort((a,b) => a[0]-b[0]), color];
  });
  const numbers = rows.flatMap(([list]) => list.map(([,value]) => value));
  const peak = Math.max(0, ...numbers);
  box.append(legend);
  if (!numbers.length) {
    box.append(node("p", "此时段暂无可绘制样本"));
  } else {
    for (const y of [3, 33, 63]) chart.append(svgElement("line", { x1:0, x2:300, y1:y, y2:y, class:"gridline" }));
    for (const [points, color] of rows) {
      const gap = 1.65 * Math.max(snap.stepMs, display.reportIntervalMs[entry.source]);
      let path = "";
      points.forEach(([time, value], i) => {
        const x = (time - snap.since) / duration * 300;
        const y = 63 - value / (peak || 1) * 60;
        const start = !i || time - points[i-1][0] > gap;
        path += (start ? "M" : "L") + x + " " + y + " ";
        if (start || i === points.length-1) chart.append(svgElement("circle", { cx:x, cy:y, r:2, fill:"currentColor", class:color }));
      });
      chart.append(svgElement("path", { d:path, class:"line " + color }));
    }
    const axis = node("div", undefined, "axis");
    const maximum = unit === "Mbps" ? formatRate(peak).join(" ") : metric(peak, " " + unit);
    axis.append(node("span", clock(snap.since)), node("span", "图中最高 " + maximum), node("span", clock(end)));
    box.append(chart, axis);
  }
  parent.append(box);
}
const icons = {
  cpu: "M5 5h14v14H5z M9 9h6v6H9z M9 2v3m6-3v3M9 19v3m6-3v3M2 9h3m-3 6h3m14-6h3m-3 6h3",
  memory: "M2 6h20v11H2z M6 10v3m4-3v3m4-3v3m4-3v3M5 17v2m4-2v2m5-2v2m5-2v2",
  disk: "M3 14l3-9h12l3 9v5H3z M3 14h18M6 16.5h1m3 0h1",
  retrans: "M4 18a9.5 9.5 0 1 1 16 0 M12 14l5-6 M11 14a1 1 0 1 0 2 0 1 1 0 1 0-2 0",
  reports: "M4 6a8 3 0 1 0 16 0 8 3 0 1 0-16 0v12a8 3 0 0 0 16 0V6 M4 12a8 3 0 0 0 16 0",
  up: "M12 20V4m-6 6 6-6 6 6", down: "M12 4v16m-6-6 6 6 6-6",
};
function icon(id) {
  const svg = svgElement("svg", { viewBox:"0 0 24 24", class:"icon " + id, "aria-hidden":"true" });
  svg.append(svgElement("path", { d:icons[id] }));
  return svg;
}

function resourceGrid(card, host) {
  const block = node("div", undefined, "resources");
  for (const [key, label, color] of resourceFields) {
    const value = host[key], count = segmentCount(value);
    const part = node("div", undefined, "resource " + color);
    const line = node("div", undefined, "reading");
    line.append(icon(color), node("span", label), node("strong", metric(value, "%", key === "tcpRetransmitPct" ? 2 : 1)));
    const bar = node("div", undefined, "strip meter");
    bar.setAttribute("aria-hidden", "true");
    for (let i = 0; i < display.segments; i++) {
      const cell = node("i");
      if (i < count) {
        // Fractional fill keeps 0.5% distinct from 5%, without inline styles under the viewer CSP.
        const fraction = value * display.segments / 100 - i;
        if (fraction >= 1) cell.className = "filled";
        else {
          const svg = svgElement("svg", { width:"100%", height:"100%" });
          svg.append(svgElement("rect", { width:Math.max(12, fraction * 100) + "%", height:"100%", fill:"currentColor" }));
          cell.append(svg);
        }
      }
      bar.append(cell);
    }
    part.append(line, bar);
    block.append(part);
  }
  card.append(block);
}

function carrierTags(card, items) {
  const tags = node("div", undefined, "tags");
  tags.setAttribute("role", "group");
  tags.setAttribute("aria-label", "最近 15 分钟 TCP 握手成功率");
  tags.append(node("span", "成功率", "hint"));
  const families = new Set(items.filter(x => x.successPct !== undefined).map(x => x.family));
  for (const [id, label] of Object.entries(familyText)) {
    if (families.has(id)) {
      const tag = node("span", label, "tag family");
      tag.title = "握手采样使用 IPv" + id.slice(1);
      tags.append(tag);
    }
  }
  for (const { id, label, successPct } of items) {
    const tag = node("span", label + " " + metric(successPct, "%"), "tag " + (successPct === undefined ? "missing" : id));
    tag.title = label + " · 近 15 分钟握手成功率 " + metric(successPct, "%");
    tags.append(tag);
  }
  card.append(tags);
}

function trafficStrip(card, row, snap, host, service, path) {
  const strip = node("div", undefined, "traffic");
  for (const peak of [false, true]) {
    const group = node("div");
    group.append(node("span", peak ? "窗口峰值" : "当前速率", "caption"));
    for (const [key, dir, label] of [["txMbps", "up", "发送"], ["rxMbps", "down", "接收"]]) {
      const mbps = peak ? visiblePeak(row, snap, key) : host[key];
      const line = node("div", undefined, "transfer " + dir);
      const [value, unit] = formatRate(mbps);
      line.append(icon(dir), node("span", label, "sr-only"), node("b", value));
      if (unit) line.append(node("small", unit));
      group.append(line);
    }
    strip.append(group);
  }
  const group = node("div", undefined, "checks");
  group.append(node("span", "运行检查", "caption"));
  const pathOK = path?.egress === "mismatch" ? false : path?.proxy204?.ok;
  for (const [label, value, state] of [
    ["服务", { ok:"运行中", failed:"已停止" }[service] || "未知", service],
    [path?.egress === "mismatch" ? "出口" : "请求", path?.egress === "mismatch" ? "不匹配" : outcome(pathOK), pathOK === true ? "ok" : pathOK === false ? "failed" : "unknown"],
  ]) {
    const line = node("div", undefined, "transfer");
    const text = node("b", value);
    text.dataset.tone = state === "ok" ? "good" : state === "failed" ? "bad" : "muted";
    line.append(node("span", label), text);
    group.append(line);
  }
  strip.append(group);
  card.append(strip);
}

function historyStrip(row, snap, kind, id) {
  const bar = node("div", undefined, "strip history");
  const reports = kind === "reports";
  const unit = kind === "p95" ? " ms" : "%";
  const slots = historySlots(row, snap, kind, id);
  const label = reports ? "上报状态" : carriers[id] + (kind === "p95" ? " P95 延迟" : "握手失败率");
  const values = [];
  for (const point of slots) {
    const cell = node("i");
    cell.dataset.level = reports && point ? reportColors[point.value] : heat(point?.value, kind);
    const value = point ? (reports ? reportLabels[point.value] : metric(point.value, unit)) : "无样本";
    cell.title = point ? prettyTime(point.time, snap.generatedAt) + " · " + value : value;
    values.push(value);
    bar.append(cell);
  }
  bar.setAttribute("role", "img");
  bar.setAttribute("aria-label", label + "，从早到晚，" + values.join("、"));
  return bar;
}

function reports(card, row, snap) {
  const box = node("div", undefined, "reports-row");
  const line = node("div", undefined, "reading");
  line.append(icon("reports"), node("b", "上报记录"), node("span", "· " + windows[snap.window], "hint"));
  const stamp = node("span", "采样 " + prettyTime(row.observedAt, snap.generatedAt), "stamp");
  stamp.dataset.tone = active(row) ? "good" : "warn";
  line.append(stamp);
  const track = node("div", undefined, "report-track");
  track.append(historyStrip(row, snap, "reports"), node("span", row.history.length + " 个样本"));
  box.append(line, track);
  card.append(box);
}

function carrierReadings(card, row, snap, items) {
  const block = node("div", undefined, "networks");
  for (const item of items) {
    const network = node("div", undefined, "network");
    for (const kind of ["p95", "failurePct"]) {
      const latency = kind === "p95", value = item[kind];
      const part = node("div", undefined, "measurement");
      const line = node("div", undefined, "reading");
      if (latency) {
        line.append(node("b", item.label + (familyText[item.family] ? " " + familyText[item.family] : "")), node("small", "P95"));
      } else line.append(node("small", "握手失败率"));
      const result = node("strong", latency ? metric(value) : Number.isFinite(value) ? value.toFixed(1) : "—");
      result.dataset.level = heat(value, kind);
      if (Number.isFinite(value)) result.append(node("small", latency ? " ms" : "%"));
      line.append(result);
      part.append(line, historyStrip(row, snap, kind, item.id));
      network.append(part);
    }
    block.append(network);
  }
  card.append(block);
}

function carrierDetails(fold, row, snap, items) {
  fold.append(node("h3", "三网握手 · 最近 15 分钟"));
  const table = node("table"), head = node("tr");
  table.setAttribute("aria-label", "三网 TCP 握手采样明细");
  for (const title of ["三网", "成功 / 已测", "缺测", "抖动"]) head.append(node("th", title));
  table.append(head);
  for (const item of items) {
    const sample = row.data.carriers?.find(x => x.id === item.id);
    const fresh = sample && recent(row, "carriers", snap, sample.lastAt);
    const tr = node("tr");
    const count = fresh ? sample.success + " / " + sample.tested : "—";
    const missed = fresh && sample.planned !== undefined ? sample.planned - sample.tested : "—";
    tr.append(node("td", item.label), node("td", count), node("td", missed), node("td", metric(item.jitter, " ms")));
    table.append(tr);
  }
  fold.append(table);
  for (const sample of row.data.carriers || []) {
    const stamp = sample.lastAt || row.observedAt;
    const status = recent(row, "carriers", snap, stamp) ? "" : " · 已过期";
    const success = sample.lastSuccessAt ? " · 最近成功 " + prettyTime(sample.lastSuccessAt, snap.generatedAt) : "";
    fold.append(node("p", carriers[sample.id] + " · 计划 " + (sample.planned ?? "—") + " · 采样 " + prettyTime(stamp, snap.generatedAt) + success + status, "note"));
  }
  fold.append(node("p", "标签显示握手成功率。缺测不计作失败。色块从左到右由早到晚，每格保留时段内较高的 P95 或失败率，灰色表示缺测。", "note"));
  graph(fold, row, snap, items.map(({ id, label }, i) => [label + " P95", p => {
    const value = p.p95.find(([key]) => key === id);
    return [value?.[2], value?.[1]];
  }, ["a","b","c"][i]]), "ms");
}

function makeCard(title, role, state, id) {
  const card = node("article", undefined, "card");
  card.id = id;
  const head = node("div", undefined, "heading"), h = node("h2", title);
  h.append(node("small", role));
  head.append(h, tone(...state));
  card.append(head);
  return card;
}
function botCard(row, snap) {
  const bot = botStatus(row, snap);
  const card = makeCard("Companion Bot", "Entry B · 伴随 Bot", [bot.process, bot.stopped ? "bad" : bot.process === "运行中" ? "good" : "muted"], "bot");
  grid(card, [["轮询状态", bot.poll, bot.poll.includes("失败")], ["自动重启", bot.restart]]);
  if (bot.at) card.append(node("p", "轮询记录 " + prettyTime(bot.at, snap.generatedAt), "note"));
  const text = !active(row) ? "Entry B 没有新上报，暂时无法判断 Bot 状态。" :
    "服务状态由系统提供。没有独立心跳时，无法确认收信是否正常。";
  card.append(node("p", text, "note"));
  return card;
}
function sourceCard(row, snap) {
  const id = row.source;
  const card = makeCard(names[id], roles[id], badge(row, snap), id);
  if (!row.data) {
    card.append(node("p", row.status === "invalid" ? "这份上报未通过校验，已隐藏。" : "等待首次上报", "empty"));
    return card;
  }
  const host = measurement(row, "host", snap) || {}, path = measurement(row, "path", snap);
  const service = measurement(row, "service", snap);
  const items = id === "exit" ? [] : Object.entries(carriers).map(([key, label]) =>
    ({ id:key, label, ...currentCarrier(row, snap, key) }));
  if (!active(row)) card.append(node("p", "上次采样已超过有效期，当前状态未知。", "note"));
  if (items.length) carrierTags(card, items);
  resourceGrid(card, host);
  trafficStrip(card, row, snap, host, service, path);
  reports(card, row, snap);
  if (items.length) carrierReadings(card, row, snap, items);
  else {
    const { outlet, dns } = exitEvidence(row, snap);
    grid(card, [["TCP 监听", check(outlet?.tcp), outlet?.tcp === "failed"], ["UDP 监听", check(outlet?.udp), outlet?.udp === "failed"],
      ["来源策略", check(outlet?.sourcePolicy), outlet?.sourcePolicy === "failed"], ["DoT", check(dns?.dot), dns?.dot === "failed"],
      ["DoH", check(dns?.doh), dns?.doh === "failed"], ["自动切换", check(dns?.failover), dns?.failover === "failed"]], 3);
  }
  const more = details(card, "采样明细与趋势", id);
  if (items.length) carrierDetails(more, row, snap, items);
  more.append(node("h3", "收发速率 · " + windows[snap.window]));
  graph(more, row, snap, [["接收", p => [p.hostTime, p.rxMbps], "a"], ["发送", p => [p.hostTime, p.txMbps], "b"]], "Mbps");
  more.append(node("p", "峰值取自图中样本。上报记录按时段显示遥测状态，灰格表示该时段没有样本。", "note"));
  grid(more, [["外部连接", outcome(path?.tcp443?.ok)], ["完整请求", pathText(path)], ["IPv4", outcome(path?.ipv4?.ok)], ["IPv6", outcome(path?.ipv6?.ok)]]);
  const times = { host:"主机", service:"服务", bot:"Bot", path:"业务路径", dns:"DNS", outlet:"出口" };
  for (const [key, at] of Object.entries(row.data.measuredAt || {})) {
    more.append(node("p", times[key] + " · " + prettyTime(at, snap.generatedAt) + (recent(row, key, snap) ? "" : " · 已过期")));
  }
  more.append(node("p", "接收 · " + prettyTime(row.receivedAt, snap.generatedAt), "note"));
  return card;
}

let viewer = "", selected = "15m", pending;
try { viewer = sessionStorage.getItem(SESSION_KEY) || ""; } catch { /* Private browsing may block storage. */ }
function saveViewer(value) {
  viewer = value;
  try {
    if (value) sessionStorage.setItem(SESSION_KEY, value);
    else sessionStorage.removeItem(SESSION_KEY);
  } catch { /* Keep the value in memory only. */ }
}
function message(text, state = "muted") {
  notice.dataset.tone = state;
  notice.textContent = text;
}
function lock(reason) {
  pending?.abort();
  pending = undefined;
  saveViewer("");
  input.value = "";
  cards.replaceChildren();
  footer.hidden = refresh.hidden = ranges.hidden = true;
  auth.hidden = false;
  auth.querySelector("button").disabled = false;
  message(reason);
}
function render(snap) {
  const open = new Set(Array.from(cards.querySelectorAll("details[open]"), el => el.dataset.fold));
  const focused = document.activeElement?.closest("details")?.dataset.fold;
  const entryB = snap.sources.find(row => row.source === "entry_b");
  const panels = snap.sources.map(row => sourceCard(row, snap));
  panels.splice(2, 0, botCard(entryB, snap));
  cards.replaceChildren(...panels);
  cards.querySelectorAll("details").forEach(el => {
    el.open = open.has(el.dataset.fold);
    if (focused === el.dataset.fold) el.querySelector("summary").focus({preventScroll:true});
  });
  const [label, state] = diagnosis(snap);
  message(label, state);
  notice.append(node("span", clock(snap.generatedAt, true) + " 更新", "time"));
  $("#updated").textContent = "每分钟刷新 · 超过 " + snap.staleAfterSeconds / 60 + " 分钟标为过期";
  footer.hidden = ranges.hidden = refresh.hidden = false;
  auth.hidden = true;
}
async function load() {
  if (!viewer || document.hidden) return;
  pending?.abort();
  const controller = pending = new AbortController();
  const timer = setTimeout(() => controller.abort(), display.readTimeoutMs);
  refresh.disabled = auth.querySelector("button").disabled = true;
  message("正在读取…");
  try {
    const response = await fetch("/api/v1/snapshot?window=" + selected, {
      headers: { "X-Probe-Viewer": viewer }, cache:"no-store", redirect:"error", signal:controller.signal,
    });
    if (pending !== controller) return;
    if (response.status === 401 || response.status === 403) return lock("查看凭据无效或已过期，请重新输入。");
    if (!response.ok) throw new Error();
    const snapshot = await response.json();
    if (pending !== controller) return;
    render(snapshot);
    saveViewer(viewer);
  } catch {
    if (pending !== controller) return;
    cards.replaceChildren();
    footer.hidden = ranges.hidden = false;
    $("#updated").textContent = "暂时无法判断节点状态";
    refresh.hidden = false;
    message("读取失败，请检查网络后刷新重试。", "bad");
  } finally {
    clearTimeout(timer);
    if (pending === controller) {
      pending = undefined;
      refresh.disabled = auth.querySelector("button").disabled = false;
    }
  }
}
for (const [key, title] of Object.entries(windows)) {
  const button = node("button", title);
  button.type = "button";
  button.setAttribute("aria-pressed", String(key === selected));
  button.addEventListener("click", () => {
    if (key === selected) return;
    selected = key;
    for (const item of ranges.children) item.setAttribute("aria-pressed", String(item === button));
    load();
  });
  ranges.append(button);
}
auth.addEventListener("submit", event => {
  event.preventDefault();
  viewer = input.value.trim();
  input.value = "";
  if (viewer) load();
});
$("#logout").addEventListener("click", () => lock("已退出查看。"));
refresh.addEventListener("click", load);
document.addEventListener("visibilitychange", () => {
  if (document.hidden) {
    pending?.abort();
    pending = undefined;
    // A suspended tab may wake hours later. Never leave an old green status on screen.
    cards.replaceChildren();
    if (viewer) message("等待重新读取…");
  }
  else if (viewer) load();
});
setInterval(() => { if (viewer && !document.hidden && !pending) load(); }, display.refreshMs);
if (viewer) load();
else lock("");
