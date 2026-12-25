export const carriers = { telecom: "电信", unicom: "联通", mobile: "移动" };
export const windows = { "15m": "15 分钟", "1h": "1 小时", "24h": "24 小时" };
export const names = { entry_a: "Entry A", entry_b: "Entry B", exit: "Shared Exit" };
export const roles = { entry_a: "日常上网", entry_b: "下载与观影", exit: "共用出口" };
export const checkText = { ok: "通过", failed: "异常", unknown: "未核验" };
export const familyText = { v4: "V4", v6: "V6" };
export const resourceFields = [
  ["cpuPct", "CPU", "cpu"], ["memoryPct", "内存", "memory"],
  ["diskPct", "磁盘", "disk"], ["tcpRetransmitPct", "TCP 重传", "retrans"],
];
export const reportColors = { ok: "green", degraded: "gold", error: "red", unknown: "unknown" };
export const reportLabels = { ok: "正常", degraded: "需留意", error: "异常", unknown: "未核验" };
// Keep the standalone view aligned with uiConfig.fleet, without bundling the desktop client.
export const display = Object.freeze({
  segments: 20,
  rttThresholdsMs: [180, 250, 350],
  failureThresholdsPct: [1, 3, 5],
  // Split the healthy range for a visible low / moderate RTT distinction.
  lowLatencyMs: 100,
  refreshMs: 60_000,
  readTimeoutMs: 12_000,
  reportIntervalMs: { entry_a: 60_000, entry_b: 60_000, exit: 120_000 },
});

export function segmentCount(percent) {
  if (!Number.isFinite(percent)) return 0;
  return Math.ceil(Math.min(100, Math.max(0, percent)) * display.segments / 100);
}

// Input is decimal Mbps. Keep small but nonzero transfers visible on a narrow card.
export function formatRate(mbps) {
  if (!Number.isFinite(mbps)) return ["—", ""];
  const [value, unit] = mbps >= 1000 ? [mbps / 1000, "Gbps"] :
    mbps > 0 && mbps < 1 ? [mbps * 1000, "Kbps"] : [mbps, "Mbps"];
  const digits = value >= 100 ? 1 : 2;
  return [value > 0 && value < 0.01 ? "<0.01" : String(Number(value.toFixed(digits))), unit];
}

export function heat(value, kind) {
  if (!Number.isFinite(value)) return "empty";
  const latency = kind === "p95";
  const [good, warn, high] = latency ? display.rttThresholdsMs : display.failureThresholdsPct;
  if (value >= high) return "red";
  if (value >= warn) return "orange";
  if (value >= good) return "gold";
  if (latency && value >= display.lowLatencyMs) return "lime";
  return "green";
}

// The same (since, generatedAt] axis is used on each node. Preserve holes and
// never turn repeat uploads of an old observation into new measurements.
export function historySlots(row, snap, kind, carrier) {
  const end = Date.parse(snap.generatedAt);
  const duration = end - snap.since;
  const count = Math.min(display.segments, Math.ceil(duration / snap.stepMs));
  if (!Number.isFinite(count) || count <= 0) return [];
  const slots = Array(count).fill(null);
  const report = kind === "reports";
  const rank = { unknown: 0, ok: 1, degraded: 2, error: 3 };
  for (const point of row.history || []) {
    const item = report ? null : point[kind]?.find(([id]) => id === carrier);
    const stamp = report ? point.time : item?.[2];
    const value = report ? point.health : item?.[1];
    if (!(stamp > snap.since && stamp <= end) || (!report && !Number.isFinite(value))) continue;
    const index = Math.ceil((stamp - snap.since) * count / duration) - 1;
    const old = slots[index];
    const worse = report ? rank[value] > rank[old?.value] : value > old?.value;
    if (!old || worse || (value === old.value && stamp > old.time)) {
      slots[index] = { time: stamp, value };
    }
  }
  return slots;
}

export function currentCarrier(row, snap, id) {
  const sample = row.data?.carriers?.find(item => item.id === id);
  if (!sample || !recent(row, "carriers", snap, sample.lastAt)) return {};
  const { success, tested, p95Ms, family } = sample;
  return {
    family,
    p95: success ? p95Ms : undefined,
    jitter: success ? sample.jitterMs : undefined,
    successPct: tested ? success * 100 / tested : undefined,
    failurePct: tested ? (tested - success) * 100 / tested : undefined,
  };
}

// Use only visible samples, just like the line graph. A zero rate is a measurement.
export function visiblePeak(row, snap, key) {
  let peak;
  const end = Date.parse(snap.generatedAt);
  for (const point of row.history || []) {
    if (point.hostTime > snap.since && point.hostTime <= end && Number.isFinite(point[key])) {
      peak = Math.max(peak ?? 0, point[key]);
    }
  }
  return peak;
}
export const active = entry => entry?.status === "ok" && !entry.stale && Boolean(entry.data);

export function recent(entry, group, snapshot, stamp) {
  if (!active(entry)) return false;
  const time = Date.parse(stamp || entry.data.measuredAt?.[group] || entry.observedAt);
  const age = Date.parse(snapshot.generatedAt) - Math.min(time, Date.parse(entry.receivedAt));
  return Number.isFinite(age) && age <= snapshot.staleAfterSeconds * 1000;
}

export function measurement(entry, group, snapshot) {
  return recent(entry, group, snapshot) ? entry.data[group] : undefined;
}

export function botStatus(entry, snapshot) {
  const bot = measurement(entry, "bot", snapshot);
  const state = bot?.process;
  const process = { running: "运行中", stopped: "已停止" }[state] || "未知";
  let poll = "轮询未核验";
  if (state === "running" && bot.lastPollAt && recent(entry, "bot", snapshot, bot.lastPollAt)) {
    if (bot.lastPollOk === true) poll = "最近轮询成功";
    if (bot.lastPollOk === false) poll = "最近轮询失败";
  }
  let restart = "—";
  if (bot?.restartCount !== undefined) {
    const first = entry.history?.find(p => p.restartCount !== undefined && p.botTime > snapshot.since);
    const delta = first ? bot.restartCount - first.restartCount : undefined;
    restart = bot.restartCount + " 次";
    if (delta > 0) restart += "（+" + delta + "）";
    if (delta < 0) restart += "（计数重置）";
  }
  return { process, poll, restart, at: bot?.lastPollAt, stopped: state === "stopped" };
}

export function exitEvidence(entry, snapshot) {
  const raw = measurement(entry, "outlet", snapshot);
  const outlet = raw?.lastVerifiedAt && !recent(entry, "outlet", snapshot, raw.lastVerifiedAt) ? undefined : raw;
  const dns = measurement(entry, "dns", snapshot) || outlet?.dns;
  const service = measurement(entry, "service", snapshot);
  const failed = [service, outlet?.tcp, outlet?.udp, outlet?.sourcePolicy, dns?.dot, dns?.doh, dns?.failover].includes("failed")
    || outlet?.state === "error";
  return { outlet, dns, service, failed };
}

export function badge(entry, snapshot) {
  if (!entry || entry.status === "no_data") return ["暂无样本", "muted"];
  if (entry.status === "invalid") return ["数据无效", "warn"];
  if (entry.stale) return ["数据过期", "warn"];
  const path = measurement(entry, "path", snapshot);
  if (path?.egress === "mismatch") return ["出口不符", "bad"];
  if (measurement(entry, "service", snapshot) === "failed") return ["服务异常", "bad"];
  if (path?.proxy204?.ok === false || path?.tcp443?.ok === false) return ["链路异常", "bad"];
  if (entry.source === "exit" && exitEvidence(entry, snapshot).failed) return ["分项异常", "bad"];
  if (entry.data.health === "error") return ["异常", "bad"];
  if (entry.data.health === "degraded") return ["需留意", "warn"];
  if (entry.data.host && !measurement(entry, "host", snapshot)) return ["主机数据过期", "warn"];
  return entry.data.health === "ok" ? ["遥测正常", "good"] : ["部分未核验", "muted"];
}

export function diagnosis(snapshot) {
  const rows = Object.fromEntries(snapshot.sources.map(entry => [entry.source, entry]));
  const paths = [rows.entry_a, rows.entry_b].map(entry => measurement(entry, "path", snapshot));
  const wrong = paths.findIndex(path => path?.egress === "mismatch");
  if (wrong >= 0) return [names[["entry_a", "entry_b"][wrong]] + " 出口不符", "bad"];
  const failure = paths.map(path => path?.proxy204?.ok === false);
  const exit = exitEvidence(rows.exit, snapshot);
  // Fresh values may still come from different observation cycles.
  const times = [rows.entry_a, rows.entry_b].map(row => Date.parse(row?.data?.measuredAt?.path || row?.observedAt));
  if (failure.some(Boolean) && paths.every(path => path?.proxy204?.ok !== undefined) &&
      Math.abs(times[0] - times[1]) > 120000) return ["路径实测时间不同，原因待查", "warn"];
  if (failure.every(Boolean)) return exit.failed ? ["两路实测失败，疑似共用出口异常", "bad"] : ["两路实测失败，原因待查", "warn"];
  if (failure.some(Boolean)) {
    const index = failure.indexOf(true);
    const other = paths[1 - index];
    return [(other?.proxy204?.ok && other.egress === "match" ? "优先检查 " : "实测失败 · ") + names[index ? "entry_b" : "entry_a"], "bad"];
  }
  if (exit.failed) return ["共用出口有异常项", "warn"];
  if (snapshot.sources.some(row => row.stale && row.status === "ok")) return ["部分数据已过期", "warn"];
  if (snapshot.sources.some(row => row.status === "invalid")) return ["部分数据无法校验", "warn"];
  if (snapshot.sources.some(row => badge(row, snapshot)[1] === "bad")) return ["有服务或链路异常", "bad"];
  if (snapshot.sources.some(row => badge(row, snapshot)[1] === "warn")) return ["部分指标需留意", "warn"];
  if (botStatus(rows.entry_b, snapshot).stopped) return ["Companion Bot 服务已停止", "bad"];
  if (!snapshot.sources.some(active)) return ["等待首次上报", "muted"];
  if (!snapshot.sources.every(active)) return ["部分来源暂无样本", "muted"];
  if (paths.every(path => path?.proxy204?.ok && path.egress === "match")) return ["两路实测通过，出口匹配", "good"];
  return ["已收到三台主机的上报", "good"];
}

export function pathText(path) {
  if (path?.egress === "mismatch") return "出口不符";
  if (path?.proxy204?.ok === false) return "全程请求失败";
  if (path?.proxy204?.ok === true) return path.egress === "match" ? "请求成功 · 出口匹配" : "请求成功 · 出口未核验";
  return "全程未测";
}
