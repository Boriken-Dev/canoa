// `KeepAwake` in a real browser: the browser's own wake locks, as the page hides and shows and with a pop-up of the app in front
// of a hidden page. The page is `app/` (build it first) opened with `?playback`.
//
//   cd app && flutter build web --release --no-web-resources-cdn
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node keep_awake.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi. Each window's `navigator.wakeLock.request` is noted on its way to the
// browser, so that the locks it gave can be read. The page is hidden by minimising its window. What is not tried here: that a
// screen stays on (a headless browser has none), and a battery saver's refusal (the refusal here is the test's own).
//
// Measured on Windows 11 (Arm64), headless, all 7 cases passing: Chrome 159, Edge 159 and Firefox 162.0.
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
  // The page has no icon; a 404 would be a console error of the test's own.
  if (name === "favicon.ico") {
    response.writeHead(204).end();
    return;
  }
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

const work = mkdtempSync(path.join(tmpdir(), "caney-keep-awake-"));
let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  process.exit(1);
}, 300_000);

const outcomes = [];
let recover = async () => {};
async function check(name, run) {
  try {
    await run();
    outcomes.push({ name, status: "pass" });
    console.log(`ok   ${name}`);
  } catch (error) {
    outcomes.push({ name, status: "fail" });
    console.log(`FAIL ${name}: ${error.message}`);
    await recover().catch((again) => console.log(`     could not start the next case afresh: ${again.message}`));
  }
}
function expect(condition, detail) {
  if (!condition) throw new Error(detail);
}
async function waitFor(what, test, ms = 15_000) {
  const until = Date.now() + ms;
  let last;
  for (;;) {
    last = await test();
    if (last) return last;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(100);
  }
}

// Runs before the page's own scripts: keeps the locks each window was given, a pop-up's as it is opened.
const NOTE = `
  const note = (w) => {
    if (!w.WakeLock || w.locks) return;
    w.locks = [];
    const request = w.WakeLock.prototype.request;
    w.WakeLock.prototype.request = function (type) {
      if (window.refuseLocks) return Promise.reject(new DOMException('refused by the test', 'NotAllowedError'));
      return request.call(this, type).then((lock) => { w.locks.push(lock); return lock; });
    };
  };
  note(window);
  const open = window.open;
  window.open = function (...args) { const opened = open.apply(this, args); if (opened) note(opened); return opened; };
`;

// The locks of one window that are still held, run in that window.
const HELD = "(window.locks ?? []).filter((lock) => !lock.released).length";

// Whether the browser shows the window's document. The app answers `document.visibilityState` of the page itself as visible while
// a window of its own shows, so the browser's own getter is asked.
const STATE = "Object.getOwnPropertyDescriptor(Document.prototype, 'visibilityState').get.call(document)";

try {
  chrome = await launch({ path: browser, profile: path.join(work, "profile") });
  const opener = await chrome.newPage();
  await opener.front();
  await opener.before(NOTE);
  await opener.navigate(`${origin}/index.html?playback`);
  await waitFor("the page", () => opener.run("typeof window.probeKeepAwake === 'object' && Boolean(document.querySelector('flutter-view'))").catch(() => false), 60_000).catch((error) => {
    throw new Error(`${error.message}; the page's console: ${opener.logs.slice(-8).join(" // ")}`);
  });
  await sleep(1000);
  const agent = await opener.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}\n`);

  const hold = () => opener.run("probeKeepAwake.hold()");
  const release = (which) => opener.run(`probeKeepAwake.release(${which})`);
  const active = (which) => opener.run(`probeKeepAwake.active(${which})`);
  const held = (page = opener) => page.run(HELD);
  const until = (what, test) => waitFor(what, async () => Boolean(await test()));
  const hidden = () => until("the page to hide", async () => (await opener.run(STATE)) === "hidden");
  const shown = () => until("the page to show", async () => (await opener.run(STATE)) === "visible");
  const pageIds = async () => (await chrome.listPages()).map((each) => each.id);
  const holds = [];
  const releaseAll = async () => {
    for (const each of holds.splice(0)) await release(each);
  };
  recover = async () => {
    await opener.run("window.refuseLocks = false");
    await chrome.restore(opener);
    for (const each of await chrome.listPages()) if (each.id !== opener.id) await chrome.closePage(each.id);
    await releaseAll();
    await sleep(500);
  };
  const take = async () => {
    const which = await hold();
    holds.push(which);
    return which;
  };

  await check("a hold has a lock of the page's, and is active", async () => {
    expect(await opener.run("probeKeepAwake.available()"), "not available");
    const one = await take();
    await until("active", () => active(one));
    expect((await held()) === 1, `${await held()} locks held`);
  });

  await check("several holds share one lock, let go with the last", async () => {
    const two = await take();
    expect(await active(two), "the second hold is not active");
    expect((await held()) === 1, `${await held()} locks held`);
    const one = holds[0];
    await release(one);
    expect(!(await active(one)) && (await active(two)) && (await held()) === 1, "after the first release");
    await release(two);
    holds.length = 0;
    await until("the lock let go", async () => (await held()) === 0);
    expect(!(await active(two)), "still active");
  });

  await check("released while the request is on its way, it holds nothing", async () => {
    const before = await opener.run("window.locks.length");
    await opener.run("probeKeepAwake.release(probeKeepAwake.hold())");
    await until("the answer", async () => (await opener.run("window.locks.length")) > before);
    await until("the lock let go", async () => (await held()) === 0);
  });

  await check("let go as the page hides, and asked again as it shows", async () => {
    const one = await take();
    await until("active", () => active(one));
    await chrome.minimize(opener);
    await hidden();
    await until("not active", async () => !(await active(one)));
    expect((await held()) === 0, "a lock is held");
    await chrome.restore(opener);
    await shown();
    await until("active again", () => active(one));
    expect((await held()) === 1, `${await held()} locks held`);
    await releaseAll();
  });

  await check("a window in front of a hidden page keeps the screen on by a lock of its own", async () => {
    const one = await take();
    await until("active", () => active(one));
    const before = await pageIds();
    expect((await opener.run("probePlayback.open()", { gesture: true })) === "window", "no window");
    const id = await waitFor("the window", async () => (await pageIds()).find((each) => !before.includes(each)));
    const window = await chrome.attach(id);
    await until("the window's lock", async () => (await held(window)) === 1);
    await chrome.minimize(opener);
    await hidden();
    await until("the page's lock let go", async () => (await held()) === 0);
    expect((await window.run(STATE)) === "visible", "the window hid too");
    expect((await active(one)) && (await held(window)) === 1, "not active with the window in front");
    // A hold made now is asked of the window.
    const two = await take();
    expect(await active(two), "a hold made while the page is hidden is not active");
    await chrome.restore(opener);
    await shown();
    await until("the page's lock again", async () => (await held()) === 1);
    await opener.run("probePlayback.close()");
    await until("the window to close", async () => !(await pageIds()).includes(id));
    expect((await active(one)) && (await held()) === 1, "not active after the window closed");
    await releaseAll();
    await until("the lock let go", async () => (await held()) === 0);
  });

  await check("a refusal is not active, and throws nothing", async () => {
    await opener.run("window.refuseLocks = true");
    const one = await take();
    await sleep(300);
    expect(!(await active(one)), "active after a refusal");
    await opener.run("window.refuseLocks = false");
    await releaseAll();
  });

  await check("no console error in the page or its windows", async () => {
    const lines = [];
    for (const page of chrome.pages.values()) lines.push(...page.logs, ...page.entries);
    const errors = lines.filter((line) => /^(error|exception)|\/error:/i.test(line));
    expect(errors.length === 0, errors.slice(0, 20).join("\n"));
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
