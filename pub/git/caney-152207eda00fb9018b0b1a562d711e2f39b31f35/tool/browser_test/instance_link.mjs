// A link between two tabs of one origin over `pageChannel`: linked, a call each way, state followed, a hand-over, a tab closed while
// a hand-over starts, a tab gone to another address and back, and a third tab refused. The page is `app/` (build it first) opened
// with `?link&name=...&side=first|second&me=...`; `app/lib/link_page.dart` links again whenever its link ends.
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node instance_link.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`) instead of Chrome or Edge over the DevTools protocol (`cdp.mjs`).
//
// Measured and printed, not passed or failed: whether a page framed in a page of another site (`localhost` in `127.0.0.1`) reaches a
// tab of its own origin, and (Chromium) whether an extension's side panel or popup page reaches a full page of the same extension.
//
// What is the browser's own and what the test makes: the tabs, their BroadcastChannel, their closing, the navigation and the history
// are the browser's; the calls and hand-overs are made by the page's own code when the script asks (`probeLinkDo`), with no click.
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";

const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_DRIVER: driver = "cdp" } = process.env;
const { launch } = await import(driver === "bidi" ? "./bidi.mjs" : "./cdp.mjs");
const { endTree } = await import("./ending.mjs");
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };
const server = http.createServer((request, response) => {
  const url = new URL(request.url, "http://x");
  const name = decodeURIComponent(url.pathname).replace(/^\/+/, "") || "index.html";
  if (name === "elsewhere.html") {
    response.writeHead(200, { "content-type": "text/html" }).end("<!doctype html><title>elsewhere</title><p>elsewhere</p>");
    return;
  }
  if (name === "framed.html") {
    // A page of this site with the app of another site in a frame.
    const inner = url.searchParams.get("src") ?? "";
    response.writeHead(200, { "content-type": "text/html" }).end(`<!doctype html><iframe src="${inner.replace(/"/g, "")}" width="700" height="400"></iframe>`);
    return;
  }
  const file = path.join(path.resolve(pageDir), name);
  const body = file.startsWith(path.resolve(pageDir)) && existsSync(file) ? readFileSync(file) : null;
  if (!body) {
    response.writeHead(404).end();
    return;
  }
  // A page sent with no-store is never put in the back/forward cache; `?bfcache` asks for one that may be.
  const store = url.searchParams.has("bfcache") ? {} : { "cache-control": "no-store" };
  response.writeHead(200, { "content-type": TYPES[path.extname(name)] ?? "application/octet-stream", ...store });
  response.end(body);
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const port = server.address().port;
const origin = `http://127.0.0.1:${port}`;
// The same server under another name: another origin, and another site.
const otherSite = `http://localhost:${port}`;

const work = mkdtempSync(path.join(tmpdir(), "caney-link-"));
let chrome;
let extensionBrowser;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  process.exit(1);
}, 420_000);

const outcomes = [];
const measured = [];
async function check(name, run) {
  try {
    await run();
    outcomes.push({ name, status: "pass" });
    console.log(`ok   ${name}`);
  } catch (error) {
    outcomes.push({ name, status: "fail" });
    console.log(`FAIL ${name}: ${error.message}`);
  }
}
function expect(condition, detail) {
  if (!condition) throw new Error(detail);
}
async function waitFor(what, test, ms = 15_000) {
  const until = Date.now() + ms;
  for (;;) {
    const value = await test().catch(() => false);
    if (value) return value;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(100);
  }
}

let serial = 0;
try {
  chrome = await launch({ path: browser, profile: path.join(work, "profile") });
  const probe = await chrome.newPage();
  await probe.navigate(`${origin}/elsewhere.html`);
  await sleep(300);
  const agent = await probe.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}`);
  const chromium = chrome.name === "chromium";
  const isChrome = chromium && !/Edg\//.test(agent);

  const ready = (page) => waitFor("the page", () => page.run("typeof window.probeLink === 'function'"), 60_000);
  const state = async (page) => JSON.parse(await page.run("window.probeLink()"));
  const call = async (page, name, args = {}) => {
    const reply = JSON.parse(await page.run(`window.probeLinkDo(${JSON.stringify(name)}, ${JSON.stringify(JSON.stringify(args))})`));
    if (reply.error) throw new Error(`${name}: ${reply.error}`);
    return reply.value;
  };
  /** A tab of the app at [at] linking over [name] as [side], called [me]. */
  async function open({ name, side, me, start = 0, at = origin, cache = false }) {
    const page = await chrome.newPage();
    await page.navigate(`${at}/index.html?link&name=${name}&side=${side}&me=${me}&start=${start}${cache ? "&bfcache" : ""}`);
    await ready(page);
    return page;
  }
  const linkedTo = (page, peer, count = 1) => waitFor(`${peer} linked`, async () => {
    const now = await state(page);
    return now.up && now.linked >= count && now.peers.at(-1) === peer;
  }).catch(async (error) => {
    throw new Error(`${error.message}: ${await page.run("window.probeLink()").catch((e) => e.message)}; console ${page.logs?.slice(-4).join(" // ")}`);
  });
  /** Two tabs linked over a name of their own. */
  async function pair({ start = 0, cache = false } = {}) {
    const name = `n${++serial}${Date.now().toString(36)}`;
    const a = await open({ name, side: "first", me: `a${serial}` });
    const b = await open({ name, side: "second", me: `b${serial}`, start, cache });
    await linkedTo(a, `b${serial}`);
    await linkedTo(b, `a${serial}`);
    return { name, a, b, aId: `a${serial}`, bId: `b${serial}` };
  }
  const close = (page) => chrome.closePage(page.id);

  const first = await pair();
  await check("two tabs are linked by a page channel, each told who the other is", async () => {
    const [a, b] = [await state(first.a), await state(first.b)];
    expect(a.peers.at(-1) === first.bId && b.peers.at(-1) === first.aId, `peers ${a.peers} and ${b.peers}`);
  });

  await check("a call goes each way", async () => {
    expect(await call(first.a, "call", { text: "hello" }) === `hello, said ${first.bId}`, "a to b");
    expect(await call(first.b, "call", { text: "hi" }) === `hi, said ${first.aId}`, "b to a");
  });

  await check("the second tab follows the first tab's state", async () => {
    for (let i = 0; i < 3; i++) await call(first.a, "bump");
    await waitFor("followed 3", async () => (await state(first.b)).followed === 3, 5000);
  });

  await check("a hand-over is taken, and its start ran once", async () => {
    expect(await call(first.a, "handOver", { id: "h1" }) === "taken", "not taken");
    const offers = (await state(first.b)).log.filter((each) => each.offer === "h1");
    expect(offers.length === 1 && offers[0].taken === true && offers[0].startDone === true, JSON.stringify(offers));
    expect(await call(first.a, "fate", { id: "h1" }) === "taken", "fate");
  });

  await check("a third tab is refused, and the two stay linked", async () => {
    const third = await open({ name: first.name, side: "second", me: "c" });
    await waitFor("the third refused", async () => (await state(third)).refused, 10_000);
    expect((await state(third)).linked === 0, "the third linked");
    expect(await call(first.a, "call", { text: "still" }) === `still, said ${first.bId}`, "the pair broke");
    await close(third);
  });

  async function awayAndBack(first, what) {
    const before = (await state(first.a)).ended.length;
    const went = Date.now();
    await first.b.navigate(`${origin}/elsewhere.html`);
    await waitFor("the link ended at a", async () => (await state(first.a)).ended.length > before, 10_000);
    const seenIn = Date.now() - went;
    expect((await state(first.a)).ended.at(-1) === "ended", `ended ${(await state(first.a)).ended}`);
    await first.b.history(-1);
    await ready(first.b);
    await linkedTo(first.a, first.bId, 2).catch(async (error) => {
      throw new Error(`${error.message}; the tab that came back: ${await first.b.run("window.probeLink()").catch((e) => e.message)} at ${await first.b.run("location.href").catch(() => "")}`);
    });
    await waitFor("b linked again", async () => (await state(first.b)).up, 15_000);
    const back = await state(first.b);
    // A page brought back from the back/forward cache keeps its Dart state: it has linked twice.
    measured.push(`${what}: back from another address: the other end saw the link end in ${seenIn} ms; the page came back ${back.linked >= 2 ? "from the back/forward cache" : "loaded again"}`);
    expect(await call(first.a, "call", { text: "again" }) === `again, said ${first.bId}`, "no call after coming back");
    expect(await call(first.b, "call", { text: "back" }) === `back, said ${first.aId}`, "no call from the tab that came back");
  }
  await check("a tab gone to another address ends the link at once; back, it is linked again", () => awayAndBack(first, "a page sent with no-store"));
  await close(first.a);
  await close(first.b);

  await check("the same, with a page the browser may keep in its back/forward cache", async () => {
    const cached = await pair({ cache: true });
    await awayAndBack(cached, "a page that may be cached");
    await close(cached.a);
    await close(cached.b);
  });

  await check("the receiving tab closed while start runs: the sender is told unknown", async () => {
    const { a, b } = await pair({ start: 8000 });
    const result = call(a, "handOver", { id: "h2" });
    await waitFor("start running", async () => (await state(b)).log.some((each) => each.offer === "h2" && each.started), 10_000);
    await close(b);
    expect(await result === "unknown", `result ${await result}`);
    await waitFor("the link ended at the sender", async () => (await state(a)).ended.at(-1) === "ended", 10_000);
    await close(a);
  });

  await check("the sending tab closed while start runs: the receiver has it", async () => {
    const { a, b } = await pair({ start: 1500 });
    const result = call(a, "handOver", { id: "h3" }).catch(() => "gone");
    await waitFor("start running", async () => (await state(b)).log.some((each) => each.offer === "h3" && each.started), 10_000);
    await close(a);
    await result;
    await waitFor("the start done", async () => (await state(b)).log.some((each) => each.offer === "h3" && each.taken === true && each.startDone), 10_000);
    await waitFor("the link ended at the receiver", async () => (await state(b)).ended.at(-1) === "ended", 10_000);
    await close(b);
  });

  // Measured: a page of this origin framed in a page of another site, beside the same page framed in a page of its own site, which
  // shows that a framed page links at all.
  for (const [framerAt, what] of [[otherSite, "its own site"], [origin, "another site"]]) {
    try {
      const name = `f${Date.now().toString(36)}`;
      const top = await open({ name, side: "first", me: "top", at: otherSite });
      const framer = await chrome.newPage();
      const inner = `${otherSite}/index.html?link&name=${name}&side=second&me=framed`;
      await framer.navigate(`${framerAt}/framed.html?src=${encodeURIComponent(inner)}`);
      const linked = await waitFor("the frame linked", async () => (await state(top)).up, 12_000).then(() => true, () => false);
      measured.push(`a page of ${otherSite} framed in a page of ${what} (${framerAt}): ${linked ? "reaches" : "does not reach"} a tab of its own origin over BroadcastChannel (12 s)`);
      await close(framer);
      await close(top);
    } catch (error) {
      measured.push(`a page framed in a page of ${what}: not measured (${error.message})`);
    }
  }

  if (isChrome && driver !== "bidi") {
    measured.push(await measureExtension());
  } else {
    measured.push("an extension's pages: measured in Chrome alone");
  }

  const count = (status) => outcomes.filter((each) => each.status === status).length;
  for (const line of measured) console.log(`measured: ${line}`);
  console.log(`\n${count("pass")} passed, ${count("fail")} failed`);
  exitCode = count("fail") === 0 ? 0 : 1;
} catch (error) {
  console.log(`FAILED: ${error.stack ?? error}`);
} finally {
  clearTimeout(watchdog);
  await chrome?.kill();
  if (extensionBrowser && extensionBrowser.exitCode === null) {
    await Promise.race([new Promise((resolve) => extensionBrowser.once("exit", resolve)), sleep(5000)]);
    if (extensionBrowser.exitCode === null) endTree(extensionBrowser);
  }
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

/** An unpacked extension of the test's own: whether its side panel or popup page and a full page of it reach each other. */
async function measureExtension() {
  const dir = path.join(work, "extension");
  mkdirSync(dir);
  writeFileSync(path.join(dir, "manifest.json"), JSON.stringify({
    manifest_version: 3,
    name: "caney link measure",
    version: "1",
    permissions: ["sidePanel"],
    side_panel: { default_path: "panel.html" },
    action: { default_popup: "popup.html" },
    background: { service_worker: "worker.js" },
  }));
  writeFileSync(path.join(dir, "worker.js"), "self.addEventListener('install', () => self.skipWaiting());\n");
  // Each page says its name on the channel every 200 ms and keeps the names it heard.
  writeFileSync(path.join(dir, "probe.js"), [
    "const channel = new BroadcastChannel('caney-measure');",
    "window.heard = [];",
    "channel.onmessage = (event) => { if (!window.heard.includes(event.data)) window.heard.push(event.data); };",
    "setInterval(() => channel.postMessage(location.pathname + (window.self === window.top ? '' : ' in a frame')), 200);",
  ].join("\n"));
  for (const page of ["page", "panel", "popup"]) {
    writeFileSync(path.join(dir, `${page}.html`), `<!doctype html><title>${page}</title><script src="probe.js"></script>`);
  }
  // Branded Chrome loads no extension from the command line; over the debugging pipe, with this switch, it takes Extensions.loadUnpacked.
  const child = spawn(browser, [
    "--headless=new", "--mute-audio", `--user-data-dir=${path.join(work, "extension-profile")}`, "--remote-debugging-pipe",
    "--enable-unsafe-extension-debugging", "--no-first-run", "--no-default-browser-check", "about:blank",
  ], { stdio: ["ignore", "ignore", "ignore", "pipe", "pipe"] });
  extensionBrowser = child;
  const [toBrowser, fromBrowser] = [child.stdio[3], child.stdio[4]];
  let buffer = "";
  let next = 1;
  const waiting = new Map();
  fromBrowser.on("data", (data) => {
    buffer += data.toString();
    for (let end; (end = buffer.indexOf("\0")) >= 0;) {
      const message = JSON.parse(buffer.slice(0, end));
      buffer = buffer.slice(end + 1);
      waiting.get(message.id)?.(message);
      waiting.delete(message.id);
    }
  });
  const send = (method, params = {}, sessionId) => new Promise((resolve, reject) => {
    const id = next++;
    waiting.set(id, (message) => (message.error ? reject(new Error(message.error.message)) : resolve(message.result)));
    toBrowser.write(`${JSON.stringify({ id, method, params, sessionId })}\0`);
  });
  const open = async (url) => {
    const { targetId } = await send("Target.createTarget", { url });
    const { sessionId } = await send("Target.attachToTarget", { targetId, flatten: true });
    const run = async (expression, gesture = false) => (await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true, userGesture: gesture }, sessionId)).result.value;
    await waitFor("the extension's page", () => run("Array.isArray(window.heard)"), 5000);
    return { targetId, run };
  };
  const pageTargets = async (url) => (await send("Target.getTargets")).targetInfos.filter((each) => each.url === url).map((each) => each.type);
  try {
    const { id } = await send("Extensions.loadUnpacked", { path: dir });
    const base = `chrome-extension://${id}/`;
    const full = await open(`${base}page.html`);
    const panelTab = await open(`${base}panel.html`);
    await sleep(1500);
    const tabs = (await full.run("window.heard")).includes("/panel.html") && (await panelTab.run("window.heard")).includes("/page.html");
    const lines = [`a full page and the side panel's page opened as a tab ${tabs ? "reach" : "do not reach"} each other`];
    await send("Target.closeTarget", { targetId: panelTab.targetId });
    await sleep(300);
    await full.run("window.heard = []");
    const panel = await full.run(`chrome.tabs.getCurrent().then((tab) => chrome.sidePanel.open({ tabId: tab.id })).then(() => "opened", (error) => "refused: " + error.message)`, true);
    await sleep(1500);
    const panelSeen = await pageTargets(`${base}panel.html`);
    const heardPanel = (await full.run("window.heard")).includes("/panel.html");
    lines.push(`chrome.sidePanel.open in a click: ${panel}, targets of panel.html: ${panelSeen.join(", ") || "none"}, and the full page ${heardPanel ? "hears" : "does not hear"} it`);
    await full.run("window.heard = []");
    const popup = await full.run(`chrome.action.openPopup().then(() => "opened", (error) => "refused: " + error.message)`, true);
    await sleep(1500);
    const popupSeen = await pageTargets(`${base}popup.html`);
    const heardPopup = (await full.run("window.heard")).includes("/popup.html");
    lines.push(`chrome.action.openPopup in a click: ${popup}, targets of popup.html: ${popupSeen.join(", ") || "none"}, and the full page ${heardPopup ? "hears" : "does not hear"} it`);
    return `an extension's pages (headless Chrome, the extension loaded by Extensions.loadUnpacked): ${lines.join("; ")}`;
  } catch (error) {
    return `an extension's pages: not measured (${error.message})`;
  } finally {
    await Promise.race([send("Browser.close").catch(() => {}), sleep(3000)]);
  }
}
