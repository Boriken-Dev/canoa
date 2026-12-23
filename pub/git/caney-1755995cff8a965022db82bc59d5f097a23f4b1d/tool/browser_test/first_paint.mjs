// A page built with caney, on a network that reaches nothing but its own server: the test app is served under a path prefix
// (`<base href>`), with the content security policy of `tool/web/content_security_policy.txt`, and every request outside the
// page's own origin is refused by the browser. Checks that the splash is in the page before the first frame and gone after it,
// that the engine paints, that the policy refused nothing and that no request tried to leave the origin.
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node first_paint.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`), and `CANEY_DRIVER=webdriver` drives Safari over
// WebDriver classic (`webdriver.mjs`), instead of Chrome or Edge over the DevTools protocol (`cdp.mjs`). `CANEY_CDN=1` serves the
// page starting with `engineFiles: "cdn"`, which lets the engine use Google's CDNs (and the policy that allows them), and then only
// checks that the engine asked there. The exit code is 1 when any item failed.
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { NotMeasurable } from "./bidi.mjs";

const DRIVERS = { cdp: "./cdp.mjs", bidi: "./bidi.mjs", webdriver: "./webdriver.mjs" };
const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_CDN: cdn, CANEY_DRIVER: driver = "cdp" } = process.env;
if (!DRIVERS[driver]) throw new Error(`unknown CANEY_DRIVER: ${driver}`);
const { launch } = await import(DRIVERS[driver]);
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const prefix = "/some/prefix/";
const root = path.resolve(pageDir);
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };
const here = path.dirname(fileURLToPath(import.meta.url));
const policy = readFileSync(path.join(here, "..", "web", "content_security_policy.txt"), "utf8").trim();

const served = [];
const server = http.createServer((request, response) => {
  const url = decodeURIComponent(new URL(request.url, "http://x").pathname);
  served.push(url);
  const name = url.startsWith(prefix) ? url.slice(prefix.length) || "index.html" : null;
  const file = name === null ? null : path.join(root, name);
  if (!file || !file.startsWith(root) || !existsSync(file) || name.endsWith("/")) {
    response.writeHead(404).end();
    return;
  }
  let body = readFileSync(file);
  if (name === "index.html") {
    let text = body.toString("utf8").replace(/<base href="[^"]*">/, `<base href="${prefix}">`);
    body = Buffer.from(text);
  }
  if (cdn && name === "flutter_bootstrap.js") body = Buffer.from(body.toString("utf8").replace("caneyStart();", 'caneyStart({ engineFiles: "cdn" });'));
  response.writeHead(200, {
    "content-type": TYPES[path.extname(name)] ?? "application/octet-stream",
    "cache-control": "no-store",
    "content-security-policy": cdn ? policy.replace(/'self'/g, "'self' https://www.gstatic.com https://fonts.gstatic.com") : policy,
  });
  response.end(body);
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

const work = mkdtempSync(path.join(tmpdir(), "caney-first-paint-"));
let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  chrome?.kill();
  process.exit(1);
}, 180_000);

// Runs in the page before any of its own script.
const probe = `(() => {
  const seen = window.__caney = { violations: [], splashAtLoad: null, splashAtFirstFrame: null, firstFrame: false, stages: [] };
  document.addEventListener('securitypolicyviolation', (event) => seen.violations.push(event.violatedDirective + ' ' + event.blockedURI));
  document.addEventListener('DOMContentLoaded', () => { seen.splashAtLoad = Boolean(document.getElementById('caney-splash')); });
  window.addEventListener('flutter-first-frame', () => { seen.firstFrame = true; seen.splashAtFirstFrame = Boolean(document.getElementById('caney-splash')); }, { capture: true, once: true });
  new MutationObserver((records) => {
    for (const record of records) {
      const value = record.target.getAttribute && record.target.getAttribute('data-stage');
      if (record.attributeName === 'data-stage' && value) seen.stages.push(value);
    }
  }).observe(document, { subtree: true, attributes: true, attributeFilter: ['data-stage'] });
})()`;

const results = [];
async function check(item, run) {
  try {
    const detail = await run();
    results.push({ item, ok: true });
    console.log(`ok   ${item}${detail ? `: ${detail}` : ""}`);
  } catch (error) {
    if (error instanceof NotMeasurable) {
      results.push({ item, ok: null });
      console.log(`n/a  ${item}: not measurable here: ${error.message}`);
    } else {
      results.push({ item, ok: false });
      console.log(`FAIL ${item}: ${String(error.message).slice(0, 600)}`);
    }
  }
}

try {
  const profile = path.join(work, "profile");
  chrome = await launch({ path: browser, profile });
  const page = await chrome.newPage();
  const outside = [];
  let requestsReason = null;
  let beforeReason = null;
  try {
    await page.requests((url) => {
      const own = url.startsWith(origin) || !/^https?:/.test(url);
      if (own) return "continue";
      outside.push(url);
      return "block";
    });
  } catch (error) {
    if (error instanceof NotMeasurable) requestsReason = error.message;
    else throw error;
  }
  try {
    await page.before(probe);
  } catch (error) {
    if (error instanceof NotMeasurable) beforeReason = error.message;
    else throw error;
  }
  await page.navigate(`${origin}${prefix}`);

  let painted = true;
  const until = Date.now() + 40_000;
  const readyExpr = beforeReason
    ? "Boolean(document.querySelector('flutter-view'))"
    : "window.__caney?.firstFrame === true && Boolean(document.querySelector('flutter-view'))";
  while (!(await page.run(readyExpr).catch(() => false))) {
    if (Date.now() > until) {
      painted = false;
      break;
    }
    await sleep(100);
  }
  await sleep(1000);
  const seen = await page.run("JSON.stringify({ ...(window.__caney ?? {}), splash: Boolean(document.getElementById('caney-splash')), views: document.querySelectorAll('flutter-view').length, base: document.baseURI })").catch(() => "{}");
  const now = JSON.parse(seen);

  if (cdn) {
    await check("the engine asked the CDN when the page says so", async () => {
      if (requestsReason) throw new NotMeasurable(requestsReason);
      if (!outside.some((url) => url.includes("gstatic.com"))) throw new Error(`asked: ${outside.join(", ") || "nothing outside"}`);
    });
  } else {
    await check("the engine paints its first frame with every outside request refused", async () => {
      if (requestsReason) throw new NotMeasurable(requestsReason);
      if (!painted) throw new Error(`no first frame; outside: ${outside.join(", ") || "none"}; console: ${page.logs.slice(-5).join(" // ")}`);
      if (now.views < 1) throw new Error("no view");
      if (now.base !== `${origin}${prefix}`) throw new Error(`the page's base is ${now.base}`);
    });
    await check("the splash is in the page before the first frame", async () => {
      if (beforeReason) throw new NotMeasurable(beforeReason);
      if (now.splashAtLoad !== true) throw new Error(`at DOMContentLoaded: ${now.splashAtLoad}`);
      if (now.splashAtFirstFrame !== true) throw new Error(`at the first frame: ${now.splashAtFirstFrame}`);
    });
    await check("the splash is gone after the first frame", async () => {
      if (!painted) throw new Error("no first frame");
      for (let i = 0; i < 30 && JSON.parse(await page.run("JSON.stringify({ s: Boolean(document.getElementById('caney-splash')) })")).s; i++) await sleep(100);
      if (await page.run("Boolean(document.getElementById('caney-splash'))")) throw new Error("still there");
    });
    await check("the splash reports the stages the loader goes through, in order", async () => {
      if (beforeReason) throw new NotMeasurable(beforeReason);
      const stages = now.stages ?? [];
      if (stages.length === 0 || stages.some((value, index) => index > 0 && Number(value) < Number(stages[index - 1]))) throw new Error(`stages: ${JSON.stringify(stages)}`);
      return stages.join(",");
    });
    await check("the content security policy refused nothing", async () => {
      if (beforeReason || chrome.hasLogs === false) throw new NotMeasurable(beforeReason ?? "the driver has no console log stream");
      const refused = [...(now.violations ?? []), ...page.entries.filter((entry) => /security|violat|refused/i.test(entry))];
      if (refused.length) throw new Error(refused.join(" | "));
    });
    await check("no request left the page's origin", async () => {
      if (requestsReason) throw new NotMeasurable(requestsReason);
      if (outside.length) throw new Error(outside.join(", "));
    });
  }
  const passed = results.filter((each) => each.ok).length;
  const failed = results.filter((each) => each.ok === false).length;
  const unmeasured = results.filter((each) => each.ok === null).length;
  console.log(`\n${passed} ok, ${failed} failed${unmeasured ? `, ${unmeasured} not measurable here` : ""}`);
  exitCode = failed === 0 ? 0 : 1;
  await page.close();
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
