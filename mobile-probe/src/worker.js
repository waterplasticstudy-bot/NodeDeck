import {
  MAX_BODY_BYTES, SCHEMA_VERSION, SOURCE_META, WINDOWS,
  normalizeSnapshot, parseRetentionSeconds, parseStaleAfterSeconds, sourceMeta,
} from "./contract.js";

const encoder = new TextEncoder();
const security = {
  "Cache-Control": "no-store, max-age=0",
  "Content-Security-Policy": "default-src 'none'; style-src 'self'; script-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'",
  "Referrer-Policy": "no-referrer",
  "X-Content-Type-Options": "nosniff",
  "X-Frame-Options": "DENY",
  "Permissions-Policy": "camera=(), microphone=(), geolocation=()",
};
const assets = new Set(["/", "/app.css", "/app.js", "/status.js"]);

function json(body, status = 200) {
  return new Response(JSON.stringify(body), { status, headers: { ...security, "Content-Type": "application/json; charset=utf-8" } });
}

async function authorized(env, key, actual) {
  const expected = env[key];
  if (typeof expected !== "string" || !/^[!-~]{16,512}$/.test(expected) || !actual || actual.length > 512) return false;
  // Fail closed when two roles have accidentally been configured with the same secret.
  const roles = ["VIEWER_TOKEN", ...Object.values(SOURCE_META).map(item => item.tokenEnv)];
  if (roles.some(role => role !== key && env[role] === expected)) return false;
  const [left, right] = await Promise.all([expected, actual].map(async value =>
    new Uint8Array(await crypto.subtle.digest("SHA-256", encoder.encode(value)))));
  let difference = 0;
  for (let index = 0; index < left.length; index++) difference |= left[index] ^ right[index];
  return difference === 0;
}

async function readBody(request) {
  if (Number(request.headers.get("Content-Length")) > MAX_BODY_BYTES) throw new RangeError();
  const reader = request.body?.getReader();
  if (!reader) throw new SyntaxError();
  const buffer = new Uint8Array(MAX_BODY_BYTES);
  let used = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      if (used + value.byteLength > buffer.length) {
        void reader.cancel().catch(() => {});
        throw new RangeError();
      }
      buffer.set(value, used);
      used += value.byteLength;
    }
  } finally {
    reader.releaseLock();
  }
  return JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(buffer.subarray(0, used)));
}

async function report(request, env, source, now) {
  const meta = sourceMeta(source);
  const token = /^Bearer ([^\s]+)$/.exec(request.headers.get("Authorization") || "")?.[1];
  if (!meta || !await authorized(env, meta.tokenEnv, token)) return json({ error: "unauthorized" }, 401);
  if (!/^application\/json(?:\s*;|$)/i.test(request.headers.get("Content-Type") || "")) return json({ error: "content_type_required" }, 415);
  let input, normalized;
  try { input = await readBody(request); }
  catch (error) { return json({ error: "invalid_body" }, error instanceof RangeError ? 413 : 400); }
  try { normalized = normalizeSnapshot(input, source, now); }
  catch { return json({ error: "invalid_snapshot" }, 422); }
  const cutoff = now - parseRetentionSeconds(env) * 1000;
  if (normalized.observedAtMs < cutoff) return json({ error: "outside_retention" }, 422);
  const args = [source, normalized.observedAtMs, now, JSON.stringify(normalized.snapshot)];
  const [, latest] = await env.DB.batch([
    env.DB.prepare("INSERT OR IGNORE INTO probe_snapshots (source, observed_at_ms, received_at_ms, payload_json) VALUES (?, ?, ?, ?)").bind(...args),
    env.DB.prepare("INSERT INTO probe_latest (source, observed_at_ms, received_at_ms, payload_json) VALUES (?, ?, ?, ?) ON CONFLICT(source) DO UPDATE SET observed_at_ms = excluded.observed_at_ms, received_at_ms = excluded.received_at_ms, payload_json = excluded.payload_json WHERE excluded.observed_at_ms > probe_latest.observed_at_ms").bind(...args),
    env.DB.prepare("DELETE FROM probe_snapshots WHERE observed_at_ms < ?").bind(cutoff),
    env.DB.prepare("DELETE FROM probe_latest WHERE observed_at_ms < ?").bind(cutoff),
  ]);
  return json({ ok: true, source, accepted: latest.meta.changes > 0, observedAt: normalized.snapshot.observedAt });
}

// Older or damaged stored rows must pass the same allowlist as new reports.
// Never return raw database JSON, including when just one source is invalid.
function readRow(row, source, now, cutoff, staleMs) {
  const meta = SOURCE_META[source];
  const empty = { source, label: meta.label, title: meta.title, role: meta.role, status: "no_data", stale: true, data: null };
  if (!row || row.observed_at_ms < cutoff) return empty;
  try {
    if (!Number.isSafeInteger(row.received_at_ms) || row.received_at_ms > now || row.received_at_ms <= 0 ||
        typeof row.payload_json !== "string" || row.payload_json.length > MAX_BODY_BYTES) throw new Error();
    const { source: claimed, role, ...raw } = JSON.parse(row.payload_json);
    if (claimed !== source || role !== meta.role) throw new Error();
    const { snapshot: data, observedAtMs } = normalizeSnapshot(raw, source, row.received_at_ms);
    if (observedAtMs !== row.observed_at_ms) throw new Error();
    const age = now - Math.min(observedAtMs, row.received_at_ms);
    return { ...empty, status: "ok", stale: age > staleMs, ageSeconds: Math.floor(age / 1000),
      observedAt: data.observedAt, receivedAt: new Date(row.received_at_ms).toISOString(), data };
  } catch {
    return { ...empty, status: "invalid" };
  }
}

// Read one real sample per time bucket. The index bounds scans by source and
// time, with at most 97 returned rows per source for the longest window.
const historySql = "SELECT s.source, s.observed_at_ms, s.received_at_ms, s.payload_json FROM probe_snapshots s JOIN " +
  "(SELECT source, MAX(observed_at_ms) AS observed_at_ms FROM probe_snapshots " +
  "WHERE source IN ('entry_a','entry_b','exit') AND observed_at_ms > ? AND observed_at_ms <= ? " +
  "GROUP BY source, CAST(observed_at_ms / ? AS INTEGER)) b USING(source, observed_at_ms) ORDER BY s.observed_at_ms";

function point(entry) {
  const data = entry.data;
  if (!data) return null;
  const { rxMbps, txMbps, tcpRetransmitPct } = data.host || {};
  const hostAt = data.measuredAt?.host || data.observedAt;
  const time = Date.parse(data.observedAt);
  const p95 = (data.carriers || []).filter(row => row.success && row.p95Ms !== undefined);
  // Reuse the same rolling TCP attempt counters, without counting missing checks as failures.
  const tested = (data.carriers || []).filter(row => row.tested > 0);
  return {
    time, hostTime: Date.parse(hostAt), rxMbps, txMbps, tcpRetransmitPct,
    p95: p95.map(row => [row.id, row.p95Ms, Date.parse(row.lastAt || data.observedAt)]),
    failurePct: tested.map(row => [row.id, 100 * (row.tested - row.success) / row.tested, Date.parse(row.lastAt || data.observedAt)]),
    restartCount: data.bot?.restartCount, botTime: Date.parse(data.measuredAt?.bot || data.observedAt),
    health: data.health,
  };
}

async function snapshot(env, now, window) {
  if (window !== null && !Object.hasOwn(WINDOWS, window)) return json({ error: "invalid_window" }, 400);
  const staleAfterSeconds = parseStaleAfterSeconds(env);
  const cutoff = now - parseRetentionSeconds(env) * 1000;
  const [minutes, step] = WINDOWS[window] || [];
  const since = now - minutes * 60000;
  const statements = [env.DB.prepare("SELECT source, observed_at_ms, received_at_ms, payload_json FROM probe_latest WHERE source IN ('entry_a','entry_b','exit')")];
  if (window) statements.push(env.DB.prepare(historySql).bind(since, now, step * 60000));
  const [latest, history] = await env.DB.batch(statements);
  const sources = Object.keys(SOURCE_META).map(source => {
    const decode = row => readRow(row, source, now, cutoff, staleAfterSeconds * 1000);
    const entry = decode(latest.results.find(row => row.source === source));
    if (history) entry.history = history.results.filter(row => row.source === source).map(decode).map(point).filter(Boolean);
    return entry;
  });
  return json({ schemaVersion: SCHEMA_VERSION, generatedAt: new Date(now).toISOString(), staleAfterSeconds, sources,
    ...(window && { window, since, stepMs: step * 60000 }) });
}

export async function handleRequest(request, env, scope, now = Date.now()) {
  const url = new URL(request.url);
  const path = url.pathname;
  try {
    if (scope === "viewer" && request.method === "GET") {
      if (assets.has(path)) {
        const asset = await env.ASSETS.fetch(request);
        const headers = new Headers(asset.headers);
        for (const [name, value] of Object.entries(security)) headers.set(name, value);
        return new Response(asset.body, { status: asset.status, headers });
      }
      if (path === "/api/v1/snapshot") {
        if (!await authorized(env, "VIEWER_TOKEN", request.headers.get("X-Probe-Viewer"))) return json({ error: "unauthorized" }, 401);
        return await snapshot(env, now, url.searchParams.get("window"));
      }
    }
    if (scope === "ingest" && request.method === "POST") {
      const match = /^\/api\/v1\/report\/([^/]+)$/.exec(path);
      if (match) return await report(request, env, match[1], now);
    }
    return json({ error: "Not found" }, 404);
  } catch {
    return json({ error: "storage_unavailable" }, 503);
  }
}

export default { fetch: (request, env) => handleRequest(request, env, "viewer") };
