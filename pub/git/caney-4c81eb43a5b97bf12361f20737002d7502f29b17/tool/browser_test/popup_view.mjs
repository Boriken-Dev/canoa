// What a person can do in a window that is another view of the running app, in a real browser: type, compose with an IME, press
// Enter, Tab and a shortcut, switch between windows, close either side. The page is `app/` (build it first); real input is
// dispatched into each browser window's own target through the DevTools protocol.
//
// The browser is started from a clean profile and lets pop-ups open with a click: open and draw, the pointer, one state in both views, typing ASCII and non-ASCII, arrow keys,
//    Backspace, Enter, a Ctrl shortcut, Tab, a composition, a paste, focus switching, frames with the opener minimized, and the
//    three ways a window ends (the person closes it, the app closes it, the opener closes), and a window the browser refuses to
//    open, which falls back inline.
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node popup_view.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`), and `CANEY_DRIVER=webdriver` drives Safari over
// WebDriver classic (`webdriver.mjs`), instead of Chrome or Edge over the DevTools protocol (`cdp.mjs`). A case the driver cannot
// make (an input method's composition over WebDriver classic) says "not measurable here" and is counted apart from the
// passes and the failures. `CANEY_QUERY` is appended to the page's address (`?caney_windows=views` for a browser the bootstrap does
// not start views in), and `CANEY_SHIMS_OFF` is the comma-separated names of the page-side shims to leave out (`all`, or `types`,
// `focus`, `visibility`, `frames`, `keys`, `selection`, `ratio`).
//
// The page takes its fallback fonts from the CDN (`caneyStart({ engineFiles: "cdn" })`), since the build has none and the IME and paste items type
// Japanese glyphs the app's own font lacks.
//
// `CANEY_OUT` writes the results as JSON. The exit code is 1 when any item failed.
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";

import { NotMeasurable } from "./bidi.mjs";

const DRIVERS = { cdp: "./cdp.mjs", bidi: "./bidi.mjs", webdriver: "./webdriver.mjs" };
const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_OUT: out, CANEY_DRIVER: driver = "cdp", CANEY_QUERY: query = "", CANEY_SHIMS_OFF: shimsOff = "" } = process.env;
if (!DRIVERS[driver]) throw new Error(`unknown CANEY_DRIVER: ${driver}`);
const { launch, lastCall } = await import(DRIVERS[driver]);
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };
const server = http.createServer((request, response) => {
  const name = decodeURIComponent(new URL(request.url, "http://x").pathname).replace(/^\/+/, "") || "index.html";
  const file = path.join(path.resolve(pageDir), name);
  let body = file.startsWith(path.resolve(pageDir)) && existsSync(file) ? readFileSync(file) : null;
  if (!body) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, { "content-type": TYPES[path.extname(name)] ?? "application/octet-stream", "cache-control": "no-store" });
  const head = shimsOff ? `<script>window.caneyShimsOff = ${JSON.stringify(shimsOff.split(","))};</script>` : "";
  if (name === "index.html") body = Buffer.from(body.toString("utf8").replace("<head>", `<head>${head}`));
  if (name === "flutter_bootstrap.js") body = Buffer.from(body.toString("utf8").replace("caneyStart();", 'caneyStart({ engineFiles: "cdn" });'));
  response.end(body);
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

async function waitFor(what, test, ms = 20_000) {
  const until = Date.now() + ms;
  for (;;) {
    const value = await test();
    if (value) return value;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(100);
  }
}
const same = (actual, expected, what) => {
  if (JSON.stringify(actual) !== JSON.stringify(expected)) throw new Error(`${what}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(actual)}`);
};

const work = mkdtempSync(path.join(tmpdir(), "caney-popup-view-"));
let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log(`FAILED: the run took too long, at: ${lastCall()}`);
  process.exit(1);
}, 1_200_000);

/** One browser: every item's outcome, as `{ item, ok, detail }`, with `ok` null for a case the driver cannot make. */
async function runBrowser(name, items) {
  const results = [];
  const profile = path.join(work, `profile-${name}`);
  chrome = await launch({ path: browser, profile });
  await chrome.allowClipboard(origin);
  const targets = () => chrome.pageIds();
  const attach = (id) => chrome.attach(id);

  async function check(item, run) {
    let record;
    try {
      const detail = await run();
      record = { item, ok: true, detail: detail ?? "" };
    } catch (error) {
      if (error instanceof NotMeasurable) {
        record = { item, ok: null, detail: `not measurable here: ${error.message}` };
      } else {
        let seen = "";
        try {
          const now = JSON.parse(await opener.run("window.probeState()"));
          seen = ` | app: ${JSON.stringify({ frames: now.frames, inline: now.inline, refusal: now.refusal, available: now.available, windows: now.windows, popupViews: now.popupViews, views: Object.keys(now.views) })} console: ${opener.logs.slice(-5).join(" // ")}`;
        } catch (reading) {
          seen = ` | the app could not be read: ${String(reading.message).slice(0, 100)}`;
        }
        record = { item, ok: false, detail: `${String(error.message).slice(0, 700)}${seen}` };
      }
    }
    results.push({ browser: name, ...record });
    console.log(`[${name}] ${record.ok ? "ok  " : record.ok === null ? "n/a " : "FAIL"} ${item}${record.detail ? `: ${record.detail}` : ""}`);
  }

  const opener = await chrome.newPage();
  await opener.front();
  await opener.navigate(`${origin}/index.html${query}`);
  await waitFor("the page", () => opener.run("typeof window.probeState === 'function' && Boolean(window.caneyApp) && Boolean(document.querySelector('flutter-view'))").catch(() => false), 60_000).catch((error) => {
    throw new Error(`${error.message}; the page's console: ${opener.logs.slice(-8).join(" // ")}`);
  });
  await sleep(1500);

  /** Calls a function of the app's probe from the window in use: a call made through the opener makes WebDriver bring the opener's window to the front, which takes the keyboard from the window the keys are for. */
  const probe = (call) => (driver === "webdriver" && context.activePage && context.activePage !== opener ? context.activePage.run(`window.opener.${call}`) : opener.run(`window.${call}`));
  const state = async () => {
    if (driver === "webdriver" && context.activePage && context.activePage !== opener) {
      return JSON.parse(await context.activePage.run("window.opener.probeState()"));
    }
    return JSON.parse(await opener.run("window.probeState()"));
  };
  async function click(page, x, y) {
    context.activePage = page;
    await page.pointer("move", x, y);
    await page.pointer("down", x, y);
    await page.pointer("up", x, y);
    await sleep(500);
  }
  const center = (rect) => [rect.x + rect.w / 2, rect.y + rect.h / 2];
  const front = async (page) => {
    context.activePage = page;
    await page.front();
    await sleep(300);
  };
  const ids = async () => {
    const now = await state();
    const popup = now.popupViews.at(-1);
    const own = Object.keys(now.views).find((key) => !now.popupViews.includes(Number(key)));
    return { now, popup: popup === undefined ? undefined : String(popup), own };
  };
  /** Presses [key] with the modifiers held, and waits for what it did to settle. */
  async function modifierKey(page, [key, modifiers]) {
    await page.press(key, modifiers);
    await sleep(350);
  }
  const mac = (await opener.run("navigator.platform")).includes("Mac");
  const named = {
    Backspace: ["Backspace", {}],
    Enter: ["Enter", {}],
    Tab: ["Tab", {}],
    Left: ["ArrowLeft", {}],
    K: ["k", { ctrl: true }],
    C: ["c", mac ? { meta: true } : { ctrl: true }],
    V: ["v", mac ? { meta: true } : { ctrl: true }],
  };
  async function typeAscii(page, text) {
    for (const character of text) await modifierKey(page, [character, {}]);
  }
  /** What the window's document says, for the evidence of a failure. */
  const diag = async (page) => {
    const text = await page.run(`(() => { const active = document.activeElement; return JSON.stringify({ active: active?.tagName, value: active?.value, hasFocus: document.hasFocus(), visible: document.visibilityState, dpr: devicePixelRatio, views: document.querySelectorAll('flutter-view').length }); })()`).catch((error) => String(error.message));
    const own = (driver === "webdriver" && page !== opener
      ? await page.run("JSON.stringify({ openerHasFocus: window.opener.document.hasFocus(), visible: window.opener.document.visibilityState })").catch(() => "?")
      : await opener.run("JSON.stringify({ openerHasFocus: document.hasFocus(), visible: document.visibilityState })").catch(() => "?"));
    return `${text} ${own} console: ${opener.logs.slice(-4).join(" // ")}`;
  };
  const withDiag = async (page, run) => {
    try {
      return await run();
    } catch (error) {
      if (error instanceof NotMeasurable) throw error;
      throw new Error(`${error.message} | ${await diag(page)}`);
    }
  };

  const context = { probe, opener, activePage: opener, browser: chrome, targets, attach, state, click, center, front, ids, modifierKey, named, typeAscii, withDiag, check, waitFor, same, sleep, popup: undefined, popupId: undefined, ownId: undefined };

  /** Clicks "open" in the opener's own view and waits for the window's target and the view drawn in it. */
  context.openPopup = async () => {
    const known = await targets();
    await front(opener);
    const view = (await state()).views[(await ids()).own];
    await click(opener, ...center(view.rects.open));
    const found = await waitFor("the popup's target", async () => (await targets()).find((each) => !known.includes(each)), 15_000);
    const page = await attach(found);
    await waitFor("the popup's view", async () => {
      const now = await state();
      const id = now.popupViews.at(-1);
      return id !== undefined && now.views[id]?.rects.a && now.frames > 0;
    }, 15_000);
    await front(page);
    context.popup = page;
    const seen = await ids();
    context.popupId = seen.popup;
    context.ownId = seen.own;
    return seen;
  };

  await items(context);
  await chrome.kill();
  await sleep(800);
  return results;
}

/** The browser that lets pop-ups open. */
async function allowed(c) {
  const { browser: chrome, opener, targets, state, click, center, front, ids, modifierKey, named, typeAscii, withDiag, check, waitFor, same, sleep } = c;

  await check("open: window.open in the click, a view added to the window's document, drawn", async () => {
    const found = await c.openPopup();
    const view = found.now.views[found.popup];
    if (!view.width || view.width < 100) throw new Error(`the view has no size: ${JSON.stringify(view.width)}`);
    same(await c.popup.run("document.querySelectorAll('flutter-view').length"), 1, "flutter-view elements in the window's document");
    same(await c.popup.run("document.title"), "caney probe window", "the window's title");
    const shot = await c.popup.screenshot();
    const bytes = shot.length;
    if (bytes < 2500) throw new Error(`the window's picture is ${bytes} bytes, blank`);
    if (process.env.CANEY_SHOT) writeFileSync(path.join(process.env.CANEY_SHOT, "popup.png"), shot);
    const windows = (await state()).windows;
    same(windows.length, 1, "AppWindows.windows");
    return `view ${found.popup} ${view.width}px wide, picture ${bytes} bytes`;
  });

  await check("pointer: a click in the window changes the state the opener's view shows (one isolate)", async () => {
    const view = (await state()).views[c.popupId];
    await click(c.popup, ...center(view.rects.inc));
    same((await state()).shared, 1, "shared after a click in the window");
    await front(opener);
    const own = (await state()).views[c.ownId];
    await click(opener, ...center(own.rects.inc));
    await front(c.popup);
    same((await state()).shared, 2, "shared after a click in the opener");
  });

  await check("focus: a click on a field gives it the keyboard (the window's hidden input is the active element)", async () => {
    const view = (await state()).views[c.popupId];
    await click(c.popup, ...center(view.rects.a));
    await withDiag(c.popup, async () => {
      await waitFor("the field focused", async () => (await state()).views[c.popupId].aFocus, 3000);
      const tag = await c.popup.run("document.activeElement?.tagName");
      if (!/^(INPUT|TEXTAREA)$/.test(tag)) throw new Error(`the active element is ${tag}`);
    });
  });

  await check("type ASCII: key events with text reach the field", async () => {
    await typeAscii(c.popup, "hello");
    await withDiag(c.popup, async () => same((await state()).views[c.popupId].a, "hello", "the field"));
  });

  await check("type non-ASCII: inserted text (é, a CJK character, an emoji) reaches the field", async () => {
    await c.popup.insertText("é你😀");
    await sleep(400);
    await withDiag(c.popup, async () => same((await state()).views[c.popupId].a, "helloé你😀", "the field"));
  });

  await check("arrow keys: Left moves the caret, and the framework's selection follows", async () => {
    await c.popup.press("End");
    await sleep(300);
    const length = [..."helloé你😀"].join("").length;
    await modifierKey(c.popup, named.Left);
    await modifierKey(c.popup, named.Left);
    await withDiag(c.popup, async () => {
      // An emoji is two UTF-16 units and one Left: the caret is two code units plus one unit left of the end.
      const selection = (await state()).views[c.popupId].selection;
      same(selection[0], selection[1], "a collapsed caret");
      same(selection[0], length - 3, "the caret after two Left presses over 'é你😀'");
    });
  });

  await check("Backspace: removes the character before the caret", async () => {
    await modifierKey(c.popup, named.Backspace);
    await withDiag(c.popup, async () => same((await state()).views[c.popupId].a, "hello你😀", "the field after Backspace removed the é before the caret"));
  });

  await check("Enter: the field's submit action fires once", async () => {
    await c.probe("probeReset()");
    await modifierKey(c.popup, named.Enter);
    await withDiag(c.popup, async () => same((await state()).views[c.popupId].submitted, 1, "submitted"));
  });

  // A handled key ends at the view: the engine's text input would hear a handled Enter as a submit of its own.
  async function enterOnce(page, id) {
    await click(page, ...center((await state()).views[id].rects.c));
    await withDiag(page, () => waitFor("the field focused", async () => (await state()).views[id].cFocus, 3000));
    await c.probe("probeReset()");
    await modifierKey(page, named.Enter);
    const { entered, enteredTwice } = (await state()).views[id];
    await withDiag(page, async () => same([entered, enteredTwice], [1, 0], "handled by the app, submitted by the field"));
  }

  await check("Enter: one the app handles is not submitted by the field too", async () => {
    try {
      await enterOnce(c.popup, c.popupId);
    } finally {
      await click(c.popup, ...center((await state()).views[c.popupId].rects.a));
    }
  });

  await check("Ctrl shortcut: Ctrl+K reaches Shortcuts/Actions", async () => {
    await modifierKey(c.popup, named.K);
    await withDiag(c.popup, async () => {
      const now = await state();
      same(now.views[c.popupId].pings, 1, `pings (the framework heard ${JSON.stringify(now.keys.slice(-6))})`);
    });
  });

  await check("Tab: moves the focus from the first field to the second", async () => {
    await modifierKey(c.popup, named.Tab);
    await withDiag(c.popup, async () => {
      const view = (await state()).views[c.popupId];
      same([view.aFocus, view.bFocus], [false, true], "focus of the first and second field");
    });
  });

  /** A composition in a field of the view [id] of [page]: the composing range while it is open, then no range after the commit. */
  async function composeIn(page, id, field) {
    const view = (await state()).views[id];
    await click(page, ...center(view.rects[field]));
    await page.compose("ni", 2);
    await sleep(500);
    await withDiag(page, async () => {
      const during = (await state()).views[id];
      same(during[field], "ni", "the field during composition");
      same(during.composing[field], [0, 2], "the composing range during the composition");
    });
    await page.compose("に", 1);
    await sleep(300);
    await page.insertText("に");
    await sleep(500);
    await withDiag(page, async () => {
      const after = (await state()).views[id];
      same(after[field], "に", "the field after the commit");
      same(after.composing[field], [-1, -1], "no composing range after the commit");
    });
  }

  await check("IME: a composition shows in the field, then commits", () => composeIn(c.popup, c.popupId, "b"));

  await check("Enter after a composition: the field's submit action fires", async () => {
    const view = (await state()).views[c.popupId];
    await click(c.popup, ...center(view.rects.a));
    await c.probe("probeReset()");
    await c.popup.compose("ka", 2);
    await sleep(300);
    await c.popup.insertText("か");
    await sleep(300);
    // Firefox's composition is committed by an Enter that is the input method's, and is no submit.
    await withDiag(c.popup, async () => same((await state()).views[c.popupId].submitted, 0, "submitted by the commit"));
    await modifierKey(c.popup, named.Enter);
    await withDiag(c.popup, async () => same((await state()).views[c.popupId].submitted, 1, "submitted after the composition"));
  });

  await check("clipboard: a paste key puts the clipboard's text in the field", async () => {
    await c.popup.run("navigator.clipboard.writeText('pasted')", { gesture: true });
    // What the engine's read of the clipboard (it is the opener's navigator that reads) answers, for the report of a failure.
    await opener.run("(() => { const read = navigator.clipboard.readText.bind(navigator.clipboard); window.__clip = []; navigator.clipboard.readText = () => read().then((v) => { window.__clip.push('ok:' + v); return v; }, (e) => { window.__clip.push('err:' + e.message); throw e; }); })()");
    const before = (await state()).views[c.popupId].b;
    const view = (await state()).views[c.popupId];
    await click(c.popup, ...center(view.rects.b));
    await modifierKey(c.popup, named.V);
    await withDiag(c.popup, async () => same((await state()).views[c.popupId].b, before + "pasted", `the field (clipboard reads: ${await opener.run("JSON.stringify(window.__clip)")}, keys the framework heard: ${JSON.stringify((await state()).keys.slice(-8))}, focus a/b: ${JSON.stringify([(await state()).views[c.popupId].aFocus, (await state()).views[c.popupId].bFocus])})`));
  });

  // A field whose paste key is the app's own (it reads the clipboard and reports the key handled): the browser's paste must not
  // insert the text a second time.
  async function pasteOnce(page, id, text) {
    await page.run(`navigator.clipboard.writeText(${JSON.stringify(text)})`, { gesture: true });
    const view = (await state()).views[id];
    await click(page, ...center(view.rects.c));
    const before = (await state()).views[id].c;
    await modifierKey(page, named.V);
    await sleep(500);
    await withDiag(page, async () => same((await state()).views[id].c, before + text, `the field that pastes for itself (keys the framework heard: ${JSON.stringify((await state()).keys.slice(-6))})`));
  }

  await check("clipboard: a paste key the app handles itself inserts the text once, not twice", async () => {
    await pasteOnce(c.popup, c.popupId, "PASTE");
    await pasteOnce(c.popup, c.popupId, "again");
  });

  // The same field's copy key: the clipboard, read back as a person's own paste would, holds the field's text.
  async function copyOnce(page, id) {
    const view = (await state()).views[id];
    await click(page, ...center(view.rects.c));
    await typeAscii(page, "x");
    const text = (await state()).views[id].c;
    await page.run("navigator.clipboard.writeText('before the copy')", { gesture: true });
    await modifierKey(page, c.named.C);
    await sleep(500);
    // Safari asks the person to allow a read of text another document wrote (a prompt no driver answers): where the browser can
    // read the system clipboard itself, it does.
    const read = chrome.readClipboard ? () => chrome.readClipboard() : () => page.run("navigator.clipboard.readText()", { gesture: true });
    await withDiag(page, async () => same(await read(), text, "the clipboard after the copy key of the field that copies for itself"));
  }

  await check("clipboard: a copy key the app handles itself puts the field's text on the clipboard", () => copyOnce(c.popup, c.popupId));

  await check("control: the same composition in the opener's own view", async () => {
    await front(opener);
    await composeIn(opener, c.ownId, "b");
    await front(c.popup);
  });

  await check("focus and blur: after the other window was used, typing in this one reaches its field", async () => {
    await front(opener);
    const own = (await state()).views[c.ownId];
    await click(opener, ...center(own.rects.a));
    await typeAscii(opener, "q");
    let now = await state();
    await withDiag(opener, async () => same(now.views[c.ownId].a, "q", "the opener's field after typing there"));
    await front(c.popup);
    const view = now.views[c.popupId];
    const before = view.a;
    await click(c.popup, ...center(view.rects.a));
    await typeAscii(c.popup, "z");
    now = await state();
    await withDiag(c.popup, async () => {
      same(now.views[c.popupId].a, before + "z", "the window's field after typing there");
      same(now.views[c.ownId].a, "q", "the opener's field is left alone");
    });
  });

  // A person who goes to the other window and comes back finds the cursor where it was: the field keeps the keyboard with no click.
  await check("focus and blur: back in a window after the other one was used, typing reaches the field it had, with no click", async () => {
    await front(c.popup);
    const before = (await state()).views[c.popupId].a;
    await front(opener);
    await sleep(700);
    await front(c.popup);
    await sleep(700);
    await typeAscii(c.popup, "y");
    let now = await state();
    // The key arrives in the field. What was in it is not asked here: Firefox selects the whole text of a field it gives the focus
    // back to, so the key replaces it.
    await withDiag(c.popup, async () => {
      if (!now.views[c.popupId].a.endsWith("y")) throw new Error(`the window's field after coming back to it: expected to end with "y", got ${JSON.stringify(now.views[c.popupId].a)} (it held ${JSON.stringify(before)})`);
    });
    await front(opener);
    await sleep(700);
    await click(opener, ...center(now.views[c.ownId].rects.a));
    const own = (await state()).views[c.ownId].a;
    await front(c.popup);
    await sleep(700);
    await front(opener);
    await sleep(700);
    await typeAscii(opener, "w");
    now = await state();
    await withDiag(opener, async () => {
      if (!now.views[c.ownId].a.endsWith("w")) throw new Error(`the opener's field after coming back to it: expected to end with "w", got ${JSON.stringify(now.views[c.ownId].a)} (it held ${JSON.stringify(own)})`);
    });
    await front(c.popup);
  });

  await check("attended: going between the app's windows tells nothing; another window tells false, and coming back true", async () => {
    if (driver === "cdp") throw new NotMeasurable("a headless Chromium says every window is focused");
    // The changes are read from the app's log once back in the window: reading while the other window is in front would, in Safari,
    // bring one of the app's to the front.
    const told = async () => (await state()).attendedLog;
    await front(c.popup);
    await sleep(300);
    same((await state()).attended, true, "in the window");
    const before = (await told()).length;
    for (const page of [opener, c.popup, opener, c.popup]) {
      await front(page);
      await sleep(400);
    }
    same((await told()).slice(before), [], "between the app's windows");
    const other = await chrome.newPage();
    await other.front();
    await sleep(600);
    await other.close();
    await front(c.popup);
    await sleep(400);
    same((await told()).slice(before), [false, true], "another window, then back");
  });

  await check("frames: they keep coming with the opener minimized (the window's own animation frames as the control)", async () => {
    await c.popup.run("window.__raf = 0; (function loop() { window.__raf++; requestAnimationFrame(loop); })()");
    try {
      await chrome.minimize(opener);
    } catch (error) {
      throw new NotMeasurable(`the browser would not minimize the opener's window: ${error.message}`);
    }
    await sleep(1000);
    const hidden = await opener.run("Object.getOwnPropertyDescriptor(Document.prototype, 'visibilityState').get.call(document)");
    try {
      if (hidden !== "hidden") throw new Error(`could not hide the opener: its real visibilityState is ${hidden}`);
      const before = [(await state()).frames, await c.popup.run("window.__raf"), await c.popup.run("document.visibilityState")];
      await sleep(1500);
      const after = [(await state()).frames, await c.popup.run("window.__raf")];
      if (after[1] - before[1] < 20) throw new Error(`the window itself drew no frames (${before[1]} to ${after[1]}, visible: ${before[2]}): the control is void`);
      if (after[0] - before[0] < 20) throw new Error(`the app's frames went ${before[0]} to ${after[0]} while the window's own went ${before[1]} to ${after[1]}`);
      return `app frames ${before[0]} to ${after[0]}, the window's own ${before[1]} to ${after[1]}`;
    } finally {
      await chrome.restore(opener).catch(() => {});
      await sleep(500);
    }
  });

  await check("control: the same paste in the opener's own view", async () => {
    await front(opener);
    await opener.run("navigator.clipboard.writeText('again')", { gesture: true });
    const own = (await state()).views[c.ownId];
    await click(opener, ...center(own.rects.b));
    const before = (await state()).views[c.ownId].b;
    await modifierKey(opener, named.V);
    await withDiag(opener, async () => same((await state()).views[c.ownId].b, before + "again", `the opener's field (clipboard reads: ${await opener.run("JSON.stringify(window.__clip)")})`));
    await front(c.popup);
  });

  await check("viewDocument: a paste listener on the pop-up's document hears a paste key there once, and the opener's hears none", async () => {
    await front(c.popup);
    await c.popup.run("navigator.clipboard.writeText('doc-popup')", { gesture: true });
    const before = await state();
    const view = before.views[c.popupId];
    await click(c.popup, ...center(view.rects.b));
    await modifierKey(c.popup, named.V);
    await sleep(400);
    await withDiag(c.popup, async () => {
      const after = await state();
      same(after.views[c.popupId].pastes, before.views[c.popupId].pastes + 1, "pop-up pastes");
      same(after.views[c.ownId].pastes, before.views[c.ownId].pastes, "opener pastes");
    });
  });

  await check("viewDocument: a paste listener on the opener's document hears a paste key there once, and the pop-up's hears none", async () => {
    await front(opener);
    await opener.run("navigator.clipboard.writeText('doc-opener')", { gesture: true });
    const before = await state();
    const own = before.views[c.ownId];
    await click(opener, ...center(own.rects.b));
    await modifierKey(opener, named.V);
    await sleep(400);
    await withDiag(opener, async () => {
      const after = await state();
      same(after.views[c.ownId].pastes, before.views[c.ownId].pastes + 1, "opener pastes");
      same(after.views[c.popupId].pastes, before.views[c.popupId].pastes, "pop-up pastes");
    });
    await front(c.popup);
  });

  await check("control: the same self-pasting field in the opener's own view", async () => {
    await front(opener);
    await pasteOnce(opener, c.ownId, "own");
    await front(c.popup);
  });

  await check("control: the same Enter in the opener's own view", async () => {
    await front(opener);
    await enterOnce(opener, c.ownId);
    await front(c.popup);
  });

  await check("control: the same self-copying field in the opener's own view", async () => {
    await front(opener);
    await copyOnce(opener, c.ownId);
    await front(c.popup);
  });

  // The window sits on a screen of another scale than the opener: the target's device scale factor is emulated through the protocol,
  // the opener's stays 1. What the view draws at is read three ways: the ratio the framework reports, the canvas's pixels against
  // the view's CSS pixels, and the screenshot the browser takes of the window.
  const scaleOf = async (page, scale) => {
    if (chrome.canScale === false) throw new NotMeasurable("WebDriver classic cannot emulate devicePixelRatio");
    await page.setScale(scale);
  };
  // A headless browser reports every window as focused and fires no focus event on `bringToFront`, so the window is also pressed in
  // (a corner of the view, where nothing is), as a person's click does.
  const use = async (page) => {
    await front(page);
    await click(page, 4, 4);
  };
  const near = (value, expected, tolerance = 0.02) => typeof value === "number" && Math.abs(value - expected) <= tolerance;
  async function measure(page, id) {
    const seen = JSON.parse(await page.run(`(() => {
      const canvases = [];
      const walk = (root) => { for (const element of root.querySelectorAll('*')) { if (element.tagName === 'CANVAS') canvases.push(element); if (element.shadowRoot) walk(element.shadowRoot); } };
      walk(document);
      const canvas = canvases.sort((a, b) => b.width * b.height - a.width * a.height)[0];
      const view = document.querySelector('flutter-view');
      return JSON.stringify({ dpr: devicePixelRatio, inner: [innerWidth, innerHeight], canvasPx: canvas ? [canvas.width, canvas.height] : null, viewCss: view ? [view.clientWidth, view.clientHeight] : null });
    })()`));
    const shot = await page.screenshot();
    const view = (await state()).views[id];
    const pxPerCss = seen.canvasPx && seen.viewCss ? seen.canvasPx[0] / seen.viewCss[0] : null;
    return { dpr: seen.dpr, viewRatio: view?.ratio, canvasPx: seen.canvasPx, viewCss: seen.viewCss, inner: seen.inner, pxPerCss, shot: [shot.readUInt32BE(16), shot.readUInt32BE(20)], shotBytes: shot.length };
  }
  /** Waits for the view of [page] to draw at [scale]: the framework's ratio, one canvas pixel per device pixel, and the view the size of its window. */
  async function drawsAt(page, id, scale, what) {
    let seen;
    try {
      await waitFor(what, async () => {
        seen = await measure(page, id);
        return near(seen.dpr, scale) && near(seen.viewRatio, scale) && near(seen.pxPerCss, scale, 0.03) && seen.viewCss.every((side, index) => near(side, seen.inner[index], 1));
      }, 5000);
    } catch {
      throw new Error(`${what}: the window is at scale ${scale} and measured ${JSON.stringify(seen)}`);
    }
    return seen;
  }
  const brief = (seen) => `ratio ${seen.viewRatio}, canvas ${seen.canvasPx} px for ${seen.viewCss} CSS px, screenshot ${seen.shot}`;

  await check("ratio: a window on a screen at scale 2, the opener at 1, draws its view at 2", async () => {
    await scaleOf(c.popup, 2);
    await use(c.popup);
    return brief(await drawsAt(c.popup, c.popupId, 2, "the window's view"));
  });

  await check("ratio: the opener in front draws at 1, the window back in front at 2", async () => {
    if (chrome.canScale === false) throw new NotMeasurable("WebDriver classic cannot emulate devicePixelRatio");
    await use(opener);
    const own = await drawsAt(opener, c.ownId, 1, "the opener's view");
    await use(c.popup);
    return `${brief(own)}; then ${brief(await drawsAt(c.popup, c.popupId, 2, "the window's view"))}`;
  });

  await check("ratio: the opener brought to the front with no press in it and nothing focused in it draws at 1", async () => {
    if (chrome.canScale === false) throw new NotMeasurable("WebDriver classic cannot emulate devicePixelRatio");
    if (driver === "cdp") throw new NotMeasurable("a headless Chromium fires no focus event when a window comes to the front");
    await use(c.popup);
    await drawsAt(c.popup, c.popupId, 2, "the window's view");
    await opener.run("document.activeElement?.blur()");
    await front(opener);
    await drawsAt(opener, c.ownId, 1, "the opener's view");
    await use(c.popup);
    await drawsAt(c.popup, c.popupId, 2, "the window's view, again");
  });

  await check("ratio: a change of the window's scale is followed while it is open (1.25, 2, 1)", async () => {
    const steps = [];
    for (const scale of [1.25, 2, 1]) {
      await scaleOf(c.popup, scale);
      steps.push(`${scale}: ${brief(await drawsAt(c.popup, c.popupId, scale, `the window's view after a change to ${scale}`))}`);
    }
    return steps.join("; ");
  });

  // A page's own code, not the engine, asks `matchMedia` for the ratio too: its query hears every change that flips it, as a real one does.
  const observe = () => opener.run(`(() => {
    window.__seen = { change: [], on: [], legacy: [], removed: [], quiet: [] };
    const first = matchMedia('(resolution: 1dppx)');
    first.addEventListener('change', (event) => window.__seen.change.push([event.matches, event.media, first.matches]));
    const handler = matchMedia('(resolution: 1dppx)');
    handler.onchange = (event) => window.__seen.on.push([event.matches, event.media]);
    const legacy = matchMedia('(resolution: 1dppx)');
    legacy.addListener((event) => window.__seen.legacy.push(event.matches));
    const gone = () => window.__seen.removed.push(true);
    const removed = matchMedia('(resolution: 1dppx)');
    removed.addListener(gone);
    removed.removeListener(gone);
    const quiet = matchMedia('(resolution: 3dppx)');
    quiet.addEventListener('change', () => window.__seen.quiet.push(true));
    window.__held = [first, handler, legacy, removed, quiet];
  })()`);
  const heard = async () => JSON.parse(await opener.run("JSON.stringify(window.__seen)"));

  await check("matchMedia: a query of the page's own hears two changes in a row, with the right matches each time", async () => {
    await use(opener);
    await observe();
    await scaleOf(c.popup, 2);
    await use(c.popup);
    await drawsAt(c.popup, c.popupId, 2, "the window's view");
    await use(opener);
    await drawsAt(opener, c.ownId, 1, "the opener's view");
    const seen = await heard();
    same(seen.change, [[false, "(resolution: 1dppx)", false], [true, "(resolution: 1dppx)", true]], "the change events of a query held by the page");
    return JSON.stringify(seen.change);
  });

  await check("matchMedia: onchange and addListener hear them; a removed listener does not; a query that does not flip stays quiet", async () => {
    if (chrome.canScale === false) throw new NotMeasurable("WebDriver classic cannot emulate devicePixelRatio");
    const seen = await heard();
    same(seen.on, [[false, "(resolution: 1dppx)"], [true, "(resolution: 1dppx)"]], "onchange");
    same(seen.legacy, [false, true], "addListener");
    same(seen.removed, [], "removeListener");
    same(seen.quiet, [], "a query for 3dppx");
    same(await opener.run("window.__held.map((query) => query.matches)"), [true, true, true, true, false], "matches, read now");
  });

  await check("matchMedia: a query listened to only after the ratio changed hears the change back", async () => {
    if (chrome.canScale === false) throw new NotMeasurable("WebDriver classic cannot emulate devicePixelRatio");
    await use(opener);
    await drawsAt(opener, c.ownId, 1, "the opener's view");
    await opener.run("window.__late = matchMedia('(resolution: 1dppx)'); window.__lateSeen = []; void 0");
    await use(c.popup);
    await drawsAt(c.popup, c.popupId, 2, "the window's view");
    await opener.run("window.__late.addEventListener('change', (event) => window.__lateSeen.push(event.matches)); void 0");
    await use(opener);
    await drawsAt(opener, c.ownId, 1, "the opener's view");
    same(await opener.run("window.__lateSeen"), [true], "what it heard");
    await opener.run("window.__late = null; window.__lateSeen = null; void 0");
  });

  await check("matchMedia: a hundred switches between two windows leave no more queries held than before", async () => {
    const held = async () => (await state()).ratioQueries;
    await opener.run("window.__held = null; window.__seen = null");
    const before = await held();
    const press = async (page) => {
      await page.pointer("move", 4, 4);
      await page.pointer("down", 4, 4);
      await page.pointer("up", 4, 4);
      await sleep(60);
    };
    for (let round = 0; round < 100; round++) await press(round % 2 === 0 ? c.popup : opener);
    await sleep(500);
    await use(opener);
    const after = await held();
    if (typeof before !== "number" || after > before) throw new Error(`queries held: ${before} before, ${after} after`);
    return `${before} before, ${after} after`;
  });

  /** A tap, a drag and typing in the view [id] of [page]: each lands where it was made. */
  async function inputIn(page, id) {
    const view = (await state()).views[id];
    const shared = (await state()).shared;
    await click(page, ...center(view.rects.inc));
    same((await state()).shared, shared + 1, "the counter after a tap on its button");
    const area = view.rects.drag;
    const [x, y] = [area.x + 20, area.y + 10];
    const move = (type, at) => page.pointer(type, at[0], at[1]);
    await move("move", [x, y]);
    await move("down", [x, y]);
    for (let step = 1; step <= 8; step++) await move("move", [x + step * 10, y + step * 2]);
    await move("up", [x + 80, y + 16]);
    await sleep(400);
    const drag = (await state()).views[id].drag;
    if (!drag.down || !near(drag.down[0], 20, 1.5) || !near(drag.down[1], 10, 1.5)) throw new Error(`the drag began at ${JSON.stringify(drag.down)}, not at [20,10] of the area`);
    if (!drag.last || !near(drag.last[0], 100, 1.5) || !near(drag.last[1], 26, 1.5)) throw new Error(`the drag ended at ${JSON.stringify(drag.last)}, not at [100,26] of the area`);
    await click(page, ...center(view.rects.a));
    const before = (await state()).views[id].a;
    await typeAscii(page, "k");
    same((await state()).views[id].a, before + "k", "the field after typing in it");
  }

  for (const scale of [2, 1.25]) {
    await check(`input at scale ${scale}: a tap, a drag and typing in the window land where they are made, the opener at 1`, async () => {
      await scaleOf(c.popup, scale);
      await use(c.popup);
      await drawsAt(c.popup, c.popupId, scale, "the window's view");
      await withDiag(c.popup, () => inputIn(c.popup, c.popupId));
    });
  }

  await check("input in the opener with the window open at scale 2: a tap, a drag and typing land where they are made", async () => {
    await scaleOf(c.popup, 2);
    await use(opener);
    await drawsAt(opener, c.ownId, 1, "the opener's view");
    await withDiag(opener, () => inputIn(opener, c.ownId));
    await scaleOf(c.popup, 1);
    await use(c.popup);
  });

  await check("zoom: the opener zoomed while a window is in use, then used again, draws at its new ratio", async () => {
    await scaleOf(c.popup, 2);
    await use(c.popup);
    await drawsAt(c.popup, c.popupId, 2, "the window's view");
    await scaleOf(opener, 1.5);
    await sleep(700);
    await drawsAt(c.popup, c.popupId, 2, "the window's view, still in use");
    await use(opener);
    try {
      return brief(await drawsAt(opener, c.ownId, 1.5, "the opener's view after its zoom"));
    } finally {
      await scaleOf(opener, 1);
      await scaleOf(c.popup, 1);
      await use(c.popup);
    }
  });

  await check("close by the person: the window's view is removed, AppWindows forgets it, and the opener keeps running", async () => {
    const closing = c.popup;
    c.activePage = opener;
    await closing.close();
    await waitFor("the view removed", async () => {
      const now = await state();
      return now.popupViews.length === 0 && Object.keys(now.views).length === 1 && now.windows.length === 0;
    }, 8000);
    const before = (await state()).frames;
    await sleep(500);
    if ((await state()).frames <= before) throw new Error("the opener stopped drawing");
  });

  await check("close by the app: handle.close() removes the view and the browser window", async () => {
    await c.openPopup();
    await front(opener);
    await opener.run("window.probeClose()");
    await waitFor("the view and window gone", async () => {
      const now = await state();
      return now.popupViews.length === 0 && Object.keys(now.views).length === 1 && now.windows.length === 0 && !(await targets()).includes(c.popup.id);
    }, 8000);
  });

  await check("blocked pop-up: window.open with no click behind it returns null, nothing opens, and the content is shown inline", async () => {
    if (chrome.canBlockPopups === false) throw new NotMeasurable("safaridriver allows window.open without a click");
    const known = await targets();
    const before = (await state()).inline;
    same(await opener.run("window.probeOpenWithoutClick()"), "blocked", "the answer");
    const now = await state();
    same(now.refusal, "blocked", "AppWindows.lastRefusal");
    same(now.inline, before + 1, "the content shown inline");
    same(now.windows.length, 0, "AppWindows.windows");
    same((await targets()).filter((id) => !known.includes(id)), [], "new browser windows");
    same(now.popupViews, [], "views other than the page's");
  });

  await check("ratio: when the window in use closes, the opener's view draws at its own again", async () => {
    if (chrome.canScale === false) throw new NotMeasurable("WebDriver classic cannot emulate devicePixelRatio");
    await c.openPopup();
    await scaleOf(c.popup, 2);
    await use(c.popup);
    await drawsAt(c.popup, c.popupId, 2, "the window's view");
    await use(opener);
    await use(c.popup);
    await opener.run("window.probeClose()");
    await waitFor("the window gone", async () => (await state()).popupViews.length === 0, 8000);
    return brief(await drawsAt(opener, c.ownId, 1, "the opener's view"));
  });

  await check("close by the opener: its pagehide closes every window", async () => {
    await c.openPopup();
    const first = c.popup.id;
    await c.openPopup();
    const second = c.popup.id;
    same((await state()).windows.length, 2, "two windows open");
    await front(opener);
    await opener.navigate("about:blank");
    await waitFor("both windows gone", async () => !(await targets()).some((id) => id === first || id === second), 10_000);
  });

  // A frame is always waiting as the click comes: the panel has an animation that runs.
  await check("tab: the first window is a tab, which hides the page in its click, and the app goes on drawing", async () => {
    await opener.navigate(`${origin}/index.html${query ? `${query}&` : "?"}tab`);
    await waitFor("the page", async () => opener.run("typeof window.probeState === 'function' && Object.values(JSON.parse(window.probeState()).views).some((view) => view.rects.open)").catch(() => false), 60_000);
    await sleep(1000);
    const known = await targets();
    await click(opener, ...center((await state()).views[(await ids()).own].rects.open));
    const found = await waitFor("the tab", async () => (await targets()).find((each) => !known.includes(each)), 15_000);
    const tab = await c.attach(found);
    c.activePage = tab;
    const hidden = await tab.run("Object.getOwnPropertyDescriptor(Document.prototype, 'visibilityState').get.call(window.opener.document)");
    if (hidden !== "hidden") throw new NotMeasurable(`the page is ${hidden} beside its tab`);
    await waitFor("a view drawn in the tab", async () => {
      const now = await state();
      return now.views[now.popupViews.at(-1)]?.rects.a;
    }, 15_000);
    const before = (await state()).frames;
    await sleep(1500);
    const after = (await state()).frames;
    if (after - before < 5) throw new Error(`the app's frames went ${before} to ${after}`);
    await front(opener);
    await opener.run("window.probeClose()");
    await waitFor("the tab gone", async () => !(await targets()).includes(found), 8000);
    return `the app's frames ${before} to ${after}`;
  });
}

try {
  const browserName = driver === "bidi" ? "firefox" : driver === "webdriver" ? "safari" : path.basename(browser).replace(/\.exe$/, "");
  const all = await runBrowser(browserName, allowed);
  const passed = all.filter((each) => each.ok).length;
  const failed = all.filter((each) => each.ok === false).length;
  const unmeasured = all.filter((each) => each.ok === null).length;
  console.log(`\n${passed} ok, ${failed} failed, ${unmeasured} not measurable here`);
  if (out) writeFileSync(out, JSON.stringify(all, null, 2));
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
