/** Optional browser acceptance with a disposable profile and all requests intercepted in memory. */
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { handleRequest } from "../src/worker.js";
import { sample, sandbox, now } from "./support.mjs";
const { chromium } = createRequire(import.meta.url)("playwright");
const { send, env, sql } = sandbox();
for (const name of ["entry_a", "entry_b", "exit"]) await send(name, sample(name));
const browser = await chromium.launch({ channel:process.env.PROBE_BROWSER || "chrome", headless:true });
try {
  const context = await browser.newContext({ viewport:{width:390,height:844}, serviceWorkers:"block" });
  const page = await context.newPage();
  const errors = [], traffic = [];
  let reads = 0, offline = false, at = now;
  page.setDefaultTimeout(4000);
  page.on("pageerror", error => errors.push(error.name));
  await context.route("**/*", async route => {
    const req = route.request();
    const url = new URL(req.url());
    if (url.origin !== "https://probe.invalid" || req.method() !== "GET") {
      traffic.push("unexpected");
      return route.abort();
    }
    if (url.pathname === "/api/v1/snapshot") {
      reads++;
      if (offline) return route.abort();
    }
    const response = await handleRequest(new Request(url, { headers:req.headers() }), env, "viewer", at);
    await route.fulfill({ status:response.status, headers:Object.fromEntries(response.headers), body:await response.text() });
  });
  await page.goto("https://probe.invalid/");
  const input = page.locator("#viewer-token");
  await input.waitFor();
  assert.equal(reads,0);
  await input.fill("invalid");
  await input.press("Enter");
  await page.getByText(/凭据无效/).waitFor();
  assert.equal(await page.locator("article").count(),0);
  await input.fill(env.VIEWER_TOKEN);
  await input.press("Enter");
  await page.locator("#entry_a").waitFor();
  assert.equal(await page.locator("article").count(),4);
  assert.equal(await input.inputValue(),"");
  assert.ok(!await page.content().then(text => text.includes(env.VIEWER_TOKEN)));
  for (const id of ["entry_a","entry_b","exit"]) {
    const panel = page.locator("#" + id);
    assert.equal(await panel.locator(".resource").count(),4);
    assert.equal(await panel.locator(".meter i").count(),80);
    assert.equal(await panel.locator(".cpu .filled").count(),4);
    assert.equal(await panel.locator(".traffic > div").count(),3);
    assert.equal(await panel.locator(".network").count(),id === "exit" ? 0 : 3);
    assert.equal(await panel.locator(".history").count(),id === "exit" ? 1 : 7);
    if (id === "exit") continue;
    assert.deepEqual(await panel.locator(".family").allTextContents(),["V4"]);
    assert.equal(await panel.locator(".unicom").textContent(),"联通 93.3%");
    assert.equal(await panel.locator(".network .history i").count(),90);
    assert.equal(await panel.locator(".network [data-level=empty]").count(),84);
    assert.equal(await panel.locator(".network strong[data-level=red]").textContent(),"6.7%");
  }
  await page.locator("#entry_a summary").first().focus();
  await page.keyboard.press("Enter");
  for (const width of [320,360,390,430,731,768,1024]) {
    await page.setViewportSize({width,height:844});
    for (const colorScheme of ["light","dark"]) {
      await page.emulateMedia({colorScheme});
      assert.equal(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth),false);
      assert.deepEqual(await page.evaluate(() => Array.from(document.querySelectorAll(".transfer,.reading,.resource,.network,.tags"))
        .filter(el => el.scrollWidth > el.clientWidth + 1).map(el => el.className)), []);
      assert.equal(await page.locator("#entry_a").evaluate(el => getComputedStyle(el).boxShadow),"none");
      assert.equal(await page.locator("#entry_b details").evaluate(el => el.open),false);
    }
  }
  for (const label of ["1 小时","24 小时","15 分钟"]) {
    await page.getByRole("button",{name:label,exact:true}).click();
    await page.locator("#refresh:enabled").waitFor();
    assert.equal(await page.locator("#entry_a details").first().getAttribute("open"),"");
  }
  at += 360_000;
  await page.locator("#refresh").click();
  await page.locator("#bot .badge").getByText("未知").waitFor();
  assert.deepEqual(await page.locator("#entry_b .resource strong").allTextContents(),["—","—","—","—"]);
  assert.equal(await page.locator("#entry_b .family").count(),0);
  assert.equal(await page.locator("#entry_b .network strong[data-level=empty]").count(),6);
  assert.equal(await page.locator("#entry_b .network .history i:last-child[data-level=empty]").count(),6);
  assert.equal(await page.locator("#entry_b .network .history i:not([data-level=empty])").count(),6);
  await send("entry_b",sample("entry_b",at),at);
  const before = reads;
  await page.evaluate(() => {
    Object.defineProperty(document,"hidden",{value:true,configurable:true});
    document.dispatchEvent(new Event("visibilitychange"));
    document.querySelector("#refresh").click();
  });
  assert.equal(reads,before);
  await page.evaluate(() => {
    delete document.hidden;
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await page.locator("#bot .badge").getByText("运行中").waitFor();
  assert.equal(reads,before+1);
  offline = true;
  await page.locator("#refresh").click();
  await page.locator("#notice").getByText(/读取失败/).waitFor();
  assert.equal(await page.locator("article").count(),0);
  offline = false;
  await page.locator("#refresh").click();
  await page.locator("#entry_a").waitFor();
  await page.locator("#logout").click();
  await input.waitFor();
  assert.equal(await page.locator("article").count(),0);
  assert.equal(await page.evaluate(() => sessionStorage.length),0);
  assert.deepEqual(traffic,[]);
  assert.deepEqual(errors,[]);
  console.log("Browser OK: login, 14 layouts, segmented meters, carrier gaps, keyboard, 3 windows, stale, visibility, network recovery, logout, intercepted reads", reads);
} finally {
  await browser.close();
  sql.close();
}
