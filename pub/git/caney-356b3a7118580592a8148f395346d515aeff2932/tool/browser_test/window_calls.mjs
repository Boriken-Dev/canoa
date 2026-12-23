// What a browser does with calls a page makes from a click in a view of the running app, when the view is drawn in a browser window of
// its own (a pop-up) or in the page's: `window.open`, a link with `target="_blank"`, a download, a file chooser. Each call is made in
// the click, on the page's own window and document ("main") and on the window and document of the view clicked in ("view"); the page is
// `app/` (build it first) opened with `?calls`, and the test app draws a button for each call.
//
// It measures and prints a table; it writes no fix and fails on nothing but its controls: that the drivers start the browser with the
// pop-up blocker on, that a browser so started refuses a `window.open` with no click behind it, and that one with a click in the same
// document opens a window.
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node window_calls.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`) instead of Chrome or Edge over the DevTools protocol (`cdp.mjs`).
// A window is counted when the browser lists a new page; a download when the browser says it will begin (`Browser.downloadWillBegin`,
// `browsingContext.downloadWillBegin`); a chooser when it is opened (`Page.fileChooserOpened` after `Page.setInterceptFileChooserDialog`,
// `input.fileDialogOpened`), and none is shown.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { NotMeasurable } from "./bidi.mjs";

const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_DRIVER: driver = "cdp" } = process.env;
if (driver !== "cdp" && driver !== "bidi") throw new Error(`CANEY_DRIVER=${driver} is not one this test can use: cdp or bidi`);
const { launch } = await import(driver === "bidi" ? "./bidi.mjs" : "./cdp.mjs");
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const here = path.dirname(fileURLToPath(import.meta.url));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };
const server = http.createServer((request, response) => {
  const name = decodeURIComponent(new URL(request.url, "http://x").pathname).replace(/^\/+/, "") || "index.html";
  if (name === "landing.html") {
    response.writeHead(200, { "content-type": "text/html" }).end("<!doctype html><title>landing</title><p>landed");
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

const work = mkdtempSync(path.join(tmpdir(), "caney-window-calls-"));
let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  chrome?.kill();
  process.exit(1);
}, 400_000);

const controls = [];
function control(item, ok, detail = "") {
  controls.push({ item, ok });
  console.log(`${ok ? "ok  " : "FAIL"} control: ${item}${detail ? `: ${detail}` : ""}`);
}

async function waitFor(what, test, ms = 20_000) {
  const until = Date.now() + ms;
  for (;;) {
    const value = await test();
    if (value) return value;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(100);
  }
}

const calls = ["open_main", "open_view", "link_main", "link_view", "download_main", "download_view", "file_main", "file_view"];

try {
  // The drivers start the browser with the blocker as a person has it.
  const drivers = ["cdp.mjs", "bidi.mjs"].map((name) => readFileSync(path.join(here, name), "utf8"));
  const switched = drivers.some((text) => /disable-popup-blocking/.test(text)) || /disable_open_during_load/.test(process.env.CANEY_FIREFOX_PREFS ?? "");
  const firefoxPref = /"dom\.disable_open_during_load": true/.test(drivers[1]);
  control("the drivers start the browser with no switch that turns the pop-up blocker off", !switched && firefoxPref);

  const profile = path.join(work, "profile");
  const downloads = path.join(work, "downloads");
  mkdirSync(downloads, { recursive: true });
  chrome = await launch({
    path: browser,
    profile,
    prefs: { "browser.download.folderList": 2, "browser.download.dir": downloads, "browser.download.useDownloadDir": true, "browser.download.always_ask_before_handling_new_types": false },
  });
  await chrome.watchDownloads(downloads);

  const opener = await chrome.newPage();
  await opener.front();
  await opener.navigate(`${origin}/index.html?calls`);
  await waitFor("the page", () => opener.run("typeof window.probeState === 'function' && Boolean(window.caneyApp) && Boolean(document.querySelector('flutter-view'))").catch(() => false), 60_000).catch((error) => {
    throw new Error(`${error.message}; the page's console: ${opener.logs.slice(-8).join(" // ")}`);
  });
  await sleep(1500);
  const agent = await opener.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}`);

  const state = async () => JSON.parse(await opener.run("window.probeState()"));
  const front = async (page) => {
    await page.front();
    await sleep(300);
  };
  async function click(page, rect) {
    const [x, y] = [rect.x + rect.w / 2, rect.y + rect.h / 2];
    await page.pointer("move", x, y);
    await page.pointer("down", x, y);
    await page.pointer("up", x, y);
  }
  const ids = async () => {
    const now = await state();
    const popup = now.popupViews.at(-1);
    return { now, popup: popup === undefined ? undefined : String(popup), own: Object.keys(now.views).find((key) => !now.popupViews.includes(Number(key))) };
  };
  const landing = (pages) => pages.filter((each) => each.url.includes("landing.html"));

  // Control: a window.open with no click behind it is refused by the browser as it starts.
  const known = (await chrome.listPages()).map((each) => each.id);
  const answer = await opener.run("(() => { const opened = window.open('/landing.html?from=control', '_blank'); return opened === null ? 'null' : 'window'; })()");
  await sleep(1000);
  const strays = (await chrome.listPages()).filter((each) => !known.includes(each.id));
  control("a window.open with no click behind it is refused", answer === "null" && strays.length === 0, `returned ${answer}, ${strays.length} new pages`);
  for (const each of strays) await chrome.closePage(each.id);

  // What the first click on the opener's own view does is measured below as the first row, and is the second control.
  const seenIds = await ids();
  const openerView = seenIds.own;

  // The pop-up: opened by the app's own button in the opener's view.
  const beforePopup = (await chrome.listPages()).map((each) => each.id);
  await front(opener);
  await click(opener, seenIds.now.views[openerView].rects.open);
  const popupId = await waitFor("the pop-up", async () => (await chrome.listPages()).find((each) => !beforePopup.includes(each.id))?.id, 15_000);
  const popup = await chrome.attach(popupId);
  const popupView = await waitFor("the pop-up's view", async () => {
    const seen = await ids();
    return seen.popup !== undefined && seen.now.views[seen.popup]?.rects.calls.open_main ? seen.popup : null;
  }, 15_000);

  let chooserNote = null;
  try {
    await opener.watchFileChoosers();
    await popup.watchFileChoosers();
  } catch (error) {
    if (!(error instanceof NotMeasurable)) throw error;
    chooserNote = error.message;
  }

  const rows = [];
  for (const [from, page, view] of [["opener", opener, openerView], ["pop-up", popup, popupView]]) {
    for (const name of calls) {
      await front(page);
      const now = await state();
      const rect = now.views[view].rects.calls[name];
      if (!rect) throw new Error(`no button ${name} in the ${from}'s view`);
      const pagesBefore = (await chrome.listPages()).map((each) => each.id);
      const counts = { downloads: chrome.downloads.length, choosers: chrome.choosers, calls: now.calls.length };
      await click(page, rect);
      await sleep(1500);
      const after = await state();
      const opened = (await chrome.listPages()).filter((each) => !pagesBefore.includes(each.id));
      const row = {
        from,
        name,
        window: opened.length,
        landed: landing(opened).length,
        returned: after.calls.length > counts.calls ? after.calls.at(-1).result : "no call",
        download: chrome.downloads.length - counts.downloads,
        chooser: chooserNote ? "not measurable here" : chrome.choosers - counts.choosers,
      };
      rows.push(row);
      for (const each of opened) await chrome.closePage(each.id);
      await sleep(300);
    }
  }

  const control2 = rows.find((row) => row.from === "opener" && row.name === "open_main");
  control("a window.open in the click, on the document the click was in, opens a window", control2?.window === 1 && control2.returned === "window", `${control2?.window} new pages, returned ${control2?.returned}`);

  const cell = (value) => String(value).padEnd(6);
  console.log(`\n${"click in".padEnd(9)}${"call".padEnd(15)}${"window".padEnd(8)}${"returned".padEnd(10)}${"download".padEnd(10)}file chooser`);
  for (const row of rows) {
    console.log(`${row.from.padEnd(9)}${row.name.padEnd(15)}${cell(row.window).padEnd(8)}${String(row.returned).padEnd(10)}${cell(row.download).padEnd(10)}${row.chooser}`);
  }
  if (chooserNote) console.log(`\nfile chooser: ${chooserNote}`);
  console.log(`\n${controls.filter((each) => each.ok).length} controls ok, ${controls.filter((each) => !each.ok).length} failed`);
  exitCode = controls.every((each) => each.ok) ? 0 : 1;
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
