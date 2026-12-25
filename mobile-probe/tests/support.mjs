import { readFileSync } from "node:fs";
import { randomBytes } from "node:crypto";
import { DatabaseSync } from "node:sqlite";
import { handleRequest } from "../src/worker.js";
import { SOURCE_META } from "../src/contract.js";

export const now = Date.parse("2026-12-23T00:00:00.000Z");
const migration = readFileSync(new URL("../migrations/0001_init.sql", import.meta.url), "utf8");
const random = () => randomBytes(24).toString("hex");

export function sandbox() {
  const sql = new DatabaseSync(":memory:");
  sql.exec(migration);
  const DB = {
    prepare(query) {
      const statement = sql.prepare(query);
      return { statement, args: [], bind(...args) { this.args = args; return this; } };
    },
    async batch(statements) {
      sql.exec("BEGIN");
      try {
        const result = statements.map(({ statement, args }) => statement.columns().length
          ? { results: statement.all(...args) } : { meta: statement.run(...args) });
        sql.exec("COMMIT");
        return result;
      } catch (error) {
        sql.exec("ROLLBACK");
        throw error;
      }
    },
  };
  const ASSETS = { fetch(request) {
    const path = new URL(request.url).pathname;
    const type = path.endsWith(".js") ? "text/javascript" : path.endsWith(".css") ? "text/css" : "text/html";
    return new Response(readFileSync(new URL("../public" + (path === "/" ? "/index.html" : path), import.meta.url)),
      { headers: { "Content-Type": type + "; charset=utf-8" } });
  } };
  const env = { DB, ASSETS, VIEWER_TOKEN: random() };
  for (const source of Object.values(SOURCE_META)) env[source.tokenEnv] = random();
  const send = (source, payload, at = now, token = env[SOURCE_META[source]?.tokenEnv]) => handleRequest(
    request("/api/v1/report/" + source, { method:"POST", headers:auth(token), body:JSON.stringify(payload) }), env, "ingest", at);
  const read = async (at = now, window = "15m") => {
    const response = await handleRequest(request("/api/v1/snapshot?window=" + window,
      { headers: { "X-Probe-Viewer":env.VIEWER_TOKEN } }), env, "viewer", at);
    if (!response.ok) throw new Error("read failed " + response.status);
    return response.json();
  };
  return { env, sql, send, read };
}
export function request(path, init = {}) { return new Request("https://probe.invalid" + path, init); }
export function auth(token) { return { Authorization:"Bearer " + token, "Content-Type":"application/json" }; }
export function sample(source = "entry_a", at = now) {
  const observedAt = new Date(at).toISOString();
  return {
    schemaVersion:1, observedAt, health:"ok", service:"ok",
    host:{ cpuPct:20, memoryPct:35, diskPct:23, rxMbps:12.5, txMbps:3.5, tcpRetransmitPct:0.2 },
    path:{ tcp443:{ok:true,latencyMs:131}, proxy204:{ok:true,latencyMs:212}, ipv4:{ok:true}, ipv6:{ok:false}, egress:"match" },
    ...(source !== "exit" ? { carriers:["telecom","unicom","mobile"].map((id, i) => ({
      id, success: i === 1 ? 14 : 15, tested:15, planned:15, rttAvgMs:120 + i, p95Ms:[131,178,154][i],
      jitterMs:2.1+i, lastAt:observedAt, lastSuccessAt:observedAt, family:"v4", intervalMs:60000,
    })) } : {}),
    ...(source === "entry_b" ? { bot:{ process:"running", restartCount:0 } } : {}),
    ...(source === "exit" ? { dns:{ dot:"ok", doh:"ok", failover:"unknown" },
      outlet:{ state:"ok", lastVerifiedAt:observedAt, ipv4Only:true, tcp:"ok", udp:"ok", sourcePolicy:"unknown" } } : {}),
  };
}
