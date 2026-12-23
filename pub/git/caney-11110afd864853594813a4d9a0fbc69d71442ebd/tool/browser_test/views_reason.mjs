// Why a page got no views, as the app reads it: the page is started in a real browser in each way the bootstrap decides, and the
// reason it leaves (`window.caneyViewsReason`) and the one `AppWindows.webFallback` gives are read back. The page is `app/` (build it
// first), served as it is, except where a case says what it changes.
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node views_reason.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`), and `CANEY_DRIVER=webdriver` drives Safari over
// WebDriver classic (`webdriver.mjs`), instead of Chrome or Edge over the DevTools protocol (`cdp.mjs`). The exit code is 1 when
// any item failed.
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";

import { NotMeasurable } from "./bidi.mjs";

const DRIVERS = { cdp: "./cdp.mjs", bidi: "./bidi.mjs", webdriver: "./webdriver.mjs" };
const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_DRIVER: driver = "cdp" } = process.env;
if (!DRIVERS[driver]) throw new Error(`unknown CANEY_DRIVER: ${driver}`);
const { launch } = await import(DRIVERS[driver]);
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };

// What the server changes for the case being run.
let variant = {};
const server = http.createServer((request, response) => {
  const name = decodeURIComponent(new URL(request.url, "http://x").pathname).replace(/^\/+/, "") || "index.html";
  if (name === "framed.html") {
    response.writeHead(200, { "content-type": "text/html" }).end('<!doctype html><iframe src="/index.html" style="width:900px;height:600px"></iframe>');
    return;
  }
  const file = path.join(path.resolve(pageDir), name);
  let body = file.startsWith(path.resolve(pageDir)) && existsSync(file) ? readFileSync(file) : null;
  if (!body) {
    response.writeHead(404).end();
    return;
  }
  // Replaces the app's `caneyStart(...)` call for a case that tests options or a bootstrap without caney.
  if (name === "flutter_bootstrap.js" && (variant.call || variant.withoutCaney)) {
    const text = body.toString("utf8");
    const call = /caneyStart\([^;]*\);/;
    if (!call.test(text)) throw new Error("the bootstrap changed: the case cannot replace its caneyStart() call");
    const replacement = variant.withoutCaney
      ? `_flutter.loader.load({\n  onEntrypointLoaded: async (initializer) => {\n    const engine = await initializer.initializeEngine({ multiViewEnabled: false });\n    await engine.runApp();\n  },\n});`
      : variant.call;
    body = Buffer.from(text.replace(call, replacement));
  }
  if (name === "flutter_bootstrap.js" && !variant.withoutCaney) body = Buffer.from(body.toString("utf8").replace(/caneyStart\(\{?/, (open) => (open.endsWith("{") ? 'caneyStart({ engineFiles: "cdn", ' : 'caneyStart({ engineFiles: "cdn" }')));
  response.writeHead(200, { "content-type": TYPES[path.extname(name)] ?? "application/octet-stream", "cache-control": "no-store" });
  response.end(body);
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

const work = mkdtempSync(path.join(tmpdir(), "caney-views-reason-"));
let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  chrome?.kill();
  process.exit(1);
}, 300_000);

const cases = [
  { item: "a measured browser starts views: the page says views and the app reads none", expect: { reason: "views", multiView: true, fallback: null, available: true } },
  { item: "with engines naming none, the browser starts without views, open refuses unavailable and the app reads engine", variant: { call: "caneyStart({ engines: [] });" }, clickOpen: true, expect: { reason: "engine", multiView: false, fallback: "engine", available: false } },
  { item: "?caney_windows=views starts views whatever engines says", variant: { call: "caneyStart({ engines: [] });" }, url: "/index.html?caney_windows=views", expect: { reason: "views", multiView: true, fallback: null, available: true } },
  { item: "?caney_windows=copies is an ordinary address: a measured browser starts views", url: "/index.html?caney_windows=copies", expect: { reason: "views", multiView: true, fallback: null, available: true } },
  { item: "in a frame, open refuses unavailable and the app reads frame", url: "/framed.html", framed: true, clickOpen: true, expect: { reason: "frame", multiView: false, fallback: "frame", available: false } },
  { item: "a bootstrap that does not start views, open refuses unavailable and the app reads start", variant: { withoutCaney: true }, clickOpen: true, expect: { reason: null, multiView: null, fallback: "start", available: false } },
  { item: "with viewsReason returning app, the browser starts without views, open refuses unavailable and the app reads app", variant: { call: 'caneyStart({ viewsReason: () => "app" });' }, clickOpen: true, expect: { reason: "app", multiView: false, fallback: "app", available: false } },
  { item: "?caney_windows=views does not pass over viewsReason returning app", variant: { call: 'caneyStart({ viewsReason: () => "app" });' }, url: "/index.html?caney_windows=views", clickOpen: true, expect: { reason: "app", multiView: false, fallback: "app", available: false } },
  { item: "an unknown option to caneyStart throws an error naming it", variant: { call: "caneyStart({ unknownFlag: true });" }, expectError: "unknownFlag" },
  { item: "an unknown engineFiles value throws an error naming it", variant: { call: 'caneyStart({ engineFiles: "cloud" });' }, expectError: "cloud" },
];

const results = [];
try {
  const profile = path.join(work, "profile");
  chrome = await launch({ path: browser, profile });

  for (const each of cases) {
    variant = each.variant ?? {};
    let record;
    let page;
    try {
      page = await chrome.newPage();
      await page.front();
      if (each.init) await page.before(each.init);
      await page.navigate(`${origin}${each.url ?? "/index.html"}`);
      const world = each.framed ? "document.querySelector('iframe').contentWindow" : "window";
      if (each.expectError) {
        if (chrome.hasLogs === false) throw new NotMeasurable("the driver has no console log stream");
        const until = Date.now() + 15_000;
        let seenError = false;
        while (Date.now() < until) {
          if (page.logs.some((line) => line.includes(each.expectError))) {
            seenError = true;
            break;
          }
          await sleep(150);
        }
        if (!seenError) throw new Error(`expected an error naming ${each.expectError}; console: ${page.logs.slice(-5).join(" // ")}`);
        const started = JSON.parse(await page.run("JSON.stringify({ reason: window.caneyViewsReason ?? null, multiView: window.caneyMultiView ?? null })"));
        if (started.reason !== null || started.multiView !== null) throw new Error(`expected engine not to start, got ${JSON.stringify(started)}`);
      } else {
      const read = `(() => { const w = ${world}; return JSON.stringify({ reason: w.caneyViewsReason ?? null, multiView: w.caneyMultiView ?? null, ready: typeof w.probeState === 'function' ? JSON.parse(w.probeState()).available : null, state: typeof w.probeState === 'function' ? JSON.parse(w.probeState()) : null }); })()`;
      const openRect = (state) => {
        for (const view of Object.values(state?.views ?? {})) {
          if (view.rects?.open) return view.rects.open;
        }
        return null;
      };
      let seen = {};
      const until = Date.now() + 60_000;
      while (Date.now() < until) {
        try {
          seen = JSON.parse(await page.run(read));
        } catch {
          seen = {};
        }
        if (seen.ready !== null && seen.ready !== undefined && (!each.clickOpen || openRect(seen.state))) break;
        await sleep(200);
      }
      const got = { reason: seen.reason, multiView: seen.multiView, fallback: seen.state?.fallback ?? null, available: seen.state?.available ?? null };
      if (JSON.stringify(got) !== JSON.stringify(each.expect)) throw new Error(`expected ${JSON.stringify(each.expect)}, got ${JSON.stringify(got)}; console: ${page.logs.slice(-3).join(" // ")}`);
      if (each.clickOpen) {
        const beforeTargets = (await chrome.pageIds()).length;
        const rect = openRect(seen.state);
        const offset = each.framed ? JSON.parse(await page.run("(() => { const r = document.querySelector('iframe').getBoundingClientRect(); return JSON.stringify({ x: r.left, y: r.top }); })()")) : { x: 0, y: 0 };
        const [x, y] = [offset.x + rect.x + rect.w / 2, offset.y + rect.y + rect.h / 2];
        await page.pointer("move", x, y);
        await page.pointer("down", x, y);
        await page.pointer("up", x, y);
        let after = seen;
        const waitClick = Date.now() + 5000;
        while (Date.now() < waitClick) {
          await sleep(150);
          after = JSON.parse(await page.run(read));
          if ((after.state?.inline ?? 0) > 0 || (after.state?.windows?.length ?? 0) > 0) break;
        }
        const afterTargets = (await chrome.pageIds()).length;
        if (afterTargets !== beforeTargets) throw new Error(`expected no second window, saw ${afterTargets} targets (was ${beforeTargets})`);
        if (after.state?.windows?.length !== 0) throw new Error(`expected no open handle, got ${JSON.stringify(after.state?.windows)}`);
        if (after.state?.inline !== 1) throw new Error(`expected open to fall back inline once, got inline=${after.state?.inline}`);
        if (after.state?.refusal !== "unavailable") throw new Error(`expected lastRefusal unavailable, got ${after.state?.refusal}`);
        if (after.state?.fallback !== each.expect.fallback) throw new Error(`expected fallback ${each.expect.fallback}, got ${after.state?.fallback}`);
      }
      }
      record = { item: each.item, ok: true };
    } catch (error) {
      if (error instanceof NotMeasurable) {
        record = { item: each.item, ok: null, detail: `not measurable here: ${error.message}` };
      } else {
        record = { item: each.item, ok: false, detail: String(error.message).slice(0, 700) };
      }
    }
    if (page) await chrome.closePage(page.id);
    results.push(record);
    console.log(`${record.ok ? "ok  " : record.ok === null ? "n/a " : "FAIL"} ${record.item}${record.detail ? `: ${record.detail}` : ""}`);
  }
  const passed = results.filter((each) => each.ok).length;
  const failed = results.filter((each) => each.ok === false).length;
  const unmeasured = results.filter((each) => each.ok === null).length;
  console.log(`\n${passed} ok, ${failed} failed${unmeasured ? `, ${unmeasured} not measurable here` : ""}`);
  exitCode = failed === 0 ? 0 : 1;
} catch (error) {
  console.log(`FAILED: ${error.stack ?? error}`);
} finally {
  clearTimeout(watchdog);
  await chrome?.kill();
  server.close();
  await sleep(500);
  try {
    rmSync(work, { recursive: true, force: true });
  } catch {
    // The browser may still hold its profile; the folder is in the temporary directory.
  }
  console.log(exitCode === 0 ? "DONE" : "FAILED");
  process.exit(exitCode);
}
