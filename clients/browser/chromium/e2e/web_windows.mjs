// The web app's windows in a real browser: the session list, the Files panel and a terminal's shells of the real app
// (`app/tool/windows_page.dart`: two conversations answered by an agent in the page, a folder of two files and a shell that runs what
// it is typed), each opened as a browser window of its own, a child of the page.
//
//  - a session opens in a window that is a child of the page (window.opener), sends from there, and the answer reaches both;
//  - a terminal opens in a window that types into the page's shell, and closing the window leaves the shell where it was;
//  - a paste key in the terminal's window (the browser's own paste event) reaches that window's shell once and no other, Ctrl+Shift+C
//    there copies, and a terminal in the page itself still takes its own paste while the window is open;
//  - a file dropped in a window goes to the conversation shown there and to no hidden tab, the drag over says `copy` where a place takes
//    it and `none` where none does, and the browser never opens it;
//  - a file opens in a window that draws the file the page serves it;
//  - a link clicked in a window opens its page in a new tab, by that window's own click;
//  - the conversation's right panel goes out to a window of its own with its tabs, a file clicked there opens in it and in no third
//    window, and its button brings it back beside the conversation;
//  - a panel with a terminal in it, the right one and the bottom one, goes out and comes back with the shell it had (the same one, not
//    started again), its screen and scroll, and the file the other tab held; what is typed before, in the window and after arrives once
//    and in order, the keyboard goes to the terminal after a click in each place, and a control shows keys meant for another field do not;
//  - the setting: with "this window" a click on a session shows it where it is, with "new windows" the same click opens a window and
//    shows nothing here, and a click on a file does the same;
//  - with `views`, the window's keyboard, against the real composer: ASCII, non-ASCII, a composition, Backspace, the caret, Enter, Tab,
//    a Ctrl shortcut, a paste, focus and blur between two windows, and frames with the page minimized, each read from what the
//    framework holds (`canoaWindowsFocus`), and three controls that take one shim of the page away and expect its check to fail.
//
// A window is another view of the one running app, drawn into the browser window the click opened; there is no second copy of the app.
//
//   cd app && flutter build web --release --no-web-resources-cdn -t tool/windows_page.dart -o <dir>
//   CANOA_E2E_BROWSER=path/to/chrome CANOA_E2E_PAGE=<dir> [CANOA_E2E_SHOT=<dir for pictures>] node e2e/web_windows.mjs
//   CANOA_E2E_WINDOWED=1 (real windows, not headless) adds whether the person is at the app as the focus moves between windows; the
//   paste and minimized checks are written for headless and depend there on the desktop
import { spawn } from "node:child_process";
import { createReadStream, existsSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";

import { lastCall, Session } from "./cdp.mjs";

const { CANOA_E2E_BROWSER: browser, CANOA_E2E_PAGE: pageDir, CANOA_E2E_SHOT: shots } = process.env;
if (!browser || !pageDir) throw new Error("set CANOA_E2E_BROWSER and CANOA_E2E_PAGE");
// Real windows on the desktop, whose focus the system gives: only then can whether the person is at the app be read.
const windowed = process.env.CANOA_E2E_WINDOWED === "1";
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };

const server = http.createServer((request, response) => {
  const name = decodeURIComponent(new URL(request.url, "http://x").pathname).replace(/^\/+/, "") || "index.html";
  const file = path.join(pageDir, name);
  if (!file.startsWith(path.resolve(pageDir)) || !existsSync(file)) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, { "content-type": TYPES[path.extname(file)] ?? "application/octet-stream" });
  createReadStream(file).pipe(response);
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

const work = mkdtempSync(path.join(tmpdir(), "canoa-web-windows-"));
const profile = path.join(work, "profile");
if (shots) mkdirSync(shots, { recursive: true });
const results = [];
// CANOA_E2E_ONLY=text runs only the checks whose name has that text, for a run on a part while it is written.
async function check(name, run) {
  if (process.env.CANOA_E2E_ONLY && !name.includes(process.env.CANOA_E2E_ONLY)) return;
  try {
    await run();
    results.push(`ok   ${name}`);
  } catch (error) {
    results.push(`FAIL ${name}: ${String(error.message).slice(0, 800)}`);
  }
  console.log(results.at(-1));
}
async function waitFor(what, test, ms = 60_000) {
  const until = Date.now() + ms;
  for (;;) {
    const value = await test();
    if (value) return value;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(150);
  }
}
const same = (actual, expected, what) => {
  if (JSON.stringify(actual) !== JSON.stringify(expected)) throw new Error(`${what}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(actual)}`);
};

let chrome;
let root;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log(`FAILED: the run took too long, at: ${lastCall()}`);
  chrome?.kill();
  process.exit(1);
}, 900_000);
try {
  chrome = spawn(browser, [
    ...(windowed ? [] : ["--headless=new"]), "--mute-audio", `--user-data-dir=${profile}`, "--remote-debugging-port=0", "--no-first-run", "--no-default-browser-check",
    "--window-size=1100,760", "about:blank",
  ], { stdio: "ignore" });
  const debug = await waitFor("the browser", () => {
    try {
      return readFileSync(path.join(profile, "DevToolsActivePort"), "utf8").split("\n")[0];
    } catch {
      return null;
    }
  });
  const targets = async () => (await (await fetch(`http://127.0.0.1:${debug}/json/list`)).json()).filter((each) => each.type === "page");
  const attach = async (target) => {
    const page = new Session(target.webSocketDebuggerUrl);
    page.id = target.id;
    await page.call("Page.enable");
    await page.call("Runtime.enable");
    await page.call("Emulation.setFocusEmulationEnabled", { enabled: true });
    return page;
  };
  const closeTarget = (id) => fetch(`http://127.0.0.1:${debug}/json/close/${id}`).catch(() => null);
  root = new Session((await (await fetch(`http://127.0.0.1:${debug}/json/version`)).json()).webSocketDebuggerUrl);
  await root.call("Browser.grantPermissions", { origin, permissions: ["clipboardReadWrite", "clipboardSanitizedWrite"] });

  /** The page of the app: the session list, the files and the page's own agent. */
  async function openApp() {
    const made = await (await fetch(`http://127.0.0.1:${debug}/json/new?about:blank`, { method: "PUT" })).json();
    const page = await attach(made);
    await page.call("Page.bringToFront");
    await page.call("Page.navigate", { url: `${origin}/index.html` });
    await waitFor("the app", () => page.run("typeof window.canoaWindowsState === 'function' && Boolean(document.querySelector('flutter-view, flt-glass-pane'))").catch(() => false));
    await sleep(1500);
    await page.run("document.querySelector('flt-semantics-placeholder')?.click()");
    await sleep(500);
    return page;
  }
  const state = async (page) => JSON.parse(await page.run("window.canoaWindowsState()"));
  /** A window the page opened: the blank page a view is drawn into. */
  const isWindow = (each) => each.url === "about:blank";
  /** The windows the page opened, that are not in [known]: their targets, as they appear. */
  async function newWindow(known, what) {
    return waitFor(what, async () => (await targets()).find((each) => !known.includes(each.id) && isWindow(each)), 30_000);
  }
  const labels = (page) => page.run(`[...document.querySelectorAll('flt-semantics')].map((node) => node.getAttribute('aria-label') || node.textContent).join('\\n')`);
  /** The middle of the smallest semantics node whose label has [text], or null. */
  const nodeBox = (page, text) => page.run(`(() => {
    const area = (each) => { const rect = each.getBoundingClientRect(); return rect.width * rect.height; };
    const node = [...document.querySelectorAll('flt-semantics')].filter((each) => (each.getAttribute('aria-label') || each.textContent).includes(${JSON.stringify(text)})).sort((a, b) => area(a) - area(b))[0];
    if (!node) return null;
    const rect = node.getBoundingClientRect();
    return { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 };
  })()`);
  const mouse = (page, type, x, y) => page.call("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1, buttons: type === "mousePressed" ? 1 : 0 });
  async function click(page, x, y) {
    await mouse(page, "mouseMoved", x, y);
    await mouse(page, "mousePressed", x, y);
    await mouse(page, "mouseReleased", x, y);
    await sleep(900);
  }
  async function clickOn(page, text) {
    const box = await waitFor(`'${text}' on screen`, () => nodeBox(page, text).catch(() => null), 20_000);
    await click(page, box.x, box.y);
  }
  async function enter(page) {
    const base = { key: "Enter", code: "Enter", windowsVirtualKeyCode: 13, nativeVirtualKeyCode: 13 };
    await page.call("Input.dispatchKeyEvent", { type: "rawKeyDown", ...base, text: "\r" });
    await page.call("Input.dispatchKeyEvent", { type: "keyUp", ...base });
    await sleep(600);
  }
  const CTRL = 2;
  const SHIFT = 8;
  /** One key, with the modifiers held around it, as the protocol sends a keyboard's. */
  async function key(page, { key: name, code, vk, modifiers = 0, text }) {
    const held = [[CTRL, "Control", "ControlLeft", 17], [SHIFT, "Shift", "ShiftLeft", 16]].filter(([flag]) => modifiers & flag);
    let down = 0;
    for (const [flag, modifierName, modifierCode, modifierVk] of held) {
      down |= flag;
      await page.call("Input.dispatchKeyEvent", { type: "rawKeyDown", key: modifierName, code: modifierCode, windowsVirtualKeyCode: modifierVk, nativeVirtualKeyCode: modifierVk, modifiers: down });
    }
    const base = { key: name, code, windowsVirtualKeyCode: vk, nativeVirtualKeyCode: vk, modifiers };
    await page.call("Input.dispatchKeyEvent", { type: text ? "keyDown" : "rawKeyDown", ...base, ...(text ? { text, unmodifiedText: text } : {}) });
    await page.call("Input.dispatchKeyEvent", { type: "keyUp", ...base });
    for (const [flag, modifierName, modifierCode, modifierVk] of held.reverse()) {
      down &= ~flag;
      await page.call("Input.dispatchKeyEvent", { type: "keyUp", key: modifierName, code: modifierCode, windowsVirtualKeyCode: modifierVk, nativeVirtualKeyCode: modifierVk, modifiers: down });
    }
    await sleep(300);
  }
  const keys = {
    Backspace: { key: "Backspace", code: "Backspace", vk: 8 },
    Enter: { key: "Enter", code: "Enter", vk: 13, text: "\r" },
    Tab: { key: "Tab", code: "Tab", vk: 9 },
    End: { key: "End", code: "End", vk: 35 },
    Left: { key: "ArrowLeft", code: "ArrowLeft", vk: 37 },
    K: { key: "k", code: "KeyK", vk: 75, modifiers: CTRL },
    V: { key: "v", code: "KeyV", vk: 86, modifiers: CTRL },
    ShiftA: { key: "A", code: "KeyA", vk: 65, modifiers: CTRL | SHIFT },
    ShiftC: { key: "C", code: "KeyC", vk: 67, modifiers: CTRL | SHIFT },
  };
  const typeKeys = async (page, text) => {
    for (const character of text) {
      await key(page, character === " " ? { key: " ", code: "Space", vk: 32, text: " " } : { key: character, code: `Key${character.toUpperCase()}`, vk: character.toUpperCase().charCodeAt(0), text: character });
    }
  };
  /** The framework's focus: the view it is in and, for a text field, its text, selection and composing range. */
  const focusState = async (app) => JSON.parse(await app.run("window.canoaWindowsFocus()"));
  /** The window as a page of its own, in front and with its semantics on. */
  async function intoWindow(target) {
    const page = await attach(target);
    await page.call("Page.bringToFront");
    await waitFor("the window's view", () => page.run("Boolean(document.querySelector('flutter-view, flt-glass-pane'))").catch(() => false));
    await sleep(2000);
    await page.run("document.querySelector('flt-semantics-placeholder')?.click()");
    await sleep(600);
    return page;
  }
  const shot = async (page, name) => {
    if (!shots) return;
    const { data } = await page.call("Page.captureScreenshot", { format: "png" });
    writeFileSync(path.join(shots, name), Buffer.from(data, "base64"));
  };

  // The field of a conversation window's composer is this far above the window's bottom edge: the box, and the line of controls under it.
  const composerFromBottom = 73;

  const app = await openApp();
  const known = [app.id, ...(await targets()).map((each) => each.id)];
  same((await state(app)).openInNewWindows, false, "the page starts with this window");

  let sessionWindow;
  await check("a session opens in a window of its own that is a child of the page, with the conversation's title", async () => {
    await app.run("window.canoaWindowsOpenSession('Fix calc')", { gesture: true });
    const target = await newWindow(known, "the session's window");
    known.push(target.id);
    sessionWindow = await intoWindow(target);
    same(await sessionWindow.run("window.opener !== null"), true, "the window is opened by the page");
    await waitFor("the title", async () => (await sessionWindow.run("document.title")).startsWith("Fix calc"));
    const held = await state(app);
    same(held.sessions.find((each) => each.title === "Fix calc").poppedOut, true, "the page knows it");
    same(held.windows, ["Fix calc"], "the page lists the window");
    await shot(sessionWindow, "session_window.png");
  });

  const atApp = "the person is at the app in the page and in its window, and not in a window that is not the app's";
  if (!windowed) {
    results.push(`skip ${atApp}: a headless browser gives every page the focus (CANOA_E2E_WINDOWED=1)`);
    console.log(results.at(-1));
  } else {
    await check(atApp, async () => {
      const attended = async () => (await state(app)).attended;
      const pages = [app, sessionWindow];
      for (const page of pages) await page.call("Emulation.setFocusEmulationEnabled", { enabled: false });
      const { targetId } = await root.call("Target.createTarget", { url: "data:text/html,<title>other</title>", newWindow: true });
      try {
        const other = await attach({ id: targetId, webSocketDebuggerUrl: (await targets()).find((each) => each.id === targetId).webSocketDebuggerUrl });
        await other.call("Emulation.setFocusEmulationEnabled", { enabled: false });
        const seen = [];
        const at = async (page, where, expected) => {
          await page.call("Page.bringToFront");
          const value = await waitFor(`attended ${expected} with ${where} in front`, async () => ((await attended()) === expected ? String(expected) : null), 10_000)
            .catch(async () => String(await attended()));
          seen.push(`${where}: ${value} (page hasFocus ${await app.run("document.hasFocus()")})`);
          return value === String(expected);
        };
        const all = [
          await at(app, "the page", true),
          await at(sessionWindow, "the window", true),
          await at(other, "another window", false),
          await at(sessionWindow, "the window again", true),
          await at(other, "another window again", false),
          await at(app, "the page again", true),
        ];
        console.log(`attended: ${seen.join("; ")}`);
        other.close();
        if (all.includes(false)) throw new Error(seen.join("; "));
      } finally {
        await closeTarget(targetId);
        for (const page of pages) await page.call("Emulation.setFocusEmulationEnabled", { enabled: true });
      }
    });
  }

  await check("a message sent from the window reaches the conversation, and the answer is in the window and in the page", async () => {
    // The composer is the box along the bottom of the window.
    const [width, height] = await sessionWindow.run("[innerWidth, innerHeight]");
    await click(sessionWindow, width / 2, height - composerFromBottom);
    await waitFor("the keyboard in the composer", () => sessionWindow.run("/INPUT|TEXTAREA/.test(document.activeElement?.tagName ?? '')").catch(() => false), 10_000);
    await sessionWindow.call("Input.insertText", { text: "hello from the window" });
    await sleep(400);
    await enter(sessionWindow);
    const held = await waitFor("the answer", async () => {
      const now = await state(app);
      const texts = now.sessions.find((each) => each.title === "Fix calc").messages;
      return texts.some((text) => text.includes("echo: hello from the window")) ? now : null;
    }, 30_000);
    same(held.sessions.find((each) => each.title === "Fix calc").messages.some((text) => text === "hello from the window"), true, "the question is in the conversation");
    await waitFor("the answer in the window", async () => (await labels(sessionWindow)).includes("echo: hello from the window"), 30_000);
    await shot(sessionWindow, "session_after_send.png");
  });

  await check("a paste key puts the clipboard's text in the composer once,", async () => {
    const [width, height] = await sessionWindow.run("[innerWidth, innerHeight]");
    await click(sessionWindow, width / 2, height - composerFromBottom);
    await waitFor("the keyboard in the composer", () => sessionWindow.run("/INPUT|TEXTAREA/.test(document.activeElement?.tagName ?? '')").catch(() => false), 10_000);
    await sessionWindow.run("navigator.clipboard.writeText('PASTE')", { gesture: true });
    await key(sessionWindow, keys.V);
    const held = await sessionWindow.run("document.activeElement?.value ?? ''");
    same(held.split("PASTE").length - 1, 1, `the composer holds ${JSON.stringify(held)}, PASTE`);
    for (let i = 0; i < 5; i++) await key(sessionWindow, keys.Backspace);
  });

  let terminalWindow;
  await check("a terminal opens in a window that types into the page's shell", async () => {
    await app.run("window.canoaWindowsOpenTerminal()", { gesture: true });
    const target = await newWindow(known, "the terminal's window");
    known.push(target.id);
    terminalWindow = await intoWindow(target);
    same(await terminalWindow.run("window.opener !== null"), true, "the window is opened by the page");
    await waitFor("the shell drawn in the window", async () => (await state(app)).shellsOpened === 1, 20_000);
    // The shell takes the keyboard on its own when the window opens; a click makes sure.
    const [width, height] = await terminalWindow.run("[innerWidth, innerHeight]");
    await click(terminalWindow, width / 2, height / 2);
    // The terminal takes its keys from the keyboard events; its text input exists only while the page's accessibility tree is off.
    await typeKeys(terminalWindow, "echo hi");
    await enter(terminalWindow);
    const held = await waitFor("the shell to run the line", async () => {
      const now = await state(app);
      return now.shellScreen.includes("ran: echo hi") ? now : null;
    }, 20_000);
    same(held.shellsOpened, 1, "the window opened no shell of its own");
    same(held.shellWrites[0].includes("echo hi"), true, "the typing reached the page's shell");
    await shot(terminalWindow, "terminal_window.png");
  });

  await check("closing the terminal window leaves the shell running, and it opens again on the same shell", async () => {
    await closeTarget(terminalWindow.id);
    await waitFor("the window gone", async () => (await state(app)).items.length === 0, 20_000);
    const held = await state(app);
    same(held.shellsOpened, 1, "the shell stays the page's");
    same(held.shellScreen.includes("ran: echo hi"), true, "with the screen it had");
    await app.run("window.canoaWindowsOpenTerminal()", { gesture: true });
    const again = await newWindow(known, "the terminal's window again");
    known.push(again.id);
    await waitFor("it is served", async () => (await state(app)).items.length === 1, 20_000);
    same((await state(app)).shellsOpened, 1, "no shell was made for the new window");
    await closeTarget(again.id);
  });

  await check("a paste key in the terminal's window reaches that shell once and no other, a copy key there copies, and the page's own terminal still takes its paste", async () => {
    const writesOf = async () => (await state(app)).shellWriteLists;
    const count = (shell, text) => shell.filter((each) => each === text).length;
    // The page's own terminal, a second shell, beside the window's.
    await app.run("window.canoaWindowsShowPageTerminal(true)");
    await waitFor("the page's own shell", async () => (await state(app)).shellsOpened === 2, 20_000);
    await app.run("window.canoaWindowsOpenTerminal()", { gesture: true });
    const target = await newWindow(known, "the terminal's window for the paste");
    known.push(target.id);
    const window = await intoWindow(target);
    try {
      const [width, height] = await window.run("[innerWidth, innerHeight]");
      await click(window, width / 2, height / 2);

      // The browser's own paste event: the clipboard is set and Ctrl+V is a key, as a person's.
      await window.run("navigator.clipboard.writeText('PASTE-WINDOW')", { gesture: true });
      await key(window, keys.V);
      await waitFor("the window's paste in its shell", async () => count((await writesOf())[0], "PASTE-WINDOW") >= 1, 5_000).catch(() => null);
      let lists = await writesOf();
      same(count(lists[0], "PASTE-WINDOW"), 1, "the window's shell got the paste once");
      same(count(lists[1], "PASTE-WINDOW"), 0, "the page's shell got none");
      if (lists.flat().some((each) => each.includes("\x16"))) throw new Error("a shell was sent ^V");

      // Copy: the whole screen is selected with the keyboard, and Ctrl+Shift+C puts it on the clipboard.
      await window.run("navigator.clipboard.writeText('stale')", { gesture: true });
      await key(window, keys.ShiftA);
      await key(window, keys.ShiftC);
      const copied = await window.run("navigator.clipboard.readText()", { gesture: true });
      if (!copied.includes("ran: echo hi")) throw new Error(`the copy put ${JSON.stringify(copied)} on the clipboard`);

      // The page's own terminal, with the window open.
      await app.call("Page.bringToFront");
      const [pageWidth, pageHeight] = await app.run("[innerWidth, innerHeight]");
      await click(app, 320 + (pageWidth - 320) / 2, pageHeight - 110);
      await app.run("navigator.clipboard.writeText('PASTE-PAGE')", { gesture: true });
      await key(app, keys.V);
      await waitFor("the page's paste in its shell", async () => count((await writesOf())[1], "PASTE-PAGE") >= 1, 5_000).catch(() => null);
      lists = await writesOf();
      same(count(lists[1], "PASTE-PAGE"), 1, "the page's shell got its paste once");
      same(count(lists[0], "PASTE-PAGE"), 0, "the window's shell got none of it");
      same(count(lists[0], "PASTE-WINDOW"), 1, "and the window's paste is still the only one");

    } finally {
      await app.run("window.canoaWindowsShowPageTerminal(false)");
      await closeTarget(target.id);
      await waitFor("the window gone", async () => (await state(app)).items.length === 0, 20_000);
    }
  });

  const view = "views";
  let composer;
  let pasted;
  let other;
  const compose = async (page) => {
    const [width, height] = await page.run("[innerWidth, innerHeight]");
    await click(page, width / 2, height - composerFromBottom);
    await waitFor("the keyboard in the composer", async () => (await focusState(app)).field !== null, 10_000);
  };
  const field = async () => (await focusState(app)).field;
  const text = async () => (await field())?.text;

  await check(`${view}: a click on the composer gives it the keyboard, in the window's own view`, async () => {
    composer = sessionWindow;
    await compose(composer);
    same(await composer.run("/INPUT|TEXTAREA/.test(document.activeElement?.tagName ?? '')"), true, "the window's active element is the hidden input");
    const { view: viewId } = await focusState(app);
    if (!viewId || viewId <= 1) throw new Error(`the focus is in view ${viewId}, not a window's`);
  });

  await check(`${view}: ASCII typed with key events reaches the composer`, async () => {
    await typeKeys(composer, "hello");
    same(await text(), "hello", "the composer");
  });

  await check(`${view}: non-ASCII inserted text (é, a CJK character, an emoji) reaches the composer`, async () => {
    await composer.call("Input.insertText", { text: "é你😀" });
    await sleep(400);
    same(await text(), "helloé你😀", "the composer");
  });

  await check(`${view}: the arrow keys move the framework's caret, not only the browser's`, async () => {
    await key(composer, keys.End);
    await key(composer, keys.Left);
    await key(composer, keys.Left);
    const held = await field();
    same(held.selection[0], held.selection[1], "a collapsed caret");
    same(held.selection[0], 6, "the caret two Left presses from the end of 'helloé你😀'");
  });

  await check(`${view}: Backspace removes the character before the caret`, async () => {
    await key(composer, keys.Backspace);
    same(await text(), "hello你😀", "the composer");
  });

  await check(`${view}: Ctrl+K reaches the framework's keyboard`, async () => {
    await app.run("window.canoaWindowsKeysReset()");
    await key(composer, keys.K);
    const heard = JSON.parse(await app.run("window.canoaWindowsKeys()"));
    if (!heard.includes("down:K+ctrl")) throw new Error(`the framework heard ${JSON.stringify(heard)}`);
  });

  await check(`${view}: Tab moves the framework's focus and the browser's stays in the window`, async () => {
    await key(composer, keys.Tab);
    const held = await focusState(app);
    same(held.field, null, "the composer no longer has the focus");
    if (!held.view) throw new Error("the framework's focus went nowhere");
    const tag = await composer.run("document.activeElement?.tagName");
    if (tag === "BODY") throw new Error("the browser's own Tab took the focus out of the view");
  });

  await check(`${view}: a composition shows in the composer, and the commit leaves no composing range`, async () => {
    await compose(composer);
    await composer.call("Input.imeSetComposition", { text: "ni", selectionStart: 2, selectionEnd: 2 });
    await sleep(500);
    same(await text(), "hello你😀ni", "the composer during the composition");
    await composer.call("Input.imeSetComposition", { text: "に", selectionStart: 1, selectionEnd: 1 });
    await sleep(300);
    await composer.call("Input.insertText", { text: "に" });
    await sleep(500);
    const held = await field();
    same(held.text, "hello你😀に", "the composer after the commit");
    same(held.composing, [-1, -1], "no composing range after the commit");
  });

  await check(`${view}: a paste key puts the clipboard's text in the composer`, async () => {
    await composer.run("navigator.clipboard.writeText('pasted')", { gesture: true });
    await key(composer, keys.V);
    pasted = await text();
    if (!pasted.startsWith("hello你😀に") || !pasted.includes("pasted")) throw new Error(`the composer holds ${JSON.stringify(pasted)}`);
  });

  await check(`${view}: Enter sends what is in the composer, from the window`, async () => {
    await key(composer, keys.Enter);
    await waitFor("the answer", async () => (await state(app)).sessions.find((each) => each.title === "Fix calc").messages.includes(`echo: ${pasted}`), 20_000);
  });

  /** [str] typed into [page], whose composer must then hold what it did plus [str]. */
  const typedInto = async (page, str) => {
    await page.call("Page.bringToFront");
    await compose(page);
    const before = await text();
    await typeKeys(page, str);
    same(await text(), before + str, "the composer typed into");
  };
  const typedIntoOpener = async (str) => {
    await app.call("Page.bringToFront");
    // A text field's semantics node is an input holding its label.
    const box = await waitFor("the page's own field", () => app.run(`(() => {
      const node = [...document.querySelectorAll('input, textarea, flt-semantics')].find((each) => (each.getAttribute('aria-label') || '').includes('opener field'));
      if (!node) return null;
      const rect = node.getBoundingClientRect();
      return { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 };
    })()`), 10_000);
    await click(app, box.x, box.y);
    await waitFor("the keyboard in the page's own field", async () => (await focusState(app)).view === 1, 10_000);
    const before = (await field()).text;
    await typeKeys(app, str);
    same(await text(), before + str, "the page's own field typed into");
  };
  const betweenWindows = async () => {
    await typedIntoOpener("o");
    await typedInto(other, "b");
    await typedIntoOpener("p");
    await typedInto(composer, "a");
    await typedInto(other, "c");
    await typedIntoOpener("q");
  };
  await check(`${view}: typing goes to the window that was clicked last, between the page and two windows`, async () => {
    const before = (await targets()).map((each) => each.id);
    await app.run("window.canoaWindowsOpenSession('Plan docs')", { gesture: true });
    const target = await newWindow(before, "the second session window");
    known.push(target.id);
    other = await intoWindow(target);
    await betweenWindows();
  });

  await check(`${view}: frames keep coming with the page minimized, drawn from the window`, async () => {
    await composer.call("Page.bringToFront");
    await compose(composer);
    const { windowId } = await root.call("Browser.getWindowForTarget", { targetId: app.id });
    await app.call("Emulation.setFocusEmulationEnabled", { enabled: false });
    await root.call("Browser.setWindowBounds", { windowId, bounds: { windowState: "minimized" } });
    await sleep(1000);
    try {
      same(await app.run("Object.getOwnPropertyDescriptor(Document.prototype, 'visibilityState').get.call(document)"), "hidden", "the page's own visibility");
      const before = await app.run("window.canoaWindowsFrames()");
      // Each character is a frame the framework has to draw; the caret's own blinking adds more.
      for (const character of "frames") {
        await composer.call("Input.insertText", { text: character });
        await sleep(250);
      }
      const after = await app.run("window.canoaWindowsFrames()");
      if (after - before < 6) throw new Error(`the framework drew ${after - before} frames while 6 characters were typed`);
    } finally {
      await root.call("Browser.setWindowBounds", { windowId, bounds: { windowState: "normal" } });
      await app.call("Emulation.setFocusEmulationEnabled", { enabled: true });
      await sleep(500);
    }
  });

  // The controls: one shim of the page taken away, and the check that depends on it must fail, or the check says nothing.
  const minimizedFrames = async (characters) => {
    await composer.call("Page.bringToFront");
    await compose(composer);
    const { windowId } = await root.call("Browser.getWindowForTarget", { targetId: app.id });
    await app.call("Emulation.setFocusEmulationEnabled", { enabled: false });
    await root.call("Browser.setWindowBounds", { windowId, bounds: { windowState: "minimized" } });
    await sleep(1000);
    try {
      same(await app.run("Object.getOwnPropertyDescriptor(Document.prototype, 'visibilityState').get.call(document)"), "hidden", "the page's own visibility");
      const before = await app.run("window.canoaWindowsFrames()");
      for (const character of characters) {
        await composer.call("Input.insertText", { text: character });
        await sleep(250);
      }
      return (await app.run("window.canoaWindowsFrames()")) - before;
    } finally {
      await root.call("Browser.setWindowBounds", { windowId, bounds: { windowState: "normal" } });
      await app.call("Emulation.setFocusEmulationEnabled", { enabled: true });
      await sleep(500);
    }
  };
  await check(`control: without the visibility shim, no frames are drawn with the page minimized`, async () => {
    await app.run("delete document.visibilityState; delete document.hidden");
    const drawn = await minimizedFrames("stop");
    if (drawn >= 4) throw new Error(`${drawn} frames were drawn without the shim: the check proves nothing`);
  });

  await check(`control: without the widened type checks, Enter in a window sends nothing`, async () => {
    await app.run("for (const name of ['KeyboardEvent', 'CompositionEvent', 'InputEvent', 'PointerEvent', 'HTMLInputElement', 'HTMLTextAreaElement']) delete window[name][Symbol.hasInstance]");
    await composer.call("Page.bringToFront");
    await compose(composer);
    await composer.call("Input.insertText", { text: "control" });
    await sleep(300);
    await key(composer, keys.Enter);
    await sleep(1500);
    if ((await state(app)).sessions.find((each) => each.title === "Fix calc").messages.some((each) => each.includes("control"))) {
      throw new Error("Enter sent the message without the shim: the check proves nothing");
    }
  });

  await check(`control: without the focus shim, typing between two windows fails`, async () => {
    await app.run("delete document.activeElement");
    let failed = false;
    try {
      await betweenWindows();
    } catch {
      failed = true;
    }
    if (!failed) throw new Error("typing between two windows worked without the shim: the check proves nothing");
  });

  if (other) await closeTarget(other.id);

  // Attaching: a composer in a window of its own, over the real composer and the drop target the app draws (`_AttachPane`).
  const attachments = async (title) => (await state(app)).attachments[title];
  const countOf = (list, name) => list.filter((each) => each === name).length;
  const withAttachWindow = async (run) => {
    await app.run("window.canoaWindowsOpenAttach()", { gesture: true });
    const target = await newWindow(known, "the attach window");
    known.push(target.id);
    const window = await intoWindow(target);
    try {
      await run(window);
    } finally {
      await closeTarget(target.id);
      await waitFor("the window gone", async () => (await state(app)).items.length === 0, 20_000);
    }
  };
  const files = path.join(work, "files");
  mkdirSync(files, { recursive: true });
  for (const name of ["drop.txt", "chosen.txt", "page_drop.txt", "outside.txt", "tab_one.txt", "tab_two.txt"]) writeFileSync(path.join(files, name), `contents of ${name}`);
  /** A real drop of [paths] on [page] at ([x], [y]): the browser's own drag events, with files. */
  async function dropFiles(page, paths, x, y) {
    const data = { items: [], files: paths, dragOperationsMask: 1 };
    for (const type of ["dragEnter", "dragOver", "drop"]) {
      await page.call("Input.dispatchDragEvent", { type, x, y, data });
      await sleep(200);
    }
    await sleep(800);
  }
  const copyImage = (page) => page.run(`(async () => {
    const canvas = document.createElement('canvas');
    canvas.width = canvas.height = 8;
    const context = canvas.getContext('2d');
    context.fillStyle = 'red';
    context.fillRect(0, 0, 8, 8);
    const blob = await new Promise((resolve) => canvas.toBlob(resolve, 'image/png'));
    await navigator.clipboard.write([new ClipboardItem({ 'image/png': blob })]);
  })()`, { gesture: true });

  await check("attach: a file dropped on a conversation's composer in a window attaches to that conversation once and to no other", async () => {
    await app.run("window.canoaWindowsShowPageAttach(true)");
    await sleep(1000);
    await withAttachWindow(async (window) => {
      const [width, height] = await window.run("[innerWidth, innerHeight]");
      await dropFiles(window, [path.join(files, "drop.txt")], width / 2, height / 2);
      const held = await waitFor("the dropped file", async () => countOf(await attachments("Fix calc"), "drop.txt") >= 1 ? await attachments("Fix calc") : null, 5_000).catch(() => []);
      same(countOf(held, "drop.txt"), 1, "the window's conversation holds the dropped file once");
      same(countOf(await attachments("Plan docs"), "drop.txt"), 0, "the page's conversation holds none of it");
    });
  });

  await check("attach: a file dropped on the page's own composer attaches to its conversation once, with no window open", async () => {
    await app.run("window.canoaWindowsShowPageAttach(true)");
    await sleep(1000);
    await app.call("Page.bringToFront");
    const [pageWidth, pageHeight] = await app.run("[innerWidth, innerHeight]");
    await dropFiles(app, [path.join(files, "page_drop.txt")], 320 + (pageWidth - 320) / 2, pageHeight - 130);
    await waitFor("the file dropped on the page", async () => countOf(await attachments("Plan docs"), "page_drop.txt") >= 1, 5_000).catch(() => null);
    same(countOf(await attachments("Plan docs"), "page_drop.txt"), 1, "the page's conversation holds its own dropped file once");
    same(countOf(await attachments("Fix calc"), "page_drop.txt"), 0, "the window's conversation holds none of it");
  });

  await check("attach: an image pasted with Ctrl+V in the page's own composer attaches once to its conversation", async () => {
    await app.call("Page.bringToFront");
    const [pageWidth, pageHeight] = await app.run("[innerWidth, innerHeight]");
    await click(app, 320 + (pageWidth - 320) / 2, pageHeight - 46);
    await waitFor("the keyboard in the composer", async () => (await focusState(app)).field !== null, 10_000);
    await copyImage(app);
    await key(app, keys.V);
    await waitFor("the pasted image", async () => (await attachments("Plan docs")).some((each) => each.startsWith("Pasted image")), 5_000).catch(() => null);
    await sleep(500);
    same((await attachments("Plan docs")).filter((each) => each.startsWith("Pasted image")).length, 1, "the page's conversation holds one pasted image");
    same((await attachments("Fix calc")).filter((each) => each.startsWith("Pasted image")).length, 0, "the window's conversation holds none");
  });

  await check("attach: the attach button in the page's own composer opens the file chooser, and the file chosen is attached once", async () => {
    await app.call("DOM.enable");
    await app.call("Page.setInterceptFileChooserDialog", { enabled: true });
    try {
      const opened = app.expect("Page.fileChooserOpened", 8_000);
      opened.catch(() => null);
      await clickOn(app, "Add to the message");
      await clickOn(app, "Add files or images");
      const { backendNodeId } = await opened;
      await app.call("DOM.setFileInputFiles", { files: [path.join(files, "chosen.txt")], backendNodeId });
      await waitFor("the chosen file", async () => countOf(await attachments("Plan docs"), "chosen.txt") >= 1, 5_000).catch(() => null);
      same(countOf(await attachments("Plan docs"), "chosen.txt"), 1, "the page's conversation holds the chosen file once "+JSON.stringify((await state(app)).attachments));
    } finally {
      await app.call("Page.setInterceptFileChooserDialog", { enabled: false });
    }
  });

  await check("attach: a file dropped on a window that has no composer is not opened there by the browser", async () => {
    await app.run("window.canoaWindowsOpenTerminal()", { gesture: true });
    const target = await newWindow(known, "the terminal window for a drop");
    known.push(target.id);
    const window = await intoWindow(target);
    try {
      // What the window's own handlers made of each event, read after them: a drop the browser would act on is one nobody cancelled.
      await window.run("window.__drags = []; for (const type of ['dragover', 'drop']) window.addEventListener(type, (event) => window.__drags.push([type, event.defaultPrevented, event.dataTransfer.dropEffect]))");
      const [width, height] = await window.run("[innerWidth, innerHeight]");
      await dropFiles(window, [path.join(files, "outside.txt")], width / 2, height / 2);
      const seen = await window.run("window.__drags");
      // The drag over says nothing here takes the file, so the browser sends no drop at all; one that did come would have to be cancelled.
      same(seen.some(([type, prevented]) => type === "dragover" && prevented), true, `the drag over was cancelled (${JSON.stringify(seen.slice(-2))})`);
      same(seen.filter(([type]) => type === "dragover").every(([, , effect]) => effect === "none"), true, "the browser was told nothing here takes it");
      same(seen.every(([type, prevented]) => type !== "drop" || prevented), true, "and no drop the browser would act on came");
      same(await window.run("Boolean(document.querySelector('flutter-view, flt-glass-pane'))"), true, "the window still holds the app's view");
    } finally {
      await closeTarget(target.id);
      await waitFor("the window gone", async () => (await state(app)).items.length === 0, 20_000);
    }
  });

  await check("attach: with two conversations as tabs of one window, a dropped file goes to the one shown, and after the tabs are switched to the other", async () => {
    await app.run("window.canoaWindowsOpenAttachTabs()", { gesture: true });
    const target = await newWindow(known, "the window of two tabs");
    known.push(target.id);
    const window = await intoWindow(target);
    try {
      // The tabs are the page's conversations in the order it keeps them; the first of them is shown first.
      const titles = (await state(app)).sessions.map((session) => session.title);
      const held = async () => Object.fromEntries(await Promise.all(titles.map(async (title) => [title, await attachments(title)])));
      const [width, height] = await window.run("[innerWidth, innerHeight]");
      await window.run("window.__effects = []; window.addEventListener('dragover', (event) => window.__effects.push(event.dataTransfer.dropEffect))");
      await dropFiles(window, [path.join(files, "tab_one.txt")], width / 2, height / 2);
      const first = await waitFor("the file on a tab", async () => {
        const now = await held();
        return titles.find((title) => countOf(now[title], "tab_one.txt") >= 1);
      }, 5_000);
      const now = await held();
      same(titles.map((title) => countOf(now[title], "tab_one.txt")).join(), titles.map((title) => (title === first ? 1 : 0)).join(), "the first file is in the one conversation, once");
      same(first, titles[0], "and that is the tab shown first");
      same((await window.run("window.__effects")).every((effect) => effect === "copy"), true, "the browser was told the drop is taken");
      await app.run("window.canoaWindowsShowAttachTab(1)");
      await sleep(500);
      await dropFiles(window, [path.join(files, "tab_two.txt")], width / 2, height / 2);
      await waitFor("the second file", async () => countOf((await held())[titles[1]], "tab_two.txt") >= 1, 5_000).catch(() => null);
      const after = await held();
      same(countOf(after[titles[1]], "tab_two.txt"), 1, "the second file is in the conversation now shown");
      same(countOf(after[titles[0]], "tab_two.txt"), 0, "and not in the hidden one");
      same(countOf(after[titles[0]], "tab_one.txt"), 1, "the first file stayed where it was");
    } finally {
      await closeTarget(target.id);
      await waitFor("the window gone", async () => (await state(app)).items.length === 0, 20_000);
    }
  });

  await check("attach: an image pasted with Ctrl+V in a window's composer attaches once to that conversation", async () => {
    await withAttachWindow(async (window) => {
      const [width, height] = await window.run("[innerWidth, innerHeight]");
      await click(window, width / 2, height - 46);
      await waitFor("the keyboard in the composer", () => window.run("/INPUT|TEXTAREA/.test(document.activeElement?.tagName ?? '')").catch(() => false), 10_000);
      const images = async (title) => (await attachments(title)).filter((each) => each.startsWith("Pasted image")).length;
      const [here, there] = [await images("Fix calc"), await images("Plan docs")];
      await copyImage(window);
      await key(window, keys.V);
      await waitFor("the pasted image", async () => (await images("Fix calc")) > here, 5_000).catch(() => null);
      await sleep(500);
      same((await images("Fix calc")) - here, 1, "the window's conversation took one pasted image");
      same((await images("Plan docs")) - there, 0, "the page's took none");
    });
  });

  await check("attach: the attach button in a window opens the file chooser there, and the file chosen is attached once", async () => {
    await withAttachWindow(async (window) => {
      await window.call("DOM.enable");
      await window.call("Page.setInterceptFileChooserDialog", { enabled: true });
      await app.call("Page.setInterceptFileChooserDialog", { enabled: true });
      const inWindow = window.expect("Page.fileChooserOpened", 6_000);
      const inPage = app.expect("Page.fileChooserOpened", 6_000);
      inWindow.catch(() => null);
      inPage.catch(() => null);
      await clickOn(window, "Add to the message");
      await clickOn(window, "Add files or images");
      let opened;
      try {
        opened = await inWindow;
      } catch {
        const stray = await inPage.then(() => true, () => false);
        throw new Error(stray ? "the file chooser opened in the page, not the window" : "no file chooser opened");
      } finally {
        await app.call("Page.setInterceptFileChooserDialog", { enabled: false });
      }
      await window.call("DOM.setFileInputFiles", { files: [path.join(files, "chosen.txt")], backendNodeId: opened.backendNodeId });
      await waitFor("the chosen file", async () => countOf(await attachments("Fix calc"), "chosen.txt") >= 1, 5_000).catch(() => null);
      await sleep(500);
      same(countOf(await attachments("Fix calc"), "chosen.txt"), 1, "the window's conversation holds the chosen file once");
    });
  });

  await check("the session's own window has the attach button, which opens the file chooser there, and the file chosen goes to that conversation once", async () => {
    writeFileSync(path.join(files, "session_chosen.txt"), "contents of session_chosen.txt");
    await sessionWindow.call("Page.bringToFront");
    await sessionWindow.call("DOM.enable");
    await sessionWindow.call("Page.setInterceptFileChooserDialog", { enabled: true });
    await app.call("Page.setInterceptFileChooserDialog", { enabled: true });
    const inWindow = sessionWindow.expect("Page.fileChooserOpened", 6_000);
    const inPage = app.expect("Page.fileChooserOpened", 6_000);
    inWindow.catch(() => null);
    inPage.catch(() => null);
    await clickOn(sessionWindow, "Add to the message");
    await clickOn(sessionWindow, "Add files or images");
    let opened;
    try {
      opened = await inWindow;
    } catch {
      const stray = await inPage.then(() => true, () => false);
      throw new Error(stray ? "the file chooser opened in the page, not the session's window" : "no file chooser opened");
    } finally {
      await app.call("Page.setInterceptFileChooserDialog", { enabled: false });
      await sessionWindow.call("Page.setInterceptFileChooserDialog", { enabled: false });
    }
    await sessionWindow.call("DOM.setFileInputFiles", { files: [path.join(files, "session_chosen.txt")], backendNodeId: opened.backendNodeId });
    await waitFor("the chosen file", async () => countOf(await attachments("Fix calc"), "session_chosen.txt") >= 1, 5_000).catch(() => null);
    await sleep(500);
    same(countOf(await attachments("Fix calc"), "session_chosen.txt"), 1, "the session's conversation holds the chosen file once");
    same(countOf(await attachments("Plan docs"), "session_chosen.txt"), 0, "the other conversation holds none of it");
    await shot(sessionWindow, "session_attached.png");
  });

  await app.run("window.canoaWindowsShowPageAttach(false)");

  await check("a link clicked in a window opens its page in a new tab, from that window's own click", async () => {
    // Nothing serves the address: the tab that opens on it is what is checked. The page itself has no click, so a tab it opened would be blocked.
    const address = `${origin}/linked-page`;
    const before = (await targets()).map((each) => each.id);
    await app.run(`window.canoaWindowsOpenLink(${JSON.stringify(address)})`, { gesture: true });
    const target = await newWindow(known, "the link's window");
    known.push(target.id);
    const window = await intoWindow(target);
    try {
      await clickOn(window, "open the linked page");
      const opened = await waitFor("the linked page's tab", async () => (await targets()).find((each) => !before.includes(each.id) && each.url === address), 15_000);
      known.push(opened.id);
      same((await targets()).filter((each) => each.url === address).length, 1, "one tab for one click");
      await closeTarget(opened.id);
    } finally {
      await closeTarget(target.id);
      await waitFor("the window gone", async () => (await state(app)).items.length === 0, 20_000);
    }
  });

  await check("a click on a session shows it here with 'this window', and opens a window with 'new windows'", async () => {
    await closeTarget(sessionWindow.id);
    await sleep(1500);
    const before = (await targets()).map((each) => each.id);
    await app.run("window.canoaWindowsOpenIn('this_window')");
    await clickOn(app, "Plan docs");
    const here = await state(app);
    same(here.selected, "Plan docs", "this window: the click selects");
    same((await targets()).map((each) => each.id).sort(), before.sort(), "this window: no window opens");

    await app.run("window.canoaWindowsOpenIn('new_windows')");
    await sleep(500);
    await clickOn(app, "Fix calc");
    const opened = await waitFor("a window for the click", async () => (await targets()).find((each) => !before.includes(each.id) && isWindow(each)), 20_000);
    known.push(opened.id);
    const there = await state(app);
    same(there.selected, "Plan docs", "new windows: the click selects nothing here");
    same(there.openInNewWindows, true, "the setting reached the page's windows");
    same(there.sessions.find((each) => each.title === "Fix calc").poppedOut, true, "and the session is in the window");
    await closeTarget(opened.id);
  });

  await check("a click on a file shows it in the panel with 'this window', and in a window with 'new windows'", async () => {
    await app.run("window.canoaWindowsOpenIn('this_window')");
    await sleep(500);
    const before = (await targets()).map((each) => each.id);
    await clickOn(app, "todo.txt");
    await shot(app, "file_in_panel.png");
    await waitFor("the file read for the panel", async () => (await state(app)).filesRead.includes("/ws/todo.txt"), 15_000);
    same((await state(app)).items, [], "this window: no window for the file");
    same((await targets()).map((each) => each.id).sort(), before.sort(), "this window: no window opens");
    // Back to the listing.
    await app.run("window.canoaWindowsOpenIn('new_windows')");
    await sleep(500);
    await app.run("location.reload()");
    await waitFor("the app again", () => app.run("typeof window.canoaWindowsState === 'function' && Boolean(document.querySelector('flutter-view, flt-glass-pane'))").catch(() => false));
    await sleep(1500);
    await app.run("document.querySelector('flt-semantics-placeholder')?.click()");
    await app.run("window.canoaWindowsOpenIn('new_windows')");
    await sleep(500);
    await clickOn(app, "notes.txt");
    const target = await waitFor("a window for the file", async () => (await targets()).find((each) => !before.includes(each.id) && isWindow(each)), 20_000);
    const window = await intoWindow(target);
    await waitFor("the file read for the window", async () => (await state(app)).filesRead.includes("/ws/notes.txt"), 30_000);
    await waitFor("the window listed", async () => (await state(app)).items.length === 1, 10_000);
    await shot(window, "file_window.png");
    await closeTarget(target.id);
  });

  await check("the right panel goes out to a window with its tabs, a file opens in it and in no window of its own, and it comes back", async () => {
    await waitFor("the file's window gone", async () => (await state(app)).items.length === 0, 20_000);
    same((await state(app)).panel, "closed", "the panel starts closed");
    const before = (await targets()).map((each) => each.id);
    await app.run("window.canoaWindowsPanelOut()", { gesture: true });
    const target = await waitFor("the panel's window", async () => (await targets()).find((each) => !before.includes(each.id) && isWindow(each)), 20_000);
    known.push(target.id);
    const window = await intoWindow(target);
    same(await window.run("window.opener !== null"), true, "the window is opened by the page");
    same((await state(app)).panel, "window", "the page knows the panel is out");
    await waitFor("the files and the way back in the window", async () => {
      const seen = await labels(window);
      return seen.includes("todo.txt") && seen.includes("Back to the main window") && seen.includes("New tab");
    }, 20_000);
    await shot(window, "panel_window.png");
    // With 'new windows' set, a file in the panel's own window opens there: it is in a window already.
    const opened = (await targets()).map((each) => each.id);
    await clickOn(window, "todo.txt");
    await sleep(1500);
    same((await state(app)).items, [], "no window for the file");
    same((await targets()).map((each) => each.id).sort(), opened.sort(), "no third window opens");
    await clickOn(window, "Back to the main window");
    await waitFor("the window gone", async () => !(await targets()).some((each) => each.id === target.id), 20_000);
    await waitFor("the panel beside the conversation", async () => (await state(app)).panel === "beside", 10_000);
    await waitFor("the panel's tab in the page", async () => (await labels(app)).includes("New tab"), 10_000);
    await shot(app, "panel_back.png");
  });

  // A panel with a terminal in it goes out to a window and comes back, the right one and the bottom one. The shell is the page's
  // stand-in (`ran: LINE`), the panel's own, apart from the one the terminal windows above use.
  const panelOf = async () => JSON.parse(await app.run("window.canoaWindowsPanelState()"));
  /** Where the panel's terminal is drawn and where its scroll stands, in the coordinates of the view it is in. */
  const terminalBox = async () => JSON.parse(await app.run("window.canoaWindowsPanelTerminal()"));
  /** A click on the terminal where it is drawn in [page]: the keyboard must go to it from there. */
  async function clickTerminal(page) {
    await page.call("Page.bringToFront");
    const box = await waitFor("the panel's terminal on screen", () => terminalBox().catch(() => null), 20_000);
    await click(page, box.x, box.y);
    return box;
  }
  /** The scroll made by the wheel over the terminal in [page]: to the top, then [down] pixels back. */
  async function scrollTerminal(page, down) {
    const box = await clickTerminal(page);
    await page.call("Input.dispatchMouseEvent", { type: "mouseMoved", x: box.x, y: box.y });
    for (let i = 0; i < 12; i++) {
      await page.call("Input.dispatchMouseEvent", { type: "mouseWheel", x: box.x, y: box.y, deltaX: 0, deltaY: -2000 });
      await sleep(100);
    }
    await sleep(400);
    for (let moved = 0; moved < down; moved += 100) {
      await page.call("Input.dispatchMouseEvent", { type: "mouseWheel", x: box.x, y: box.y, deltaX: 0, deltaY: 100 });
      await sleep(150);
    }
    await sleep(500);
    const now = await terminalBox();
    if (!(now.pixels > 0 && now.pixels < now.max)) throw new Error(`the terminal did not scroll to the middle: ${JSON.stringify(now)}`);
    return now;
  }
  let typedInPanel = "";
  /** [token] typed after a click on the terminal in [page]; the shell must have been sent all that was typed so far, once and in order. */
  async function typeInPanel(page, token, where) {
    await clickTerminal(page);
    await typeKeys(page, token);
    typedInPanel += token;
    await waitFor(`'${token}' in the shell`, async () => ((await panelOf()).writes[0] ?? "").length >= typedInPanel.length, 8_000).catch(() => null);
    const held = await panelOf();
    same(held.writes, [typedInPanel], `what the shell was sent after typing '${token}' ${where}`);
  }
  const trimmed = (text) => text.replace(/\s+$/, "");
  const tab = async (page, name) => {
    await clickOn(page, name).catch(async (error) => {
      throw new Error(`${error.message}; the page says ${JSON.stringify((await labels(page)).slice(0, 600))}`);
    });
  };

  /** Whether [page] shows the file the Files tab opened (its name and size in the viewer's bar and the way back to the folder). */
  const fileShown = async (page) => {
    const seen = await labels(page);
    return seen.includes("todo.txt") && seen.includes("16 bytes") && seen.includes("Back to the folder");
  };

  for (const slot of ["right", "bottom"]) {
    let target;
    await check(`the ${slot} panel with a terminal goes out to a window and back, with its shell, its screen, its scroll and what the other tab held`, async () => {
      const aside = slot === "right";
      typedInPanel = "";
      try {
      await app.call("Page.bringToFront");
      await app.run("window.canoaWindowsPanelReset()");
      await waitFor("the panels closed", async () => (await panelOf()).shells === 0, 10_000);
      if (aside) {
        await app.run("window.canoaWindowsPanelShow('right', 'files')");
        await app.run("window.canoaWindowsPanelFile('/ws/todo.txt')");
        await waitFor("the file read", async () => (await panelOf()).filesRead.includes("/ws/todo.txt"), 15_000);
      }
      await app.run(`window.canoaWindowsPanelShow('${slot}', 'terminal')`);
      await waitFor("the shell started", async () => (await panelOf()).shells === 1 && (await terminalBox()) !== null, 30_000).catch(async (error) => {
        await shot(app, `panel_${slot}_terminal_missing.png`);
        const { screen, ...rest } = await panelOf();
        throw new Error(`${error.message}: the panels say ${JSON.stringify(rest)} and the terminal ${JSON.stringify(await terminalBox())}`);
      });
      await sleep(800);
      same((await panelOf())[slot], "beside", `the ${slot} panel is beside the conversation`);
      const start = await panelOf();
      let reads = start.filesRead.length;
      if (aside) {
        // The control: the tabs of the panel, in the page, with nothing moved. The window's reads are compared with what this leaves.
        await tab(app, "Files");
        await waitFor("the file the tab held, in the page", async () => (await fileShown(app)), 10_000);
        await tab(app, "Shell 1");
        await sleep(500);
        reads = (await panelOf()).filesRead.length;
      }

      // In the page: typed, then a screenful of output, and scrolled up.
      await typeInPanel(app, "one", "in the page");
      await app.run("window.canoaWindowsPanelPrint(200)");
      await waitFor("the output on the screen", async () => (await panelOf()).screen.includes("scroll line 200"), 10_000);
      const before = await scrollTerminal(app, 400);
      const screenBefore = trimmed((await panelOf()).screen);
      await shot(app, `panel_${slot}_terminal_before.png`);

      // Out to a window.
      const known$ = (await targets()).map((each) => each.id);
      await app.run(`window.canoaWindowsPanelWindow('${slot}')`, { gesture: true });
      target = await waitFor("the panel's window", async () => (await targets()).find((each) => !known$.includes(each.id) && isWindow(each)), 20_000);
      known.push(target.id);
      const window = await intoWindow(target);
      await waitFor("the way back in the window", async () => (await labels(window)).includes("Back to the main window"), 20_000);
      same((await panelOf())[slot], "window", "the page knows the panel is out");
      await waitFor("the terminal drawn in the window", async () => ((await terminalBox().catch(() => null))?.view ?? 1) > 1, 20_000);
      await sleep(800);
      await shot(window, `panel_${slot}_terminal_window.png`);
      let held = await panelOf();
      same([held.shells, held.shellSerial, held.pane], [1, start.shellSerial, start.pane], "the same shell, not started again");
      same(trimmed(held.screen), screenBefore, "the screen in the window");
      const inWindow = await terminalBox();
      if (Math.abs(inWindow.pixels - before.pixels) > 1) throw new Error(`the scroll was ${before.pixels} in the page and is ${inWindow.pixels} in the window`);

      await typeInPanel(window, "two", "in the window");
      if (aside) {
        await tab(window, "Files");
        await shot(window, `panel_${slot}_files_window.png`);
        await waitFor("the file the tab held", async () => (await fileShown(window)), 10_000).catch(async () => {
          throw new Error(`the Files tab in the window does not show the file; labels: ${JSON.stringify((await labels(window)).slice(0, 500))}`);
        });
        same((await panelOf()).filesRead.length, reads, "the file was not read again in the window");
        await tab(window, "Shell 1");
        await waitFor("the terminal tab again", async () => (await terminalBox().catch(() => null)) !== null, 10_000);
      }
      await typeInPanel(window, "four", "in the window, after the other tab");
      const afterTyping = trimmed((await panelOf()).screen);
      const scrolled = await scrollTerminal(window, 400);

      // Back to the page.
      await clickOn(window, "Back to the main window");
      await waitFor("the window gone", async () => !(await targets()).some((each) => each.id === target.id), 20_000);
      await waitFor("the panel beside the conversation", async () => (await panelOf())[slot] === "beside", 10_000);
      await waitFor("the terminal drawn in the page", async () => (await terminalBox().catch(() => null))?.view === 1, 20_000);
      await sleep(800);
      await shot(app, `panel_${slot}_terminal_back.png`);
      held = await panelOf();
      same([held.shells, held.shellSerial, held.pane], [1, start.shellSerial, start.pane], "the same shell after it came back");
      const returned = await terminalBox();
      if (Math.abs(returned.pixels - scrolled.pixels) > 1) throw new Error(`the scroll was ${scrolled.pixels} in the window and is ${returned.pixels} back in the page`);
      same(trimmed(held.screen), trimmed(afterTyping), "the screen back in the page");
      await typeInPanel(app, "three", "in the page, back");
      if (aside) {
        await tab(app, "Files");
        await waitFor("the file the tab held, back in the page", async () => (await fileShown(app)), 10_000);
        same((await panelOf()).filesRead.length, reads, "the file was not read again in the page");
        await tab(app, "Shell 1");
      }
      // The shell takes a line, and what it ran is what was typed, in order.
      await clickTerminal(app);
      await enter(app);
      await waitFor("the line run", async () => (await panelOf()).screen.includes("ran: "), 10_000);
      same((await panelOf()).screen.includes("ran: onetwofourthree"), true, "the shell ran what was typed, in order");
      same((await panelOf()).shells, 1, "no other shell was started");
      } finally {
        // A failed check must not leave its window open for the next one.
        if (target) await closeTarget(target.id);
        await sleep(500);
      }
    });
  }

  await check("control: typing into the page's own field after the terminal's round trip does not reach the panel's shell", async () => {
    const writes = (await panelOf()).writes;
    if (writes.length !== 1 || !writes[0].includes("onetwofourthree")) throw new Error(`the panel's shell holds ${JSON.stringify(writes)}: the checks above did not run`);
    await typedIntoOpener("zzz");
    await sleep(500);
    same((await panelOf()).writes, writes, "the shell was sent keys meant for another field");
  });
  exitCode = results.some((line) => line.startsWith("FAIL")) ? 1 : 0;
} catch (error) {
  console.log(`FAILED: ${error.stack ?? error}`);
} finally {
  clearTimeout(watchdog);
  root?.close();
  chrome?.kill();
  server.close();
  await sleep(1500);
  try {
    rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
  } catch {
    // The browser may still hold its profile; the folder is in the temporary directory.
  }
}
console.log(exitCode === 0 ? "PASSED" : "FAILED");
process.exit(exitCode);
