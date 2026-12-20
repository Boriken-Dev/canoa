// What a person can do in a window that is another view of the running app, in a real browser: type, compose with an IME, press
// Enter, Tab and a shortcut, switch between windows, close either side. The page is `app/` (build it first); real input is
// dispatched into each browser window's own target through the DevTools protocol.
//
// The browser is started from a clean profile and lets pop-ups open with a click: open and draw, the pointer, one state in both views, typing ASCII and non-ASCII, arrow keys,
//    Backspace, Enter, a Ctrl shortcut, Tab, a composition, a paste, focus switching, frames with the opener minimized, and the
//    three ways a window ends (the person closes it, the app closes it, the opener closes), and a window the browser refuses to
//    open, which falls back inline.
//
//   cd app && flutter build web --release --no-web-resources-cdn
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node popup_view.mjs
//
// `CANEY_OUT` writes the results as JSON. The exit code is 1 when any item failed.
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";

import { lastCall, Session } from "./cdp.mjs";

const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_OUT: out } = process.env;
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };
const CTRL = 2;
const SHIFT = 8;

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
  chrome?.kill();
  process.exit(1);
}, 1_200_000);

/** One browser: every item's outcome, as `{ item, ok, detail }`. */
async function runBrowser(name, flags, items) {
  const results = [];
  const profile = path.join(work, `profile-${name}`);
  chrome = spawn(browser, [
    "--headless=new", `--user-data-dir=${profile}`, "--remote-debugging-port=0", "--no-first-run", "--no-default-browser-check",
    "--window-size=1000,720", "--no-sandbox", ...flags, "about:blank",
  ], { stdio: "ignore" });
  const debug = await waitFor("the browser", () => {
    try {
      return readFileSync(path.join(profile, "DevToolsActivePort"), "utf8").split("\n")[0];
    } catch {
      return null;
    }
  }, 60_000);
  const root = new Session((await (await fetch(`http://127.0.0.1:${debug}/json/version`)).json()).webSocketDebuggerUrl);
  await root.call("Browser.grantPermissions", { origin, permissions: ["clipboardReadWrite", "clipboardSanitizedWrite"] });
  const targets = async () => (await (await fetch(`http://127.0.0.1:${debug}/json/list`)).json()).filter((each) => each.type === "page");
  async function attach(target) {
    const page = new Session(target.webSocketDebuggerUrl);
    page.id = target.id;
    await page.call("Page.enable");
    await page.call("Runtime.enable");
    return page;
  }

  async function check(item, run) {
    let record;
    try {
      const detail = await run();
      record = { item, ok: true, detail: detail ?? "" };
    } catch (error) {
      let seen = "";
      try {
        const now = JSON.parse(await opener.run("window.probeState()"));
        seen = ` | app: ${JSON.stringify({ frames: now.frames, inline: now.inline, refusal: now.refusal, available: now.available, windows: now.windows, popupViews: now.popupViews, views: Object.keys(now.views) })} console: ${opener.logs.slice(-5).join(" // ")}`;
      } catch (reading) {
        seen = ` | the app could not be read: ${String(reading.message).slice(0, 100)}`;
      }
      record = { item, ok: false, detail: `${String(error.message).slice(0, 700)}${seen}` };
    }
    results.push({ browser: name, ...record });
    console.log(`[${name}] ${record.ok ? "ok  " : "FAIL"} ${item}${record.detail ? `: ${record.detail}` : ""}`);
  }

  const made = await (await fetch(`http://127.0.0.1:${debug}/json/new?about:blank`, { method: "PUT" })).json();
  const opener = await attach(made);
  await opener.call("Page.bringToFront");
  await opener.call("Page.navigate", { url: `${origin}/index.html` });
  await waitFor("the page", () => opener.run("typeof window.probeState === 'function' && Boolean(window.caneyApp) && Boolean(document.querySelector('flutter-view'))").catch(() => false), 60_000).catch((error) => {
    throw new Error(`${error.message}; the page's console: ${opener.logs.slice(-8).join(" // ")}`);
  });
  await sleep(1500);

  const state = async () => JSON.parse(await opener.run("window.probeState()"));
  const mouse = (page, type, x, y) => page.call("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1, buttons: type === "mousePressed" ? 1 : 0 });
  async function click(page, x, y) {
    await mouse(page, "mouseMoved", x, y);
    await mouse(page, "mousePressed", x, y);
    await mouse(page, "mouseReleased", x, y);
    await sleep(500);
  }
  const center = (rect) => [rect.x + rect.w / 2, rect.y + rect.h / 2];
  const front = async (page) => {
    await page.call("Page.bringToFront");
    await sleep(300);
  };
  const ids = async () => {
    const now = await state();
    const popup = now.popupViews.at(-1);
    const own = Object.keys(now.views).find((key) => !now.popupViews.includes(Number(key)));
    return { now, popup: popup === undefined ? undefined : String(popup), own };
  };
  async function modifierKey(page, { key: keyName, code, vk, modifiers = 0, text }) {
    const held = [[CTRL, "Control", "ControlLeft", 17], [SHIFT, "Shift", "ShiftLeft", 16]].filter(([flag]) => modifiers & flag);
    let down = 0;
    for (const [flag, modifierName, modifierCode, modifierVk] of held) {
      down |= flag;
      await page.call("Input.dispatchKeyEvent", { type: "rawKeyDown", key: modifierName, code: modifierCode, windowsVirtualKeyCode: modifierVk, nativeVirtualKeyCode: modifierVk, modifiers: down });
    }
    const base = { key: keyName, code, windowsVirtualKeyCode: vk, nativeVirtualKeyCode: vk, modifiers };
    await page.call("Input.dispatchKeyEvent", { type: text ? "keyDown" : "rawKeyDown", ...base, ...(text ? { text, unmodifiedText: text } : {}) });
    await page.call("Input.dispatchKeyEvent", { type: "keyUp", ...base });
    for (const [flag, modifierName, modifierCode, modifierVk] of held.reverse()) {
      down &= ~flag;
      await page.call("Input.dispatchKeyEvent", { type: "keyUp", key: modifierName, code: modifierCode, windowsVirtualKeyCode: modifierVk, nativeVirtualKeyCode: modifierVk, modifiers: down });
    }
    await sleep(350);
  }
  const named = {
    Backspace: { key: "Backspace", code: "Backspace", vk: 8 },
    Enter: { key: "Enter", code: "Enter", vk: 13, text: "\r" },
    Tab: { key: "Tab", code: "Tab", vk: 9 },
    Left: { key: "ArrowLeft", code: "ArrowLeft", vk: 37 },
    K: { key: "k", code: "KeyK", vk: 75, modifiers: CTRL },
    V: { key: "v", code: "KeyV", vk: 86, modifiers: CTRL },
  };
  async function typeAscii(page, text) {
    for (const character of text) await modifierKey(page, { key: character, code: `Key${character.toUpperCase()}`, vk: character.toUpperCase().charCodeAt(0), text: character });
  }
  /** What the window's document says, for the evidence of a failure. */
  const diag = async (page) => {
    const text = await page.run(`(() => { const active = document.activeElement; return JSON.stringify({ active: active?.tagName, value: active?.value, hasFocus: document.hasFocus(), visible: document.visibilityState, dpr: devicePixelRatio, views: document.querySelectorAll('flutter-view').length }); })()`).catch((error) => String(error.message));
    const own = await opener.run("JSON.stringify({ openerHasFocus: document.hasFocus(), visible: document.visibilityState })").catch(() => "?");
    return `${text} ${own} console: ${opener.logs.slice(-4).join(" // ")}`;
  };
  const withDiag = async (page, run) => {
    try {
      return await run();
    } catch (error) {
      throw new Error(`${error.message} | ${await diag(page)}`);
    }
  };

  const context = { opener, root, debug, targets, attach, state, click, center, front, ids, modifierKey, named, typeAscii, withDiag, check, waitFor, same, sleep, popup: undefined, popupId: undefined, ownId: undefined };

  /** Clicks "open" in the opener's own view and waits for the window's target and the view drawn in it. */
  context.openPopup = async () => {
    const known = (await targets()).map((each) => each.id);
    await front(opener);
    const view = (await state()).views[(await ids()).own];
    await click(opener, ...center(view.rects.open));
    const target = await waitFor("the popup's target", async () => (await targets()).find((each) => !known.includes(each.id)), 15_000);
    const page = await attach(target);
    await waitFor("the popup's view", async () => {
      const now = await state();
      const id = now.popupViews.at(-1);
      return id !== undefined && now.views[id]?.rects.a && now.frames > 0;
    }, 15_000);
    await front(page);
    context.popup = page;
    const found = await ids();
    context.popupId = found.popup;
    context.ownId = found.own;
    return found;
  };

  await items(context);
  root.close();
  chrome.kill();
  await sleep(800);
  return results;
}

/** The browser that lets pop-ups open. */
async function allowed(c) {
  const { opener, root, debug, targets, state, click, center, front, ids, modifierKey, named, typeAscii, withDiag, check, waitFor, same, sleep } = c;

  await check("open: window.open in the click, a view added to the window's document, drawn", async () => {
    const found = await c.openPopup();
    const view = found.now.views[found.popup];
    if (!view.width || view.width < 100) throw new Error(`the view has no size: ${JSON.stringify(view.width)}`);
    same(await c.popup.run("document.querySelectorAll('flutter-view').length"), 1, "flutter-view elements in the window's document");
    same(await c.popup.run("document.title"), "caney probe window", "the window's title");
    const shot = await c.popup.call("Page.captureScreenshot", { format: "png" });
    const bytes = Buffer.from(shot.data, "base64").length;
    if (bytes < 2500) throw new Error(`the window's picture is ${bytes} bytes, blank`);
    if (process.env.CANEY_SHOT) writeFileSync(path.join(process.env.CANEY_SHOT, "popup.png"), Buffer.from(shot.data, "base64"));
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
    await c.popup.call("Input.insertText", { text: "é你😀" });
    await sleep(400);
    await withDiag(c.popup, async () => same((await state()).views[c.popupId].a, "helloé你😀", "the field"));
  });

  await check("arrow keys: Left moves the caret, and the framework's selection follows", async () => {
    await c.popup.call("Input.dispatchKeyEvent", { type: "rawKeyDown", key: "End", code: "End", windowsVirtualKeyCode: 35, nativeVirtualKeyCode: 35 });
    await c.popup.call("Input.dispatchKeyEvent", { type: "keyUp", key: "End", code: "End", windowsVirtualKeyCode: 35, nativeVirtualKeyCode: 35 });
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
    await opener.run("window.probeReset()");
    await modifierKey(c.popup, named.Enter);
    await withDiag(c.popup, async () => same((await state()).views[c.popupId].submitted, 1, "submitted"));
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
    let seen;
    const view = (await state()).views[id];
    await click(page, ...center(view.rects[field]));
    await page.call("Input.imeSetComposition", { text: "ni", selectionStart: 2, selectionEnd: 2 });
    await sleep(500);
    await withDiag(page, async () => {
      const during = (await state()).views[id];
      same(during[field], "ni", "the field during composition");
      seen = during.composing;
    });
    await page.call("Input.imeSetComposition", { text: "に", selectionStart: 1, selectionEnd: 1 });
    await sleep(300);
    await page.call("Input.insertText", { text: "に" });
    await sleep(500);
    await withDiag(page, async () => {
      const after = (await state()).views[id];
      same(after[field], "に", "the field after the commit");
      same(after.composing, [-1, -1], "no composing range after the commit");
    });
    return `composing range seen during the composition: ${JSON.stringify(seen)}`;
  }

  await check("IME: a composition shows in the field, then commits", () => composeIn(c.popup, c.popupId, "b"));

  await check("Enter after a composition: the field's submit action fires", async () => {
    const view = (await state()).views[c.popupId];
    await click(c.popup, ...center(view.rects.a));
    await c.popup.call("Input.imeSetComposition", { text: "ka", selectionStart: 2, selectionEnd: 2 });
    await sleep(300);
    await c.popup.call("Input.insertText", { text: "か" });
    await sleep(300);
    await opener.run("window.probeReset()");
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

  await check("frames: they keep coming with the opener minimized (the window's own animation frames as the control)", async () => {
    await c.popup.run("window.__raf = 0; (function loop() { window.__raf++; requestAnimationFrame(loop); })()");
    const { windowId } = await root.call("Browser.getWindowForTarget", { targetId: opener.id });
    await root.call("Browser.setWindowBounds", { windowId, bounds: { windowState: "minimized" } });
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
      await root.call("Browser.setWindowBounds", { windowId, bounds: { windowState: "normal" } });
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

  await check("control: the same self-pasting field in the opener's own view", async () => {
    await front(opener);
    await pasteOnce(opener, c.ownId, "own");
    await front(c.popup);
  });

  await check("close by the person: the window's view is removed, AppWindows forgets it, and the opener keeps running", async () => {
    const closing = c.popup;
    await fetch(`http://127.0.0.1:${debug}/json/close/${closing.id}`);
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
      return now.popupViews.length === 0 && Object.keys(now.views).length === 1 && now.windows.length === 0 && !(await targets()).some((each) => each.id === c.popup.id);
    }, 8000);
  });

  await check("blocked pop-up: window.open with no click behind it returns null, nothing opens, and the content is shown inline", async () => {
    const known = (await targets()).map((each) => each.id);
    const before = (await state()).inline;
    same(await opener.run("window.probeOpenWithoutClick()"), "blocked", "the answer");
    const now = await state();
    same(now.refusal, "blocked", "AppWindows.lastRefusal");
    same(now.inline, before + 1, "the content shown inline");
    same(now.windows.length, 0, "AppWindows.windows");
    same((await targets()).map((each) => each.id).filter((id) => !known.includes(id)), [], "new browser windows");
    same(now.popupViews, [], "views other than the page's");
  });

  await check("close by the opener: its pagehide closes every window", async () => {
    await c.openPopup();
    const first = c.popup.id;
    await c.openPopup();
    const second = c.popup.id;
    same((await state()).windows.length, 2, "two windows open");
    await front(opener);
    await opener.call("Page.navigate", { url: "about:blank" });
    await waitFor("both windows gone", async () => !(await targets()).some((each) => each.id === first || each.id === second), 10_000);
  });
}

try {
  const all = await runBrowser(path.basename(browser).replace(/\.exe$/, ""), [], allowed);
  console.log(`\n${all.filter((each) => each.ok).length} ok, ${all.filter((each) => !each.ok).length} failed`);
  if (out) writeFileSync(out, JSON.stringify(all, null, 2));
  exitCode = all.every((each) => each.ok) ? 0 : 1;
} catch (error) {
  console.log(`FAILED: ${error.stack ?? error}`);
} finally {
  clearTimeout(watchdog);
  chrome?.kill();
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
