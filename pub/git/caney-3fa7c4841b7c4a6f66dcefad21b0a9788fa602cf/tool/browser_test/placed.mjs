// Pop-ups opened where the app says and moved (`WindowRequest.place`, `setPlace`), and the windows open as a page last went, opened
// again from a click (`WindowPlaces(rememberOpen: true)`). The page is `app/` with `?placed` (build it first). A headless browser has
// no places for its windows, so this one has them on its screen: run it on a virtual display, with CANEY_VIRTUAL_SCREEN=1.
//
//   cd app && flutter build web --release
//   CANEY_VIRTUAL_SCREEN=1 CANEY_BROWSER=path/to/chromium CANEY_PAGE=app/build/web node placed.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`) instead.
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";

const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_VIRTUAL_SCREEN: screen, CANEY_DRIVER: driver = "cdp" } = process.env;
const { launch } = await import(driver === "bidi" ? "./bidi.mjs" : "./cdp.mjs");
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
if (screen !== "1") throw new Error("this opens windows on the screen: run it on a virtual display, with CANEY_VIRTUAL_SCREEN=1");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };
const root = path.resolve(pageDir);
const server = http.createServer((request, response) => {
  const name = decodeURIComponent(new URL(request.url, "http://x").pathname).replace(/^\/+/, "") || "index.html";
  const file = path.join(root, name);
  if (!file.startsWith(root) || !existsSync(file) || !statSync(file).isFile()) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, { "content-type": TYPES[path.extname(name)] ?? "application/octet-stream", "cache-control": "no-store" });
  response.end(readFileSync(file));
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

const work = mkdtempSync(path.join(tmpdir(), "caney-placed-"));
let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  process.exit(1);
}, 180_000);

const outcomes = [];
async function check(name, run) {
  try {
    const seen = await run();
    outcomes.push("pass");
    console.log(`ok   ${name}${seen ? ` (${seen})` : ""}`);
  } catch (error) {
    outcomes.push("fail");
    console.log(`FAIL ${name}: ${error.message}`);
  }
}
function expect(condition, detail) {
  if (!condition) throw new Error(detail);
}
async function waitFor(what, test, ms = 15_000) {
  const until = Date.now() + ms;
  for (;;) {
    let last;
    try {
      last = await test();
    } catch (error) {
      if (Date.now() > until) throw new Error(`timed out waiting for ${what}: ${error.message}`);
    }
    if (last) return last;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(100);
  }
}

try {
  chrome = await launch({ path: browser, profile: path.join(work, "profile"), headed: true });
  const page = await chrome.newPage();
  await page.front();
  const probe = async () => JSON.parse(await page.run("window.probePlaced()"));
  const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

  async function start() {
    await page.navigate(`${origin}/?placed`);
    await waitFor("the page", async () => (await page.run("typeof window.probePlaced === 'function'")) && (await probe()).again, 60_000);
  }
  async function click(name) {
    const rect = (await probe())[name];
    await page.front();
    await sleep(300);
    for (const what of ["move", "down", "up"]) await page.pointer(what, rect.x + rect.w / 2, rect.y + rect.h / 2);
    await sleep(700);
  }
  // Clicks [name] and returns the pop-up that opened.
  async function open(name) {
    const before = new Set(await chrome.pageIds());
    await click(name);
    const id = await waitFor("a pop-up", async () => (await chrome.pageIds()).find((each) => !before.has(each)));
    const popup = await chrome.attach(id);
    await sleep(700);
    return popup;
  }
  const where = async (popup) => JSON.parse(await popup.run("JSON.stringify({x: screenX, y: screenY, w: outerWidth, h: outerHeight, left: screen.availLeft, top: screen.availTop, wide: screen.availWidth, high: screen.availHeight})"));
  // A window manager's frame may stand between the place asked and the place told.
  const at = (it, x, y) => Math.abs(it.x - it.left - x) <= 40 && Math.abs(it.y - it.top - y) <= 40;
  const told = (it) => `at ${it.x - it.left},${it.y - it.top}, ${it.w}x${it.h}, of ${it.wide}x${it.high}`;
  async function close(popup) {
    await popup.run("setTimeout(() => window.close(), 0)").catch(() => {});
    await sleep(1500);
  }

  await start();
  const agent = await page.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent}\n`);

  let placed;
  await check("a pop-up opens at the place asked for", async () => {
    placed = await open("placed");
    const it = await where(placed);
    expect(at(it, 100, 80), told(it));
    return told(it);
  });
  await check("setPlace moves it", async () => {
    await click("move");
    const it = await where(placed);
    expect((await probe()).answer === true && at(it, 300, 200), `${(await probe()).answer}, ${told(it)}`);
    return told(it);
  });
  await check("a place out of reach stays on the screen", async () => {
    await click("far");
    const it = await where(placed);
    expect(it.x + it.w <= it.left + it.wide + 40 && it.y + it.h <= it.top + it.high + 40 && it.x > it.left + 300, told(it));
    return told(it);
  });
  await close(placed);

  const first = await open("one");
  const second = await open("two");
  await check("after a reload the two left open are offered, not the closed one", async () => {
    await start();
    await sleep(700);
    const now = await probe();
    expect(same(now.last, ["one", "two"]) && same(now.open, []), JSON.stringify([now.last, now.open]));
  });
  let again;
  await check("one click opens what the browser lets it, and says which it would not", async () => {
    again = await open("again");
    const now = await probe();
    expect(same(now.answer, ["two"]) && same(now.open, ["one"]) && same(now.last, ["two"]), JSON.stringify([now.answer, now.open, now.last]));
  });
  await check("the next click opens the other", async () => {
    await open("again");
    const now = await probe();
    expect(same(now.answer, []) && same(now.open, ["one", "two"]) && same(now.last, []), JSON.stringify([now.answer, now.open, now.last]));
  });
  await check("one closed by the person is not offered after a reload", async () => {
    await close(again);
    await start();
    await sleep(700);
    const now = await probe();
    expect(same(now.last, ["two"]), JSON.stringify(now.last));
  });

  const count = (status) => outcomes.filter((each) => each === status).length;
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
