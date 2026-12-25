// Firefox for the runs written against `startBrowser` of `signin_app.mjs`: the page it gives answers the calls those runs make (`run`,
// `call` of the dozen DevTools methods they use, `socket`'s network events, `close`), over caney's WebDriver BiDi driver, which
// starts Firefox headless on a profile of its own with its audio at no volume.
//
//   CANOA_E2E_BIDI=<caney>/tool/browser_test/bidi.mjs
//
// Where Firefox's own network events differ from the DevTools ones the run reads, only the fields it reads are given.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";

export { lastCall } from "./cdp.mjs";

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
/** When the response ended, in seconds: the browser's own mark when it gives one (the event reaches the driver later). */
const finished = (params) => {
  const timings = params.request?.timings;
  return timings?.responseEnd > 0 ? (timings.timeOrigin + timings.responseEnd) / 1000 : params.timestamp / 1000;
};
const headers = (list) => Object.fromEntries((list ?? []).map((header) => [header.name, header.value?.value ?? ""]));
/** A DevTools URL pattern (`*` for any run of characters) as a regular expression. */
const pattern = (glob) => new RegExp(`^${glob.replace(/[.+?^${}()|[\]\\]/g, "\\$&").replace(/\*/g, ".*")}$`);

class FirefoxPage {
  constructor(page) {
    this.page = page;
    this.socket = new EventTarget();
    this.blocked = [];
    this.intercepting = false;
  }

  run(expression, { gesture = false } = {}) {
    return this.page.run(expression, { gesture });
  }

  /** What a DevTools call of the runs comes to in WebDriver BiDi. */
  async call(method, params = {}) {
    const { page } = this;
    switch (method) {
      case "Page.enable":
      case "Network.enable":
      case "Runtime.enable":
      case "Network.setCacheDisabled": // the profile keeps no cache
        return {};
      case "Emulation.setDeviceMetricsOverride":
        return page.send("browsingContext.setViewport", { context: page.id, viewport: { width: params.width, height: params.height }, devicePixelRatio: params.deviceScaleFactor ?? 1 });
      case "Page.addScriptToEvaluateOnNewDocument":
        return page.before(params.source);
      case "Page.navigate":
        return page.navigate(params.url);
      case "Page.captureScreenshot":
        return { data: (await page.screenshot()).toString("base64") };
      case "Network.setBlockedURLs":
        this.blocked = params.urls.map(pattern);
        if (this.blocked.length && !this.intercepting) {
          this.intercepting = true;
          await page.requests((url) => (this.blocked.some((each) => each.test(url)) ? "block" : "continue"));
        }
        return {};
      case "Input.dispatchMouseEvent": {
        if (params.type === "mouseWheel") {
          const scroll = { type: "scroll", x: Math.round(params.x), y: Math.round(params.y), deltaX: params.deltaX, deltaY: params.deltaY, origin: "viewport" };
          return page.send("input.performActions", { context: page.id, actions: [{ type: "wheel", id: "wheel", actions: [scroll] }] });
        }
        return page.pointer({ mouseMoved: "move", mousePressed: "down", mouseReleased: "up" }[params.type], params.x, params.y);
      }
      case "Input.insertText":
        // The text goes in as one edit of the focused field, as a paste or an input method's commit would, not key by key.
        return page.run(`document.execCommand("insertText", false, ${JSON.stringify(params.text)})`);
      default:
        throw new Error(`the Firefox driver has no ${method}`);
    }
  }

  close() {
    return this.page.close().catch(() => {});
  }
}

/** Starts Firefox on a throwaway profile; the same `open(url)` and `close()` as `startBrowser`. */
export async function startFirefox(executable, { width = 1280, height = 800 } = {}) {
  if (!process.env.CANOA_E2E_BIDI) throw new Error("set CANOA_E2E_BIDI to caney's tool/browser_test/bidi.mjs");
  const { launch } = await import(pathToFileURL(process.env.CANOA_E2E_BIDI).href);
  const profile = mkdtempSync(path.join(tmpdir(), "canoa-firefox-e2e-"));
  const browser = await launch({ path: executable, profile, flags: [`--width=${width}`, `--height=${height}`], prefs: { "browser.cache.disk.enable": false, "browser.cache.memory.enable": false } });
  await browser.connection.send("session.subscribe", { events: ["network.responseCompleted", "network.fetchError"] });
  const open = new Map();
  // The network events of the runs, as DevTools names them, from BiDi's.
  browser.connection.listeners.push((method, params) => {
    const page = open.get(params.context);
    if (!page || !method.startsWith("network.")) return;
    const seconds = params.timestamp / 1000;
    const id = params.request?.request;
    const events = {
      "network.beforeRequestSent": ["Network.requestWillBeSent", { requestId: id, request: { url: params.request?.url, method: params.request?.method }, wallTime: seconds, timestamp: seconds }],
      "network.responseCompleted": [
        ["Network.responseReceived", { requestId: id, type: "", response: { url: params.request?.url, status: params.response?.status, headers: headers(params.response?.headers) } }],
        ["Network.loadingFinished", { requestId: id, encodedDataLength: (params.response?.bodySize ?? 0) + (params.response?.headersSize ?? 0), timestamp: finished(params) }],
      ],
      "network.fetchError": ["Network.loadingFailed", { requestId: id, errorText: params.errorText }],
    }[method];
    if (!events) return;
    for (const [name, body] of Array.isArray(events[0]) ? events : [events]) page.socket.dispatchEvent(new MessageEvent("message", { data: JSON.stringify({ method: name, params: body }) }));
  });
  const record = `window.__refused = [];
    document.addEventListener("securitypolicyviolation", (event) => window.__refused.push(event.violatedDirective + " " + event.blockedURI));`;
  return {
    async open(url) {
      const page = new FirefoxPage(await browser.newPage());
      open.set(page.page.id, page);
      await page.call("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1 });
      await page.call("Page.addScriptToEvaluateOnNewDocument", { source: record });
      if (url) await page.call("Page.navigate", { url });
      return page;
    },
    async close() {
      await browser.kill();
      await sleep(500);
      rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
    },
  };
}
