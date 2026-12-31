// The test page in Safari of a simulated iPhone or iPad: first as it is, where the page must start one view and work, then with
// `?caney_windows=views`, which asks for views there: what a window the app opens from a tap does. The page is `app/` (build it first).
//
//   cd app && flutter build web --release --no-web-resources-cdn
//   safaridriver -p 4467
//   CANEY_BROWSER=http://127.0.0.1:4467 CANEY_DEVICE=<udid of a booted simulator> CANEY_PAGE=app/build/web node ios_views.mjs
//
// Run it on the Mac the simulators are on, `safaridriver` in the session of the person at the screen. The first part's lines are
// checks (`ok`, `FAIL`; the exit code is 1 when one failed). The second part's are what was seen (`yes`, `no`): caney starts no
// views on these devices.
//
// The driver's keys reach a simulated page as key events and type no text, in a plain page's field neither, so the text is put in
// the focused field by the browser's own editing command (`execCommand`): the software keyboard is not measured.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import http from "node:http";
import path from "node:path";

import { launch } from "./webdriver.mjs";

const { CANEY_BROWSER: browser, CANEY_DEVICE: device, CANEY_PAGE: pageDir, CANEY_SHOT: shots } = process.env;
if (!browser || !device || !pageDir) throw new Error("set CANEY_BROWSER, CANEY_DEVICE and CANEY_PAGE");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };
const root = path.resolve(pageDir);
const server = http.createServer((request, response) => {
  const name = decodeURIComponent(new URL(request.url, "http://x").pathname).replace(/^\/+/, "") || "index.html";
  const file = path.join(root, name);
  if (!file.startsWith(root) || !existsSync(file)) return response.writeHead(404).end();
  response.writeHead(200, { "content-type": TYPES[path.extname(name)] ?? "application/octet-stream", "cache-control": "no-store" }).end(readFileSync(file));
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

async function waitFor(what, test, ms = 20_000) {
  const until = Date.now() + ms;
  for (;;) {
    const value = await test();
    if (value) return value;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(150);
  }
}
let failed = 0;
let part = 1;
/** One line of the report: a check in the first part, an observation in the second. */
async function see(what, run) {
  let ok = false;
  let detail;
  try {
    detail = await run();
    ok = true;
  } catch (error) {
    detail = String(error.message).slice(0, 400);
  }
  if (!ok && part === 1) failed++;
  console.log(`${part === 1 ? (ok ? "ok  " : "FAIL") : ok ? "yes " : "no  "} ${what}${detail ? `: ${detail}` : ""}`);
  return ok;
}
const same = (actual, expected, what) => {
  if (JSON.stringify(actual) !== JSON.stringify(expected)) throw new Error(`${what}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(actual)}`);
};
/** Waits for [read] to give [expected]: a simulator without a graphics card draws slowly. */
async function becomes(read, expected, what, ms = 10_000) {
  const until = Date.now() + ms;
  let actual = await read();
  while (JSON.stringify(actual) !== JSON.stringify(expected) && Date.now() < until) {
    await sleep(200);
    actual = await read();
  }
  same(actual, expected, what);
}

let safari;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  process.exit(1);
}, 900_000);
try {
  safari = await launch({ path: browser, capabilities: { platformName: "iOS", "safari:useSimulator": true, "safari:deviceUDID": device } });
  const opener = await safari.attach(safari.initialHandle);
  let used = opener;
  const inOpener = (text) => used.run(`(${used === opener ? "window" : "window.opener"}).${text}`);
  const state = async () => JSON.parse(await inOpener("probeState()"));
  const front = async (page) => {
    used = page;
    await page.front();
    await sleep(800);
  };
  const start = async (query) => {
    await opener.navigate(`${origin}/index.html${query}`);
    await waitFor("the page", () => opener.run("typeof window.probeState === 'function' && Object.values(JSON.parse(window.probeState()).views).some((view) => view.rects.open)").catch(() => false), 120_000);
    await sleep(2500);
  };
  async function tap(page, view, name) {
    const { x, y, w, h } = (await state()).views[view].rects[name];
    await page.tap(x + w / 2, y + h / 2);
    await sleep(700);
  }
  const shot = async (page, name) => {
    const picture = await page.screenshot();
    if (shots) writeFileSync(path.join(shots, `${name}.png`), picture);
    return picture.length;
  };
  /** The browser's own editing command in what has the focus in [page]. */
  const edit = (page, command, text = "") => page.run(`document.execCommand(${JSON.stringify(command)}, false, ${JSON.stringify(text)})`);
  /** Text put in the first field of [view], which a tap gives the focus. */
  async function type(page, view, text) {
    await tap(page, view, "a");
    await waitFor("the field's focus", async () => (await state()).views[view].aFocus, 15_000);
    const had = (await state()).views[view].a;
    await edit(page, "insertText", text);
    await becomes(async () => (await state()).views[view].a, had + text, "the field");
  }

  await start("");
  console.log(await opener.run("JSON.stringify({ agent: navigator.userAgent, platform: navigator.platform, touchPoints: navigator.maxTouchPoints, TouchEvent: typeof TouchEvent, GestureEvent: typeof GestureEvent, safari: typeof window.safari, inner: [innerWidth, innerHeight], ratio: devicePixelRatio })"));
  const only = Object.keys((await state()).views)[0];
  await see("the page starts one view: the bootstrap and the app say engine", async () => {
    const now = await state();
    const got = { reason: await opener.run("window.caneyViewsReason"), views: await opener.run("window.caneyMultiView"), fallback: now.fallback, available: now.available };
    same(got, { reason: "engine", views: false, fallback: "engine", available: false }, "what they say");
  });
  await see("it draws, and its frames go on", async () => {
    const before = (await state()).frames;
    await sleep(1000);
    const after = (await state()).frames;
    if (after <= before) throw new Error(`frames ${before} to ${after}`);
    return `frames ${before} to ${after}, picture ${await shot(opener, "page")} bytes`;
  });
  await see("a tap reaches its button", async () => {
    await tap(opener, only, "inc");
    await becomes(async () => (await state()).shared, 1, "the counter");
  });
  await see("text reaches its field", () => type(opener, only, "hello"));
  await see("open is refused as unavailable, shown inline, and no tab opens", async () => {
    await tap(opener, only, "open");
    const seen = async () => {
      const now = await state();
      return { refusal: now.refusal, inline: now.inline, windows: now.windows.length, tabs: (await safari.pageIds()).length };
    };
    await becomes(seen, { refusal: "unavailable", inline: 1, windows: 0, tabs: 1 }, "after the tap");
  });

  part = 2;
  console.log("\nwith ?caney_windows=views");
  await start("?caney_windows=views");
  const own = Object.keys((await state()).views)[0];
  const open = async () => {
    const known = await safari.pageIds();
    await tap(opener, own, "open");
    const id = await waitFor("a new tab", async () => (await safari.pageIds()).find((each) => !known.includes(each)), 20_000);
    const tab = await safari.attach(id);
    await front(tab);
    const view = await waitFor("a view in the tab", async () => {
      const now = await state();
      const last = now.popupViews.at(-1);
      return last !== undefined && now.views[last]?.rects.a ? String(last) : null;
    }, 20_000);
    return { tab, view };
  };
  await see("the page starts views", async () => same(await opener.run("window.caneyViewsReason"), "views", "the reason"));
  let window2;
  await see("a tap on open opens a tab with a view of the app in it", async () => {
    window2 = await open();
    const seen = await window2.tab.run("JSON.stringify({ views: document.querySelectorAll('flutter-view').length, title: document.title, inner: [innerWidth, innerHeight], visible: document.visibilityState, opener: document.visibilityState && window.opener.document.visibilityState })");
    return seen;
  });
  if (window2) {
    const { tab, view } = window2;
    await see("it draws: the app's frames go on while the tab is in front", async () => {
      const raf = "new Promise((done) => { let n = 0; const end = performance.now() + 1000; const step = () => { n++; performance.now() < end ? requestAnimationFrame(step) : done(n); }; requestAnimationFrame(step); setTimeout(() => done(n), 3000); })";
      const before = (await state()).frames;
      const own = await tab.run(raf);
      const after = (await state()).frames;
      const size = await shot(tab, "tab");
      if (after <= before) throw new Error(`the app's frames ${before} to ${after}, the tab's own ${own}, picture ${size} bytes`);
      return `the app's frames ${before} to ${after}, the tab's own ${own}, picture ${size} bytes`;
    });
    await see("the view has the size of the tab", async () => {
      const width = await tab.run("innerWidth");
      same(Math.round((await state()).views[view].width), width, "the view's width");
    });
    await see("a tap reaches the view", async () => {
      const before = (await state()).shared;
      await tap(tab, view, "inc");
      await becomes(async () => (await state()).shared, before + 1, "the counter");
    });
    await see("text reaches the view's field", () => type(tab, view, "in the tab"));
    await see("a deletion and the Enter key reach the field", async () => {
      await edit(tab, "delete");
      await sleep(400);
      await tab.press("Enter");
      const seen = async () => {
        const now = (await state()).views[view];
        return [now.a, now.submitted];
      };
      await becomes(seen, ["in the ta", 1], "the field, and how often it was submitted");
    });
    await see("back in the first tab, a tap and text reach the page's own view", async () => {
      await front(opener);
      const before = (await state()).shared;
      await tap(opener, own, "inc");
      await becomes(async () => (await state()).shared, before + 1, "the counter");
      await type(opener, own, "own");
    });
    await see("back in the second tab with no tap, text reaches the field it had", async () => {
      await front(tab);
      const had = (await state()).views[view].a;
      await edit(tab, "insertText", "z");
      await sleep(700);
      const now = (await state()).views[view].a;
      if (!now.endsWith("z")) throw new Error(`the field went from ${JSON.stringify(had)} to ${JSON.stringify(now)}`);
    });
    const ended = (id) => async () => {
      const now = await state();
      return now.windows.length === 0 && now.popupViews.length === 0 && !(await safari.pageIds()).includes(id);
    };
    await see("closed by the person: the view goes and the app forgets the window", async () => {
      await tab.close();
      await front(opener);
      await waitFor("the window's end", ended(tab.id), 20_000);
    });
    await see("closed by the app: the tab goes", async () => {
      await front(opener);
      const second = await open();
      await front(opener);
      await opener.run("window.probeClose()");
      await waitFor("the window's end", ended(second.tab.id), 20_000);
    });
    await see("the page left for another address: the tab goes", async () => {
      await front(opener);
      const third = await open();
      await front(opener);
      await opener.navigate("about:blank");
      await waitFor("the tab's end", async () => !(await safari.pageIds()).includes(third.tab.id), 20_000);
    });
  }
  exitCode = failed === 0 ? 0 : 1;
  console.log(`\nchecks failed: ${failed}`);
} catch (error) {
  console.log(`FAILED: ${error.stack ?? error}`);
} finally {
  clearTimeout(watchdog);
  await safari?.kill();
  server.close();
  console.log(exitCode === 0 ? "DONE" : "FAILED");
  process.exit(exitCode);
}
