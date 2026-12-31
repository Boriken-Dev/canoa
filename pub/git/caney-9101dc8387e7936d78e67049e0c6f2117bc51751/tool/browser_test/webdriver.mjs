// A browser over W3C WebDriver classic (Safari), with the interface `cdp.mjs`'s `launch` gives Chrome and Edge, in plain Node.
//
//   const browser = await launch({ path, profile, flags });
//   const page = await browser.newPage();
//
// `path` is a WebDriver endpoint URL (`http://127.0.0.1:4467`) or a driver executable (`/usr/bin/safaridriver`). Where WebDriver
// classic has no way to do what a case asks (an input method's composition, device pixel ratio emulation, preload scripts, network
// interception), the call throws `NotMeasurable`, which a case counts apart from a pass and a failure.
//
// `launch({ path, capabilities })` asks for a session with these W3C capabilities: Safari of a simulated iPhone or iPad is
// `{ platformName: "iOS", "safari:useSimulator": true, "safari:deviceUDID": "..." }`, where a page is a tab and `tap` a finger's.
import { execFileSync, spawn } from "node:child_process";
import net from "node:net";

import { NotMeasurable } from "./bidi.mjs";
import { endWithRun } from "./ending.mjs";

export { NotMeasurable };

let last = "";

/** What a run was doing when it stopped, for a watchdog's report. */
export const lastCall = () => last;

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** The WebDriver code points of the keys a case presses. */
const KEYS = {
  Backspace: "\uE003", Tab: "\uE004", Enter: "\uE007", Shift: "\uE008", Control: "\uE009", Alt: "\uE00A",
  End: "\uE010", Home: "\uE011", ArrowLeft: "\uE012", ArrowUp: "\uE013", ArrowRight: "\uE014", ArrowDown: "\uE015",
  Meta: "\uE03D",
};

async function freePort() {
  return await new Promise((resolve, reject) => {
    const server = net.createServer();
    server.unref();
    server.on("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close((error) => (error ? reject(error) : resolve(port)));
    });
  });
}

class Client {
  constructor(baseUrl) {
    this.baseUrl = baseUrl.replace(/\/$/, "");
    this.sessionId = null;
    this.currentHandle = null;
  }

  async request(method, path, body, timeoutMs = 30_000) {
    last = `${method} ${path} ${body?.script ? String(body.script).slice(0, 120) : ""}`;
    const response = await fetch(`${this.baseUrl}${path}`, {
      method,
      headers: body === undefined ? undefined : { "content-type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: AbortSignal.timeout(timeoutMs),
    });
    const text = await response.text();
    let json = {};
    try {
      json = text ? JSON.parse(text) : {};
    } catch {
      throw new Error(`${method} ${path} -> ${response.status}: ${text.slice(0, 200)}`);
    }
    if (!response.ok) {
      const info = json.value ?? json;
      const err = new Error(`${info.error ?? response.status}: ${info.message ?? text.slice(0, 200)}`);
      err.webdriverError = info.error;
      throw err;
    }
    return json.value;
  }

  async switchTo(handle) {
    if (this.currentHandle === handle) return;
    await this.request("POST", `/session/${this.sessionId}/window`, { handle });
    this.currentHandle = handle;
  }
}

/** A top-level browsing context (a tab or a pop-up window). */
class Page {
  constructor(browser, id) {
    this.browser = browser;
    this.id = id;
    this.logs = [];
    this.entries = [];
  }

  get client() {
    return this.browser.client;
  }

  async focusWindow() {
    await this.client.switchTo(this.id);
  }

  async execAsync(script, args = []) {
    const result = await this.client.request("POST", `/session/${this.client.sessionId}/execute/async`, { script, args });
    if (result && typeof result === "object" && "ok" in result) {
      if (!result.ok) throw new Error(result.error ?? "script error");
      return result.undef ? undefined : result.value;
    }
    return result;
  }

  /** Runs [expression] in the page and returns its value (a promise is awaited). [gesture] runs it inside a real pointer click. */
  async run(expression, { gesture = false } = {}) {
    await this.focusWindow();
    const wrap = (body) =>
      `const done = arguments[arguments.length - 1];\n` +
      `Promise.resolve().then(() => { ${body} }).then(\n` +
      `  (value) => done({ ok: true, undef: value === undefined, value: value === undefined ? null : value }),\n` +
      `  (error) => done({ ok: false, error: error instanceof Error ? (error.stack || error.message) : String(error) })\n` +
      `);`;
    if (gesture) {
      await this.execAsync(
        `const done = arguments[arguments.length - 1];\n` +
        `window.__caneyGesture = null;\n` +
        `const swallow = (e) => { e.preventDefault(); e.stopImmediatePropagation(); };\n` +
        `const onClick = (e) => {\n` +
        `  e.stopImmediatePropagation();\n` +
        `  for (const t of ['pointerdown','pointerup','mousedown','mouseup']) window.removeEventListener(t, swallow, true);\n` +
        `  window.__caneyGesture = Promise.resolve().then(() => (${expression})).then(\n` +
        `    (value) => ({ ok: true, undef: value === undefined, value: value === undefined ? null : value }),\n` +
        `    (error) => ({ ok: false, error: error instanceof Error ? (error.stack || error.message) : String(error) })\n` +
        `  );\n` +
        `};\n` +
        `for (const t of ['pointerdown','pointerup','mousedown','mouseup']) window.addEventListener(t, swallow, true);\n` +
        `window.addEventListener('click', onClick, { capture: true, once: true });\n` +
        `done(true);`,
      );
      await this.client.request("POST", `/session/${this.client.sessionId}/actions`, {
        actions: [{
          type: "pointer",
          id: "mouse",
          parameters: { pointerType: "mouse" },
          actions: [
            { type: "pointerMove", x: 1, y: 1, origin: "viewport" },
            { type: "pointerDown", button: 0 },
            { type: "pointerUp", button: 0 },
          ],
        }],
      });
      return await this.execAsync(
        `const done = arguments[arguments.length - 1];\n` +
        `Promise.resolve(window.__caneyGesture).then((res) => { window.__caneyGesture = null; done(res ?? { ok: false, error: 'gesture click did not fire' }); });`,
      );
    }
    try {
      return await this.execAsync(wrap(`return (${expression});`));
    } catch (error) {
      if (error.webdriverError === "javascript error" && /SyntaxError|Unexpected/i.test(error.message)) {
        return await this.execAsync(wrap(`${expression};`));
      }
      throw error;
    }
  }

  async navigate(url) {
    await this.focusWindow();
    await this.client.request("POST", `/session/${this.client.sessionId}/url`, { url });
  }

  async front() {
    this.client.currentHandle = null;
    await this.focusWindow();
  }

  /** A pointer event at [x], [y] of the page's viewport: "move", "down" or "up" of [button], "left" or "middle". */
  async pointer(type, x, y, button = "left") {
    await this.focusWindow();
    const actions = [{ type: "pointerMove", x: Math.round(x), y: Math.round(y), origin: "viewport" }];
    if (type === "down") actions.push({ type: "pointerDown", button: button === "middle" ? 1 : 0 });
    if (type === "up") actions.push({ type: "pointerUp", button: button === "middle" ? 1 : 0 });
    await this.client.request("POST", `/session/${this.client.sessionId}/actions`, {
      actions: [{ type: "pointer", id: "mouse", parameters: { pointerType: "mouse" }, actions }],
    });
  }

  /**
   * A tap, or a click, at [x], [y] of the viewport. Safari of a simulated device lets the finger go only as further requests come,
   * so two pauses follow, and puts a finger it knows down where it was the last time: each tap is another finger.
   */
  async tap(x, y) {
    await this.focusWindow();
    const id = this.browser.touch ? `finger-${this.browser.taps++}` : "mouse";
    const parameters = { pointerType: this.browser.touch ? "touch" : "mouse" };
    const act = (...actions) => this.client.request("POST", `/session/${this.client.sessionId}/actions`, { actions: [{ type: "pointer", id, parameters, actions }] });
    const pause = (duration) => ({ type: "pause", duration });
    await act({ type: "pointerMove", x: Math.round(x), y: Math.round(y), origin: "viewport" }, { type: "pointerDown", button: 0 }, pause(60), { type: "pointerUp", button: 0 });
    if (this.browser.touch) for (let i = 0; i < 2; i++) await act(pause(30));
  }

  /** Presses and releases [key] (a name from `KEYS`, or one character) with the modifiers held. */
  async press(key, { ctrl = false, shift = false, alt = false, meta = false } = {}) {
    await this.focusWindow();
    const code = KEYS[key] ?? key;
    const down = [];
    const up = [];
    if (ctrl) { down.push({ type: "keyDown", value: KEYS.Control }); up.unshift({ type: "keyUp", value: KEYS.Control }); }
    if (shift) { down.push({ type: "keyDown", value: KEYS.Shift }); up.unshift({ type: "keyUp", value: KEYS.Shift }); }
    if (alt) { down.push({ type: "keyDown", value: KEYS.Alt }); up.unshift({ type: "keyUp", value: KEYS.Alt }); }
    if (meta) { down.push({ type: "keyDown", value: KEYS.Meta }); up.unshift({ type: "keyUp", value: KEYS.Meta }); }
    await this.client.request("POST", `/session/${this.client.sessionId}/actions`, {
      actions: [{ type: "key", id: "keyboard", actions: [...down, { type: "keyDown", value: code }, { type: "keyUp", value: code }, ...up] }],
    });
  }

  /** Types [text] through key actions. */
  async insertText(text) {
    await this.focusWindow();
    const actions = [];
    for (const character of text) actions.push({ type: "keyDown", value: character }, { type: "keyUp", value: character });
    await this.client.request("POST", `/session/${this.client.sessionId}/actions`, {
      actions: [{ type: "key", id: "keyboard", actions }],
    });
  }

  async compose() {
    throw new NotMeasurable("WebDriver classic has no input method composition");
  }

  async screenshot() {
    await this.focusWindow();
    const base64 = await this.client.request("GET", `/session/${this.client.sessionId}/screenshot`);
    return Buffer.from(base64, "base64");
  }

  async setScale() {
    throw new NotMeasurable("WebDriver classic cannot emulate devicePixelRatio");
  }

  async before() {
    throw new NotMeasurable("WebDriver classic has no preload script");
  }

  async requests() {
    throw new NotMeasurable("WebDriver classic cannot intercept network requests");
  }

  close() {
    return this.browser.closePage(this.id);
  }
}

class Browser {
  constructor(child, client, name, initialHandle, touch) {
    this.touch = touch;
    this.taps = 0;
    this.name = name;
    this.child = child;
    this.client = client;
    this.initialHandle = initialHandle;
    this.pages = new Map();
    this.savedRects = new Map();
    this.canMinimize = true;
    this.hasLogs = false;
    this.canScale = false;
    this.canBlockPopups = false;
  }

  /** The ids of the pages open now. */
  async pageIds() {
    return await this.client.request("GET", `/session/${this.client.sessionId}/window/handles`);
  }

  async attach(id) {
    let page = this.pages.get(id);
    if (!page) {
      page = new Page(this, id);
      this.pages.set(id, page);
    }
    return page;
  }

  async newPage(url = "about:blank") {
    if (!this.client.currentHandle) {
      const handles = await this.pageIds();
      if (handles.length) await this.client.switchTo(handles[0]);
    }
    const made = await this.client.request("POST", `/session/${this.client.sessionId}/window/new`, { type: this.touch ? "tab" : "window" });
    const page = await this.attach(made.handle);
    await page.focusWindow();
    await this.client.request("POST", `/session/${this.client.sessionId}/window/rect`, { width: 1000, height: 720 }).catch(() => {});
    if (url !== "about:blank") await page.navigate(url);
    return page;
  }

  async closePage(id) {
    try {
      await this.client.switchTo(id);
      await this.client.request("DELETE", `/session/${this.client.sessionId}/window`);
    } catch {
      // The window may already be closed.
    }
    this.pages.delete(id);
    this.client.currentHandle = null;
    const handles = await this.pageIds().catch(() => []);
    if (handles.includes(this.initialHandle)) {
      await this.client.switchTo(this.initialHandle).catch(() => {});
    } else if (handles.length) {
      await this.client.switchTo(handles[0]).catch(() => {});
    }
  }

  /** WebDriver classic has no permission API for the clipboard. */
  async allowClipboard() {}

  async setClipboardRead() {
    throw new NotMeasurable("WebDriver classic sets no permission");
  }

  /**
   * The system clipboard's text, read by `pbpaste` when the run is on a Mac (the test then runs in the browser's own login
   * session). Safari asks the person before a page reads text another document wrote, which no driver can answer.
   */
  async readClipboard() {
    if (process.platform !== "darwin") throw new NotMeasurable("the system clipboard can be read only on the Mac the browser runs on");
    return execFileSync("pbpaste", { encoding: "utf8" });
  }

  async minimize(page) {
    await page.focusWindow();
    const rect = await this.client.request("GET", `/session/${this.client.sessionId}/window/rect`);
    this.savedRects.set(page.id, rect);
    await this.client.request("POST", `/session/${this.client.sessionId}/window/minimize`, {});
  }

  async restore(page) {
    await page.focusWindow();
    const rect = this.savedRects.get(page.id) ?? { width: 1000, height: 720 };
    await this.client.request("POST", `/session/${this.client.sessionId}/window/rect`, rect);
  }

  async kill() {
    if (this.client.sessionId) {
      await this.client.request("DELETE", `/session/${this.client.sessionId}`, undefined, 10_000).catch(() => {});
      this.client.sessionId = null;
    }
    if (this.child && this.child.exitCode === null && this.child.signalCode === null) {
      this.child.kill();
    }
  }
}

/** Connects to a WebDriver classic server (`http://...`) or starts the executable at `path`, opens a session, and returns [Browser]. */
export async function launch({ path: executable, flags = [], capabilities = {} }) {
  let child = null;
  let baseUrl = executable;
  if (!/^https?:\/\//.test(executable)) {
    const port = await freePort();
    baseUrl = `http://127.0.0.1:${port}`;
    child = spawn(executable, ["-p", String(port), ...flags], { stdio: "ignore" });
    endWithRun(child);
  }
  const client = new Client(baseUrl);
  let ready = false;
  for (let i = 0; !ready && i < 100; i++) {
    try {
      const response = await fetch(`${client.baseUrl}/status`, { signal: AbortSignal.timeout(2000) });
      if (response.ok) ready = true;
    } catch {
      await sleep(100);
    }
  }
  if (!ready) {
    child?.kill();
    throw new Error(`the WebDriver server at ${client.baseUrl} did not answer`);
  }
  const session = await client.request("POST", "/session", { capabilities: { alwaysMatch: capabilities } }, 300_000);
  client.sessionId = session.sessionId;
  const initialHandle = await client.request("GET", `/session/${client.sessionId}/window`);
  client.currentHandle = initialHandle;
  const name = String(session.capabilities?.browserName ?? "webdriver").toLowerCase();
  return new Browser(child, client, name, initialHandle, /^ios$/i.test(capabilities.platformName ?? ""));
}
