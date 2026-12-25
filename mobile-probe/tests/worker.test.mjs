import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import viewer, { handleRequest } from "../src/worker.js";
import ingest from "../src/ingest.js";
import { MAX_BODY_BYTES, SOURCE_META } from "../src/contract.js";
import { auth, now, request, sample, sandbox } from "./support.mjs";
import {
  badge, botStatus, currentCarrier, diagnosis, formatRate, heat, historySlots, pathText, segmentCount, visiblePeak,
} from "../public/status.js";

test("viewer serves static assets with restrictive headers, without a data or command surface", async () => {
  const { env } = sandbox();
  for (const path of ["/", "/app.js", "/status.js", "/app.css"]) {
    const response = await viewer.fetch(request(path), env);
    assert.equal(response.status, 200);
    assert.match(response.headers.get("Content-Security-Policy"), /script-src 'self'/);
    assert.equal(response.headers.get("X-Frame-Options"), "DENY");
    assert.match(response.headers.get("Cache-Control"), /no-store/);
    const body = await response.text();
    assert.doesNotMatch(body, /innerHTML|insertAdjacentHTML|document.write|eval\(|INGEST_TOKEN/);
    if (path === "/") assert.match(body, /id="auth"/);
  }
  for (const worker of [viewer, ingest]) {
    assert.equal((await worker.fetch(request("/api/v1/admin/delete", {method:"POST"}), env)).status, 404);
  }
  for (const config of ["wrangler.toml","wrangler.ingest.toml"]) {
    const text = readFileSync(new URL("../" + config, import.meta.url), "utf8");
    assert.match(text, /workers_dev = false/);
    assert.match(text, /preview_urls = false/);
  }
});

test("worker entry points and per-source tokens cannot be interchanged", async () => {
  const { env, send } = sandbox();
  const get = request("/api/v1/snapshot", {headers:{"X-Probe-Viewer":env.VIEWER_TOKEN}});
  assert.equal((await ingest.fetch(get, env)).status, 404);
  assert.equal((await ingest.fetch(request("/"), env)).status, 404);
  assert.equal((await viewer.fetch(request("/api/v1/report/entry_a", {method:"POST",headers:auth(env.ENTRY_A_INGEST_TOKEN)}), env)).status, 404);
  assert.equal((await viewer.fetch(request("/api/v1/snapshot"), env)).status, 401);
  for (const [source, meta] of Object.entries(SOURCE_META)) {
    assert.equal((await viewer.fetch(request("/api/v1/snapshot", {headers:{"X-Probe-Viewer":env[meta.tokenEnv]}}), env)).status, 401);
    assert.equal((await send(source, sample(source), now, env.VIEWER_TOKEN)).status, 401);
    for (const other of Object.values(SOURCE_META)) {
      if (other !== meta) assert.equal((await send(source, sample(source), now, env[other.tokenEnv])).status, 401);
    }
  }
  env.ENTRY_B_INGEST_TOKEN = env.ENTRY_A_INGEST_TOKEN;
  assert.equal((await send("entry_a", sample())).status, 401);
  assert.equal((await send("constructor", sample())).status, 401);
});

test("invalid, oversized and chunked bodies fail before any write", async () => {
  const {env, sql} = sandbox();
  const post = (body, headers=auth(env.ENTRY_A_INGEST_TOKEN)) => handleRequest(request("/api/v1/report/entry_a",
    { method:"POST", headers, body, duplex:"half" }), env, "ingest", now);
  assert.equal((await post("{}", { Authorization:"Bearer " + env.ENTRY_A_INGEST_TOKEN })).status, 415);
  assert.equal((await post("{")).status, 400);
  assert.equal((await post("x".repeat(MAX_BODY_BYTES+1))).status, 413);
  let cancelled = false;
  const stream = new ReadableStream({ pull(c) { c.enqueue(new Uint8Array(17000)); }, cancel() { cancelled = true; } });
  assert.equal((await post(stream)).status, 413);
  assert.ok(cancelled);
  assert.equal(sql.prepare("SELECT count(*) n FROM probe_latest").get().n, 0);
});

test("bad fields, mixed roles, malformed dates and missing evidence are not stored or echoed", async () => {
  const { send } = sandbox();
  for (const change of [{ "private-test-key":true }, { host:{ publicIp:"203.0.113.10" } },
    { bot:{ process:"running" } }, { outlet:{ state:"ok" } }, { schemaVersion:true },
    { observedAt:"2026-12-23" }, { observedAt:"2026-11-31T00:00:00Z" },
    { measuredAt:{host:"2026-12-23T00:00:01Z"} }, { carriers:[{id:"mobile", success:3, tested:2}] },
    { path:{ipv4:{ok:"yes"}} }, { service:"<b>ok</b>" }, { dns:{ dot:"1.2.3.4" } }]) {
    const response = await send("entry_a",{ ...sample(), ...change });
    assert.equal(response.status, 422);
    assert.deepEqual(await response.json(), {error:"invalid_snapshot"});
  }
  assert.equal((await send("entry_a",{schemaVersion:1, observedAt:sample().observedAt, host:{}})).status,422);
});

test("shared Rust cache projection survives the Python and Worker wire boundary", async () => {
  const body = JSON.parse(readFileSync(new URL("./cache.json",import.meta.url),"utf8"));
  const {send, read} = sandbox();
  assert.equal((await send("entry_b",body)).status,200);
  const stored = (await read()).sources[1].data;
  assert.deepEqual(stored,{...body,source:"entry_b",role:SOURCE_META.entry_b.role});
});

test("all three roles round-trip through real SQLite using the migration and production SQL", async () => {
  const { send, read } = sandbox();
  assert.ok((await read()).sources.every(row => row.status === "no_data"));
  for (const source of Object.keys(SOURCE_META)) {
    const response = await send(source, sample(source));
    assert.equal(response.status, 200);
    assert.equal((await response.json()).accepted, true);
  }
  const snap = await read();
  for (const row of snap.sources) {
    assert.equal(row.stale,false);
    assert.deepEqual(row.data,{ ...sample(row.source), source:row.source, role:SOURCE_META[row.source].role });
    assert.equal(row.history.length,1);
  }
  assert.equal(diagnosis(snap)[1],"good");
  assert.equal(botStatus(snap.sources[1], snap).poll,"轮询未核验");
});

test("a six-minute interruption is isolated, duplicate and delayed reports cannot renew stale data, new data recovers", async () => {
  const { send, read } = sandbox();
  for (let minute=0; minute<=36; minute++) {
    const at = now + minute * 60000;
    if (minute <= 30) await send("entry_b",sample("entry_b",at),at);
    await send("entry_a",sample("entry_a",at),at);
    if (minute % 2 === 0) await send("exit",sample("exit",at),at);
  }
  const last = now+30*60000, at = now+36*60000;
  assert.equal((await read(last+300000)).sources[1].stale,false);
  assert.equal((await read(last+300001)).sources[1].stale,true);
  for (const time of [last, last-60000]) assert.equal((await (await send("entry_b",sample("entry_b",time),at)).json()).accepted,false);
  const snap = await read(at,"1h");
  assert.deepEqual(snap.sources.map(row => row.stale), [false,true,false]);
  assert.deepEqual(snap.sources.map(row => row.history.length), [37,31,19]);
  assert.equal(snap.sources[1].receivedAt,new Date(last).toISOString());
  assert.equal(botStatus(snap.sources[1],snap).process,"未知");
  await send("entry_b",sample("entry_b",at),at);
  assert.equal((await read(at)).sources[1].stale,false);
  assert.equal((await read(at)).sources[0].history.length,15);
});

test("stored rows are revalidated on latest and history reads, with no raw fallback", async () => {
  const {send, read, sql} = sandbox();
  await send("entry_a",sample());
  await send("entry_b",sample("entry_b"));
  for (const table of ["probe_latest","probe_snapshots"]) {
    sql.prepare("UPDATE " + table + " SET payload_json = json_set(payload_json, '$.host.log', 'private-test') WHERE source='entry_a'").run();
  }
  const snap = await read();
  assert.equal(snap.sources[0].status,"invalid");
  assert.equal(snap.sources[0].data,null);
  assert.equal(snap.sources[0].history.length,0);
  assert.equal(snap.sources[1].status,"ok");
  assert.doesNotMatch(JSON.stringify(snap),/private-test/);
});

test("expired rows disappear even when reporting stops, and are pruned by the next write", async () => {
  const {send,read,sql} = sandbox();
  await send("entry_b",sample("entry_b"));
  const at = now + 8 * 86400000;
  assert.equal((await read(at)).sources[1].status,"no_data");
  await send("entry_a",sample("entry_a",at),at);
  for (const table of ["probe_latest","probe_snapshots"]) assert.equal(sql.prepare("SELECT count(*) n FROM " + table).get().n,1);
});

test("invalid windows are bounded and operational failures do not disclose database errors", async () => {
  const {env,sql} = sandbox();
  const get = key => viewer.fetch(request("/api/v1/snapshot?window="+key,{headers:{"X-Probe-Viewer":env.VIEWER_TOKEN}}),env);
  assert.equal((await get("year")).status,400);
  sql.close();
  const response = await get("15m");
  assert.equal(response.status,503);
  assert.deepEqual(await response.json(),{error:"storage_unavailable"});
});

test("healthy service is independent of polling, stale evidence and throughput", async () => {
  const {send,read} = sandbox();
  const entryB = sample("entry_b");
  entryB.host.rxMbps = 9999;
  entryB.bot.process = "stopped";
  entryB.measuredAt = {bot:new Date(now-301000).toISOString()};
  await send("entry_b",entryB);
  const snap = await read(), entry = snap.sources[1];
  assert.equal(badge(entry,snap)[1],"good");
  assert.equal(botStatus(entry,snap).process,"未知");
  entry.data.measuredAt.bot = entry.observedAt;
  assert.equal(botStatus(entry,snap).process,"已停止");
  entry.data.bot = {process:"running",lastPollOk:true};
  assert.equal(botStatus(entry,snap).poll,"轮询未核验");
  entry.data.bot.lastPollAt = entry.observedAt;
  assert.equal(botStatus(entry,snap).poll,"最近轮询成功");
  assert.equal(pathText({tcp443:{ok:true}}),"全程未测");
});

test("path failures, mismatch, stale evidence and DNS failures remain distinct", async () => {
  const {send,read} = sandbox();
  for (const source of Object.keys(SOURCE_META)) await send(source,sample(source));
  const snap = await read(), [entryA, entryB, exit] = snap.sources;
  entryA.data.path.proxy204.ok = false;
  assert.match(diagnosis(snap)[0], /优先检查 Entry A/);
  entryB.data.path.proxy204.ok = false;
  assert.match(diagnosis(snap)[0], /原因待查/);
  exit.data.dns.dot = "failed";
  assert.match(diagnosis(snap)[0], /疑似共用出口/);
  entryA.data.measuredAt = {path:new Date(now-150000).toISOString()};
  assert.match(diagnosis(snap)[0], /时间不同/);
  delete entryA.data.measuredAt;
  exit.stale = true;
  assert.match(diagnosis(snap)[0], /原因待查/);
  entryA.data.path.egress = "mismatch";
  assert.match(diagnosis(snap)[0], /出口不符/);
  exit.stale = false;
  assert.equal(badge(exit,snap)[0],"分项异常");
  delete exit.data.dns;
  exit.data.outlet.tcp = "failed";
  exit.data.outlet.lastVerifiedAt = new Date(now - 301000).toISOString();
  assert.notEqual(badge(exit,snap)[0],"分项异常");
});

test("resource bars and heat colors keep zero, missing measurements and thresholds distinct", () => {
  assert.deepEqual([undefined,NaN,-1,0,0.5,5,5.1,99,110].map(segmentCount), [0,0,0,0,1,1,2,20,20]);
  assert.deepEqual([undefined,0,100,180,250,350].map(n => heat(n,"p95")), ["empty","green","lime","gold","orange","red"]);
  assert.deepEqual([null,0,1,3,5].map(n => heat(n,"failurePct")), ["empty","green","gold","orange","red"]);
});

test("current and historical TCP readings use the same attempted counts, never planned or missing attempts", async () => {
  const { send,read,sql } = sandbox();
  const entryB = sample("entry_b");
  entryB.carriers = [
    {id:"telecom", success:3, tested:4, planned:15, p95Ms:136, jitterMs:2, family:"v4"},
    {id:"unicom", success:0, tested:4, planned:15, p95Ms:999},
    {id:"mobile", success:0, tested:0, planned:15},
  ];
  assert.equal((await send("entry_b",entryB)).status,200);
  const snap = await read(), row = snap.sources[1];
  assert.deepEqual(currentCarrier(row,snap,"telecom"), {family:"v4", p95:136, jitter:2, successPct:75, failurePct:25});
  assert.equal(currentCarrier(row,snap,"unicom").failurePct,100);
  assert.equal(currentCarrier(row,snap,"unicom").p95,undefined);
  assert.equal(currentCarrier(row,snap,"mobile").failurePct,undefined);
  assert.deepEqual(row.history[0].failurePct,[["telecom",25,now],["unicom",100,now]]);
  assert.deepEqual(row.history[0].p95,[["telecom",136,now]]);
  assert.equal(historySlots(row,snap,"p95","unicom").at(-1),null);
  assert.equal(historySlots(row,snap,"failurePct","unicom").at(-1).value,100);
  assert.equal(historySlots(row,snap,"failurePct","mobile").at(-1),null);
  row.data.carriers[0].lastAt = new Date(now - 301000).toISOString();
  assert.deepEqual(currentCarrier(row,snap,"telecom"),{});
  row.stale = true;
  assert.deepEqual(currentCarrier(row,snap,"unicom"),{});
  sql.close();
});

test("the two heat rows use measurement time, leave gaps and keep the worst visible sample per interval", async () => {
  const { send,read,sql } = sandbox();
  for (const minute of [15,8,7,6,2,1,0]) {
    const stamp = now - minute*60000;
    const report = sample("entry_a",stamp);
    report.carriers[0].lastAt = report.carriers[0].lastSuccessAt =
      new Date(minute >= 6 && minute <= 8 ? now - 8*60000 : stamp).toISOString();
    if (minute === 1) {
      report.health = "error";
      report.carriers[0].p95Ms = 410;
      report.carriers[0].success = 9;
    }
    assert.equal((await send("entry_a",report,stamp)).status,200);
  }
  const short = await read(), long = await read(now,"1h");
  const points = historySlots(short.sources[0],short,"p95","telecom");
  assert.equal(points.length,15);
  assert.deepEqual(points.flatMap((point,i) => point ? [i] : []),[6,12,13,14]);
  assert.equal(historySlots(short.sources[0],short,"reports").filter(Boolean).length,6);
  for (const [kind, worst] of [["reports","error"],["p95",410],["failurePct",40]]) {
    const slots = historySlots(long.sources[0],long,kind,"telecom");
    assert.equal(slots.length,20);
    assert.deepEqual(slots.at(-1),{time:now-60000,value:worst});
  }
  sql.close();
});

test("throughput peaks use the host timestamp and do not create zeroes in empty windows", () => {
  assert.deepEqual([undefined,0,0.000001,0.001,0.04,1,417,1500].map(formatRate), [
    ["—",""],["0","Mbps"],["<0.01","Kbps"],["1","Kbps"],["40","Kbps"],["1","Mbps"],["417","Mbps"],["1.5","Gbps"],
  ]);
  const snap = {generatedAt:new Date(now).toISOString(),since:now-900000};
  const row = { history:[{hostTime:snap.since,rxMbps:600},{hostTime:now+1,rxMbps:999}] };
  assert.equal(visiblePeak(row,snap,"rxMbps"),undefined);
  row.history.push({hostTime:now-60000,rxMbps:0,txMbps:402},{hostTime:now,txMbps:10});
  assert.equal(visiblePeak(row,snap,"rxMbps"),0);
  assert.equal(visiblePeak(row,snap,"txMbps"),402);
});
