export const MAX_BODY_BYTES = 32 * 1024;
export const DEFAULT_STALE_AFTER_SECONDS = 300;
export const DEFAULT_RETENTION_DAYS = 7;
export const SCHEMA_VERSION = 1;
export const MAX_CLOCK_SKEW_MS = 300_000;
export const WINDOWS = Object.freeze({ "15m": [15, 1], "1h": [60, 1], "24h": [1440, 15] });

export const SOURCE_META = Object.freeze({
  entry_a: Object.freeze({ label: "Entry A", title: "日常上网", role: "internet", tokenEnv: "ENTRY_A_INGEST_TOKEN" }),
  entry_b: Object.freeze({ label: "Entry B", title: "下载 / 观影 / Bot", role: "download_bot", tokenEnv: "ENTRY_B_INGEST_TOKEN" }),
  exit: Object.freeze({ label: "Shared Exit", title: "共用出口", role: "home_exit", tokenEnv: "EXIT_INGEST_TOKEN" }),
});

const SOURCE_IDS = new Set(Object.keys(SOURCE_META));
const HEALTH = new Set(["ok", "degraded", "error", "unknown"]);
const TRI_STATE = new Set(["ok", "failed", "unknown"]);
const PATH_STATE = new Set(["match", "mismatch", "unverified"]);
const BOT_PROCESS = new Set(["running", "stopped", "unknown"]);
const TIME_KEYS = new Set(["host", "service", "path", "dns", "bot", "outlet"]);
const TOP_KEYS = new Set(["schemaVersion", "observedAt", "health", "measuredAt", "carriers", ...TIME_KEYS]);
const HOST_KEYS = new Set(["cpuPct", "memoryPct", "diskPct", "rxMbps", "txMbps", "tcpRetransmitPct"]);
const PATH_KEYS = new Set(["tcp443", "proxy204", "egress", "ipv4", "ipv6"]);
const CHECK_KEYS = new Set(["ok", "latencyMs"]);
const CARRIER_KEYS = new Set(["id", "success", "tested", "rttAvgMs", "p95Ms", "jitterMs", "planned", "lastAt", "lastSuccessAt", "intervalMs", "family"]);
const DNS_KEYS = new Set(["dot", "doh", "failover"]);
const BOT_KEYS = new Set(["process", "lastPollAt", "lastPollOk", "restartCount"]);
const OUTLET_CHECKS = ["tcp", "udp", "sourcePolicy"];
const OUTLET_KEYS = new Set(["state", "lastVerifiedAt", "ipv4Only", "dns", ...OUTLET_CHECKS]);
const CARRIER_IDS = new Set(["telecom", "unicom", "mobile"]);
const IPV4 = /\b(?:\d{1,3}\.){3}\d{1,3}\b/;
const UUID = /\b[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}\b/i;
const URL_OR_TAG = /(?:https?:\/\/|<|>)/i;

export function sourceMeta(source) {
  return SOURCE_IDS.has(source) ? SOURCE_META[source] : null;
}

function object(value, label) {
  if (!value || typeof value !== "object" || Array.isArray(value)) throw new Error(label + " must be an object");
  return value;
}

function keys(value, allowed, label) {
  for (const key of Object.keys(value)) {
    if (!allowed.has(key)) throw new Error(label + "." + key + " is not allowed");
  }
}

function number(value, label, min, max) {
  if (value === undefined) return undefined;
  if (typeof value !== "number" || !Number.isFinite(value) || value < min || value > max) throw new Error(label + " is out of range");
  return Number(value);
}

function integer(value, label, min, max) {
  if (value === undefined) return undefined;
  if (!Number.isInteger(value) || value < min || value > max) throw new Error(label + " is out of range");
  return value;
}

function timestamp(value, label, allowMissing = true) {
  if (value === undefined && allowMissing) return undefined;
  if (typeof value !== "string" || !/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d{1,3})?Z$/.test(value)) throw new Error(label + " must be UTC");
  const ms = Date.parse(value);
  if (!Number.isFinite(ms) || new Date(ms).toISOString().slice(0,19) !== value.slice(0,19)) throw new Error(label + " must be an ISO timestamp");
  return ms;
}

function enumValue(value, label, set, fallback) {
  if (value === undefined) return fallback;
  if (typeof value !== "string" || !set.has(value)) throw new Error(label + " has an invalid value");
  return value;
}

function check(value, label) {
  if (value === undefined) return undefined;
  object(value, label);
  keys(value, CHECK_KEYS, label);
  const result = {};
  if (value.ok !== undefined) {
    if (typeof value.ok !== "boolean") throw new Error(label + ".ok must be boolean");
    result.ok = value.ok;
  }
  const latencyMs = number(value.latencyMs, label + ".latencyMs", 0, 120000);
  if (latencyMs !== undefined) result.latencyMs = latencyMs;
  if (result.ok === undefined && result.latencyMs === undefined) throw new Error(label + " is empty");
  return result;
}

function host(value) {
  if (value === undefined) return undefined;
  object(value, "host");
  keys(value, HOST_KEYS, "host");
  const result = {};
  for (const item of [
    ["cpuPct", 0, 100],
    ["memoryPct", 0, 100],
    ["diskPct", 0, 100],
    ["rxMbps", 0, 100000],
    ["txMbps", 0, 100000],
    ["tcpRetransmitPct", 0, 100],
  ]) {
    const valueAtKey = number(value[item[0]], "host." + item[0], item[1], item[2]);
    if (valueAtKey !== undefined) result[item[0]] = valueAtKey;
  }
  return result;
}

function path(value) {
  if (value === undefined) return undefined;
  object(value, "path");
  keys(value, PATH_KEYS, "path");
  const result = {};
  const tcp443 = check(value.tcp443, "path.tcp443");
  const proxy204 = check(value.proxy204, "path.proxy204");
  const ipv4 = check(value.ipv4, "path.ipv4");
  const ipv6 = check(value.ipv6, "path.ipv6");
  if (tcp443) result.tcp443 = tcp443;
  if (proxy204) result.proxy204 = proxy204;
  if (ipv4) result.ipv4 = ipv4;
  if (ipv6) result.ipv6 = ipv6;
  if (value.egress !== undefined) result.egress = enumValue(value.egress, "path.egress", PATH_STATE, "unverified");
  return result;
}

function carriers(value, observedAtMs) {
  if (value === undefined) return undefined;
  if (!Array.isArray(value) || value.length > 3) throw new Error("carriers must have at most three items");
  const seen = new Set();
  return value.map((item, index) => {
    const label = "carriers[" + index + "]";
    object(item, label);
    keys(item, CARRIER_KEYS, label);
    if (typeof item.id !== "string" || !CARRIER_IDS.has(item.id) || seen.has(item.id)) throw new Error(label + ".id is invalid");
    seen.add(item.id);
    const success = integer(item.success, label + ".success", 0, 100000);
    const tested = integer(item.tested, label + ".tested", 0, 100000);
    if (success === undefined || tested === undefined || success > tested) throw new Error(label + " counts are invalid");
    const result = { id: item.id, success, tested };
    if (item.planned !== undefined) result.planned = integer(item.planned, label, tested, 100000);
    if (item.intervalMs !== undefined) result.intervalMs = integer(item.intervalMs, label, 1000, 86400000);
    if (item.family !== undefined) result.family = enumValue(item.family, label, new Set(["v4", "v6", "unknown"]));
    let limit = observedAtMs;
    for (const key of ["lastAt", "lastSuccessAt"]) {
      if (item[key] === undefined) continue;
      const at = timestamp(item[key], label);
      if (at > limit) throw new Error("future carrier sample");
      result[key] = new Date(at).toISOString();
      limit = at;
    }
    for (const item2 of [["rttAvgMs", 120000], ["p95Ms", 120000], ["jitterMs", 120000]]) {
      const valueAtKey = number(item[item2[0]], label + "." + item2[0], 0, item2[1]);
      if (valueAtKey !== undefined) result[item2[0]] = valueAtKey;
    }
    return result;
  });
}

function dns(value) {
  if (value === undefined) return undefined;
  object(value, "dns");
  keys(value, DNS_KEYS, "dns");
  const result = {};
  for (const key of DNS_KEYS) {
    if (value[key] !== undefined) result[key] = enumValue(value[key], "dns." + key, TRI_STATE, "unknown");
  }
  return result;
}

function bot(value) {
  if (value === undefined) return undefined;
  object(value, "bot");
  keys(value, BOT_KEYS, "bot");
  if (!Object.hasOwn(value, "process")) throw new Error("missing process");
  const result = { process: enumValue(value.process, "bot.process", BOT_PROCESS, "unknown") };
  const lastPollAt = timestamp(value.lastPollAt, "bot.lastPollAt");
  if (lastPollAt !== undefined) result.lastPollAt = new Date(lastPollAt).toISOString();
  if (value.lastPollOk !== undefined) {
    if (typeof value.lastPollOk !== "boolean") throw new Error("bot.lastPollOk must be boolean");
    result.lastPollOk = value.lastPollOk;
  }
  const restartCount = integer(value.restartCount, "bot.restartCount", 0, 1000000);
  if (restartCount !== undefined) result.restartCount = restartCount;
  return result;
}

function outlet(value) {
  if (value === undefined) return undefined;
  object(value, "outlet");
  keys(value, OUTLET_KEYS, "outlet");
  const result = {};
  for (const key of OUTLET_CHECKS) {
    if (value[key] !== undefined) result[key] = enumValue(value[key], key, TRI_STATE);
  }
  if (value.state !== undefined) result.state = enumValue(value.state, "outlet.state", HEALTH, "unknown");
  const lastVerifiedAt = timestamp(value.lastVerifiedAt, "outlet.lastVerifiedAt");
  if (lastVerifiedAt !== undefined) result.lastVerifiedAt = new Date(lastVerifiedAt).toISOString();
  if (value.ipv4Only !== undefined) {
    if (typeof value.ipv4Only !== "boolean") throw new Error("outlet.ipv4Only must be boolean");
    result.ipv4Only = value.ipv4Only;
  }
  const dnsValue = dns(value.dns);
  if (dnsValue) result.dns = dnsValue;
  if (Object.keys(result).length === 0) throw new Error("outlet is empty");
  return result;
}

function rejectSensitive(value, label) {
  if (typeof value === "string" && (IPV4.test(value) || UUID.test(value) || URL_OR_TAG.test(value))) throw new Error(label + " contains a sensitive value");
  if (value && typeof value === "object") for (const [key, child] of Object.entries(value)) rejectSensitive(child, label + "." + key);
}

export function normalizeSnapshot(input, source, now = Date.now()) {
  if (!SOURCE_IDS.has(source)) throw new Error("unknown source");
  object(input, "payload");
  keys(input, TOP_KEYS, "payload");
  rejectSensitive(input, "payload");
  if (input.schemaVersion !== SCHEMA_VERSION) throw new Error("unsupported schemaVersion");
  const observedAtMs = timestamp(input.observedAt, "observedAt", false);
  if (observedAtMs > now + MAX_CLOCK_SKEW_MS) throw new Error("observedAt is too far in the future");
  if (observedAtMs < now - 7 * 86400000) throw new Error("observedAt is too old");
  const result = {
    schemaVersion: SCHEMA_VERSION,
    source,
    role: SOURCE_META[source].role,
    observedAt: new Date(observedAtMs).toISOString(),
    health: enumValue(input.health, "health", HEALTH, "unknown"),
  };
  const hostValue = host(input.host);
  const pathValue = path(input.path);
  const carrierValue = carriers(input.carriers, observedAtMs);
  const dnsValue = dns(input.dns);
  const botValue = bot(input.bot);
  const outletValue = outlet(input.outlet);
  if (botValue && source !== "entry_b") throw new Error("bot is only accepted from entry_b");
  if (outletValue && source !== "exit") throw new Error("outlet is only accepted from exit");
  if (input.service !== undefined) result.service = enumValue(input.service, "service", TRI_STATE);
  if (hostValue) result.host = hostValue;
  if (pathValue) result.path = pathValue;
  if (carrierValue) result.carriers = carrierValue;
  if (dnsValue) result.dns = dnsValue;
  if (botValue) result.bot = botValue;
  if (outletValue) result.outlet = outletValue;
  if (![hostValue, pathValue, carrierValue, dnsValue, botValue, outletValue].some(group => group && Object.keys(group).length) && !result.service) throw new Error("snapshot has no metrics");
  if (input.measuredAt !== undefined) {
    keys(object(input.measuredAt, "measuredAt"), TIME_KEYS, "measuredAt");
    result.measuredAt = {};
    for (const [key, value] of Object.entries(input.measuredAt)) {
      const ms = timestamp(value, key, false);
      if (!Object.hasOwn(result, key) || ms > observedAtMs) throw new Error("invalid measurement time");
      result.measuredAt[key] = new Date(ms).toISOString();
    }
  }
  for (const [group, key] of [["bot", "lastPollAt"], ["outlet", "lastVerifiedAt"]]) {
    if (Date.parse(result[group]?.[key]) > Date.parse(result.measuredAt?.[group] || result.observedAt)) throw new Error("future evidence");
  }
  return { snapshot: result, observedAtMs };
}

export function parseRetentionSeconds(env) {
  const days = Number((env && env.RETENTION_DAYS) || DEFAULT_RETENTION_DAYS);
  return Number.isFinite(days) && days >= 1 && days <= 31 ? Math.floor(days * 86400) : DEFAULT_RETENTION_DAYS * 86400;
}

export function parseStaleAfterSeconds(env) {
  const seconds = Number((env && env.STALE_AFTER_SECONDS) || DEFAULT_STALE_AFTER_SECONDS);
  return Number.isFinite(seconds) && seconds >= 60 && seconds <= 86400 ? Math.floor(seconds) : DEFAULT_STALE_AFTER_SECONDS;
}
