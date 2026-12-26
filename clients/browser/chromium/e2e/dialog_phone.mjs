// A form dialog at a phone's width, in a real browser: the page of `app/tool/dialog_page.dart` opens `showFormDialog` over a field
// and a Save button in a 390 wide window.
//
//  - the dialog is a sheet inside the window, its field and its actions in view;
//  - Escape with nothing written closes it;
//  - Escape with a name typed asks before it is thrown away, Escape on that question keeps the form as it was, and Discard closes it
//    with nothing kept;
//  - with a screen reader's semantics on, the dialog is named by its title.
//
//   cd app && flutter build web --release --no-web-resources-cdn -t tool/dialog_page.dart -o <dir>
//   CANOA_E2E_BROWSER=path/to/chrome CANOA_E2E_PAGE=<dir> node e2e/dialog_phone.mjs
import { spawn } from "node:child_process";
import { createReadStream, existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";

import { lastCall, Session } from "./cdp.mjs";

const { CANOA_E2E_BROWSER: browser, CANOA_E2E_PAGE: pageDir } = process.env;
if (!browser || !pageDir) throw new Error("set CANOA_E2E_BROWSER and CANOA_E2E_PAGE");
const WIDTH = 390;
const HEIGHT = 800;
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

const work = mkdtempSync(path.join(tmpdir(), "canoa-dialog-phone-"));
const profile = path.join(work, "profile");
const results = [];
async function check(name, run) {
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
    await sleep(100);
  }
}
const expect = (ok, what) => {
  if (!ok) throw new Error(what);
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
    `--window-size=${WIDTH},${HEIGHT}`, "about:blank",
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
  await page.call("Emulation.setDeviceMetricsOverride", { width: WIDTH, height: HEIGHT, deviceScaleFactor: 1, mobile: false });
  await page.call("Page.bringToFront");
  await page.call("Page.navigate", { url: `${origin}/index.html` });
  await waitFor("the page", () => page.run("typeof window.dialogState === 'function' && Boolean(document.querySelector('flutter-view, flt-glass-pane'))").catch(() => false));
  await sleep(1500);

  const state = async () => JSON.parse(await page.run("window.dialogState()"));
  const click = async (x, y) => {
    await page.call("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", buttons: 1, clickCount: 1 });
    await page.call("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", buttons: 0, clickCount: 1 });
    await sleep(900);
  };
  const escape = async () => {
    await page.call("Input.dispatchKeyEvent", { type: "rawKeyDown", key: "Escape", code: "Escape", windowsVirtualKeyCode: 27, nativeVirtualKeyCode: 27 });
    await page.call("Input.dispatchKeyEvent", { type: "keyUp", key: "Escape", code: "Escape", windowsVirtualKeyCode: 27, nativeVirtualKeyCode: 27 });
    await sleep(900);
  };
  const open = async () => {
    const before = (await state()).opened;
    await click(60, 25);
    await waitFor("the dialog", async () => (await state()).form);
    expect((await state()).opened === before + 1, "one press opened it once");
    await sleep(600);
  };
  const inside = ([x, y, width, height]) => x >= 0 && y >= 0 && x + width <= WIDTH && y + height <= HEIGHT;

  await check("at 390 wide the form is a sheet with its field and its actions inside the window", async () => {
    await open();
    const now = await state();
    expect(now.field && inside(JSON.parse(JSON.stringify(now.field))), `the field is outside the window: ${JSON.stringify(now)}`);
    expect(now.save && inside(now.save), `Save is outside the window: ${JSON.stringify(now)}`);
    expect(now.save[1] > HEIGHT / 2, `a sheet sits in the lower half, and Save is at ${JSON.stringify(now.save)}`);
  });

  await check("Escape with nothing written closes it", async () => {
    await escape();
    const now = await state();
    expect(!now.form && now.closed === 1, `still open: ${JSON.stringify(now)}`);
  });

  await check("Escape with a name typed asks first, Escape on the question keeps the form, and Discard closes it with nothing kept", async () => {
    await open();
    await waitFor("the keyboard in the field", () => page.run("/INPUT|TEXTAREA/.test(document.activeElement?.tagName ?? '')").catch(() => false));
    await page.call("Input.insertText", { text: "ana" });
    await sleep(500);
    await escape();
    let now = await state();
    expect(now.asks && now.form && now.closed === 1, `it did not ask: ${JSON.stringify(now)}`);
    await escape();
    now = await state();
    expect(!now.asks && now.form && now.closed === 1, `the question did not leave the form as it was: ${JSON.stringify(now)}`);
    await escape();
    now = await state();
    expect(now.asks && now.discard, `it did not ask again: ${JSON.stringify(now)}`);
    const [x, y, width, height] = now.discard;
    expect(inside(now.discard), `the question's button is outside the window: ${JSON.stringify(now.discard)}`);
    await click(x + width / 2, y + height / 2);
    now = await state();
    expect(!now.form && !now.asks && now.closed === 2 && now.kept === null, `Discard did not close it with nothing kept: ${JSON.stringify(now)}`);
  });

  // Last, since the page is built with semantics from here on.
  await check("with a screen reader's semantics on, the dialog is named by its title, which is a heading in it", async () => {
    // A click on the engine's placeholder is how a screen reader turns semantics on in a browser.
    await page.run("document.querySelector('flt-semantics-placeholder').click()");
    await waitFor("the semantics tree", () => page.run("document.querySelectorAll('flt-semantics').length > 0"));
    await open();
    const said = await page.run(`JSON.stringify([...document.querySelectorAll('[role=dialog]')].map((n) => ({ name: n.getAttribute('aria-label'), headings: [...n.querySelectorAll('h2')].map((each) => each.textContent.trim()) })))`);
    const dialogs = JSON.parse(said);
    expect(dialogs.length === 1 && dialogs[0].name === "Add a name" && dialogs[0].headings.includes("Add a name"), `the page's dialogs are ${said}`);
  });
  exitCode = results.some((line) => line.startsWith("FAIL")) ? 1 : 0;
} catch (error) {
  console.log(`FAILED: ${error.stack ?? error}`);
} finally {
  clearTimeout(watchdog);
  chrome?.kill();
  await sleep(1000);
  rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
  server.close();
}
console.log(exitCode === 0 ? "PASSED" : "FAILED");
process.exit(exitCode);
