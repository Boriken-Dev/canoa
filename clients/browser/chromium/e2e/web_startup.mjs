// How long the web app takes to start, measured in a real browser against `canoa serve --web`, in three kinds of load:
//   cold         a new, empty profile: nothing cached and no key yet (the host admits the page's own key, as it does for the add-in);
//   warm         the second and later visits of one profile, which holds the files and the key (every file is revalidated);
//   coldPaired   that same profile with its HTTP cache emptied: a returning person after a new version.
// Each is repeated CANOA_E2E_RUNS times (default 3). For each load it records, from the DevTools protocol and the page, the
// navigation timings (first byte, DOMContentLoaded, load, first paint, first contentful paint), Flutter's milestones (the view
// element, the first frame, the splash removed, the first and last frame of the links to the host), every request (type, bytes on
// the wire and decoded, start and end, whether the cache answered, totals by type), the frames of the page's WebSocket links, and
// the control calls the host answered; then it prints a JSON report and a table of medians.
//
//   CANOA_E2E_BROWSER=path/to/chrome CANOA_E2E_HOST=path/to/canoa CANOA_E2E_AGENT=path/to/stdio_agent \
//   CANOA_E2E_WEB=app/build/web [CANOA_E2E_RUNS=3] [CANOA_E2E_METHOD=noise|webcrypto] [CANOA_E2E_THROTTLE=20,80] \
//   [CANOA_E2E_LOADS=cold|warm] [CANOA_E2E_SETTLE_MS=20000] [CANOA_E2E_LOG=info] [CANOA_E2E_REPORT=<file.json>] \
//   [CANOA_E2E_SHOT=<dir>] [CANOA_E2E_OPEN=settings,store] node e2e/web_startup.mjs
//
// CANOA_E2E_OPEN=settings,store clicks the rail's button for each page once a load has settled and records, as `settingsOpen`, for each,
// how long (`partsInMs`) the page took to fetch the parts of the script it loads on first use (`parts`, with their sizes), and any error the page
// raised meanwhile. The positions are those of the rail in a 1280 x 800 window.
//
// CANOA_E2E_THROTTLE is `Mbit/s,round-trip ms` for DevTools' network emulation, which shapes the page's HTTP requests and not its
// WebSocket links. The links are sealed, so their frames show only time, direction and size; a host that logs each control call
// as a line `method=NAME ms=N` at debug level (the script asks for it) has them named and timed in `hostCalls`.
//
// The app draws on a canvas and has no DOM to wait on, so "usable" is read from the links: `firstHostAnswerAt` is when the host
// first answers the page over its control link (the key proven) and `lastHostFrameAt` when the start's burst of calls ended (a
// load waits at most CANOA_E2E_SETTLE_MS for the links to be quiet for 1.5 s). The host is built with the `web` feature, serves the
// site from a copy of CANOA_E2E_WEB with `office_local` on, which makes the host accept the page's own key at once.
import { execFileSync, spawn } from "node:child_process";
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import readline from "node:readline";

import { lastCall, Session } from "./cdp.mjs";

const {
  CANOA_E2E_BROWSER: browser, CANOA_E2E_HOST: hostProgram, CANOA_E2E_AGENT: agent, CANOA_E2E_WEB: web,
  CANOA_E2E_REPORT: reportFile, CANOA_E2E_SHOT: shotDir, CANOA_E2E_THROTTLE: throttle,
} = process.env;
if (!browser || !hostProgram || !agent || !web) throw new Error("set CANOA_E2E_BROWSER, CANOA_E2E_HOST, CANOA_E2E_AGENT and CANOA_E2E_WEB");
const RUNS = Number(process.env.CANOA_E2E_RUNS ?? 3);
const METHOD = process.env.CANOA_E2E_METHOD ?? "noise";
const LOADS = process.env.CANOA_E2E_LOADS ?? "both";
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const work = mkdtempSync(path.join(tmpdir(), "canoa-startup-e2e-"));
const home = path.join(work, "home");
const site = path.join(work, "site");
cpSync(web, site, { recursive: true });
writeFileSync(path.join(work, "canoa.cfg"), [
  "[host.agents.echo]", `program = ${JSON.stringify(agent)}`,
  "[host.control]", 'listen = "127.0.0.1:0"',
  "[host.web]", 'dir = "site"', 'listen = "127.0.0.1:0"',
  // The page's own key is admitted by the host on this computer, as the add-in's is, so a cold load needs no hand to accept it.
  "office = true", "office_local = true", "",
].join("\n"));

const env = { ...process.env, AGENTIC_PEER_HOME: home, CANOA_LOG: process.env.CANOA_E2E_LOG ?? "info,canoa_host::control::dispatch=debug" };
const host = spawn(hostProgram, ["serve", "--config", path.join(work, "canoa.cfg"), "--method", METHOD, "--until-stdin-closes"],
  { env, stdio: ["pipe", "pipe", "pipe"] });
const hostLines = [];
readline.createInterface({ input: host.stderr }).on("line", (line) => hostLines.push({ at: Date.now(), line }));
const said = readline.createInterface({ input: host.stdout })[Symbol.asyncIterator]();

async function waitFor(what, test, ms = 60_000) {
  const until = Date.now() + ms;
  for (;;) {
    const value = await test();
    if (value) return value;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(50);
  }
}

// Recorded from before the page's first script, on the page's own clock (`performance.now()`, zero at the navigation).
const RECORD = `(() => {
  const marks = (window.__startup = { marks: {}, console: [], flutter: {} });
  const mark = (name) => { if (!(name in marks.marks)) marks.marks[name] = performance.now(); };
  window.addEventListener("flutter-first-frame", () => mark("first-frame"), { capture: true, once: true });
  new MutationObserver(() => {
    if (document.querySelector("flutter-view, flt-glass-pane")) mark("flutter-view");
    if (document.querySelector("flt-semantics-placeholder")) mark("semantics-placeholder");
    if (!document.getElementById("caney-splash") && document.body) mark("splash-removed");
  }).observe(document, { childList: true, subtree: true });
  const send = WebSocket.prototype.send;
  WebSocket.prototype.send = function (data) { mark("first-ws-send"); return send.call(this, data); };
  document.addEventListener("securitypolicyviolation", (event) => marks.console.push("csp " + event.violatedDirective + " " + event.blockedURI));
})();`;

function typeOf(url, cdpType, mime) {
  const name = new URL(url).pathname.toLowerCase();
  if (/\.wasm$/.test(name) || /wasm/.test(mime ?? "")) return "wasm";
  if (/\.(woff2?|ttf|otf)$/.test(name) || cdpType === "Font" || name.includes("/fonts/")) return "font";
  if (/\.(js|mjs)$/.test(name) || cdpType === "Script") return "js";
  if (cdpType === "Image" || /\.(png|jpe?g|svg|ico|webp|gif)$/.test(name)) return "image";
  if (/\.(json|cfg)$/.test(name) || cdpType === "Fetch" || cdpType === "XHR") return "json/fetch";
  if (cdpType === "Document") return "html";
  if (cdpType === "Stylesheet") return "css";
  return (cdpType ?? "other").toLowerCase();
}

/** One load of the page in a tab of `debug`'s browser: everything the page and the protocol say about it. */
async function load(debug, url, label) {
  const made = await (await fetch(`http://127.0.0.1:${debug}/json/new?about:blank`, { method: "PUT" })).json();
  const page = new Session(made.webSocketDebuggerUrl);
  const requests = new Map();
  const sockets = new Map();
  const frames = [];
  let wall0 = null; // seconds since the epoch at the monotonic time of `mono0`
  let mono0 = null;
  page.socket.addEventListener("message", (event) => {
    const { method, params } = JSON.parse(event.data);
    if (method === "Network.requestWillBeSent") {
      if (wall0 === null) { wall0 = params.wallTime; mono0 = params.timestamp; }
      const known = requests.get(params.requestId);
      if (known && params.redirectResponse) known.redirected = true;
      requests.set(params.requestId, { id: params.requestId, url: params.request.url, cdpType: params.type, start: params.timestamp, decoded: 0, wire: 0 });
    } else if (method === "Network.responseReceived") {
      const r = requests.get(params.requestId);
      if (!r) return;
      const response = params.response;
      Object.assign(r, {
        status: response.status, mime: response.mimeType, protocol: response.protocol,
        fromDiskCache: response.fromDiskCache, fromServiceWorker: response.fromServiceWorker, fromPrefetchCache: response.fromPrefetchCache,
        firstByte: params.timestamp, encoding: response.headers?.["content-encoding"] ?? response.headers?.["Content-Encoding"],
        timing: response.timing ? { sendEnd: response.timing.sendEnd, receiveHeadersEnd: response.timing.receiveHeadersEnd, requestTime: response.timing.requestTime } : undefined,
      });
    } else if (method === "Network.dataReceived") {
      const r = requests.get(params.requestId);
      if (r) r.decoded += params.dataLength;
    } else if (method === "Network.loadingFinished") {
      const r = requests.get(params.requestId);
      if (r) { r.end = params.timestamp; r.wire = params.encodedDataLength; }
    } else if (method === "Network.loadingFailed") {
      const r = requests.get(params.requestId);
      if (r) { r.end = params.timestamp; r.failed = params.errorText; }
    } else if (method === "Runtime.exceptionThrown") {
      (run.errors ??= []).push(params.exceptionDetails.exception?.description ?? params.exceptionDetails.text);
    } else if (method === "Runtime.consoleAPICalled" && params.type === "error") {
      (run.errors ??= []).push(params.args.map((a) => a.value ?? a.description).join(" "));
    } else if (method === "Network.webSocketCreated") {
      sockets.set(params.requestId, params.url);
    } else if (method === "Network.webSocketFrameSent" || method === "Network.webSocketFrameReceived") {
      frames.push({ at: params.timestamp, dir: method.endsWith("Sent") ? "out" : "in", socket: params.requestId, opcode: params.response.opcode, text: params.response.opcode === 1 ? params.response.payloadData : undefined, bytes: params.response.payloadData?.length ?? 0 });
    }
  });
  await page.call("Page.enable");
  await page.call("Network.enable", { maxTotalBufferSize: 1 << 26 });
  await page.call("Runtime.enable");
  await page.call("Network.setCacheDisabled", { cacheDisabled: false });
  if (throttle) {
    const [mbit, rtt] = throttle.split(",").map(Number);
    await page.call("Network.emulateNetworkConditions", { offline: false, latency: rtt, downloadThroughput: (mbit * 1e6) / 8, uploadThroughput: (mbit * 1e6) / 8 });
  }
  await page.call("Page.addScriptToEvaluateOnNewDocument", { source: RECORD });
  const t0 = Date.now();
  await page.call("Page.navigate", { url });
  const run = { page, targetId: made.id, requests, frames, sockets, t0, expectControl: true, clock: () => ({ wall0, mono0 }), label };
  return run;
}

/** Clicks the rail's button for a page (the app draws on a canvas, so by position) and waits for the parts of the script it loads. */
async function openPage(run, name) {
  const at = { settings: [28, 623], store: [28, 226] }[name];
  const mouse = (type) => run.page.call("Input.dispatchMouseEvent", { type, x: at[0], y: at[1], button: "left", clickCount: 1, buttons: type === "mousePressed" ? 1 : 0 });
  const parts = () => [...run.requests.values()].filter((r) => /\.part\.js$/.test(new URL(r.url).pathname));
  const before = parts().length;
  const pressed = Date.now();
  await mouse("mouseMoved");
  await mouse("mousePressed");
  await mouse("mouseReleased");
  const until = Date.now() + 30_000;
  while (Date.now() < until && !(parts().length > before && parts().every((r) => r.end !== undefined))) await sleep(50);
  const partsInMs = Date.now() - pressed;
  await sleep(1500);
  if (shotDir) writeFileSync(path.join(shotDir, `${run.label}-${name}.png`), Buffer.from((await run.page.call("Page.captureScreenshot", { format: "png" })).data, "base64"));
  return {
    partsInMs,
    parts: parts().map((r) => ({ path: new URL(r.url).pathname, wire: r.wire, decoded: r.decoded, failed: r.failed ?? null })),
    errors: run.errors ?? [],
  };
}

/** The numbers of a finished load, in milliseconds from the navigation. */
async function collect(run, extra) {
  const { page, requests, frames, sockets } = run;
  const { wall0, mono0 } = run.clock();
  const nav = await page.run(`(() => {
    const n = performance.getEntriesByType("navigation")[0];
    const paint = Object.fromEntries(performance.getEntriesByType("paint").map((p) => [p.name, p.startTime]));
    return { nav: n && { responseStart: n.responseStart, domInteractive: n.domInteractive, dcl: n.domContentLoadedEventEnd, load: n.loadEventEnd, transfer: n.transferSize }, paint,
      marks: window.__startup.marks, console: window.__startup.console,
      resources: performance.getEntriesByType("resource").map((e) => ({ name: e.name, start: e.startTime, end: e.responseEnd, transfer: e.transferSize, encoded: e.encodedBodySize, decoded: e.decodedBodySize, type: e.initiatorType })),
    };
  })()`);
  const rel = (monotonic) => (monotonic - mono0) * 1000; // from the first request, which is the navigation
  const list = [...requests.values()].filter((r) => r.start !== undefined).map((r) => {
    const resource = nav.resources.find((e) => e.name === r.url);
    const cached = Boolean(r.fromDiskCache || r.fromServiceWorker || r.fromPrefetchCache);
    const answered304 = r.status === 304;
    return {
      path: (() => { const u = new URL(r.url); return u.pathname + u.search; })(), type: typeOf(r.url, r.cdpType, r.mime), status: r.status,
      wire: r.wire, decoded: r.decoded || resource?.decoded || 0, encoding: r.encoding, cache: cached ? "disk" : answered304 || (r.wire > 0 && r.wire < 1500 && (r.decoded || resource?.decoded || 0) > 3000) ? "revalidated" : "network",
      start: Math.round(rel(r.start)), firstByte: r.firstByte ? Math.round(rel(r.firstByte)) : null, end: r.end ? Math.round(rel(r.end)) : null,
      failed: r.failed,
    };
  }).sort((a, b) => a.start - b.start);
  const totals = {};
  for (const r of list) {
    const t = (totals[r.type] ??= { requests: 0, wire: 0, decoded: 0 });
    t.requests += 1; t.wire += r.wire; t.decoded += r.decoded;
  }
  const control = controlCalls(frames, rel, sockets);
  const m = nav.marks;
  const doc = list[0];
  return {
    label: run.label, t0Epoch: run.t0, t1Epoch: Date.now(),
    ms: {
      firstByte: Math.round(nav.nav?.responseStart ?? 0), domContentLoaded: Math.round(nav.nav?.dcl ?? 0), load: Math.round(nav.nav?.loadEventEnd ?? nav.nav?.load ?? 0),
      firstPaint: Math.round(nav.paint["first-paint"] ?? 0), firstContentfulPaint: Math.round(nav.paint["first-contentful-paint"] ?? 0),
      mainJsEnd: list.find((r) => /\/main\.dart(\.[0-9a-f]+)?\.js$/.test(r.path))?.end ?? null,
      wasmEnd: Math.max(0, ...list.filter((r) => r.type === "wasm").map((r) => r.end ?? 0)) || null,
      flutterView: m["flutter-view"] === undefined ? null : Math.round(m["flutter-view"]),
      firstFrame: m["first-frame"] === undefined ? null : Math.round(m["first-frame"]),
      splashRemoved: m["splash-removed"] === undefined ? null : Math.round(m["splash-removed"]),
      firstWsSend: m["first-ws-send"] === undefined ? null : Math.round(m["first-ws-send"]),
      ...extra,
    },
    totals, requests: list, control, console: nav.console,
    bytes: { wire: list.reduce((a, r) => a + r.wire, 0), decoded: list.reduce((a, r) => a + r.decoded, 0), count: list.length },
    docStart: doc?.start,
  };
}

/** The frames of the page's links, sealed: their times, directions and sizes (the host's own log names the calls, see `hostCalls`). */
function controlCalls(frames, rel, sockets) {
  return {
    frames: frames.length,
    timeline: frames.map((f) => [Math.round(rel(f.at)), f.dir, f.opcode, f.bytes]),
    firstFrameAt: frames.length ? Math.round(rel(frames[0].at)) : null,
    lastFrameAt: frames.length ? Math.round(rel(frames.at(-1).at)) : null,
    sockets: [...new Set(sockets.values())],
  };
}

const median = (values) => {
  const sorted = values.filter((v) => typeof v === "number").sort((a, b) => a - b);
  return sorted.length ? sorted[Math.floor(sorted.length / 2)] : null;
};
const kb = (n) => (n / 1024).toFixed(0).padStart(7);

let chromeProcess;
/** Ends the browser and the processes it started (on Windows `kill` leaves its children). */
function stopBrowser(child) {
  if (!child?.pid) return;
  try {
    if (process.platform === "win32") execFileSync("taskkill", ["/PID", String(child.pid), "/T", "/F"], { stdio: "ignore" });
    else child.kill();
  } catch { /* already gone */ }
}
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log(`FAILED: the run took too long, at: ${lastCall()}`);
  stopBrowser(chromeProcess);
  host.kill();
  process.exit(1);
}, 1_800_000);
const report = { method: METHOD, throttle: throttle ?? null, runs: RUNS, browser: null, loads: { cold: [], warm: [], coldPaired: [] }, hostLog: [] };

async function startBrowser(profile) {
  const child = spawn(browser, [
    "--headless=new", "--mute-audio", `--user-data-dir=${profile}`, "--remote-debugging-port=0", "--no-first-run", "--no-default-browser-check",
    "--window-size=1280,800", "--disable-extensions", "--disable-background-networking", "--disable-component-update", "about:blank",
  ], { stdio: "ignore" });
  const debug = await waitFor("the browser", () => {
    try { return readFileSync(path.join(profile, "DevToolsActivePort"), "utf8").split("\n")[0]; } catch { return null; }
  });
  return { child, debug };
}

/**
 * Waits until the app has started: its first frame is drawn, the page's links to the host have been answered and nothing has been
 * sent either way for a moment. Accepts the page's key as soon as the host lists it waiting, as a person does on a first visit.
 */
async function settle(run) {
  let waitingAt = null;
  let accepted = false;
  const acceptor = (async () => {
    while (!run.done) {
      try {
        const out = execFileSync(hostProgram, ["peers", "--format", "json"], { env, encoding: "utf8" });
        for (const line of out.split(/\r?\n/).filter(Boolean)) {
          const peer = JSON.parse(line);
          if (peer.state === "waiting") {
            waitingAt ??= Date.now() - run.t0;
            execFileSync(hostProgram, ["accept", "--", peer.peer], { env, encoding: "utf8" });
            accepted = true;
          }
        }
      } catch { /* the host is busy or nothing is listed */ }
      await sleep(250);
    }
  })();
  const until = Date.now() + Number(process.env.CANOA_E2E_SETTLE_MS ?? 20_000);
  let lastCount = -1;
  let lastChange = Date.now();
  let usableAt = null;
  while (Date.now() < until) {
    const frame = await run.page.run("window.__startup.marks['first-frame'] ?? null").catch(() => null);
    if (run.frames.length !== lastCount) { lastCount = run.frames.length; lastChange = Date.now(); }
    const answered = run.frames.some((f) => f.dir === "in");
    if (frame !== null && answered && usableAt === null) usableAt = run.frames.find((f) => f.dir === "in").at;
    if (frame !== null && Date.now() - lastChange > 1500 && (answered || !run.expectControl)) break;
    await sleep(100);
  }
  run.done = true;
  await acceptor;
  const { mono0 } = run.clock();
  return { waitingAt, accepted, firstAnswerAt: usableAt === null ? null : Math.round((usableAt - mono0) * 1000),
    settledAt: run.frames.length ? Math.round((run.frames.at(-1).at - mono0) * 1000) : null };
}

try {
  let webUrl;
  while (!webUrl) {
    const line = (await said.next()).value;
    if (line === undefined) throw new Error(`the host ended before it named the site: ${hostLines.map((l) => l.line).join("; ")}`);
    webUrl = JSON.parse(line).web;
  }
  console.log(`the host serves the app at ${webUrl} (method ${METHOD}${throttle ? `, throttled ${throttle}` : ""})`);

  const doLoad = async (debug, label, extra = {}) => {
    const run = await load(debug, `${webUrl}/`, label);
    const t = await settle(run);
    // A beat for the late requests, then the numbers.
    await sleep(500);
    const opens = process.env.CANOA_E2E_OPEN?.split(",").filter(Boolean) ?? [];
    const settingsOpen = opens.length ? Object.fromEntries(await opens.reduce(async (all, name) => [...(await all), [name, await openPage(run, name)]], Promise.resolve([]))) : undefined;
    const result = await collect(run, { ...extra, settingsOpen, waitingKeyAt: t.waitingAt, firstHostAnswerAt: t.firstAnswerAt, lastHostFrameAt: t.settledAt });
    if (shotDir) writeFileSync(path.join(shotDir, `${label}.png`), Buffer.from((await run.page.call("Page.captureScreenshot", { format: "png" })).data, "base64"));
    run.page.close();
    await fetch(`http://127.0.0.1:${debug}/json/close/${run.targetId}`).catch(() => null);
    return result;
  };

  if (LOADS !== "warm") {
    for (let i = 1; i <= RUNS; i += 1) {
      const profile = path.join(work, `profile-cold-${i}`);
      // A new host home each time: the key of an empty profile has never been seen by it.
      const { child, debug } = await startBrowser(profile);
      chromeProcess = child;
      report.browser ??= await (await fetch(`http://127.0.0.1:${debug}/json/version`)).json().then((v) => v.Browser);
      report.loads.cold.push(await doLoad(debug, `cold-${i}`));
      console.log(`cold ${i}: first frame ${report.loads.cold.at(-1).ms.firstFrame} ms`);
      stopBrowser(child);
      await sleep(1200);
    }
  }
  if (LOADS !== "cold") {
    // One profile, visited once to fill its cache and to pair its key; its later visits are the warm loads.
    const profile = path.join(work, "profile-warm");
    const { child, debug } = await startBrowser(profile);
    chromeProcess = child;
    report.browser ??= await (await fetch(`http://127.0.0.1:${debug}/json/version`)).json().then((v) => v.Browser);
    await doLoad(debug, "warm-fill");
    for (let i = 1; i <= RUNS; i += 1) {
      report.loads.warm.push(await doLoad(debug, `warm-${i}`));
      console.log(`warm ${i}: first frame ${report.loads.warm.at(-1).ms.firstFrame} ms`);
    }
    // The same paired profile with its cache emptied: a returning person after a new version.
    const clear = new Session((await (await fetch(`http://127.0.0.1:${debug}/json/new?about:blank`, { method: "PUT" })).json()).webSocketDebuggerUrl);
    for (let i = 1; i <= RUNS; i += 1) {
      await clear.call("Network.enable");
      await clear.call("Network.clearBrowserCache");
      report.loads.coldPaired.push(await doLoad(debug, `cold-paired-${i}`));
      console.log(`cold-paired ${i}: first frame ${report.loads.coldPaired.at(-1).ms.firstFrame} ms`);
    }
    stopBrowser(child);
  }
  // The host's own account of the control calls it answered (a line `startup_probe: method=NAME ms=N`, when the host logs them) and of
  // the key's admission, placed on each load's clock: a load owns the host lines from its navigation until it was read.
  const all = Object.values(report.loads).flat().sort((a, b) => a.t0Epoch - b.t0Epoch);
  all.forEach((one) => {
    const until = one.t1Epoch;
    one.hostCalls = [];
    one.hostEvents = [];
    for (const { at, line } of hostLines) {
      if (at < one.t0Epoch || at >= until) continue;
      const call = /(?:startup_probe: )?method=(\S+) ms=(\d+)/.exec(line);
      if (call) one.hostCalls.push({ method: call[1], ms: Number(call[2]), end: at - one.t0Epoch, start: at - one.t0Epoch - Number(call[2]) });
      else if (/key was refused|was admitted|proven entry/.test(line)) one.hostEvents.push({ at: at - one.t0Epoch, line: line.replace(/^\S+\s+/, "").slice(0, 120) });
    }
  });
  report.hostLog = hostLines.filter((l) => !/web: answered|WinHttp|system proxy/.test(l.line)).slice(0, 400);

  // The table: medians of each load kind.
  const rows = [];
  for (const [kind, runs] of Object.entries(report.loads)) {
    if (!runs.length) continue;
    const pick = (field) => median(runs.map((r) => r.ms[field]));
    rows.push({ load: kind, ttfb: pick("firstByte"), dcl: pick("domContentLoaded"), load_: pick("load"), fp: pick("firstPaint"), fcp: pick("firstContentfulPaint"),
      mainJs: pick("mainJsEnd"), view: pick("flutterView"), frame: pick("firstFrame"), hostAnswer: pick("firstHostAnswerAt"), kb: median(runs.map((r) => r.bytes.wire)) / 1024, requests: median(runs.map((r) => r.bytes.count)) });
  }
  report.summary = rows;
  if (reportFile) writeFileSync(reportFile, JSON.stringify(report, null, 1));
  console.log(JSON.stringify(report.summary));
  console.log("load          ttfb    dcl   load     fp    fcp  main.js   view  1stframe  hostAnswer   KB  requests");
  for (const r of rows) {
    console.log(`${r.load.padEnd(12)} ${String(r.ttfb).padStart(5)} ${String(r.dcl).padStart(6)} ${String(r.load_).padStart(6)} ${String(r.fp).padStart(6)} ${String(r.fcp).padStart(6)} ${String(r.mainJs).padStart(8)} ${String(r.view).padStart(6)} ${String(r.frame).padStart(9)} ${String(r.hostAnswer).padStart(11)} ${kb(r.kb)} ${String(r.requests).padStart(8)}`);
  }
  exitCode = 0;
} catch (error) {
  console.log(`FAILED: ${error.stack ?? error.message}`);
} finally {
  clearTimeout(watchdog);
  host.stdin.end();
  stopBrowser(chromeProcess);
  await sleep(1500);
  host.kill();
  try {
    rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
  } catch (error) {
    console.log(`could not remove ${work}: ${error.code}`);
  }
}
console.log(exitCode === 0 ? "PASSED" : "FAILED");
process.exit(exitCode);
