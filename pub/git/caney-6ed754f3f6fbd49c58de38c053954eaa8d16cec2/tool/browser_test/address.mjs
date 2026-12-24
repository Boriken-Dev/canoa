// The page's address for an app with a `Router` over `pageRouteInformationProvider()`: opened by a link into the app, navigation,
// replacement, back, forward, an address typed, a reload with the router's state, the path strategy under a path prefix, a
// navigation made in a window of the app, and the page in one view, where the engine keeps the address. The page is `app/` (build it
// first), served under `/some/prefix/` with every other address under it answered by `index.html`, as an app's server does for
// the path strategy; the server sets `window.caneyAddressMode` in `flutter_bootstrap.js` to turn on the address page.
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node address.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`) instead of Chrome or Edge over the DevTools protocol
// (`cdp.mjs`). Clicks are the browser's own pointer input; back, forward, reload and the address typed are the driver's, as the
// browser's buttons and address bar are.
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";

const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_DRIVER: driver = "cdp" } = process.env;
const { launch } = await import(driver === "bidi" ? "./bidi.mjs" : "./cdp.mjs");
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };
const prefix = "/some/prefix/";
const root = path.resolve(pageDir);

// How the page starts: the address page's URL strategy, and whether the page is one view.
let variant = { mode: "hash", oneView: false };
const server = http.createServer((request, response) => {
  const url = new URL(request.url, "http://x").pathname;
  if (!url.startsWith(prefix)) {
    response.writeHead(404).end();
    return;
  }
  let name = decodeURIComponent(url.slice(prefix.length)) || "index.html";
  let file = path.join(root, name);
  if (!file.startsWith(root) || !existsSync(file) || !statSync(file).isFile()) {
    // An address of the app's own (the path strategy's `/some/prefix/orders/5`) is the app's page.
    if (path.extname(name) && name !== "index.html") {
      response.writeHead(404).end();
      return;
    }
    name = "index.html";
    file = path.join(root, name);
  }
  let body = readFileSync(file);
  if (name === "index.html") body = Buffer.from(body.toString("utf8").replace(/<base href="[^"]*">/, `<base href="${prefix}">`));
  if (name === "flutter_bootstrap.js") {
    const text = body.toString("utf8");
    if (!/caneyStart\(\);/.test(text)) throw new Error("the bootstrap changed: the run cannot replace its caneyStart() call");
    const start = variant.oneView ? 'caneyStart({ viewsReason: () => "app" });' : "caneyStart();";
    body = Buffer.from(text.replace("caneyStart();", `window.caneyAddressMode = ${JSON.stringify(variant.mode)};\n${start}`));
  }
  response.writeHead(200, { "content-type": TYPES[path.extname(name)] ?? "application/octet-stream", "cache-control": "no-store" });
  response.end(body);
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;
const base = `${origin}${prefix}`;

const work = mkdtempSync(path.join(tmpdir(), "caney-address-"));
let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  chrome?.kill();
  process.exit(1);
}, 300_000);

const outcomes = [];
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
  let last;
  for (;;) {
    try {
      last = await test();
    } catch (error) {
      last = undefined;
      if (Date.now() > until) throw new Error(`timed out waiting for ${what}: ${error.message}`);
    }
    if (last) return last;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(100);
  }
}

try {
  chrome = await launch({ path: browser, profile: path.join(work, "profile") });
  const page = await chrome.newPage();
  await page.front();

  const probe = async () => JSON.parse(await page.run("window.probeAddress()"));
  const where = () => page.run("({ href: location.href, path: location.pathname, hash: location.hash, length: history.length, state: history.state })");
  // Opens [url] and waits for the app's first route; the run's own `variant` decides how the page starts.
  async function open(url) {
    // A blank page first, so that [url] is a load of the page and not a move within it.
    await page.navigate("about:blank");
    await waitFor("the blank page", () => page.run("location.href === 'about:blank'"));
    await page.navigate(url);
    await waitFor("the page", () => page.run("typeof window.probeAddress === 'function' && Boolean(document.querySelector('flutter-view'))").then((ok) => ok && probe()).then((now) => now && now.given.length > 0), 60_000).catch((error) => {
      throw new Error(`${error.message}; the page's console: ${page.logs.slice(-8).join(" // ")}`);
    });
    await sleep(500);
  }
  // The browser's reload; the old document is told from the new one by a mark the reload takes away.
  async function reload() {
    await page.run("window.__beforeReload = true");
    await page.reload();
    return waitFor("the page after the reload", async () => {
      if (await page.run("window.__beforeReload === true")) return null;
      const each = await probe();
      return each.given.length > 0 ? each : null;
    }, 60_000);
  }
  const mainView = async () => String(await page.run("window.caneyMainView ?? 0"));
  const centre = (rect) => [rect.x + rect.w / 2, rect.y + rect.h / 2];
  async function clickAt(target, rect, { closes = false } = {}) {
    await target.front();
    await sleep(150);
    const [x, y] = centre(rect);
    await target.pointer("move", x, y);
    await target.pointer("down", x, y);
    try {
      await target.pointer("up", x, y);
    } catch (error) {
      if (!closes) throw error;
    }
  }
  async function press(name, view) {
    const id = view ?? (await mainView());
    const rect = await waitFor(`the button ${name} in view ${id}`, async () => (await probe()).buttons[id]?.[name]);
    await clickAt(page, rect);
  }
  const routeIs = (route) => waitFor(`the route ${route}`, async () => {
    const now = await probe();
    return now.route === route ? now : null;
  }).catch(async (error) => {
    throw new Error(`${error.message}; the app shows ${(await probe()).route}, the address is ${(await where()).href}`);
  });

  await open(base);
  const agent = await page.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}\n`);

  // The hash strategy, the app's windows views of the page.
  let length;
  await check("a link into the app opens the page it names", async () => {
    await open(`${base}#/orders/3`);
    const now = await routeIs("/orders/3");
    expect(now.given[0]?.route === "/orders/3", `the router was first given ${JSON.stringify(now.given[0])}`);
    expect(now.provider === "caney", `the provider is ${now.provider}`);
    expect(await page.run("window.caneyMultiView === true"), "the page is not in multi-view mode");
    const at = await where();
    expect(at.hash === "#/orders/3", `the address is ${at.href}`);
    length = at.length;
  });

  await check("a navigation adds one history entry and shows its route in the address", async () => {
    await press("next");
    await routeIs("/orders/4");
    const at = await waitFor("the address", async () => ((await where()).hash === "#/orders/4" ? where() : null));
    expect(at.length === length + 1, `history.length ${at.length}, was ${length}`);
    expect(at.path === prefix, `the path is ${at.path}`);
  });

  await check("a replacement changes the address and adds no entry", async () => {
    await press("replace");
    await routeIs("/orders/4?replaced");
    const at = await waitFor("the address", async () => ((await where()).hash === "#/orders/4?replaced" ? where() : null));
    expect(at.length === length + 1, `history.length ${at.length}`);
  });

  await check("back gives the app the earlier route and writes no entry", async () => {
    const given = (await probe()).given.length;
    await page.history(-1);
    const now = await routeIs("/orders/3");
    expect(now.given.length === given + 1, `the router was given ${now.given.length - given} routes`);
    await sleep(300);
    const at = await where();
    expect(at.hash === "#/orders/3", `the address is ${at.href}`);
    expect(at.length === length + 1, `history.length ${at.length}`);
  });

  await check("forward gives the app the later route, so back wrote nothing that cut it off", async () => {
    await page.history(1);
    await routeIs("/orders/4?replaced");
    await sleep(300);
    const at = await where();
    expect(at.hash === "#/orders/4?replaced", `the address is ${at.href}`);
    expect(at.length === length + 1, `history.length ${at.length}`);
  });

  await check("another hash typed in the address bar is the app's route", async () => {
    await page.navigate(`${base}#/orders/9`);
    await routeIs("/orders/9");
    await sleep(300);
    const at = await where();
    expect(at.hash === "#/orders/9", `the address is ${at.href}`);
    expect(at.length === length + 2, `history.length ${at.length}`);
  });

  await check("the router's state is kept in the entry beside another script's, and given back on reload and on back", async () => {
    await page.run("history.replaceState({ theirs: 'kept' }, '', location.href)");
    await press("mark");
    await waitFor("the mark in the entry", async () => (await where()).state?.caneyRouteState);
    const at = await where();
    expect(at.state.theirs === "kept", `history.state ${JSON.stringify(at.state)}`);
    expect(JSON.parse(at.state.caneyRouteState).mark === 9, `history.state ${JSON.stringify(at.state)}`);
    const now = await reload();
    expect(now.given[0].route === "/orders/9", `the first route after the reload is ${now.given[0].route}`);
    expect(now.given[0].state?.mark === 9, `the first state after the reload is ${JSON.stringify(now.given[0].state)}`);
    expect((await where()).state?.theirs === "kept", "another script's state went");
    await press("next");
    await routeIs("/orders/10");
    await waitFor("the address", async () => (await where()).hash === "#/orders/10");
    await page.history(-1);
    const back = await routeIs("/orders/9");
    expect(back.state?.mark === 9, `back gave the state ${JSON.stringify(back.state)}`);
  });

  await check("a navigation in a window of the app changes the page's address and not the window's", async () => {
    const before = (await chrome.listPages()).map((each) => each.id);
    await press("open");
    const id = await waitFor("the window", async () => (await chrome.listPages()).find((each) => !before.includes(each.id))?.id);
    const popup = await chrome.attach(id);
    const view = await waitFor("the window's button", async () => Object.entries((await probe()).buttons).find(([, buttons]) => buttons.go)?.[0]);
    const popupBefore = await popup.run("location.href");
    const popupLength = await popup.run("history.length");
    const from = (await probe()).route;
    await clickAt(popup, (await probe()).buttons[view].go);
    await routeIs("/from-window");
    await waitFor("the address", async () => (await where()).hash === "#/from-window");
    expect((await popup.run("location.href")) === popupBefore, `the window's address changed to ${await popup.run("location.href")}`);
    expect((await popup.run("history.length")) === popupLength, "the window has a history entry more");
    await chrome.closePage(id);
    // One entry was added after the one shown: back returns to it.
    await page.history(-1);
    await routeIs(from);
  });

  // The path strategy under the prefix.
  variant = { mode: "path", oneView: false };
  await check("with the path strategy a link to an address under the prefix opens its page", async () => {
    await open(`${base}orders/5`);
    const now = await routeIs("/orders/5");
    expect(now.given[0]?.route === "/orders/5", `the router was first given ${JSON.stringify(now.given[0])}`);
    expect(now.mode === "path", `mode ${now.mode}`);
  });

  await check("with the path strategy a navigation writes the path under the prefix, and back returns", async () => {
    length = (await where()).length;
    await press("next");
    await routeIs("/orders/6");
    let at = await waitFor("the address", async () => ((await where()).path === `${prefix}orders/6` ? where() : null));
    expect(at.hash === "", `the address is ${at.href}`);
    expect(at.length === length + 1, `history.length ${at.length}`);
    await page.history(-1);
    await routeIs("/orders/5");
    at = await waitFor("the address", async () => ((await where()).path === `${prefix}orders/5` ? where() : null));
    expect(at.length === length + 1, `history.length ${at.length}`);
  });

  await check("with the path strategy a reload opens the same page", async () => {
    await page.history(1);
    await routeIs("/orders/6");
    await waitFor("the address", async () => (await where()).path === `${prefix}orders/6`);
    const now = await reload();
    expect(now.given[0].route === "/orders/6", `the first route after the reload is ${now.given[0].route}`);
  });

  // The page in one view: the engine keeps the address, and the provider is Flutter's own.
  variant = { mode: "hash", oneView: true };
  await check("in a page of one view the provider is Flutter's own and a link into the app opens its page", async () => {
    await open(`${base}#/orders/2`);
    const now = await routeIs("/orders/2");
    expect(now.provider === "flutter", `the provider is ${now.provider}`);
    expect(await page.run("window.caneyMultiView === false"), "the page is in multi-view mode");
  });

  await check("in a page of one view navigation, back and forward go through the address", async () => {
    length = (await where()).length;
    await press("next");
    await routeIs("/orders/3");
    const at = await waitFor("the address", async () => ((await where()).hash === "#/orders/3" ? where() : null));
    expect(at.length === length + 1, `history.length ${at.length}`);
    await page.history(-1);
    await routeIs("/orders/2");
    await waitFor("the address", async () => (await where()).hash === "#/orders/2");
    await page.history(1);
    await routeIs("/orders/3");
  });

  const count = (status) => outcomes.filter((each) => each.status === status).length;
  console.log(`\n${count("pass")} passed, ${count("fail")} failed`);
  exitCode = count("fail") === 0 ? 0 : 1;
} catch (error) {
  console.log(`FAILED: ${error.stack ?? error}`);
} finally {
  clearTimeout(watchdog);
  await chrome?.kill();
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
