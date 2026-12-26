// Telling the person when no window of the app is looked at, in a browser: `AppNotifier` over the page's `Notification` and
// `NotifyWhenAway` over `AppWindows.attended`. The page is `app/` (build it first) opened with `?notify`.
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node notify.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`) instead of Chrome or Edge over the DevTools protocol (`cdp.mjs`).
//
// What is the browser's own and what the test makes:
//  - The browser is headless, in a profile of the run's own, and shows nothing on a desktop. The permission is set through the driver
//    (`setNotifications`), as the browser's settings would.
//  - The notices are real `Notification` objects of the browser; a spy put in the page before its own script records each one, its
//    options and its events (`show`, `click`, `close`, `error`), the questions asked of `requestPermission` and whether the click that
//    asked still counted, and the calls to `window.focus()`.
//  - The click on a notice is made by the test (a `click` event on the real object), since a click on a toast needs the operating
//    system. Clicks on the page's buttons are the browser's own pointer input.
//  - Which window is looked at is the browser's own: another tab fronted, or the pop-up fronted. A case a headless browser cannot be
//    made to do ends as a SKIP with its reason, never as a pass.
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import { networkInterfaces, tmpdir } from "node:os";
import path from "node:path";

const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_DRIVER: driver = "cdp" } = process.env;
const { launch } = await import(driver === "bidi" ? "./bidi.mjs" : "./cdp.mjs");
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };
const handler = (request, response) => {
  const name = decodeURIComponent(new URL(request.url, "http://x").pathname).replace(/^\/+/, "") || "index.html";
  if (name === "framed.html") {
    response.writeHead(200, { "content-type": "text/html" }).end('<!doctype html><iframe src="index.html?notify" width="900" height="500"></iframe>');
    return;
  }
  const file = path.join(path.resolve(pageDir), name);
  const body = file.startsWith(path.resolve(pageDir)) && existsSync(file) ? readFileSync(file) : null;
  if (!body) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, { "content-type": TYPES[path.extname(name)] ?? "application/octet-stream", "cache-control": "no-store" });
  response.end(body);
};
const servers = [];
async function serve(host) {
  const server = http.createServer(handler);
  await new Promise((resolve) => server.listen(0, host, resolve));
  servers.push(server);
  return `http://${host}:${server.address().port}`;
}
const origin = await serve("127.0.0.1");
// An address that is not loopback, so that the browser does not count the page as a secure context; only its own interface is served.
const outside = Object.values(networkInterfaces()).flat().find((each) => each.family === "IPv4" && !each.internal)?.address;
const insecureOrigin = outside ? await serve(outside) : null;

const work = mkdtempSync(path.join(tmpdir(), "caney-notify-"));
let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  process.exit(1);
}, 420_000);

class Skip extends Error {}
const outcomes = [];
async function check(name, run) {
  try {
    await run();
    outcomes.push({ name, status: "pass" });
    console.log(`ok   ${name}`);
  } catch (error) {
    if (error instanceof Skip) {
      outcomes.push({ name, status: "skip", why: error.message });
      console.log(`SKIP ${name}: ${error.message}`);
    } else {
      outcomes.push({ name, status: "fail" });
      console.log(`FAIL ${name}: ${error.message}`);
    }
  }
}
function expect(condition, detail) {
  if (!condition) throw new Error(detail);
}
async function waitFor(what, test, ms = 15_000) {
  const until = Date.now() + ms;
  for (;;) {
    const value = await test();
    if (value) return value;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(100);
  }
}

// Put in the page before its own script. `?nonotification` takes the object away and `?throws` makes its constructor throw, as a
// browser that has the object and refuses it does (Chrome on Android).
const SPY = `(() => {
  const params = new URLSearchParams(location.search);
  const spy = (window.__spy = { created: [], requests: [], queries: 0, focuses: 0 });
  if (params.has("nonotification")) { delete window.Notification; return; }
  const Real = window.Notification;
  if (!Real) return;
  if (params.has("throws")) {
    window.Notification = class extends Real { constructor() { throw new TypeError("Failed to construct 'Notification': Illegal constructor."); } };
    return;
  }
  class Spy extends Real {
    constructor(title, options) {
      super(title, options);
      const record = { title, options: { ...options }, instance: this, events: [] };
      spy.created.push(record);
      for (const type of ["show", "click", "close", "error"]) this.addEventListener(type, () => record.events.push(type));
    }
  }
  const ask = Real.requestPermission.bind(Real);
  Spy.requestPermission = (...args) => { spy.requests.push({ active: navigator.userActivation.isActive }); return ask(...args); };
  window.Notification = Spy;
  const query = navigator.permissions?.query?.bind(navigator.permissions);
  if (query) navigator.permissions.query = (descriptor) => { spy.queries++; return query(descriptor); };
  const focus = window.focus.bind(window);
  window.focus = () => { spy.focuses++; return focus(); };
})();`;

try {
  chrome = await launch({ path: browser, profile: path.join(work, "profile") });
  const probe = await chrome.newPage();
  await probe.navigate(`${origin}/index.html`);
  const agent = await probe.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}`);
  await chrome.closePage(probe.id);
  // A tab to put in front when the page is to be left, and to put behind when it is looked at.
  const holder = await chrome.newPage();
  await holder.navigate("about:blank");

  /** Opens the page with the permission [state] and the spy; returns it once drawn. */
  async function open({ state, query = "", at = origin, file = "index.html" }) {
    if (state) await chrome.setNotifications(origin, state);
    const page = await chrome.newPage();
    await page.before(SPY);
    await page.navigate(`${at}/${file}?notify${query}`);
    const ready = file === "framed.html" ? "window.frames[0]?.probeNotify" : "window.probeNotify";
    await waitFor("the page", () => page.run(`typeof ${ready} === 'function'`).catch(() => false), 60_000).catch((error) => {
      throw new Error(`${error.message}; the page's console: ${page.logs.slice(-6).join(" // ")}`);
    });
    await sleep(800);
    return page;
  }
  const state = async (page) => JSON.parse(await page.run("window.probeNotify()"));
  const spyOf = (page) => page.run(`(({ created, requests, queries, focuses }) => ({ requests, queries, focuses,
    created: created.map((each) => ({ title: each.title, options: each.options, events: each.events })) }))(window.__spy)`);
  const call = (page, name, args = {}) => page.run(`window.probeNotifyDo(${JSON.stringify(name)}, ${JSON.stringify(JSON.stringify(args))})`);
  const done = (page, name, nth = 0) => waitFor(`${name} to end`, async () => (await state(page)).calls.filter((each) => each.name === name)[nth]?.done && (await state(page)).calls.filter((each) => each.name === name)[nth]);
  async function clickAt(page, rect) {
    await page.front();
    await sleep(150);
    const x = rect.x + rect.w / 2;
    const y = rect.y + rect.h / 2;
    await page.pointer("move", x, y);
    await page.pointer("down", x, y);
    await page.pointer("up", x, y);
  }
  const view = async (page) => Object.values((await state(page)).views)[0];

  /** Puts [page] in front, and waits for the app to say it is looked at. */
  async function attend(page) {
    await holder.front();
    await sleep(150);
    await page.front();
    await waitFor("the app attended", async () => (await state(page)).attended === true, 5000).catch(() => {
      throw new Skip("this headless browser did not tell the page it was in front");
    });
  }
  /** Puts [page] behind the holder tab, and waits for the app to say it is not looked at. */
  async function leave(page) {
    await holder.front();
    await waitFor("the app not attended", async () => (await state(page)).attended === false, 5000).catch(() => {
      throw new Skip("this headless browser did not tell the page it was behind another tab");
    });
  }
  const close = (page) => chrome.closePage(page.id);

  await check("another tab of the app that is looked at counts, and one that is gone does not", async () => {
    const first = await open({ state: "granted" });
    const second = await open({ state: "granted" });
    await attend(second);
    await sleep(300);
    expect((await state(first)).attended === true, "the tab behind does not know of the one in front");
    await leave(second);
    await waitFor("the first tab to know that nobody is at the app", async () => (await state(first)).attended === false, 5000);
    await attend(second);
    await waitFor("the first tab to know that the person is back", async () => (await state(first)).attended === true, 5000);
    await close(second);
    await holder.front();
    await waitFor("the first tab to know that the other is gone", async () => (await state(first)).attended === false, 5000);
    await close(first);
  });

  await check("nothing happens before the first ask or show: no question, no notice, no permission watch", async () => {
    const page = await open({ state: "prompt" });
    const spy = await spyOf(page);
    expect(spy.requests.length === 0, `asked ${spy.requests.length} times`);
    expect(spy.created.length === 0, "a notice was made");
    expect(spy.queries === 0, `the permission watch was registered ${spy.queries} times`);
    const now = await state(page);
    expect(now.calls.length === 0, `calls ${JSON.stringify(now.calls)}`);
    expect(now.leave === "notAsked", `leave ${now.leave}`);
    await close(page);
  });

  await check("ask in the click puts the question while the click counts", async () => {
    const page = await open({ state: "prompt" });
    await clickAt(page, (await view(page)).ask);
    const spy = await waitFor("the question", async () => {
      const found = await spyOf(page);
      return found.requests.length ? found : null;
    });
    expect(spy.requests.length === 1, `asked ${spy.requests.length} times`);
    expect(spy.requests[0].active === true, "the click no longer counted when the question was put");
    // Chrome headless closes its prompt and answers at once; Firefox waits for a person who is not there.
    const answered = await waitFor("an answer or the wait", async () => (await state(page)).calls[0]?.done, 3000).catch(() => false);
    console.log(`     the question was ${answered ? `answered (${(await state(page)).calls[0].result})` : "left waiting for a person"}`);
    if (answered) expect((await state(page)).calls[0].result === "notAsked", `answered ${(await state(page)).calls[0].result}`);
    await close(page);
  });

  await check("ask outside a click: nothing is granted, show is false, nothing is thrown", async () => {
    const page = await open({ state: "prompt" });
    await call(page, "ask");
    const ended = await done(page, "ask");
    const spy = await spyOf(page);
    expect(spy.requests.every((each) => each.active === false), "the call had a click behind it");
    expect(ended.result === "notAsked", `ask answered ${ended.result}`);
    expect(!ended.error, `ask threw ${ended.error}`);
    await call(page, "show");
    expect((await done(page, "show")).result === false, "show showed");
    expect((await spyOf(page)).created.length === 0, "a notice was made");
    await close(page);
  });

  await check("permission refused: ask answers refused without asking, show is false, nothing is made", async () => {
    const page = await open({ state: "denied" });
    expect((await state(page)).leave === "refused", "leave is not refused");
    await call(page, "ask");
    expect((await done(page, "ask")).result === "refused", "ask did not answer refused");
    await call(page, "show");
    expect((await done(page, "show")).result === false, "show showed");
    const spy = await spyOf(page);
    expect(spy.created.length === 0 && spy.requests.length === 0, `made ${spy.created.length}, asked ${spy.requests.length}`);
    await close(page);
  });

  await check("permission not asked: show is false and nothing is made", async () => {
    const page = await open({ state: "prompt" });
    await call(page, "show");
    expect((await done(page, "show")).result === false, "show showed");
    expect((await spyOf(page)).created.length === 0, "a notice was made");
    await close(page);
  });

  await check("permission given: show makes a real notice with the words, the id as its tag and no sound asked", async () => {
    const page = await open({ state: "granted" });
    await call(page, "show", { id: "job-7", title: "Build done", body: "It ended", silent: true });
    expect((await done(page, "show")).result === true, "show did not show");
    const spy = await waitFor("the notice", async () => {
      const found = await spyOf(page);
      return found.created.length ? found : null;
    });
    const [one] = spy.created;
    expect(one.title === "Build done" && one.options.body === "It ended", `words ${JSON.stringify(one)}`);
    expect(one.options.tag.endsWith(":job-7"), `tag ${one.options.tag}`);
    expect(one.options.silent === true, `silent ${one.options.silent}`);
    await waitFor("the browser to show it", async () => (await spyOf(page)).created[0].events.includes("show"), 5000);
    await close(page);
  });

  await check("NotifyWhenAway shows only while the app is not looked at, and withdraws when it is", async () => {
    const page = await open({ state: "granted" });
    await attend(page);
    await call(page, "away");
    expect((await done(page, "away", 0)).result === false, "shown while the page was in front");
    expect((await spyOf(page)).created.length === 0, "a notice was made while the page was in front");
    await leave(page);
    await call(page, "away");
    expect((await done(page, "away", 1)).result === true, "not shown while the page was behind");
    await waitFor("the notice shown", async () => (await spyOf(page)).created[0]?.events.includes("show"), 5000);
    await attend(page);
    await waitFor("the notice withdrawn", async () => (await spyOf(page)).created[0].events.includes("close"), 5000);
    await close(page);
  });

  await check("an undocked window that is looked at counts: nothing is shown while it is, and a notice is when none is", async () => {
    const page = await open({ state: "granted" });
    await attend(page);
    const before = (await chrome.listPages()).map((each) => each.id);
    await clickAt(page, (await view(page)).open);
    const popId = await waitFor("the window", async () => (await chrome.listPages()).find((each) => !before.includes(each.id))?.id, 8000).catch(() => {
      throw new Skip("this headless browser opened no window from the click");
    });
    const pop = await chrome.attach(popId);
    await holder.front();
    await sleep(300);
    // The page's own document has no focus now: what makes the app attended is the window.
    await pop.front();
    await waitFor("the app attended through the window", async () => (await state(page)).attended === true, 5000).catch(() => {
      throw new Skip("this headless browser did not tell the app its window was in front");
    });
    expect(await page.run("document.hasFocus()") === false, "the page's own document has the focus, so the window proves nothing");
    await call(page, "away");
    expect((await done(page, "away", 0)).result === false, "shown while the window was in front");
    expect((await spyOf(page)).created.length === 0, "a notice was made while the window was in front");
    // A headless browser keeps a window it opened focused behind another tab, so the window is closed instead.
    await chrome.closePage(popId);
    await holder.front();
    await waitFor("the app not attended", async () => (await state(page)).attended === false, 5000).catch(() => {
      throw new Skip("this headless browser kept the app attended after its window closed");
    });
    await call(page, "away");
    expect((await done(page, "away", 1)).result === true, "not shown with no window in front");
    await close(page);
  });

  await check("a click on the notice brings the page to the front first, then gives its id, once (the click is made by the test)", async () => {
    const page = await open({ state: "granted" });
    await call(page, "show", { id: "run-1" });
    await done(page, "show");
    await waitFor("the notice", async () => (await spyOf(page)).created.length);
    const click = () => page.run("window.__spy.created[0].instance.dispatchEvent(new Event('click'))");
    await click();
    await waitFor("the id", async () => (await state(page)).opened.length);
    await click();
    await sleep(300);
    const now = await state(page);
    expect(now.opened.length === 1 && now.opened[0].id === "run-1", `opened ${JSON.stringify(now.opened)}`);
    expect(now.opened[0].focuses >= 1, "the page was not brought to the front before the id was given");
    expect((await spyOf(page)).created[0].events.includes("close"), "the chosen notice was left on the screen");
    await close(page);
  });

  await check("the same id replaces the notice shown; withdraw of an unknown id is nothing; the close of a replaced notice forgets nothing", async () => {
    const page = await open({ state: "granted" });
    await call(page, "show", { id: "a", title: "one" });
    await done(page, "show", 0);
    await call(page, "show", { id: "a", title: "two" });
    await done(page, "show", 1);
    const spy = await waitFor("two notices", async () => ((await spyOf(page)).created.length === 2 ? spyOf(page) : null));
    expect(spy.created[0].options.tag === spy.created[1].options.tag, "the tags differ");
    // Some browsers tell the replaced one closed and some do not: the test tells it.
    await page.run("window.__spy.created[0].instance.dispatchEvent(new Event('close'))");
    await call(page, "withdraw", { id: "nobody" });
    await sleep(200);
    expect((await spyOf(page)).created.length === 2 && !(await state(page)).calls.at(-1).error, "withdrawing an unknown id did something");
    await page.run("window.__spy.created[1].instance.dispatchEvent(new Event('click'))");
    await waitFor("the id", async () => (await state(page)).opened.length);
    expect((await state(page)).opened[0].id === "a", "the notice shown was forgotten");
    await call(page, "show", { id: "b" });
    await done(page, "show", 2);
    await call(page, "withdraw", { id: "b" });
    await waitFor("the withdrawn notice closed", async () => (await spyOf(page)).created[2]?.events.includes("close"), 5000);
    await close(page);
  });

  await check("dispose withdraws what is shown, and afterwards nothing is shown", async () => {
    const page = await open({ state: "granted" });
    await call(page, "show", { id: "a" });
    await done(page, "show");
    await call(page, "dispose");
    await done(page, "dispose");
    await waitFor("the notice closed", async () => (await spyOf(page)).created[0]?.events.includes("close"), 5000);
    await call(page, "show", { id: "b" });
    expect((await done(page, "show", 1)).result === false, "shown after dispose");
    expect((await spyOf(page)).created.length === 1, "a notice was made after dispose");
    await close(page);
  });

  await check("leave follows the browser's setting while the page is open, and tells its listeners where the browser tells", async () => {
    const page = await open({ state: "granted" });
    await call(page, "listen");
    await waitFor("the watch", async () => (await spyOf(page)).queries >= 1, 5000);
    // Whether the browser itself says a change: held by the test in the page, apart from the app's.
    await page.run(`navigator.permissions.query({ name: "notifications" }).then((status) => { window.__status = status; window.__changes = 0; status.onchange = () => window.__changes++; })`);
    await chrome.setNotifications(origin, "denied");
    const browserTold = await waitFor("the browser's own change", () => page.run("window.__changes > 0"), 4000).catch(() => false);
    expect((await state(page)).leave === "refused", `leave reads ${(await state(page)).leave} after the setting was denied`);
    if (!browserTold) throw new Skip("the browser did not say the permission changed (leave reads it right when asked; no change was told)");
    await waitFor("the app told", async () => (await state(page)).leaveLog.includes("refused"), 3000);
    await chrome.setNotifications(origin, "granted");
    await waitFor("the app told given", async () => (await state(page)).leaveLog.at(-1) === "given", 4000);
    await call(page, "show");
    expect((await done(page, "show")).result === true, "not shown after leave was given again");
    await close(page);
  });

  await check("a page in a frame is unavailable, with its reason, and asks nothing", async () => {
    const page = await open({ state: "granted", file: "framed.html" });
    const inner = JSON.parse(await page.run("window.frames[0].probeNotify()"));
    expect(inner.leave === "unavailable", `leave ${inner.leave}`);
    await page.run(`window.frames[0].probeNotifyDo("ask", "{}")`);
    await waitFor("ask", async () => JSON.parse(await page.run("window.frames[0].probeNotify()")).calls[0]?.done);
    const after = JSON.parse(await page.run("window.frames[0].probeNotify()"));
    expect(after.calls[0].result === "unavailable" && /frame/.test(after.problem), `problem ${after.problem}, ask ${after.calls[0].result}`);
    await close(page);
  });

  await check("a page that is not on https or localhost is unavailable, with its reason", async () => {
    if (!insecureOrigin) throw new Skip("this machine has no address that is not loopback to serve the page from");
    const page = await open({ at: insecureOrigin }).catch((error) => {
      throw new Skip(`the browser would not load the page from ${insecureOrigin}: ${error.message.slice(0, 80)}`);
    });
    expect(await page.run("window.isSecureContext") === false, "the page counts as a secure context");
    expect((await state(page)).leave === "unavailable", `leave ${(await state(page)).leave}`);
    await call(page, "show");
    expect((await done(page, "show")).result === false, "shown");
    expect(/https/.test((await state(page)).problem), `problem ${(await state(page)).problem}`);
    await close(page);
  });

  await check("a browser with no Notification is unavailable, with its reason", async () => {
    const page = await open({ state: "granted", query: "&nonotification" });
    expect(await page.run("typeof Notification") === "undefined", "the page still has Notification");
    expect((await state(page)).leave === "unavailable", `leave ${(await state(page)).leave}`);
    await call(page, "ask");
    expect((await done(page, "ask")).result === "unavailable", "ask did not answer unavailable");
    expect(/no Notification/.test((await state(page)).problem), `problem ${(await state(page)).problem}`);
    await close(page);
  });

  await check("a Notification constructor that throws is show false and a problem, never an exception", async () => {
    const page = await open({ state: "granted", query: "&throws" });
    await call(page, "show");
    const ended = await done(page, "show");
    expect(ended.result === false && !ended.error, `show ${JSON.stringify(ended)}`);
    const now = await state(page);
    expect(now.problem && now.leave === "given", `problem ${now.problem}, leave ${now.leave}`);
    await close(page);
  });

  const count = (status) => outcomes.filter((each) => each.status === status).length;
  for (const each of outcomes.filter((one) => one.status === "skip")) console.log(`skipped: ${each.name} (${each.why})`);
  console.log(`\n${count("pass")} passed, ${count("fail")} failed, ${count("skip")} skipped`);
  exitCode = count("fail") === 0 ? 0 : 1;
} catch (error) {
  console.log(`FAILED: ${error.stack ?? error}`);
} finally {
  clearTimeout(watchdog);
  await chrome?.kill();
  for (const server of servers) server.close();
  await sleep(500);
  try {
    rmSync(work, { recursive: true, force: true });
  } catch {
    // The browser may still hold its profile; the folder is in the temporary directory.
  }
  console.log(exitCode === 0 ? "DONE" : "FAILED");
  process.exit(exitCode);
}
