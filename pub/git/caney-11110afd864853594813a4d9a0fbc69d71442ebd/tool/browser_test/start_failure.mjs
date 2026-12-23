// What a person sees when the page cannot start, and when it is slow to: the page is `app/` (build it first), served as it is except where
// a case says what it changes (a file missing or held back, an option, the splash's words, another script's failure). Each case is a
// new tab; what the splash shows, what the console got and what the server was asked are read back.
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node start_failure.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`) instead of Chrome or Edge over the DevTools protocol
// (`cdp.mjs`). The exit code is 1 when any item failed.
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";

const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_DRIVER: driver = "cdp" } = process.env;
if (driver !== "cdp" && driver !== "bidi") throw new Error(`CANEY_DRIVER=${driver} is not one this test can use: cdp or bidi`);
const { launch } = await import(driver === "bidi" ? "./bidi.mjs" : "./cdp.mjs");
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };

// What the server changes for the case being run, and what it was asked.
let variant = {};
let asked = [];
const server = http.createServer((request, response) => {
  const name = decodeURIComponent(new URL(request.url, "http://x").pathname).replace(/^\/+/, "") || "index.html";
  asked.push(name);
  const file = path.join(path.resolve(pageDir), name);
  let body = file.startsWith(path.resolve(pageDir)) && existsSync(file) ? readFileSync(file) : null;
  if (!body || (variant.missing ?? []).some((pattern) => pattern.test(name))) {
    response.writeHead(404).end();
    return;
  }
  if (name === "index.html") {
    let text = body.toString("utf8");
    if (variant.splash) text = text.replace('id="caney-splash"', `id="caney-splash" ${variant.splash}`);
    if (variant.body) text = text.replace("</body>", `${variant.body}</body>`);
    body = Buffer.from(text);
  }
  if (name === "flutter_bootstrap.js") {
    const call = /caneyStart\([^;]*\);/;
    const text = body.toString("utf8");
    if (!call.test(text)) throw new Error("the bootstrap changed: the case cannot replace its caneyStart() call");
    body = Buffer.from(`${variant.prelude ?? ""}\n${text.replace(call, () => variant.call ?? "caneyStart();")}`);
  }
  const send = () => {
    response.writeHead(200, { "content-type": TYPES[path.extname(name)] ?? "application/octet-stream", "cache-control": "no-store" });
    response.end(body);
  };
  if (variant.hold && variant.hold.file === name) setTimeout(send, variant.hold.ms);
  else send();
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

const work = mkdtempSync(path.join(tmpdir(), "caney-start-failure-"));
let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  chrome?.kill();
  process.exit(1);
}, 300_000);

// Runs in the page before any of its own script.
const probe = `(() => {
  const seen = window.__sf = { events: [], states: [], frame: false };
  window.addEventListener('caney-load', (event) => seen.events.push(event.detail));
  window.addEventListener('flutter-first-frame', () => { seen.frame = true; }, { capture: true, once: true });
  new MutationObserver((records) => {
    for (const record of records) seen.states.push(record.target.getAttribute('data-state'));
  }).observe(document, { subtree: true, attributes: true, attributeFilter: ['data-state'] });
})()`;

const read = `(() => {
  const el = document.getElementById('caney-splash');
  const text = el?.querySelector('.caney-splash-text');
  const button = el?.querySelector('button');
  const bar = el?.querySelector('.caney-splash-bar');
  const box = button?.getBoundingClientRect();
  const active = document.activeElement;
  return JSON.stringify({
    present: Boolean(el),
    state: el?.getAttribute('data-state') ?? null,
    text: text?.textContent ?? null,
    live: text?.getAttribute('aria-live') ?? null,
    role: text?.getAttribute('role') ?? null,
    buttons: el ? el.querySelectorAll('button').length : 0,
    button: button ? { text: button.textContent, shown: button.getClientRects().length > 0 && getComputedStyle(button).visibility !== 'hidden', x: box.x + box.width / 2, y: box.y + box.height / 2 } : null,
    bar: bar ? getComputedStyle(bar).display : null,
    active: active ? active.tagName + (active.id ? '#' + active.id : '') : null,
    views: document.querySelectorAll('flutter-view').length,
    events: window.__sf?.events ?? [],
    states: window.__sf?.states ?? [],
    frame: window.__sf?.frame ?? false,
    failure: window.caneyFailure ?? null,
  });
})()`;

const slow = "The app is taking longer than usual to start.";
const failed = "The app could not start.";
const noEngine = [/^canvaskit\//];
const reports = (page) => page.logs.filter((line) => line.startsWith("exception:"));

/** Reads the splash until [test] likes what it sees, or [ms] pass. */
async function until(page, what, test, ms = 15_000) {
  const end = Date.now() + ms;
  let seen = {};
  for (;;) {
    try {
      seen = JSON.parse(await page.run(read));
    } catch {
      seen = {};
    }
    if (test(seen)) return seen;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}; the splash: ${JSON.stringify({ ...seen, states: undefined })}; console: ${page.logs.slice(-4).join(" // ")}`);
    await sleep(150);
  }
}
/** Waits for a console line that has [word] in it. */
async function logged(page, word) {
  const end = Date.now() + 5000;
  while (!page.logs.some((line) => line.includes(word))) {
    if (Date.now() > end) throw new Error(`nothing in the console names ${word}: ${page.logs.slice(-4).join(" // ")}`);
    await sleep(100);
  }
}
const same = (actual, expected, what) => {
  if (JSON.stringify(actual) !== JSON.stringify(expected)) throw new Error(`${what}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(actual)}`);
};

const cases = [
  {
    item: "the engine's files missing: the splash says it failed, offers to reload, the bar is gone and the words are announced",
    variant: { missing: noEngine, splash: 'data-slow-seconds="60"' },
    async run(page) {
      const seen = await until(page, "the failure", (now) => now.state === "failed");
      same(seen.text, failed, "the words");
      same([seen.live, seen.role], ["polite", "status"], "the live region");
      same(seen.button?.text, "Reload", "the button's words");
      if (!seen.button?.shown) throw new Error("the button is not shown");
      same(seen.buttons, 1, "buttons");
      same(seen.bar, "none", "the bar");
      same(seen.events.at(-1), "failed", "the last caney-load");
      same(seen.active, "BUTTON", "the focus, with nothing else of the page holding it");
      same(seen.views, 0, "views");
    },
  },
  {
    item: "the failure is one report in the console when the app ignores the promise",
    variant: { call: "caneyStart({ unknownFlag: true });", splash: 'data-slow-seconds="60"' },
    async run(page) {
      await until(page, "the failure", (now) => now.state === "failed");
      await sleep(1000);
      const lines = reports(page);
      same(lines.length, 1, `reports (${lines.join(" // ")})`);
      if (!lines[0].includes("unknownFlag")) throw new Error(`the report: ${lines[0]}`);
    },
  },
  {
    item: "the promise rejects with the error for an app that handles it, and the console has no report of it",
    variant: { call: "caneyStart({ unknownFlag: true }).then(() => { window.caneyFailure = 'started'; }, (error) => { window.caneyFailure = String((error && error.message) || error); });", splash: 'data-slow-seconds="60"' },
    async run(page) {
      const seen = await until(page, "the failure", (now) => now.state === "failed" && now.failure !== null);
      if (!seen.failure.includes("unknownFlag")) throw new Error(`the promise gave ${JSON.stringify(seen.failure)}`);
      await sleep(1000);
      same(reports(page).length, 0, "reports");
    },
  },
  {
    item: "the promise rejects when the engine's files are missing",
    variant: { missing: noEngine, splash: 'data-slow-seconds="60"', call: "caneyStart().then(() => { window.caneyFailure = 'started'; }, (error) => { window.caneyFailure = String((error && error.message) || error); });" },
    async run(page) {
      const seen = await until(page, "the failure", (now) => now.state === "failed" && now.failure !== null);
      if (seen.failure === "started" || seen.failure === "") throw new Error(`the promise gave ${JSON.stringify(seen.failure)}`);
    },
  },
  {
    item: "an unknown option fails the start at once, naming the option",
    variant: { call: "caneyStart({ unknownFlag: true });", splash: 'data-slow-seconds="60"' },
    async run(page) {
      const seen = await until(page, "the failure", (now) => now.state === "failed");
      same(seen.text, failed, "the words");
      same(seen.events.includes("script"), false, "the loader ran");
      await logged(page, "unknownFlag");
    },
  },
  {
    item: "an unknown engineFiles value fails the start, naming the value",
    variant: { call: 'caneyStart({ engineFiles: "cloud" });', splash: 'data-slow-seconds="60"' },
    async run(page) {
      await until(page, "the failure", (now) => now.state === "failed");
      await logged(page, "cloud");
    },
  },
  {
    item: "the app's script missing never settles in the loader: the splash says it is slow, and offers to reload, not that it failed",
    variant: { missing: [/^main\.dart\.js$/], splash: 'data-slow-seconds="1"' },
    async run(page) {
      const seen = await until(page, "the slow words", (now) => now.state === "slow");
      same(seen.text, slow, "the words");
      if (!seen.button?.shown) throw new Error("the button is not shown");
      if (seen.bar === "none") throw new Error("the bar is gone");
      await sleep(1500);
      const later = JSON.parse(await page.run(read));
      same(later.state, "slow", "the state later");
      same(later.events.includes("failed"), false, "a failure was reported");
    },
  },
  {
    item: "another script's unhandled rejection and error show nothing, and the app starts",
    variant: {
      splash: 'data-slow-seconds="60"',
      prelude: 'Promise.reject(new Error("another script")); setTimeout(() => { throw new Error("another script, later"); }, 400); window.addEventListener("unhandledrejection", () => {});',
    },
    async run(page) {
      const seen = await until(page, "the first frame", (now) => now.frame && !now.present, 40_000);
      same(seen.states, [], "states the splash went through");
      same(seen.events.includes("failed"), false, "a failure was reported");
      if (seen.views < 1) throw new Error("no view");
    },
  },
  {
    item: "a script held back past the slow time shows the slow words and the button with the bar, and both go when the start goes on",
    variant: { splash: 'data-slow-seconds="1"', hold: { file: "main.dart.js", ms: 3500 } },
    async run(page) {
      const seen = await until(page, "the slow words", (now) => now.state === "slow");
      same(seen.text, slow, "the words");
      if (!seen.button?.shown) throw new Error("the button is not shown");
      if (seen.bar === "none") throw new Error("the bar is gone");
      const going = await until(page, "the start to go on", (now) => now.state === null, 10_000);
      if (going.button?.shown) throw new Error("the button is still shown");
      same(going.text === slow, false, "the slow words are still there");
      const done = await until(page, "the first frame", (now) => now.frame && !now.present, 40_000);
      same(done.states.includes("failed"), false, "a failure");
      if (done.views < 1) throw new Error("no view");
    },
  },
  {
    item: "with data-slow-seconds 0, a script held back three seconds shows nothing slow",
    variant: { splash: 'data-slow-seconds="0"', hold: { file: "main.dart.js", ms: 3000 } },
    async run(page) {
      await sleep(2500);
      const seen = JSON.parse(await page.run(read));
      same(seen.state, null, "the state while held");
      await until(page, "the first frame", (now) => now.frame, 40_000);
    },
  },
  {
    item: "with no data-slow-seconds, three seconds of nothing is not slow",
    variant: { hold: { file: "main.dart.js", ms: 3000 } },
    async run(page) {
      await sleep(2500);
      const seen = JSON.parse(await page.run(read));
      same(seen.state, null, "the state while held");
      await until(page, "the first frame", (now) => now.frame, 40_000);
    },
  },
  {
    item: "the button loads the page again",
    variant: { missing: noEngine, splash: 'data-slow-seconds="60"' },
    async run(page) {
      const seen = await until(page, "the failure", (now) => now.state === "failed");
      same(asked.filter((name) => name === "index.html").length, 1, "page loads before");
      await page.pointer("move", seen.button.x, seen.button.y);
      await page.pointer("down", seen.button.x, seen.button.y);
      await page.pointer("up", seen.button.x, seen.button.y);
      const end = Date.now() + 10_000;
      while (asked.filter((name) => name === "index.html").length < 2) {
        if (Date.now() > end) throw new Error("the page was not asked for again");
        await sleep(150);
      }
      await until(page, "the failure again", (now) => now.state === "failed");
    },
  },
  {
    item: "the app's own words are the ones shown, when it failed and when it is slow",
    variant: { missing: noEngine, splash: 'data-slow-seconds="60" data-text-failed="Nothing started." data-text-slow="Still going." data-text-reload="Try again"' },
    async run(page) {
      const seen = await until(page, "the failure", (now) => now.state === "failed");
      same([seen.text, seen.button?.text], ["Nothing started.", "Try again"], "the words");
    },
  },
  {
    item: "the app's own words are the ones shown when it is slow",
    variant: { splash: 'data-slow-seconds="1" data-text-failed="Nothing started." data-text-slow="Still going." data-text-reload="Try again"', hold: { file: "main.dart.js", ms: 3500 } },
    async run(page) {
      const seen = await until(page, "the slow words", (now) => now.state === "slow");
      same([seen.text, seen.button?.text], ["Still going.", "Try again"], "the words");
      await until(page, "the first frame", (now) => now.frame, 40_000);
    },
  },
  {
    item: "words the page sets while it starts stay through the stages and after the slow words, where it gives a stage none",
    variant: {
      splash: 'data-slow-seconds="1"',
      hold: { file: "main.dart.js", ms: 3500 },
      body: `<script>(() => {
        const splash = document.getElementById("caney-splash");
        for (const stage of ["script", "engine", "app"]) splash.removeAttribute("data-text-" + stage);
        const text = splash.querySelector(".caney-splash-text");
        text.textContent = "Abriendo.";
        window.__said = [];
        window.addEventListener("caney-load", () => window.__said.push(text.textContent));
      })()</script>`,
    },
    async run(page) {
      await until(page, "the slow words", (now) => now.state === "slow" && now.text === slow);
      await until(page, "the first frame", (now) => now.frame, 40_000);
      const said = JSON.parse(await page.run("JSON.stringify(window.__said)"));
      if (said.length === 0) throw new Error("no stage was seen");
      same([...new Set(said)], ["Abriendo."], "the words at each stage");
    },
  },
  {
    item: "the button does not take the focus from an element of the page that has it",
    variant: { missing: noEngine, splash: 'data-slow-seconds="60"', body: '<input id="other" autofocus>' },
    async run(page) {
      const seen = await until(page, "the failure", (now) => now.state === "failed");
      same(seen.active, "INPUT#other", "the focus");
    },
  },
];

const results = [];
try {
  const profile = path.join(work, "profile");
  chrome = await launch({ path: browser, profile });
  for (const each of cases) {
    variant = each.variant ?? {};
    asked = [];
    let record;
    let page;
    try {
      page = await chrome.newPage();
      await page.front();
      await page.before(probe);
      await page.navigate(`${origin}/index.html`);
      await each.run(page);
      record = { item: each.item, ok: true };
    } catch (error) {
      record = { item: each.item, ok: false, detail: String(error.message).slice(0, 900) };
    }
    if (page) await chrome.closePage(page.id);
    results.push(record);
    console.log(`${record.ok ? "ok  " : "FAIL"} ${record.item}${record.detail ? `: ${record.detail}` : ""}`);
  }
  console.log(`\n${results.filter((each) => each.ok).length} ok, ${results.filter((each) => !each.ok).length} failed`);
  exitCode = results.every((each) => each.ok) ? 0 : 1;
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
