// A browser over WebDriver BiDi (Firefox), with the interface `cdp.mjs`'s `launch` gives Chrome and Edge, in plain Node.
//
//   const browser = await launch({ path, profile, flags });
//   const page = await browser.newPage();
//
// Where BiDi has no way to do what a case asks (a click on a file dialog this Firefox does not report), the call throws
// `NotMeasurable`, which a case counts apart from a pass and a failure. An input method's composition is made with Firefox's own
// `nsITextInputProcessor` from its browser window, which the driver reaches only with `MOZ_REMOTE_ALLOW_SYSTEM_ACCESS`.
import { spawn } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";

import { endTree, endWithRun } from "./ending.mjs";

export class NotMeasurable extends Error {}

let last = "";

/** What a run was doing when it stopped, for a watchdog's report. */
export const lastCall = () => last;

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** The WebDriver code points of the keys a case presses. */
const KEYS = {
  Backspace: "\uE003", Tab: "\uE004", Enter: "\uE007", Shift: "\uE008", Control: "\uE009", End: "\uE010", Home: "\uE011",
  ArrowLeft: "\uE012", ArrowUp: "\uE013", ArrowRight: "\uE014", ArrowDown: "\uE015", Escape: "\uE00C", Alt: "\uE00A",
  Insert: "\uE016", Delete: "\uE017", F8: "\uE038", F9: "\uE039", F10: "\uE03A", F11: "\uE03B", Meta: "\uE03D",
};

/** A BiDi value as the plain JavaScript value it stands for. */
function plain(value) {
  if (!value) return undefined;
  switch (value.type) {
    case "undefined": return undefined;
    case "null": return null;
    case "string": case "boolean": case "bigint": return value.value;
    case "number": return value.value === "NaN" ? NaN : value.value === "Infinity" ? Infinity : value.value === "-Infinity" ? -Infinity : value.value === "-0" ? -0 : value.value;
    case "array": case "set": return (value.value ?? []).map(plain);
    case "object": return Object.fromEntries((value.value ?? []).map(([key, each]) => [typeof key === "string" ? key : plain(key), plain(each)]));
    default: return value.value ?? `[${value.type}]`;
  }
}

class Connection {
  constructor(url) {
    this.socket = new WebSocket(url);
    this.pending = new Map();
    this.listeners = [];
    this.next = 1;
    this.opened = new Promise((resolve, reject) => {
      this.socket.onopen = resolve;
      this.socket.onerror = reject;
    });
    this.socket.onclose = () => {
      for (const waiting of this.pending.values()) waiting.reject(new Error("the browser closed"));
      this.pending.clear();
    };
    this.socket.onmessage = (event) => {
      const message = JSON.parse(event.data);
      if (message.type === "event") {
        for (const listener of this.listeners) listener(message.method, message.params);
        return;
      }
      const waiting = this.pending.get(message.id);
      if (!waiting) return;
      this.pending.delete(message.id);
      if (message.type === "error") waiting.reject(new Error(`${message.error}: ${message.message}`));
      else waiting.resolve(message.result);
    };
  }

  async send(method, params = {}) {
    last = `${method} ${String(params.expression ?? "").slice(0, 120)}`;
    await this.opened;
    const id = this.next++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.socket.send(JSON.stringify({ id, method, params }));
    });
  }
}

/** A top-level browsing context (a tab or a pop-up window). */
class Page {
  constructor(browser, id) {
    this.browser = browser;
    this.id = id;
    this.logs = [];
    this.entries = [];
    this.frames = new Set();
    this.down = false;
    this.composing = false;
  }

  send(method, params = {}) {
    return this.browser.connection.send(method, params);
  }

  /** Runs [expression] in the page and returns its value (a promise is awaited). [gesture] runs it as a click's own. */
  async run(expression, { gesture = false } = {}) {
    const reply = await this.send("script.evaluate", {
      expression,
      target: { context: this.id },
      awaitPromise: true,
      resultOwnership: "none",
      userActivation: gesture,
      serializationOptions: { maxObjectDepth: 20, maxDomDepth: 0 },
    });
    if (reply.type === "exception") throw new Error(reply.exceptionDetails.text + (reply.exceptionDetails.exception ? ` ${JSON.stringify(plain(reply.exceptionDetails.exception))}` : ""));
    return plain(reply.result);
  }

  async navigate(url) {
    await this.send("browsingContext.navigate", { context: this.id, url, wait: "none" });
  }

  /** The browser's back ([delta] -1) or forward (1) through the page's history entries, as its buttons go. */
  async history(delta) {
    await this.send("browsingContext.traverseHistory", { context: this.id, delta });
  }

  /**
   * Closes the page as a person does, so that it may have the browser ask first. The question, if one comes within [within] ms, is
   * answered with [leave]; returns whether one came.
   */
  async closeAsPerson(leave, within = 1500) {
    const { connection } = this.browser;
    await this.send("session.subscribe", { events: ["browsingContext.userPromptOpened"] });
    let answered;
    const listener = (method, params) => {
      if (method !== "browsingContext.userPromptOpened" || params.context !== this.id || params.type !== "beforeunload") return;
      answered = this.send("browsingContext.handleUserPrompt", { context: this.id, accept: leave }).catch(() => {});
    };
    connection.listeners.push(listener);
    this.send("browsingContext.close", { context: this.id, promptUnload: true }).catch(() => {});
    for (let i = 0; !answered && i < within / 50; i++) await sleep(50);
    await answered;
    connection.listeners.splice(connection.listeners.indexOf(listener), 1);
    return Boolean(answered);
  }

  /** The browser's reload. */
  async reload() {
    await this.send("browsingContext.reload", { context: this.id, wait: "none" });
  }

  async front() {
    await this.send("browsingContext.activate", { context: this.id });
  }

  /** A pointer event at [x], [y] of the page's viewport: "move", "down" or "up" of [button], "left" or "middle". */
  async pointer(type, x, y, button = "left") {
    const actions = [{ type: "pointerMove", x: Math.round(x), y: Math.round(y), origin: "viewport" }];
    if (type === "down") actions.push({ type: "pointerDown", button: { left: 0, middle: 1, right: 2 }[button] });
    if (type === "up") actions.push({ type: "pointerUp", button: { left: 0, middle: 1, right: 2 }[button] });
    await this.send("input.performActions", { context: this.id, actions: [{ type: "pointer", id: "mouse", parameters: { pointerType: "mouse" }, actions }] });
  }

  /** How many elements the browser tells a screen reader of with this [role] and [name]. */
  async countNamed(role, name) {
    const { nodes } = await this.send("browsingContext.locateNodes", { context: this.id, locator: { type: "accessibility", value: { role, name } } });
    return nodes.length;
  }

  /** Presses and releases [key] (a name from `KEYS`, or one character) with the modifiers held; held down, it comes [repeats] times more. */
  async press(key, { ctrl = false, alt = false, shift = false, meta = false, repeats = 0 } = {}) {
    const code = KEYS[key] ?? key;
    const down = [];
    const up = [];
    const again = Array.from({ length: repeats }, (_, i) => [{ type: "pause", duration: i === 0 ? 400 : 40 }, { type: "keyDown", value: code }]).flat();
    if (ctrl) { down.push({ type: "keyDown", value: KEYS.Control }); up.unshift({ type: "keyUp", value: KEYS.Control }); }
    if (alt) { down.push({ type: "keyDown", value: KEYS.Alt }); up.unshift({ type: "keyUp", value: KEYS.Alt }); }
    if (shift) { down.push({ type: "keyDown", value: KEYS.Shift }); up.unshift({ type: "keyUp", value: KEYS.Shift }); }
    if (meta) { down.push({ type: "keyDown", value: KEYS.Meta }); up.unshift({ type: "keyUp", value: KEYS.Meta }); }
    await this.send("input.performActions", {
      context: this.id,
      actions: [{ type: "key", id: "keyboard", actions: [...down, { type: "keyDown", value: code }, ...again, { type: "keyUp", value: code }, ...up] }],
    });
  }

  /** Types [text] as the browser's own text input does; while a composition is open ([compose]), commits it as [text]. */
  async insertText(text) {
    if (this.composing) {
      this.composing = false;
      await this.inputMethod(`input.commitCompositionWith(${JSON.stringify(text)}, key("Enter", "Enter", 13));`);
      return;
    }
    const actions = [];
    for (const character of text) actions.push({ type: "keyDown", value: character }, { type: "keyUp", value: character });
    await this.send("input.performActions", { context: this.id, actions: [{ type: "key", id: "keyboard", actions }] });
  }

  /** An input method's open composition: [text] with the caret at [caret], after the key press the method took (`Process`). */
  async compose(text, caret) {
    await this.inputMethod(`
      if (!input.hasComposition && !input.beginInputTransaction(window, () => true)) throw new Error("the window takes no input method");
      input.setPendingCompositionString(${JSON.stringify(text)});
      input.appendClauseToPendingComposition(${text.length}, input.ATTR_RAW_CLAUSE);
      input.setCaretInPendingComposition(${caret});
      input.flushPendingComposition(key("a", "KeyA", 65));`);
    this.composing = true;
  }

  /** Runs [script] in the browser window this page is in, with `input`, the window's text input processor, and `key(key, code, keyCode)`. */
  async inputMethod(script) {
    await this.inBrowserWindow(`{
      const input = (window.caneyInput ??= Cc["@mozilla.org/text-input-processor;1"].createInstance(Ci.nsITextInputProcessor));
      const key = (key, code, keyCode) => new KeyboardEvent("", { key, code, keyCode });
      ${script}
    }`);
  }

  /**
   * Firefox's own question before a page reads what another site copied, a menu with "Paste" alone: with [what] "press" that is pressed,
   * with "close" the menu is closed, with "look" neither. Returns whether it is open and can be pressed, which it is a second after it came;
   * with "state" what it is just now, in words.
   */
  async pasteQuestion(what = "look") {
    return this.inBrowserWindow(`{
      const menu = document.getElementById("clipboardReadPasteMenuPopup"), item = document.getElementById("clipboardReadPasteMenuItem");
      const open = menu?.state === "open" && !item.disabled;
      if (open && ${what === "press"}) menu.activateItem(item);
      if (open && ${what === "close"}) menu.hidePopup();
      ${what === "state"} ? (menu?.state ?? "none") + (item?.disabled ? ", not to be pressed yet" : "") + ", the focus here " + document.hasFocus() : open;
    }`);
  }

  /** Runs [expression] in the browser window this page is in, and returns its value. */
  async inBrowserWindow(expression) {
    const clientWindow = await this.browser.windowOf(this);
    const { contexts } = await this.send("browsingContext.getTree", { "moz:scope": "chrome" });
    const window = contexts.find((each) => each.clientWindow === clientWindow);
    const reply = await this.send("script.evaluate", {
      expression,
      target: { context: window.context },
      awaitPromise: false,
      resultOwnership: "none",
    });
    if (reply.type === "exception") throw new Error(`in the browser's window: ${reply.exceptionDetails.text}`);
    return plain(reply.result);
  }

  async screenshot() {
    const reply = await this.send("browsingContext.captureScreenshot", { context: this.id, origin: "viewport" });
    return Buffer.from(reply.data, "base64");
  }

  /** The page's device pixel ratio as [scale] (1 and a zoom of the opener alike), the viewport kept. */
  async setScale(scale) {
    const [width, height] = await this.run("[innerWidth, innerHeight]");
    await this.send("browsingContext.setViewport", { context: this.id, viewport: { width, height }, devicePixelRatio: scale });
  }

  /** Whether a drag of files is the browser's own input (it is not where the protocol has none). */
  get realDrag() {
    return false;
  }

  /**
   * One step of a drag of [files] (`{ name, text, type }`) at [x], [y]: WebDriver BiDi has no drag input, so the events are made by
   * the test, on the element under the point, with a `DataTransfer` that holds the files. A browser opens nothing for them.
   */
  async drag(type, x, y, files) {
    return this.run(`((type, x, y, files) => {
      if (type === "enter" || !window.__caneyDrag) {
        const transfer = new DataTransfer();
        for (const file of files) transfer.items.add(new File([file.text], file.name, { type: file.type }));
        window.__caneyDrag = transfer;
      }
      const transfer = window.__caneyDrag;
      if (type === "cancel") { window.__caneyDrag = null; return null; }
      const target = document.elementFromPoint(x, y) ?? document.body;
      const name = { enter: "dragenter", over: "dragover", drop: "drop" }[type];
      const event = new DragEvent(name, { bubbles: true, cancelable: true, clientX: x, clientY: y, dataTransfer: transfer });
      const notCancelled = target.dispatchEvent(event);
      if (type === "drop") window.__caneyDrag = null;
      return { cancelled: !notCancelled };
    })(...${JSON.stringify([type, x, y, files])})`);
  }

  /** Counts (in `browser.choosers`) the file choosers the browser opens; not measurable where it has no `input.fileDialogOpened`. */
  async watchFileChoosers() {
    if (this.browser.chooserEvents) return;
    try {
      await this.send("session.subscribe", { events: ["input.fileDialogOpened"] });
    } catch (error) {
      throw new NotMeasurable(`this Firefox cannot report a file dialog: ${String(error.message).slice(0, 120)}`);
    }
    this.browser.chooserEvents = true;
  }

  /** Runs [source] in every document of the page before its own script. */
  async before(source) {
    await this.send("script.addPreloadScript", { functionDeclaration: `() => { ${source} }`, contexts: [this.id] });
  }

  /** Answers each request the page makes: [decide] gets the URL and says "continue" or "block". */
  async requests(decide) {
    await this.send("network.addIntercept", { phases: ["beforeRequestSent"], contexts: [this.id] });
    this.browser.requestHandlers.set(this.id, decide);
  }

  close() {
    return this.send("browsingContext.close", { context: this.id, promptUnload: false });
  }
}

class Browser {
  constructor(child, connection, profile) {
    this.name = "firefox";
    this.child = child;
    this.connection = connection;
    this.profile = profile;
    this.pages = new Map();
    this.requestHandlers = new Map();
    this.canMinimize = true;
    this.downloads = [];
    this.choosers = 0;
    this.chooserEvents = false;
    this.chooserAnswer = null;
    this.chooserErrors = [];
    this.cancelsFirst = true;
    connection.listeners.push((method, params) => {
      if (method === "log.entryAdded") {
        const text = params.text ?? "";
        const line = params.type === "javascript" ? `exception: ${text}` : `${params.method ?? params.level}: ${(params.args ?? []).map((arg) => plain(arg)).join(" ") || text}`;
        const page = this.pageOf(params.source?.context);
        page?.logs.push(line);
        if (params.type !== "console") page?.entries.push(line);
      }
      if (method === "browsingContext.downloadWillBegin") this.downloads.push(params.url);
      if (method === "input.fileDialogOpened") {
        this.choosers++;
        this.answerChooser(params).catch((error) => this.chooserErrors.push(String(error.message)));
      }
      if (method === "network.beforeRequestSent" && params.isBlocked) {
        const decide = this.requestHandlers.get(params.context) ?? (() => "continue");
        const verdict = decide(params.request.url);
        connection.send(verdict === "block" ? "network.failRequest" : "network.continueRequest", { request: params.request.request }).catch(() => {});
      }
    });
  }

  /** Answers a chooser as `chooserAnswer` says: `{ files: [paths] }`, or `"cancel"` (no files, which makes the browser fire `cancel`). */
  async answerChooser(params) {
    const answer = this.chooserAnswer;
    if (!answer || !params.element) return;
    await this.connection.send("input.setFiles", { context: params.context, element: params.element, files: answer === "cancel" ? [] : answer.files });
  }

  /** The top-level page a context belongs to (a frame's logs go to its page). */
  pageOf(context) {
    return this.pages.get(context) ?? [...this.pages.values()].find((page) => page.frames?.has(context));
  }

  /** Reads the top-level contexts and keeps a [Page] for each. */
  async refresh() {
    const tree = await this.connection.send("browsingContext.getTree", {});
    const collect = (node, set) => {
      for (const child of node.children ?? []) {
        set.add(child.context);
        collect(child, set);
      }
    };
    for (const each of tree.contexts) {
      let page = this.pages.get(each.context);
      if (!page) {
        page = new Page(this, each.context);
        this.pages.set(each.context, page);
      }
      page.frames.clear();
      collect(each, page.frames);
    }
    const live = new Set(tree.contexts.map((each) => each.context));
    for (const id of [...this.pages.keys()]) if (!live.has(id)) this.pages.delete(id);
    return tree.contexts;
  }

  /** The pages open now, as `{ id, url }`. */
  async listPages() {
    return (await this.refresh()).map((each) => ({ id: each.context, url: each.url }));
  }

  /** Keeps the address of each download the browser starts in `downloads`; where the files go is the profile's setting. */
  async watchDownloads() {
    await this.connection.send("session.subscribe", { events: ["browsingContext.downloadWillBegin"] });
  }

  /** The ids of the pages open now, in the order the browser lists them. */
  async pageIds() {
    return (await this.refresh()).map((each) => each.context);
  }

  async attach(id) {
    await this.refresh();
    return this.pages.get(id);
  }

  /** A tab, or with [window] a window of its own: a tab behind another draws nothing. */
  async newPage(url = "about:blank", { window = false } = {}) {
    const made = await this.connection.send("browsingContext.create", { type: window ? "window" : "tab" });
    const page = new Page(this, made.context);
    this.pages.set(made.context, page);
    if (url !== "about:blank") await page.navigate(url);
    return page;
  }

  async closePage(id) {
    await this.connection.send("browsingContext.close", { context: id, promptUnload: false }).catch(() => {});
  }

  /** Lets the page at [origin] read and write the clipboard: Firefox has no permission to grant; it asks a person for a paste. */
  async allowClipboard() {}

  /** The clipboard's read permission, where the browser takes it through the driver; NotMeasurable where it does not. */
  async setClipboardRead(origin, state) {
    try {
      await this.connection.send("permissions.setPermission", { descriptor: { name: "clipboard-read" }, state, origin });
    } catch (error) {
      throw new NotMeasurable(`the driver cannot set the clipboard's read permission: ${error.message}`);
    }
  }

  /** Sets the notification permission of the page at [origin] to "granted", "denied" or "prompt" (not asked), as the browser's settings would. */
  async setNotifications(origin, state) {
    await this.connection.send("permissions.setPermission", { descriptor: { name: "notifications" }, state, origin });
  }

  /** Hides the window [page] is in; false when it cannot be done. */
  async minimize(page) {
    const window = await this.windowOf(page);
    await this.connection.send("browser.setClientWindowState", { clientWindow: window, state: "minimized" });
  }

  async restore(page) {
    const window = await this.windowOf(page);
    await this.connection.send("browser.setClientWindowState", { clientWindow: window, state: "normal" });
  }

  async windowOf(page) {
    const tree = await this.connection.send("browsingContext.getTree", {});
    return tree.contexts.find((each) => each.context === page.id).clientWindow;
  }

  async kill() {
    const exited = this.child.exitCode !== null || this.child.signalCode !== null
      ? Promise.resolve()
      : new Promise((resolve) => this.child.once("exit", resolve));
    try {
      await Promise.race([this.connection.send("browser.close", {}), sleep(3000)]);
    } catch {
      // The browser may already be going.
    }
    await Promise.race([exited, sleep(10_000)]);
    endTree(this.child);
    await Promise.race([exited, sleep(3000)]);
  }
}

/**
 * Starts Firefox headless with the profile folder [profile] (new, the caller deletes it) and returns the [Browser]. With [headed] it
 * has windows on the screen and the system's clipboard, which a headless one does not.
 */
export async function launch({ path: executable, profile, flags = [], prefs: more = {}, headed = false }) {
  mkdirSync(profile, { recursive: true });
  // Preferences of a test profile: nothing phones home, and a pop-up the page opens with no click is blocked, as in a person's browser
  // (WebDriver's own setting lets it open).
  const prefs = {
    "dom.disable_open_during_load": true,
    // Headless plays through the speakers of whoever sits there; at no volume a page's media and Web Audio run the same.
    "media.volume_scale": "0.0",
    "browser.shell.checkDefaultBrowser": false,
    "datareporting.policy.dataSubmissionEnabled": false,
    "app.update.enabled": false,
    "browser.startup.homepage_override.mstone": "ignore",
    "browser.aboutwelcome.enabled": false,
    "network.captive-portal-service.enabled": false,
    "extensions.update.enabled": false,
    "browser.search.update": false,
    "browser.region.update.enabled": false,
    "app.normandy.enabled": false,
    "toolkit.telemetry.enabled": false,
    ...JSON.parse(process.env.CANEY_FIREFOX_PREFS ?? "{}"),
    ...more,
  };
  writeFileSync(path.join(profile, "user.js"), Object.entries(prefs).map(([key, value]) => `user_pref(${JSON.stringify(key)}, ${JSON.stringify(value)});`).join("\n") + "\n");
  const child = spawn(executable, [...(headed ? [] : ["--headless"]), "--remote-debugging-port=0", "--profile", profile, "--no-remote", ...flags, "about:blank"], {
    stdio: ["ignore", "ignore", "pipe"],
    env: { ...process.env, MOZ_REMOTE_ALLOW_SYSTEM_ACCESS: "1" },
  });
  endWithRun(child, profile);
  let address;
  let seen = "";
  child.stderr.on("data", (chunk) => {
    seen += chunk;
    address ??= /WebDriver BiDi listening on (ws:\/\/\S+)/.exec(seen)?.[1];
  });
  for (let i = 0; !address && i < 600; i++) await sleep(100);
  if (!address) throw new Error(`Firefox did not start: ${seen.slice(0, 300)}`);
  const connection = new Connection(`${address}/session`);
  await connection.send("session.new", { capabilities: { alwaysMatch: { acceptInsecureCerts: true, unhandledPromptBehavior: { beforeUnload: "ignore" } } } });
  await connection.send("session.subscribe", { events: ["log.entryAdded", "network.beforeRequestSent", "browsingContext.contextCreated", "browsingContext.contextDestroyed"] });
  const browser = new Browser(child, connection, profile);
  await browser.refresh();
  return browser;
}

