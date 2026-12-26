// Windows of the app that open again in the size they were left in (`WindowPlaces` over `browserLayoutStore`): each kind its own, in the
// same page and after a reload. The page is `app/` with `?places` (build it first). A pop-up is sized by
// the browser (over the DevTools protocol) or with `resizeTo` from inside it, which reach the page as a person dragging its edge does.
// A browser that gives every headless window a size of its own (Chrome and Edge do) is said to, and what the page asked `window.open`
// for is checked in place of the window's size.
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node places.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`) instead of Chrome or Edge over the DevTools protocol
// (`cdp.mjs`). Clicks are the browser's own pointer input.
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync } from "node:fs";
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
  if (!file.startsWith(root) || !existsSync(file) || !statSync(file).isFile()) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, { "content-type": TYPES[path.extname(name)] ?? "application/octet-stream", "cache-control": "no-store" });
  response.end(readFileSync(file));
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

const work = mkdtempSync(path.join(tmpdir(), "caney-places-"));
let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  process.exit(1);
}, 180_000);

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
  let last;
  for (;;) {
    try {
      last = await test();
    } catch (error) {
      last = undefined;
      if (Date.now() > until) throw new Error(`timed out waiting for ${what}: ${error.message}`);
    }
    if (last) return last;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(100);
  }
}

try {
  chrome = await launch({ path: browser, profile: path.join(work, "profile") });
  const page = await chrome.newPage();
  await page.front();
  const probe = async () => JSON.parse(await page.run("window.probePlaces()"));
  const size = (target) => target.run("JSON.stringify([innerWidth, innerHeight])").then(JSON.parse);
  const kept = async () => JSON.parse((await page.run("localStorage.getItem('caney-places')")) ?? "null");
  const near = (a, b) => Math.abs(a[0] - b[0]) <= 1 && Math.abs(a[1] - b[1]) <= 1;

  async function start() {
    await page.navigate(`${origin}/?places`);
    await waitFor("the page", async () => (await page.run("typeof window.probePlaces === 'function'")) && (await probe()).run, 60_000);
    await page.run("(() => { const open = window.open; window.open = (url, name, features) => { window.asked = features; return open.call(window, url, name, features); }; return true; })()");
  }
  async function open(kind) {
    const before = new Set(await chrome.pageIds());
    const rect = (await probe())[kind];
    await page.front();
    await sleep(150);
    await page.pointer("move", rect.x + rect.w / 2, rect.y + rect.h / 2);
    await page.pointer("down", rect.x + rect.w / 2, rect.y + rect.h / 2);
    await page.pointer("up", rect.x + rect.w / 2, rect.y + rect.h / 2);
    const id = await waitFor("the window", async () => (await chrome.pageIds()).find((each) => !before.has(each)));
    const popup = await chrome.attach(id);
    await waitFor("the window to be drawn", async () => (await probe()).open === 1);
    await sleep(300);
    return { popup, id };
  }
  const asked = async () => {
    const features = await page.run("window.asked");
    return ["width", "height"].map((side) => Number(features.match(new RegExp(`${side}=(\\d+)`))?.[1]));
  };
  // How large the window opened, where the browser does as it is asked, else how large it was asked to be.
  let does = true;
  const opened = async (window) => (does ? size(window.popup) : asked());
  async function close({ popup }) {
    // The window may be gone before it answers.
    await popup.run("setTimeout(() => window.close(), 0)").catch(() => {});
    await waitFor("the window to go", async () => (await probe()).open === 0);
    await sleep(200);
  }

  await start();
  const agent = await page.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}\n`);

  let left;
  await check("a window nobody sized keeps nothing", async () => {
    const window = await open("run");
    does = near(await size(window.popup), [480, 320]);
    if (!does) console.log(`     this browser opens a window of ${await size(window.popup)} whatever it is asked: what it is asked is checked`);
    const first = await opened(window);
    await close(window);
    expect(near(first, [480, 320]), `it opened ${first}`);
    expect((await kept()) === null, `kept: ${JSON.stringify(await kept())}; it opened ${first}`);
  });

  await check("a window sized by a person is kept", async () => {
    const window = await open("run");
    const before = await size(window.popup);
    if (chrome.grow) await chrome.grow(window.popup, -100, -70);
    else await window.popup.run("window.resizeTo(outerWidth - 100, outerHeight - 70)");
    await waitFor("the new size", async () => near(await size(window.popup), [before[0] - 100, before[1] - 70]));
    left = await size(window.popup);
    await sleep(900);
    const now = (await kept())?.windows?.run;
    expect(now && near(now.size, left), `kept ${JSON.stringify(now)}, the window is ${left}`);
    expect(!("at" in now) && !("maximized" in now), JSON.stringify(now));
    await close(window);
  });

  await check("it opens again in that size, twice, and grows by nothing", async () => {
    for (let time = 0; time < 2; time++) {
      const window = await open("run");
      const now = await opened(window);
      await close(window);
      expect(near(now, left), `it opened ${now}, it was left ${left}`);
    }
  });
  await check("another kind opens in the size asked for", async () => {
    const window = await open("chat");
    const now = await opened(window);
    await close(window);
    expect(near(now, [480, 320]), `it opened ${now}`);
  });
  await check("after a reload of the page it is remembered", async () => {
    await start();
    const window = await open("run");
    const now = await opened(window);
    await close(window);
    expect(near(now, left), `it opened ${now}, it was left ${left}`);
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
