// The keyboard shortcuts of the web app, in a real browser and a release build: the app's own shortcut table bound over the page of
// `app/tool/shortcuts_page.dart`, with real key events. Each of several chords does its own action and no other, and the page binds
// one activator for each of the table's chords.
//
//   cd app && flutter build web --release --no-web-resources-cdn -t tool/shortcuts_page.dart -o <dir>
//   CANOA_E2E_BROWSER=path/to/chrome CANOA_E2E_PAGE=<dir> node e2e/shortcuts.mjs
import { spawn } from "node:child_process";
import { createReadStream, existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";

import { lastCall, Session } from "./cdp.mjs";

const { CANOA_E2E_BROWSER: browser, CANOA_E2E_PAGE: pageDir } = process.env;
if (!browser || !pageDir) throw new Error("set CANOA_E2E_BROWSER and CANOA_E2E_PAGE");
const CTRL = 2;
const SHIFT = 8;
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };

// Chords the browser leaves to a page, none of them the last of the table.
const CHORDS = [
  { id: "palette", key: "k", code: "KeyK", vk: 75, modifiers: CTRL },
  { id: "toggle_index", key: "b", code: "KeyB", vk: 66, modifiers: CTRL },
  { id: "settings", key: ",", code: "Comma", vk: 188, modifiers: CTRL },
  { id: "stop_turn", key: ".", code: "Period", vk: 190, modifiers: CTRL },
  { id: "show_changes", key: "D", code: "KeyD", vk: 68, modifiers: CTRL | SHIFT },
];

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

const work = mkdtempSync(path.join(tmpdir(), "canoa-shortcuts-"));
const profile = path.join(work, "profile");
async function waitFor(what, test, ms = 60_000) {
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

let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log(`FAILED: the run took too long, at: ${lastCall()}`);
  chrome?.kill();
  process.exit(1);
}, 180_000);
try {
  chrome = spawn(browser, [
    "--headless=new", "--mute-audio", `--user-data-dir=${profile}`, "--remote-debugging-port=0", "--no-first-run", "--no-default-browser-check",
    "--window-size=1000,700", "about:blank",
  ], { stdio: "ignore" });
  const debug = await waitFor("the browser", () => {
    try {
      return readFileSync(path.join(profile, "DevToolsActivePort"), "utf8").split("\n")[0];
    } catch {
      return null;
    }
  });
  const made = await (await fetch(`http://127.0.0.1:${debug}/json/new?about:blank`, { method: "PUT" })).json();
  const page = new Session(made.webSocketDebuggerUrl);
  await page.call("Page.enable");
  await page.call("Runtime.enable");
  await page.call("Emulation.setFocusEmulationEnabled", { enabled: true });
  // A page that is not in front gets no key events from the protocol.
  await page.call("Page.bringToFront");
  await page.call("Page.navigate", { url: `${origin}/index.html` });
  await waitFor("the page", () => page.run("typeof window.shortcutsFired === 'function' && Boolean(document.querySelector('flutter-view, flt-glass-pane'))").catch(() => false));
  await sleep(2000);
  for (const type of ["mousePressed", "mouseReleased"]) {
    await page.call("Input.dispatchMouseEvent", { type, x: 100, y: 100, button: "left", clickCount: 1, buttons: type === "mousePressed" ? 1 : 0 });
  }
  await sleep(1000);

  /** A chord pressed as a keyboard does: each modifier goes down first, so the page knows it is held. */
  async function press({ key, code, vk, modifiers }) {
    const held = [[CTRL, "Control", "ControlLeft", 17], [SHIFT, "Shift", "ShiftLeft", 16]].filter(([flag]) => modifiers & flag);
    let down = 0;
    for (const [flag, modifierKey, modifierCode, modifierVk] of held) {
      down |= flag;
      await page.call("Input.dispatchKeyEvent", { type: "rawKeyDown", key: modifierKey, code: modifierCode, windowsVirtualKeyCode: modifierVk, nativeVirtualKeyCode: modifierVk, modifiers: down });
    }
    const base = { key, code, windowsVirtualKeyCode: vk, nativeVirtualKeyCode: vk, modifiers };
    await page.call("Input.dispatchKeyEvent", { type: "rawKeyDown", ...base });
    await page.call("Input.dispatchKeyEvent", { type: "keyUp", ...base });
    for (const [flag, modifierKey, modifierCode, modifierVk] of held.reverse()) {
      down &= ~flag;
      await page.call("Input.dispatchKeyEvent", { type: "keyUp", key: modifierKey, code: modifierCode, windowsVirtualKeyCode: modifierVk, nativeVirtualKeyCode: modifierVk, modifiers: down });
    }
    await sleep(500);
  }

  const bound = await page.run("window.shortcutsBound()");
  for (const chord of CHORDS) await press(chord);
  const fired = JSON.parse(await page.run("window.shortcutsFired()"));
  console.log(`bound ${bound} chords, fired ${JSON.stringify(fired)}`);
  same(fired, CHORDS.map((chord) => chord.id), "each chord does its own action");
  if (bound < 20) throw new Error(`only ${bound} chords are bound`);
  page.close();
  exitCode = 0;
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
    // The browser may still hold its profile; the temporary folder is removed with the machine's own cleanup.
  }
  console.log(exitCode === 0 ? "PASS" : "FAILED");
  process.exit(exitCode);
}
