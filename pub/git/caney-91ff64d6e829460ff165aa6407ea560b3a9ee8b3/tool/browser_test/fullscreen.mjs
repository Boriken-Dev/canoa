// Full screen of the page and of a window of the app (`WindowFullscreen`): asked for by a click, left by a click and by the browser
// itself, each window for itself, and a request with no click behind it, which the browser refuses. The page is `app/` with
// `?fullscreen` (build it first). The browser runs headless: that a screen is covered is not seen here, only what the documents say.
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node fullscreen.mjs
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

const work = mkdtempSync(path.join(tmpdir(), "caney-fullscreen-"));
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
  const probe = async () => JSON.parse(await page.run("window.probeFullscreen()"));
  const full = (target) => target.run("document.fullscreenElement === document.documentElement");
  async function click(target, view, name) {
    const rect = await waitFor(`the button ${name}`, async () => (await probe())[view]?.buttons[name]);
    await target.front();
    await sleep(150);
    await target.pointer("move", rect.x + rect.w / 2, rect.y + rect.h / 2);
    await target.pointer("down", rect.x + rect.w / 2, rect.y + rect.h / 2);
    await target.pointer("up", rect.x + rect.w / 2, rect.y + rect.h / 2);
  }
  const says = (view, value) => waitFor(`the view ${view} to say ${value}`, async () => (await probe())[view]?.value === value);

  // The document says it before its event reaches the listeners.
  const heard = async (view, values) => {
    const same = async () => JSON.stringify((await probe())[view].heard) === JSON.stringify(values);
    await waitFor(`the listeners of view ${view} to have heard ${JSON.stringify(values)}`, same).catch(async (error) => {
      throw new Error(`${error.message}; they heard ${JSON.stringify((await probe())[view].heard)}`);
    });
    await sleep(300);
    expect(await same(), `more was heard: ${JSON.stringify((await probe())[view].heard)}`);
  };

  await page.navigate(`${origin}/?fullscreen`);
  await waitFor("the page", async () => (await page.run("typeof window.probeFullscreen === 'function'")) && Object.keys(await probe()).length === 1, 60_000);
  const agent = await page.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}\n`);
  const main = Object.keys(await probe())[0];

  await check("a request with no click behind it is refused, the state stays and nothing is thrown", async () => {
    const errors = page.logs.length;
    await page.run("document.documentElement.requestFullscreen().then(() => { window.__granted = true; }, () => { window.__granted = false; })");
    await waitFor("the browser's answer", () => page.run("window.__granted !== undefined"));
    expect((await page.run("window.__granted")) === false, "the browser granted it: this driver cannot show a refusal");
    expect((await probe())[main].value === false, "the state changed");
    expect(page.logs.length === errors, `the console: ${page.logs.slice(errors).join(" // ")}`);
  });

  await check("a click makes the page full screen, and the listeners hear it once", async () => {
    await click(page, main, "full");
    await says(main, true);
    expect(await full(page), "the document is not full screen");
    await heard(main, [true]);
  });

  await check("another click leaves it", async () => {
    await click(page, main, "full");
    await says(main, false);
    expect(!(await full(page)), "the document is still full screen");
    await heard(main, [true, false]);
  });

  await check("full screen left by the browser and not by the app is heard", async () => {
    await click(page, main, "full");
    await heard(main, [true, false, true]);
    await page.run("document.exitFullscreen().then(() => true)");
    await says(main, false);
    await heard(main, [true, false, true, false]);
  });

  await check("a window of the app has its own", async () => {
    const before = new Set(await chrome.pageIds());
    await click(page, main, "open");
    const id = await waitFor("the window", async () => (await chrome.pageIds()).find((each) => !before.has(each)));
    const popup = await chrome.attach(id);
    const view = await waitFor("the window's view", async () => Object.keys(await probe()).find((each) => each !== main));
    await click(popup, view, "full");
    await says(view, true);
    expect(await full(popup), "the window's document is not full screen");
    expect((await probe())[main].value === false, "the page says it is full screen too");
    await click(popup, view, "full");
    await says(view, false);
    await heard(view, [true, false]);
    await heard(main, [true, false, true, false]);
    await chrome.closePage(id);
    await waitFor("the window's view to go", async () => Object.keys(await probe()).length === 1);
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
