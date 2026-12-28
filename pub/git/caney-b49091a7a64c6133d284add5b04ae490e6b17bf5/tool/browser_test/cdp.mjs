// A target of a browser over its DevTools protocol, for the real-browser runs.
let last = "";

/** What a run was doing when it stopped, for a watchdog's report. */
export const lastCall = () => last;

export class Session {
  constructor(url) {
    this.socket = new WebSocket(url);
    this.pending = new Map();
    this.logs = [];
    this.handlers = new Map();
    this.next = 1;
    this.opened = new Promise((resolve, reject) => {
      this.socket.onopen = resolve;
      this.socket.onerror = reject;
    });
    // A click can close the window it was in, and then no answer comes.
    this.socket.onclose = () => {
      for (const waiting of this.pending.values()) waiting.reject(new Error("the target closed"));
      this.pending.clear();
    };
    this.socket.onmessage = (event) => {
      const message = JSON.parse(event.data);
      if (message.method === "Runtime.consoleAPICalled") this.logs.push(`${message.params.type}: ${message.params.args.map((arg) => arg.value ?? arg.description ?? "").join(" ")}`);
      if (message.method === "Runtime.exceptionThrown") this.logs.push(`exception: ${message.params.exceptionDetails.exception?.description ?? message.params.exceptionDetails.text}`);
      if (message.method) this.handlers.get(message.method)?.(message.params);
      const waiting = this.pending.get(message.id);
      if (!waiting) return;
      this.pending.delete(message.id);
      if (message.error) waiting.reject(new Error(message.error.message));
      else waiting.resolve(message.result);
    };
  }
  /** Runs [handler] with the parameters of each event named [method]. */
  on(method, handler) {
    this.handlers.set(method, handler);
  }
  async call(method, params = {}) {
    last = `${method} ${String(params.expression ?? "").slice(0, 120)}`;
    await this.opened;
    const id = this.next++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.socket.send(JSON.stringify({ id, method, params }));
    });
  }
  async run(expression, { gesture = false } = {}) {
    const reply = await this.call("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true, userGesture: gesture });
    if (reply.exceptionDetails) throw new Error(reply.exceptionDetails.exception?.description ?? reply.exceptionDetails.text);
    return reply.result.value;
  }
  close() {
    this.socket.close();
  }
}

// A browser the tests drive, over the DevTools protocol (Chrome and Edge). `bidi.mjs` gives Firefox the same interface:
//
//   const browser = await launch({ path, profile, flags });
//   const page = await browser.newPage();
//
// A case that the protocol cannot make throws `NotMeasurable`, which the run counts apart from a pass and a failure.
import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import path from "node:path";

import { endTree, endWithRun } from "./ending.mjs";

export { NotMeasurable } from "./bidi.mjs";

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** The keys a case presses: the DevTools key, code, virtual key and the text it types (none under Ctrl). */
const NAMED = {
  Backspace: { key: "Backspace", code: "Backspace", vk: 8 },
  Enter: { key: "Enter", code: "Enter", vk: 13, text: "\r" },
  Tab: { key: "Tab", code: "Tab", vk: 9 },
  "=": { key: "=", code: "Equal", vk: 187, text: "=" },
  0: { key: "0", code: "Digit0", vk: 48, text: "0" },
  Escape: { key: "Escape", code: "Escape", vk: 27 },
  ArrowLeft: { key: "ArrowLeft", code: "ArrowLeft", vk: 37 },
  ArrowUp: { key: "ArrowUp", code: "ArrowUp", vk: 38 },
  ArrowRight: { key: "ArrowRight", code: "ArrowRight", vk: 39 },
  ArrowDown: { key: "ArrowDown", code: "ArrowDown", vk: 40 },
  ContextMenu: { key: "ContextMenu", code: "ContextMenu", vk: 93 },
  End: { key: "End", code: "End", vk: 35 },
  Insert: { key: "Insert", code: "Insert", vk: 45 },
  Delete: { key: "Delete", code: "Delete", vk: 46 },
  F8: { key: "F8", code: "F8", vk: 119 },
  F9: { key: "F9", code: "F9", vk: 120 },
  F10: { key: "F10", code: "F10", vk: 121 },
  F11: { key: "F11", code: "F11", vk: 122 },
};
const ALT = 1;
const CTRL = 2;
const META = 4;
const SHIFT = 8;

class Page {
  constructor(browser, session, id) {
    this.browser = browser;
    this.session = session;
    this.id = id;
    this.down = false;
    this.entries = [];
  }

  get logs() {
    return this.session.logs;
  }

  call(method, params) {
    return this.session.call(method, params);
  }

  run(expression, options) {
    return this.session.run(expression, options);
  }

  async navigate(url) {
    await this.call("Page.navigate", { url });
  }

  /** The browser's back ([delta] -1) or forward (1) through the page's history entries, as its buttons go. */
  async history(delta) {
    const { currentIndex, entries } = await this.call("Page.getNavigationHistory");
    const entry = entries[currentIndex + delta];
    if (!entry) throw new Error(`no history entry ${delta} from ${currentIndex} of ${entries.length}`);
    await this.call("Page.navigateToHistoryEntry", { entryId: entry.id });
  }

  /**
   * Closes the page as a person does, so that it may have the browser ask first. The question, if one comes within [within] ms, is
   * answered with [leave]; returns whether one came.
   */
  async closeAsPerson(leave, within = 1500) {
    let answered;
    this.onUnload = () => {
      answered = this.call("Page.handleJavaScriptDialog", { accept: leave }).catch(() => {});
    };
    if (!this.watchesUnload) {
      this.watchesUnload = true;
      this.session.on("Page.javascriptDialogOpening", (event) => event.type === "beforeunload" && this.onUnload());
    }
    this.call("Page.close").catch(() => {});
    for (let i = 0; !answered && i < within / 50; i++) await sleep(50);
    await answered;
    return Boolean(answered);
  }

  /** The browser's reload. */
  async reload() {
    await this.call("Page.reload");
  }

  async front() {
    await this.call("Page.bringToFront");
  }

  /** A pointer event at [x], [y] of the page's viewport: "move", "down" or "up" of [button], "left", "middle" or "right". */
  async pointer(type, x, y, button = "left") {
    const cdp = { move: "mouseMoved", down: "mousePressed", up: "mouseReleased" }[type];
    if (type === "down") this.down = true;
    await this.call("Input.dispatchMouseEvent", { type: cdp, x, y, button, clickCount: 1, buttons: this.down && type !== "up" ? { left: 1, right: 2, middle: 4 }[button] : 0 });
    if (type === "up") this.down = false;
  }

  /** How many elements the browser tells a screen reader of with this [role] and [name]. */
  async countNamed(role, name) {
    const { root } = await this.call("DOM.getDocument", { depth: 0 });
    const { nodes } = await this.call("Accessibility.queryAXTree", { nodeId: root.nodeId, role, accessibleName: name });
    return nodes.length;
  }

  /** Presses and releases [key] (a name from `NAMED`, or one character) with the modifiers held; held down, it comes [repeats] times more. */
  async press(key, { ctrl = false, alt = false, shift = false, meta = false, repeats = 0 } = {}) {
    const modifiers = (ctrl ? CTRL : 0) | (alt ? ALT : 0) | (shift ? SHIFT : 0) | (meta ? META : 0);
    const held = [
      [CTRL, "Control", "ControlLeft", 17], [ALT, "Alt", "AltLeft", 18], [META, "Meta", "MetaLeft", 91], [SHIFT, "Shift", "ShiftLeft", 16],
    ].filter(([flag]) => modifiers & flag);
    let down = 0;
    for (const [flag, name, code, vk] of held) {
      down |= flag;
      await this.call("Input.dispatchKeyEvent", { type: "rawKeyDown", key: name, code, windowsVirtualKeyCode: vk, nativeVirtualKeyCode: vk, modifiers: down });
    }
    const named = NAMED[key] ?? { key, code: `Key${key.toUpperCase()}`, vk: key.toUpperCase().charCodeAt(0), text: key };
    const text = modifiers & (CTRL | ALT | META) ? undefined : named.text;
    // On a Mac the edit keys are the menu's, which the protocol's keys do not reach: the command goes with the key.
    const command = { c: "copy", v: "paste", x: "cut", a: "selectAll" }[key];
    const commands = meta && command ? { commands: [command] } : {};
    const base = { key: named.key, code: named.code, windowsVirtualKeyCode: named.vk, nativeVirtualKeyCode: named.vk, modifiers };
    const pressed = { type: text ? "keyDown" : "rawKeyDown", ...base, ...commands, ...(text ? { text, unmodifiedText: text } : {}) };
    await this.call("Input.dispatchKeyEvent", pressed);
    for (let i = 0; i < repeats; i++) {
      await new Promise((resolve) => setTimeout(resolve, i === 0 ? 400 : 40));
      await this.call("Input.dispatchKeyEvent", { ...pressed, autoRepeat: true });
    }
    await this.call("Input.dispatchKeyEvent", { type: "keyUp", ...base });
    for (const [flag, name, code, vk] of held.reverse()) {
      down &= ~flag;
      await this.call("Input.dispatchKeyEvent", { type: "keyUp", key: name, code, windowsVirtualKeyCode: vk, nativeVirtualKeyCode: vk, modifiers: down });
    }
  }

  /** Types [text] as the browser's own text input does, as a paste or an input method's commit would. */
  async insertText(text) {
    await this.call("Input.insertText", { text });
  }

  /** An input method's open composition: [text] with the caret at [caret]. */
  async compose(text, caret) {
    await this.call("Input.imeSetComposition", { text, selectionStart: caret, selectionEnd: caret });
  }

  async screenshot() {
    return Buffer.from((await this.call("Page.captureScreenshot", { format: "png" })).data, "base64");
  }

  /** The page's device pixel ratio as [scale] (1 and a zoom of the opener alike), the viewport kept. */
  async setScale(scale) {
    await this.call("Emulation.setDeviceMetricsOverride", { width: 0, height: 0, deviceScaleFactor: scale, mobile: false });
  }

  /**
   * Counts (in `browser.choosers`) the file choosers the page opens, without showing one, and answers each as
   * `browser.chooserAnswer` says: `{ files: [paths] }` sets them on the input, `"cancel"` fires its `cancel` event (the protocol has
   * no way to close a chooser, so that event is made by the test).
   */
  async watchFileChoosers() {
    this.session.on("Page.fileChooserOpened", (event) => {
      this.browser.choosers++;
      this.answerChooser(event).catch(() => {});
    });
    await this.call("Page.setInterceptFileChooserDialog", { enabled: true });
  }

  async answerChooser(event) {
    const answer = this.browser.chooserAnswer;
    if (answer?.files) {
      await this.call("DOM.setFileInputFiles", { files: answer.files, backendNodeId: event.backendNodeId });
    } else if (answer === "cancel") {
      const { object } = await this.call("DOM.resolveNode", { backendNodeId: event.backendNodeId });
      await this.call("Runtime.callFunctionOn", { objectId: object.objectId, functionDeclaration: "function () { this.dispatchEvent(new Event('cancel')); }" });
    }
  }

  /** Whether a drag of files is the browser's own input (it is not where the protocol has none). */
  get realDrag() {
    return true;
  }

  /** One step of a drag of [files] (`{ path }`) at [x], [y] of the viewport: [type] is "enter", "over", "drop" or "cancel". */
  async drag(type, x, y, files) {
    const kind = { enter: "dragEnter", over: "dragOver", drop: "drop", cancel: "dragCancel" }[type];
    await this.call("Input.dispatchDragEvent", { type: kind, x, y, data: { items: [], files: files.map((file) => file.path), dragOperationsMask: 1 } });
  }

  /** Runs [source] in every document of the page before its own script. */
  async before(source) {
    await this.call("Page.addScriptToEvaluateOnNewDocument", { source });
  }

  /** Answers each request the page makes: [decide] gets the URL and says "continue" or "block". */
  async requests(decide) {
    this.session.on("Fetch.requestPaused", (event) => {
      if (decide(event.request.url) === "block") this.call("Fetch.failRequest", { requestId: event.requestId, errorReason: "BlockedByClient" }).catch(() => {});
      else this.call("Fetch.continueRequest", { requestId: event.requestId }).catch(() => {});
    });
    await this.call("Fetch.enable", { patterns: [{ urlPattern: "*" }] });
  }

  close() {
    return fetch(`http://127.0.0.1:${this.browser.port}/json/close/${this.id}`);
  }
}

class Browser {
  constructor(child, port, root) {
    this.name = "chromium";
    this.child = child;
    this.port = port;
    this.root = root;
    this.canMinimize = true;
    this.pages = new Map();
    this.downloads = [];
    this.choosers = 0;
    this.chooserAnswer = null;
  }

  /** The pages open now, as `{ id, url }`. */
  async listPages() {
    return (await this.targets()).map((each) => ({ id: each.id, url: each.url }));
  }

  /** Keeps the address of each download the browser starts in `downloads`; the files go to the folder [dir]. */
  async watchDownloads(dir) {
    this.root.on("Browser.downloadWillBegin", (event) => this.downloads.push(event.url));
    await this.root.call("Browser.setDownloadBehavior", { behavior: "allow", downloadPath: dir, eventsEnabled: true });
  }

  async targets() {
    return (await (await fetch(`http://127.0.0.1:${this.port}/json/list`)).json()).filter((each) => each.type === "page");
  }

  /** The ids of the pages open now. */
  async pageIds() {
    return (await this.targets()).map((each) => each.id);
  }

  async attachTarget(target) {
    const session = new Session(target.webSocketDebuggerUrl);
    await session.call("Page.enable");
    await session.call("Runtime.enable");
    await session.call("Log.enable");
    const page = new Page(this, session, target.id);
    session.on("Log.entryAdded", (event) => page.entries.push(`${event.entry.source}/${event.entry.level}: ${event.entry.text} ${event.entry.url ?? ""}`));
    this.pages.set(target.id, page);
    return page;
  }

  async attach(id) {
    return this.attachTarget((await this.targets()).find((each) => each.id === id));
  }

  /** A tab, or with [window] a window of its own: a tab behind another draws nothing. */
  async newPage(url = "about:blank", { window = false } = {}) {
    const page = window
      ? await this.attach((await this.root.call("Target.createTarget", { url: "about:blank", newWindow: true })).targetId)
      : await this.attachTarget(await (await fetch(`http://127.0.0.1:${this.port}/json/new?about:blank`, { method: "PUT" })).json());
    if (url !== "about:blank") await page.navigate(url);
    return page;
  }

  async closePage(id) {
    await fetch(`http://127.0.0.1:${this.port}/json/close/${id}`).catch(() => {});
  }

  /** Lets the page at [origin] read and write the clipboard. */
  async allowClipboard(origin) {
    await this.root.call("Browser.grantPermissions", { origin, permissions: ["clipboardReadWrite", "clipboardSanitizedWrite"] });
  }

  /** Sets the page's leave to read the clipboard at [origin] to "granted", "denied" or "prompt", as the browser's settings would. */
  async setClipboardRead(origin, state) {
    await this.root.call("Browser.setPermission", { permission: { name: "clipboard-read" }, setting: state, origin });
  }

  /** Sets the notification permission of the page at [origin] to "granted", "denied" or "prompt" (not asked), as the browser's settings would. */
  async setNotifications(origin, state) {
    await this.root.call("Browser.setPermission", { permission: { name: "notifications" }, setting: state, origin });
  }

  async window(page) {
    return (await this.root.call("Browser.getWindowForTarget", { targetId: page.id })).windowId;
  }

  /** Hides the window [page] is in. */
  async grow(page, width, height) {
    const windowId = await this.window(page);
    const { bounds } = await this.root.call("Browser.getWindowBounds", { windowId });
    await this.root.call("Browser.setWindowBounds", { windowId, bounds: { width: bounds.width + width, height: bounds.height + height } });
  }

  async minimize(page) {
    await this.root.call("Browser.setWindowBounds", { windowId: await this.window(page), bounds: { windowState: "minimized" } });
  }

  async restore(page) {
    await this.root.call("Browser.setWindowBounds", { windowId: await this.window(page), bounds: { windowState: "normal" } });
  }

  // The browser is asked to close, and given the time: it answers before it has ended, and on Windows ending its main process
  // then leaves its other processes running.
  async kill() {
    const exited = this.child.exitCode !== null || this.child.signalCode !== null
      ? Promise.resolve()
      : new Promise((resolve) => this.child.once("exit", resolve));
    try {
      await Promise.race([this.root.call("Browser.close"), sleep(3000)]);
    } catch {
      // The browser may already be going.
    }
    this.root.close();
    await Promise.race([exited, sleep(10_000)]);
    endTree(this.child);
    await Promise.race([exited, sleep(3000)]);
  }
}

/**
 * Starts a Chromium browser headless with the profile folder [profile] (new, the caller deletes it) and returns the [Browser]. With
 * [headed] it has windows on the screen and the system's clipboard, which a headless one does not.
 */
export async function launch({ path: executable, profile, flags = [], headed = false }) {
  // Headless plays through the speakers of whoever sits there; muted, a page's media and Web Audio run the same.
  const child = spawn(executable, [
    ...(headed ? [] : ["--headless=new"]), "--mute-audio", `--user-data-dir=${profile}`, "--remote-debugging-port=0", "--no-first-run", "--no-default-browser-check",
    "--window-size=1000,720", "--no-sandbox", ...flags, "about:blank",
  ], { stdio: "ignore" });
  endWithRun(child, profile);
  let port;
  for (let i = 0; !port && i < 600; i++) {
    try {
      port = readFileSync(path.join(profile, "DevToolsActivePort"), "utf8").split("\n")[0];
    } catch {
      await sleep(100);
    }
  }
  if (!port) throw new Error("the browser did not start");
  const root = new Session((await (await fetch(`http://127.0.0.1:${port}/json/version`)).json()).webSocketDebuggerUrl);
  return new Browser(child, port, root);
}
