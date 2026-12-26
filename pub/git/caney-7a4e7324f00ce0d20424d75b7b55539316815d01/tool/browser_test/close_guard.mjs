// A window that asks before it closes, in a browser: the browser's own question comes for the page and for a window of the app while a
// `CloseGuard` of theirs holds something, and not otherwise, nor when the app closes the window itself.
// The page is `app/` (build it first) opened with `?guard`.
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node close_guard.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`) instead of Chrome or Edge over the DevTools protocol (`cdp.mjs`).
// A close is the driver's, made so that the browser asks as it does for a person; clicks are the browser's own input.
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";

const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_DRIVER: driver = "cdp" } = process.env;
const { launch } = await import(driver === "bidi" ? "./bidi.mjs" : "./cdp.mjs");
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };
const server = http.createServer((request, response) => {
  const name = decodeURIComponent(new URL(request.url, "http://x").pathname).replace(/^\/+/, "") || "index.html";
  const file = path.join(path.resolve(pageDir), name);
  const body = file.startsWith(path.resolve(pageDir)) && existsSync(file) ? readFileSync(file) : null;
  if (!body) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, { "content-type": TYPES[path.extname(name)] ?? "application/octet-stream", "cache-control": "no-store" });
  response.end(body);
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

const work = mkdtempSync(path.join(tmpdir(), "caney-close-"));
let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  process.exit(1);
}, 300_000);

const outcomes = [];
async function check(name, run) {
  try {
    await run();
    outcomes.push({ name, status: "pass" });
    console.log(`ok   ${name}`);
  } catch (error) {
    outcomes.push({ name, status: "fail" });
    console.log(`FAIL ${name}: ${error.message}`);
  }
}
function expect(condition, detail) {
  if (!condition) throw new Error(detail);
}
async function waitFor(what, test, ms = 15_000) {
  const until = Date.now() + ms;
  for (;;) {
    const value = await test();
    if (value) return value;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(100);
  }
}

try {
  chrome = await launch({ path: browser, profile: path.join(work, "profile") });
  const opener = await chrome.newPage();
  await opener.front();
  await opener.navigate(`${origin}/index.html?guard`);
  await waitFor("the page", () => opener.run("typeof window.probeGuard === 'function' && Boolean(document.querySelector('flutter-view'))").catch(() => false), 60_000).catch((error) => {
    throw new Error(`${error.message}; the page's console: ${opener.logs.slice(-8).join(" // ")}`);
  });
  await sleep(1500);
  const agent = await opener.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}\n`);

  const state = async () => JSON.parse(await opener.run("window.probeGuard()"));
  const pageIds = async () => (await chrome.listPages()).map((each) => each.id);
  const isOpen = async (id) => (await pageIds()).includes(id);
  // A browser asks only for a page the person has used.
  async function click(page, x, y) {
    await page.front();
    await page.pointer("move", x, y);
    await page.pointer("down", x, y);
    await page.pointer("up", x, y);
    await sleep(200);
  }
  async function open() {
    const before = await pageIds();
    const count = (await state()).open;
    await click(opener, 100, 30);
    const id = await waitFor("the window", async () => (await pageIds()).find((each) => !before.includes(each)), 8_000);
    await waitFor("the window's guard", async () => (await state()).open === count + 1, 5_000);
    const popup = await chrome.attach(id);
    await sleep(500);
    await click(popup, 100, 100);
    return popup;
  }
  const hold = (page, popup) => opener.run(`window.holdGuard(${page}, ${popup})`);

  await check("a window with something to lose has the browser ask, stays, and then goes", async () => {
    await hold(false, true);
    const popup = await open();
    expect(await popup.closeAsPerson(false), "the browser asked nothing");
    await sleep(700);
    expect(await isOpen(popup.id), "the window went though the person stayed");
    expect((await state()).open === 1, JSON.stringify(await state()));
    expect(await popup.closeAsPerson(true), "the browser asked nothing the second time");
    await waitFor("the window to go", async () => !(await isOpen(popup.id)), 5_000);
    await waitFor("the app to know", async () => (await state()).open === 0, 5_000);
  });

  await check("a window with nothing to lose goes unasked", async () => {
    await hold(false, false);
    const popup = await open();
    expect(!(await popup.closeAsPerson(true)), "the browser asked");
    await waitFor("the window to go", async () => !(await isOpen(popup.id)), 5_000);
    await waitFor("the app to know", async () => (await state()).open === 0, 5_000);
  });

  await check("the app closes a window that holds something, unasked", async () => {
    await hold(false, true);
    const popup = await open();
    await opener.run("window.closeWindows()");
    await waitFor("the window to go", async () => !(await isOpen(popup.id)), 5_000);
    expect((await state()).open === 0, JSON.stringify(await state()));
  });

  await check("the page asks for what a window of it holds, and for its own", async () => {
    await hold(false, true);
    await open();
    expect(await opener.closeAsPerson(false), "the page asked nothing for its window");
    expect((await state()).open === 1, "the window went with a page that stayed");
    await opener.run("window.closeWindows()");
    await hold(true, false);
    expect(await opener.closeAsPerson(false), "the page asked nothing for itself");
    expect((await state()).asked === 0, "the app's own question was asked in a browser");
  });

  await check("a page with nothing to lose goes unasked", async () => {
    await hold(false, false);
    expect(!(await opener.closeAsPerson(true)), "the browser asked");
    await waitFor("the page to go", async () => !(await isOpen(opener.id)), 5_000);
  });

  const count = (status) => outcomes.filter((each) => each.status === status).length;
  console.log(`\n${count("pass")} passed, ${count("fail")} failed`);
  exitCode = count("fail") === 0 ? 0 : 1;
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
