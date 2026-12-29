// Two and three tabs of an app that `caney create` made: what is chosen in one is chosen in the others at once, and a tab that
// changes something else keeps what the other chose. The page is that app's, unlike the other scripts' here:
//
//   CANEY_NEW_APP=<folder> flutter test --run-skipped test/create_app_test.dart && cd <folder> && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=<folder>/build/web node new_app_tabs.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`) instead of Chrome or Edge over the DevTools protocol (`cdp.mjs`).
//
// Clicks are the browser's own pointer input. What a tab shows is read from its semantics, as a screen reader has it, and what is
// kept from the page's `localStorage`.
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";

const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_DRIVER: driver = "cdp" } = process.env;
const { launch } = await import(driver === "bidi" ? "./bidi.mjs" : "./cdp.mjs");
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };
const root = path.resolve(pageDir);
const server = http.createServer((request, response) => {
  const name = decodeURIComponent(new URL(request.url, "http://x").pathname).replace(/^\/+/, "") || "index.html";
  const file = path.join(root, name);
  if (name === "elsewhere.html") {
    response.writeHead(200, { "content-type": "text/html" }).end("<!doctype html><title>elsewhere</title>");
  } else if (!file.startsWith(root) || !existsSync(file)) {
    response.writeHead(404).end();
  } else {
    response.writeHead(200, { "content-type": TYPES[path.extname(name)] ?? "application/octet-stream" }).end(readFileSync(file));
  }
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

const work = mkdtempSync(path.join(tmpdir(), "caney-tabs-"));
let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  process.exit(1);
}, 240_000);

const outcomes = [];
async function check(name, run) {
  try {
    const detail = await run();
    outcomes.push(true);
    console.log(`ok   ${name}${detail ? `: ${detail}` : ""}`);
  } catch (error) {
    outcomes.push(false);
    console.log(`FAIL ${name}: ${error.message}`);
  }
}
async function waitFor(what, test, ms = 10_000) {
  const until = Date.now() + ms;
  for (;;) {
    const value = await test().catch(() => false);
    if (value) return value;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(20);
  }
}

// The element a screen reader has for the control named [name] that can be on or off, with its place.
const control = (page, name) => page.run(`(() => {
  const named = [...document.querySelectorAll('flt-semantics[aria-checked], flt-semantics[aria-selected], flt-semantics[aria-current]')]
    .find((each) => (each.getAttribute('aria-label') || each.textContent).trim().startsWith(${JSON.stringify(name)}));
  if (!named) return null;
  const { x, y, width, height } = named.getBoundingClientRect();
  return { on: ['aria-checked', 'aria-selected', 'aria-current'].some((each) => named.getAttribute(each) === 'true'), x: x + width / 2, y: y + height / 2 };
})()`);
const isOn = async (page, name, on = true) => (await control(page, name))?.on === on;
const kept = async (page) => JSON.parse(await page.run("Object.entries(localStorage).find(([key]) => key.endsWith('.settings'))?.[1] ?? '{}'"));

/** Shows the settings of [page] with semantics on. */
async function ready(page) {
  await waitFor("the page", () => page.run("Boolean(document.querySelector('flt-semantics-placeholder'))"), 60_000);
  await page.run("document.querySelector('flt-semantics-placeholder').click()");
  await waitFor("the settings", () => control(page, "Dark"), 20_000).catch(async (error) => {
    throw new Error(`${error.message}: ${await page.run("document.querySelector('flt-semantics-host')?.innerHTML.slice(0, 3000)")}; ${page.logs.slice(-4).join(" // ")}`);
  });
}
async function open({ window = true } = {}) {
  const page = await chrome.newPage(`${origin}/#/settings`, { window });
  await ready(page);
  return page;
}
async function choose(page, name) {
  await page.front();
  const { x, y } = await control(page, name);
  await page.pointer("move", x, y);
  await page.pointer("down", x, y);
  await page.pointer("up", x, y);
}
/** Waits until [page] shows [name] on, and says how long after [from]. */
async function follows(page, name, from, on = true) {
  await waitFor(`${name} in the other tab`, () => isOn(page, name, on), 5000);
  return `${Date.now() - from} ms`;
}

try {
  chrome = await launch({ path: browser, profile: path.join(work, "profile") });
  // In windows of their own, so that both draw what they are told: a tab behind another draws nothing until it is looked at.
  const a = await open();
  console.log(`browser: ${await a.run("navigator.userAgent")}, driver ${driver}`);
  const b = await open();

  await check("a theme chosen in one tab is chosen in the other at once", async () => {
    if (await isOn(b, "Dark")) throw new Error("dark from the start");
    const from = Date.now();
    await choose(a, "Dark");
    return follows(b, "Dark", from);
  });
  await check("a switch turned in the other tab comes back, and the theme is still kept", async () => {
    const from = Date.now();
    await choose(b, "Names in the narrow rail");
    const took = await follows(a, "Names in the narrow rail", from);
    const now = await kept(a);
    if (now.theme !== "dark" || now.names !== true) throw new Error(JSON.stringify(now));
    if (!(await isOn(b, "Dark"))) throw new Error("the theme went");
    return took;
  });
  await check("a third tab, in front of one of them, begins with both, and each follows the others once it is looked at", async () => {
    const c = await open({ window: false });
    await waitFor("both in the third tab", async () => (await isOn(c, "Dark")) && (await isOn(c, "Names in the narrow rail")));
    await choose(c, "Light");
    for (const page of [a, b]) {
      await page.front();
      await follows(page, "Light", 0);
    }
    await choose(a, "Names in the narrow rail");
    for (const page of [b, c]) {
      await page.front();
      await follows(page, "Names in the narrow rail", 0, false);
    }
    await chrome.closePage(c.id);
  });
  await check("a tab that went to another address and comes back has what was chosen meanwhile, and is followed again", async () => {
    await b.run("window.before = true");
    await b.navigate(`${origin}/elsewhere.html`);
    await sleep(500);
    await choose(a, "Dark");
    await b.history(-1);
    // A page from the browser's back/forward cache has its semantics on still.
    await waitFor("the page back", async () => (await control(b, "Dark")) || (await b.run("Boolean(document.querySelector('flt-semantics-placeholder'))")), 60_000);
    if (!(await control(b, "Dark"))) await ready(b);
    await waitFor("dark in the tab that came back", () => isOn(b, "Dark"));
    const cached = await b.run("window.before === true");
    await choose(b, "System");
    await follows(a, "System", 0);
    const now = await kept(b);
    if (now.theme !== "system" || now.names !== false) throw new Error(JSON.stringify(now));
    return cached ? "from the back/forward cache" : "loaded again";
  });
  await check("nothing was written to the console as an error", async () => {
    const errors = [a, b].flatMap((page) => page.logs).filter((each) => /^(error|exception)/i.test(each));
    if (errors.length) throw new Error(errors.join(" // "));
  });

  const failed = outcomes.filter((each) => !each).length;
  console.log(`\n${outcomes.length - failed} passed, ${failed} failed`);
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
