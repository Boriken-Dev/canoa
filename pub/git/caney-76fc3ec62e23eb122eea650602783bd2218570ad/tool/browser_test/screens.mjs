// `ScreenAddress` and `PageStack` against a browser's own history: a push, the app's back, the browser's back and forward, two backs
// at once, Back held down, a reload in the middle, a typed address, an address written another way, ten quick changes, a dialog with
// an address, what is held, a remote's Back keys, a circle of pages, another page's entry under, a restored and a duplicated tab,
// channels passed, an entry replaced in place or cleared by a script, a script's own entry, more pushes than a history keeps, the
// app's back and the browser's at once, a page that refuses to be left, a `BackHandler` (in the app's own navigator too, and on
// content that comes late), a detail and a dialog whose address took the place of the one before, and dialogs without an address. The page is `app/` (build it first), served
// under `/some/prefix/`; the server sets `window.caneyScreens` in `flutter_bootstrap.js` to say which app the page is. Each case has
// a tab of its own, so that its history is its own.
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node screens.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`). Back, forward, reload and the address typed are the
// driver's, as the browser's buttons and address bar are; clicks are the browser's own pointer input; a remote's keys are events
// the script makes, as no keyboard here has them. `CANEY_ONLY=text` runs the cases whose name has it. With
// `CANEY_NO_NAVIGATION` set the page is one of a browser without the Navigation API.
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";

const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_DRIVER: driver = "cdp", CANEY_ONLY: only, CANEY_NO_NAVIGATION: noNavigation } = process.env;
const { launch } = await import(driver === "bidi" ? "./bidi.mjs" : "./cdp.mjs");
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };
const prefix = "/some/prefix/";
const root = path.resolve(pageDir);

// Which app the page is, and whether it is one view (Flutter's own provider) or views (caney's).
let variant = { mode: "stack", path: false, oneView: false, leaves: false };
const server = http.createServer((request, response) => {
  const url = new URL(request.url, "http://x").pathname;
  if (!url.startsWith(prefix)) {
    response.writeHead(404).end();
    return;
  }
  let name = decodeURIComponent(url.slice(prefix.length)) || "index.html";
  // A document that is not the app, for a history that has one.
  if (name === "another.html") {
    response.writeHead(200, { "content-type": "text/html" }).end("<!doctype html><title>another</title><p>another page");
    return;
  }
  let file = path.join(root, name);
  if (!file.startsWith(root) || !existsSync(file) || !statSync(file).isFile()) {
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
    const { oneView, ...app } = variant;
    const said = JSON.stringify(JSON.stringify(app));
    const without = noNavigation ? 'Object.defineProperty(window, "navigation", { value: undefined });\n' : "";
    body = Buffer.from(text.replace("caneyStart();", `${without}window.caneyScreens = ${said};\n${start}`));
  }
  response.writeHead(200, { "content-type": TYPES[path.extname(name)] ?? "application/octet-stream", "cache-control": "no-store" });
  response.end(body);
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const base = `http://127.0.0.1:${server.address().port}${prefix}`;

const work = mkdtempSync(path.join(tmpdir(), "caney-screens-"));
let chrome;
let page;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  process.exit(1);
}, 1_500_000);

const outcomes = [];
async function check(name, run) {
  if (only && !name.includes(only)) return;
  try {
    await run();
    const thrown = page.logs.filter((line) => /EXCEPTION CAUGHT|^exception:|Another exception/.test(line));
    expect(thrown.length === 0, `the page threw: ${thrown.slice(0, 3).join(" // ").slice(0, 600)}`);
    outcomes.push({ name, status: "pass" });
    console.log(`ok   ${name}`);
  } catch (error) {
    if (error.constructor.name === "NotMeasurable") {
      outcomes.push({ name, status: "not" });
      console.log(`n/a  ${name}: ${error.message}`);
      return;
    }
    outcomes.push({ name, status: "fail" });
    console.log(`FAIL ${name}: ${error.message}`);
  }
}
class NotMeasurable extends Error {}
function expect(condition, detail) {
  if (!condition) throw new Error(detail);
}
async function waitFor(what, test, ms = 15_000) {
  const until = Date.now() + ms;
  for (;;) {
    let last;
    try {
      last = await test();
    } catch (error) {
      if (Date.now() > until) throw new Error(`timed out waiting for ${what}: ${error.message}`);
    }
    if (last) return last;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(100);
  }
}

const probe = async () => JSON.parse(await page.run("window.probeScreens()"));
// The route the address says, by the strategy of the page.
const route = () => page.run(variant.path ? `location.pathname.slice(${prefix.length - 1}) + location.search` : "location.hash.slice(1) || '/'");
const length = () => page.run("history.length");
const shownNow = (now) => (variant.mode === "stack" ? now.pages.join(" ") : now.screen);

// The app shows [shows] (the pages of a stack, the foot first, or the screen) and the address says [address], and still does a
// moment later.
async function settles(shows, address, ms = 400) {
  const said = async () => `${shownNow(await probe())} @ ${await route()}`;
  const wanted = `${shows} @ ${address}`;
  await waitFor(wanted, async () => (await said()) === wanted).catch(async (error) => {
    throw new Error(`${error.message}; it is ${await said()} (history.length ${await length()}, the app was asked ${(await probe()).asked.join(" ") || "nothing"})`);
  });
  await sleep(ms);
  const then = await said();
  expect(then === wanted, `it went on to ${then}, after ${wanted}`);
}

async function ready() {
  await waitFor("the page", () => page.run("typeof window.probeScreens === 'function' && Boolean(document.querySelector('flutter-view'))"), 60_000).catch((error) => {
    throw new Error(`${error.message}; the page's console: ${page.logs.slice(-8).join(" // ")}`);
  });
  await sleep(700);
}

// A new tab at [at], an address under the prefix, so that the history is the case's own.
async function open(at, mode) {
  variant = { mode: "stack", path: false, oneView: false, leaves: false, ...mode };
  const before = page;
  page = await chrome.newPage();
  if (before) await chrome.closePage(before.id);
  await page.front();
  await page.navigate(`${base}${at}`);
  await ready();
}

async function does(command) {
  await page.run(`window.screensDo(${JSON.stringify(command)})`);
}
// A push, the address saying it and the page drawn: the address is written before the frame that gives the navigator the page,
// and a back of the app's pops what the navigator has.
async function push(to) {
  await does(`push ${to}`);
  await waitFor(`the address ${to}`, async () => (await route()) === to);
  await waitFor(`the page ${to}`, async () => (await probe()).way);
}
async function reload() {
  await page.run("window.__beforeReload = true");
  await page.reload();
  await waitFor("the page after the reload", async () => !(await page.run("window.__beforeReload === true")), 60_000);
  await ready();
}
// A click on the way out of the page shown: its back button, or a dialog's Close.
async function clickWayOut() {
  await sleep(500);
  const rect = await waitFor("the way out of the page", async () => (await probe()).way);
  await page.front();
  const [x, y] = [rect.x + rect.w / 2, rect.y + rect.h / 2];
  await page.pointer("move", x, y);
  await page.pointer("down", x, y);
  await page.pointer("up", x, y);
}
// The browser's forward and back, one entry at a time, each said by the address and the app.
async function walk(delta, shows, address) {
  await page.history(delta);
  await settles(shows, address, 150);
}
// The browser's back where the app takes the step back at once: Firefox's driver may then never see the entry it waits for.
async function backRefused() {
  await page.history(-1).catch((error) => {
    if (!/History was not updated/.test(error.message)) throw error;
  });
}
// A remote's key, as the browser would give it; whether the page took it, which cancels the browser's own. The engine cancels a
// microtask after the framework's answer, which for an event a script made comes after the dispatch.
const key = (name) => page.run(`(async () => {
  const said = { key: ${JSON.stringify(name)}, code: ${JSON.stringify(name)}, bubbles: true, cancelable: true };
  const down = new KeyboardEvent("keydown", said);
  window.dispatchEvent(down);
  await new Promise((resolve) => setTimeout(resolve, 0));
  window.dispatchEvent(new KeyboardEvent("keyup", said));
  return down.defaultPrevented;
})()`);

const items = (n) => ["/", ...Array.from({ length: n }, (_, i) => `/item/${i + 1}`)];
const stackOf = (n) => items(n).join(" ");

try {
  chrome = await launch({ path: browser, profile: path.join(work, "profile") });
  await open("", {});
  const agent = await page.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}, ${(await page.run("Boolean(window.navigation)")) ? "with" : "without"} the Navigation API\n`);

  // The stack, in a page of views (caney's provider) and in a page of one view (Flutter's own, and the engine's history).
  for (const oneView of [false, true]) {
    const how = oneView ? "one view" : "views";
    const mode = { oneView };

    await check(`[${how}] a push adds an entry; the app's back goes back in the browser and forward opens the page again`, async () => {
      await open("", mode);
      const start = await length();
      await push("/item/1");
      await settles("/ /item/1", "/item/1");
      expect((await length()) === start + 1, `history.length ${await length()}, was ${start}`);
      await clickWayOut();
      await settles("/", "/");
      expect((await length()) === start + 1, `history.length ${await length()}`);
      await walk(1, "/ /item/1", "/item/1");
      expect((await length()) === start + 1, `history.length ${await length()}`);
    });

    await check(`[${how}] the browser's back and forward show their pages and write nothing`, async () => {
      await open("", mode);
      await push("/item/1");
      await push("/item/2");
      const full = await length();
      const asked = (await probe()).asked.length;
      await walk(-1, stackOf(1), "/item/1");
      await walk(-1, "/", "/");
      await walk(1, stackOf(1), "/item/1");
      await walk(1, stackOf(2), "/item/2");
      expect((await length()) === full, `history.length ${await length()}, was ${full}`);
      expect((await probe()).asked.length === asked + 4, `the app was asked ${(await probe()).asked.slice(asked)}`);
    });

    await check(`[${how}] two backs of the browser at once`, async () => {
      await open("", mode);
      for (const n of [1, 2, 3]) await push(`/item/${n}`);
      const full = await length();
      await page.run("history.back()");
      await page.run("history.back()");
      await settles(stackOf(1), "/item/1", 1000);
      expect((await length()) === full, `history.length ${await length()}`);
      await walk(1, stackOf(2), "/item/2");
      await walk(1, stackOf(3), "/item/3");
    });

    await check(`[${how}] two backs of the app at once, and then all of them`, async () => {
      await open("", mode);
      for (const n of [1, 2, 3, 4]) await push(`/item/${n}`);
      const full = await length();
      await does("popTwo");
      await settles(stackOf(2), "/item/2", 1000);
      await does("popAll");
      await settles("/", "/", 1000);
      expect((await length()) === full, `history.length ${await length()}, was ${full}`);
      for (const n of [1, 2, 3, 4]) await walk(1, stackOf(n), `/item/${n}`);
    });

    await check(`[${how}] a reload in the middle, then the app's back`, async () => {
      await open("", mode);
      await push("/item/1");
      const start = await length();
      await reload();
      await settles("/ /item/1", "/item/1");
      expect((await length()) === start, `history.length ${await length()} after the reload, was ${start}`);
      await clickWayOut();
      await settles("/", "/");
      expect((await length()) === start, `history.length ${await length()}`);
      await walk(1, "/ /item/1", "/item/1");

      // The entry says which pages are under its own: the app's back takes them off one by one.
      await push("/item/2");
      await push("/item/3");
      await walk(-1, "/ /item/1 /item/2", "/item/2");
      const full = await length();
      await reload();
      await settles(stackOf(2), "/item/2");
      await clickWayOut();
      await settles(stackOf(1), "/item/1");
      await clickWayOut();
      await settles("/", "/");
      expect((await length()) === full, `history.length ${await length()}, was ${full}`);
      await walk(1, "/ /item/1", "/item/1");
      await walk(1, "/ /item/1 /item/2", "/item/2");
      await walk(1, "/ /item/1 /item/2 /item/3", "/item/3");
    });

    await check(`[${how}] an address written another way than the app writes it`, async () => {
      await open("#/old/3", mode);
      await settles("/ /item/3", "/item/3");
      const start = await length();
      await page.navigate(`${base}#/old/4`);
      await settles("/ /item/3 /item/4", "/item/4");
      expect((await length()) === start + 1, `history.length ${await length()}, was ${start}`);
      await page.navigate(`${base}#/no/where`);
      await settles("/ /item/3 /item/4", "/item/4");
    });

    await check(`[${how}] ten quick changes, and all of them back at once`, async () => {
      await open("", mode);
      const start = await length();
      for (let n = 1; n <= 10; n++) {
        await does(`push /item/${n}`);
        await sleep(20);
      }
      await settles(stackOf(10), "/item/10", 1000);
      expect((await length()) === start + 10, `history.length ${await length()}, was ${start}`);
      await does("popAll");
      await settles("/", "/", 1500);
      expect((await length()) === start + 10, `history.length ${await length()}`);
      for (let n = 1; n <= 10; n++) await walk(1, stackOf(n), `/item/${n}`);
    });

    await check(`[${how}] a typed address is put over the page shown, and the app's back goes back to it`, async () => {
      await open("", mode);
      await push("/item/1");
      const start = await length();
      await page.navigate(`${base}#/item/9`);
      await settles("/ /item/1 /item/9", "/item/9");
      expect((await length()) === start + 1, `history.length ${await length()}, was ${start}`);
      await clickWayOut();
      await settles("/ /item/1", "/item/1");
      expect((await length()) === start + 1, `history.length ${await length()}`);
      await walk(1, "/ /item/1 /item/9", "/item/9");
    });

    await check(`[${how}] a page with an address in a dialog`, async () => {
      await open("", mode);
      await push("/item/1");
      await push("/settings");
      await settles("/ /item/1 /settings", "/settings");
      const full = await length();
      await clickWayOut();
      await settles("/ /item/1", "/item/1");
      await walk(1, "/ /item/1 /settings", "/settings");
      await walk(-1, "/ /item/1", "/item/1");
      expect((await length()) === full, `history.length ${await length()}, was ${full}`);
      // Opened by its address: closed, the entry is replaced.
      await open("#/settings", mode);
      await settles("/ /settings", "/settings");
      const alone = await length();
      await clickWayOut();
      await settles("/", "/");
      expect((await length()) === alone, `history.length ${await length()}, was ${alone}`);
    });
  }

  await check("Back held down goes back an entry at a time and leaves the history whole", async () => {
    await open("", {});
    for (let n = 1; n <= 8; n++) await push(`/item/${n}`);
    const full = await length();
    // As a held Alt+Left repeats.
    await page.run("for (let i = 0; i < 8; i++) setTimeout(() => history.back(), i * 33)");
    await settles("/", "/", 1500);
    expect((await length()) === full, `history.length ${await length()}, was ${full}`);
    for (let n = 1; n <= 8; n++) await walk(1, stackOf(n), `/item/${n}`);
  });

  await check("a foot takes the place of the stack, and back and back in the browser end at home alone", async () => {
    await open("", {});
    await does("foot /films");
    await settles("/films", "/films");
    await push("/item/1");
    await walk(-1, "/films", "/films");
    await walk(-1, "/", "/");
  });

  await check("what a page shows changes its address with no entry of its own", async () => {
    await open("", {});
    await push("/search");
    const full = await length();
    for (const typed of ["n", "no", "nor"]) {
      await does(`replace /search?q=${typed}`);
      await sleep(40);
    }
    await settles("/ /search?q=nor", "/search?q=nor");
    expect((await length()) === full, `history.length ${await length()}, was ${full}`);
    await clickWayOut();
    await settles("/", "/");
  });

  await check("what is held in memory reaches no entry of the history", async () => {
    await open("", {});
    await push("/item/1");
    const state = JSON.stringify(await page.run("history.state"));
    expect(state.includes("under"), `history.state ${state}`);
    expect(!state.includes("held-in-memory"), `history.state ${state}`);
  });

  for (const name of ["GoBack", "BrowserBack"]) {
    await check(`the key ${name} is the app's Back where it has one and the browser's where not`, async () => {
      await open("", {});
      await push("/item/1");
      await push("/item/2");
      const full = await length();
      await sleep(500);
      expect(await key(name), "the key was not taken over a page");
      await settles(stackOf(1), "/item/1", 800);
      await sleep(300);
      expect(await key(name), "the key was not taken over the last page");
      await settles("/", "/", 800);
      expect(!(await key(name)), "the key was taken at home, where the app has nothing to go back to");
      await settles("/", "/");
      expect((await length()) === full, `history.length ${await length()}, was ${full}`);
    });
  }

  await check("with the path strategy a push, a reload, the app's back and forward", async () => {
    await open("item/1", { path: true });
    await settles("/ /item/1", "/item/1");
    await push("/item/2");
    await reload();
    await settles(stackOf(2), "/item/2");
    await clickWayOut();
    await settles(stackOf(1), "/item/1");
    await walk(1, stackOf(2), "/item/2");
  });

  await check("after a reload the browser's back and the app's take the pages off one by one, and the app's never walks forward", async () => {
    await open("", {});
    for (const n of [1, 2, 3]) await push(`/item/${n}`);
    await reload();
    await settles(stackOf(3), "/item/3");
    const full = await length();
    await walk(-1, stackOf(2), "/item/2");
    await clickWayOut();
    await settles(stackOf(1), "/item/1", 1000);
    await clickWayOut();
    await settles("/", "/", 1000);
    expect((await length()) === full, `history.length ${await length()}, was ${full}`);
    await walk(1, stackOf(1), "/item/1");
  });

  await check("pages in a circle: forward opens the copy it was", async () => {
    await open("", {});
    for (const n of [1, 2, 1]) await push(`/item/${n}`);
    const full = await length();
    await walk(-1, "/ /item/1 /item/2", "/item/2");
    await walk(1, "/ /item/1 /item/2 /item/1", "/item/1");
    await clickWayOut();
    await settles("/ /item/1 /item/2", "/item/2");
    expect((await length()) === full, `history.length ${await length()}, was ${full}`);
  });

  // What a history does that the app is not the cause of, in both kinds of page.
  for (const oneView of [false, true]) {
    const how = oneView ? "one view" : "views";
    const mode = { oneView };

    // The page of the address that stayed is kept under the next one.
    for (const [name, script, shows, address, after] of [
      ["by location.replace with another address", "location.replace('#/item/9')", "/ /item/9", "/item/9", "/ /item/2"],
      ["by a link to the address shown", "location.assign(location.href)", "/ /item/1", "/item/1", "/ /item/1 /item/2"],
    ]) {
      await check(`[${how}] an entry replaced in place ${name} takes no other entry's place`, async () => {
        await open("", mode);
        await push("/item/1");
        await push("/item/2");
        await walk(-1, "/ /item/1", "/item/1");
        await page.run(script);
        await settles(shows, address, 1000);
        await walk(1, after, "/item/2");
        await walk(-1, shows, address);
      });
    }

    await check(`[${how}] a script's own entry is gone past by the app's back`, async () => {
      await open("", mode);
      await push("/item/1");
      await page.run("history.pushState({ other: 1 }, '', '#/script')");
      await push("/item/2");
      await does("popAll");
      await settles("/", "/", 1500);
    });

    await check(`[${how}] an entry whose state a script cleared keeps its page under the next`, async () => {
      await open("", mode);
      await push("/item/1");
      await page.run("history.replaceState(null, '')");
      await push("/item/2");
      await walk(-1, "/ /item/1", "/item/1");
      await walk(1, "/ /item/1 /item/2", "/item/2");
    });

    await check(`[${how}] the browser's back asks a page that refuses to be left, and is taken back`, async () => {
      await open("", mode);
      await push("/keep");
      const full = await length();
      await backRefused();
      await settles("/ /keep", "/keep", 1000);
      expect((await probe()).refused === 1, `the page was asked ${(await probe()).refused} times`);
      expect((await length()) === full, `history.length ${await length()}, was ${full}`);
    });
  }

  // The app, after another document: `another.html` under its first entry.
  const afterAnother = async () => {
    await open("", {});
    await page.navigate(`${base}another.html`);
    await page.navigate(`${base}#/`);
    await ready();
    await settles("/", "/");
  };
  const stillTheApp = async () => {
    await sleep(1500);
    expect(await page.run("typeof window.probeScreens === 'function'"), `the app went back out of itself, to ${await page.run("location.href")}`);
  };

  await check("more pushes than a history keeps, with no press by a person, and back to the start stays in the app", async () => {
    await afterAnother();
    for (let n = 1; n <= 56; n++) {
      await does(`push /item/${n}`);
      await sleep(60);
    }
    await settles(stackOf(56), "/item/56", 1000);
    await does("popAll");
    await stillTheApp();
    await settles("/", "/", 1500);
  });

  // The start is gone from the history by then; a step asked to it is never answered.
  await check("after a full history, shorter again, the app's back to what was dropped is there at once", async () => {
    await afterAnother();
    for (let n = 1; n <= 56; n++) {
      await does(`push /item/${n}`);
      await sleep(60);
    }
    await settles(stackOf(56), "/item/56", 1000);
    await page.run("history.go(-40)");
    await settles(stackOf(16), "/item/16", 500);
    await push("/item/99");
    await does("popAll");
    await waitFor("the address of the start", async () => (await route()) === "/", 1200);
    await stillTheApp();
    await settles("/", "/", 1500);
  });

  await check("the app's back and the browser's at once, one page above the foot, are one step", async () => {
    await afterAnother();
    await push("/item/1");
    await sleep(500);
    await page.run("window.screensDo('popAll'); history.back()");
    await stillTheApp();
    await settles("/", "/", 1500);
  });

  // The screen over ScreenAddress, its channels passed (watched after 3 seconds).
  const screen = { mode: "screen" };
  const leaves = { mode: "screen", leaves: true };

  await check("two channels and a Back that goes home: the first press reaches it, the next is the browser's", async () => {
    await open("", leaves);
    await does("go /channel/1");
    await settles("/channel/1", "/channel/1");
    await sleep(3200);
    await does("go /channel/2");
    await settles("/channel/2", "/channel/2");
    const full = await length();
    expect(await key("BrowserBack"), "the key was not taken over a channel");
    await settles("/", "/", 1000);
    expect((await length()) === full, `history.length ${await length()}, was ${full}: an entry was added`);
    expect(!(await key("BrowserBack")), "the key was taken at home");
    await settles("/", "/", 1000);
    // Home's entry was gone back to: what was there is still ahead.
    await walk(1, "/channel/1", "/channel/1");
  });

  await check("the browser's back from a watched channel goes to the one before, past its BackHandler", async () => {
    await open("", leaves);
    await does("go /channel/1");
    await settles("/channel/1", "/channel/1");
    await sleep(3200);
    await does("go /channel/2");
    await settles("/channel/2", "/channel/2");
    const full = await length();
    await walk(-1, "/channel/1", "/channel/1");
    await walk(-1, "/", "/");
    expect((await length()) === full, `history.length ${await length()}, was ${full}`);
  });

  await check("the Back of a watched channel with a BackHandler is one step, to what is under it", async () => {
    await open("", leaves);
    await does("go /channel/1");
    await settles("/channel/1", "/channel/1");
    await sleep(3200);
    const full = await length();
    expect(await key("BrowserBack"), "the key was not taken over a channel");
    await settles("/", "/", 1000);
    expect((await length()) === full, `history.length ${await length()}, was ${full}`);
    expect(!(await key("BrowserBack")), "the key was taken at home");
    await walk(1, "/channel/1", "/channel/1");
  });

  // A dialog the address says nothing of: one press closes it and the address stays, the next goes back.
  const over = async () => (await probe()).over.join(" ");
  for (const [kind, what] of [["plain", "a plain dialog"], ["shell", "a ShellDialog"]]) {
    await check(`the browser's back over ${what} closes it, and the address stays`, async () => {
      await open("", screen);
      await does("go /channel/1");
      await settles("/channel/1", "/channel/1");
      await does(`ask ${kind}`);
      await waitFor("the dialog", async () => (await over()) === kind);
      await sleep(500);
      const full = await length();
      await backRefused();
      await waitFor("the dialog to close", async () => (await over()) === "");
      await settles("/channel/1", "/channel/1", 1000);
      expect((await length()) === full, `history.length ${await length()}, was ${full}`);
      await walk(-1, "/", "/");
    });
  }

  await check("the browser's back over a held dialog asks it, and it stays", async () => {
    await open("", screen);
    await does("go /channel/1");
    await settles("/channel/1", "/channel/1");
    await does("ask held");
    await waitFor("the dialog", async () => (await over()) === "held");
    await sleep(500);
    await backRefused();
    await settles("/channel/1", "/channel/1", 1000);
    expect((await over()) === "held", `over the screen: ${await over()}`);
  });

  await check("the browser's back calls the BackHandler of a step in the app's own navigator, and the address stays", async () => {
    await open("", { mode: "screen", nested: true });
    await does("go /films");
    await settles("/films", "/films");
    await does("step");
    await waitFor("the step", async () => (await probe()).step);
    await sleep(500);
    const full = await length();
    await backRefused();
    await waitFor("the step to end", async () => !(await probe()).step);
    await settles("/films", "/films", 1000);
    expect((await length()) === full, `history.length ${await length()}, was ${full}`);
    await walk(-1, "/", "/");
  });

  const loaded = (at) => waitFor(`the content of ${at}`, async () => (await probe()).loaded === at);
  const twoItems = async () => {
    for (const at of ["/item/1", "/item/2"]) {
      await does(`go ${at}`);
      await settles(at, at);
      await loaded(at);
      await sleep(500);
    }
  };

  await check("a step that says it has an entry, on content that comes late: the browser's back goes to the one before", async () => {
    await open("", { mode: "screen", late: "said" });
    await twoItems();
    await walk(-1, "/item/1", "/item/1");
    await loaded("/item/1");
    await sleep(300);
    await walk(-1, "/", "/");
  });

  await check("content that loads after a reload while nothing is shown: the browser's back goes to the one before", async () => {
    await open("", { mode: "screen", late: "unshown" });
    await twoItems();
    await reload();
    await settles("/item/2", "/item/2");
    await loaded("/item/2");
    await sleep(500);
    await walk(-1, "/item/1", "/item/1");
    await loaded("/item/1");
    await sleep(300);
    await walk(-1, "/", "/");
  });

  await check("the browser's back closes a detail whose address is a query, and the address goes back", async () => {
    await open("", screen);
    await does("go /mail");
    await settles("/mail", "/mail");
    const full = await length();
    await does("go /mail?item=3");
    await settles("/mail?item=3", "/mail?item=3");
    expect((await length()) === full, `history.length ${await length()}, was ${full}`);
    await backRefused();
    await settles("/mail", "/mail", 1000);
    expect((await length()) === full, `history.length ${await length()}, was ${full}`);
    await walk(-1, "/", "/");
  });

  await check("the browser's back closes a dialog the app told the address of, and the address goes back", async () => {
    await open("", screen);
    await does("go /list");
    await settles("/list", "/list");
    const full = await length();
    await does("askAt shell /list?dialog=new");
    await waitFor("the dialog", async () => (await over()) === "shell");
    await settles("/list?dialog=new", "/list?dialog=new");
    expect((await length()) === full, `history.length ${await length()}, was ${full}`);
    await backRefused();
    await waitFor("the dialog to close", async () => (await over()) === "");
    await settles("/list", "/list", 1000);
    expect((await length()) === full, `history.length ${await length()}, was ${full}`);
    await walk(-1, "/", "/");
  });

  await check("an entry under that is another's, or says nothing of the app's, is not gone back to", async () => {
    await open("#/a", screen);
    await page.navigate(`${base}another.html`);
    await page.navigate(`${base}#/a`);
    await ready();
    await settles("/a", "/a");
    // As a version of the app that wrote nothing would have left them.
    await page.run("history.replaceState(null, ''); history.pushState(null, '', '#/b')");
    await reload();
    await settles("/b", "/b");
    await walk(-1, "/a", "/a");
    await does("go /b");
    await sleep(1500);
    expect(await page.run("typeof window.probeScreens === 'function'"), `the app went back out of itself, to ${await page.run("location.href")}`);
    await settles("/b", "/b");
    await walk(-1, "/a", "/a");
  });

  await check("channels passed quickly are one entry, and one watched is a step of its own", async () => {
    await open("", screen);
    const start = await length();
    await does("go /channel/1");
    await settles("/channel/1", "/channel/1");
    await sleep(3200);
    for (const n of [2, 3, 4]) {
      await does(`go /channel/${n}`);
      await sleep(100);
    }
    await settles("/channel/4", "/channel/4");
    expect((await length()) === start + 2, `history.length ${await length()}, was ${start}`);
    await walk(-1, "/channel/1", "/channel/1");
    await walk(-1, "/", "/");
    await walk(1, "/channel/1", "/channel/1");
    await walk(1, "/channel/4", "/channel/4");
  });

  await check("ten channels passed quickly leave one entry", async () => {
    await open("", screen);
    const start = await length();
    for (let n = 1; n <= 10; n++) {
      await does(`go /channel/${n}`);
      await sleep(50);
    }
    await settles("/channel/10", "/channel/10");
    expect((await length()) === start + 1, `history.length ${await length()}, was ${start}`);
    await walk(-1, "/", "/");
  });

  await check("a channel passed on the way back to the one before is gone back from; a watched one is left", async () => {
    await open("", screen);
    await does("go /channel/1");
    await settles("/channel/1", "/channel/1");
    await sleep(3200);
    await does("go /channel/2");
    await settles("/channel/2", "/channel/2");
    const full = await length();
    await does("go /channel/1");
    await settles("/channel/1", "/channel/1");
    expect((await length()) === full, `history.length ${await length()}, was ${full}`);
    await walk(1, "/channel/2", "/channel/2");
    await walk(-1, "/channel/1", "/channel/1");
    await does("go /channel/2");
    await settles("/channel/2", "/channel/2");
    await sleep(3200);
    await does("go /channel/1");
    await settles("/channel/1", "/channel/1");
    const after = await length();
    await walk(-1, "/channel/2", "/channel/2");
    expect((await length()) === after, `history.length ${await length()}, was ${after}`);
  });

  await check("a dialog with an address over the screen: closed by its button and by the browser", async () => {
    await open("", screen);
    await does("go /channel/1");
    await settles("/channel/1", "/channel/1");
    await does("go /settings");
    await settles("/settings", "/settings");
    expect((await probe()).dialog, "no dialog");
    const full = await length();
    await clickWayOut();
    await settles("/channel/1", "/channel/1");
    expect(!(await probe()).dialog, "the dialog stayed");
    expect((await length()) === full, `history.length ${await length()}, was ${full}`);
    await walk(1, "/settings", "/settings");
    expect((await probe()).dialog, "forward opened no dialog");
    await walk(-1, "/channel/1", "/channel/1");
    await sleep(300);
    expect(!(await probe()).dialog, "the browser's back left the dialog");
  });

  await check("a tab closed and restored by the browser", async () => {
    await open("", {});
    await push("/item/1");
    await push("/item/2");
    await sleep(1000);
    if (driver === "bidi") {
      // Another tab, so that closing this one leaves the window.
      const closing = page;
      const other = await chrome.newPage();
      await sleep(500);
      await chrome.closePage(closing.id);
      await sleep(1000);
      await other.inBrowserWindow("(SessionStore.undoCloseTab(window, 0), true)");
      const id = await waitFor("the restored tab", async () => (await chrome.listPages()).find((each) => each.url.includes("#/item/2"))?.id);
      page = await chrome.attach(id);
    } else {
      // The browser is closed and started again on its profile, told to restore what was open.
      const profile = path.join(work, "profile");
      await chrome.kill();
      page = undefined;
      // Its other processes hold the profile for a moment, and a browser started meanwhile hands itself to them and ends.
      for (let tried = 0; ; tried++) {
        await sleep(3000);
        rmSync(path.join(profile, "DevToolsActivePort"), { force: true });
        try {
          chrome = await launch({ path: browser, profile, flags: ["--restore-last-session"] });
          break;
        } catch (error) {
          if (tried > 0) throw error;
        }
      }
      const found = await waitFor("the restored tab", async () => (await chrome.listPages()).find((each) => each.url.includes("#/item/2")), 8000).catch(() => undefined);
      if (!found) {
        page = await chrome.newPage();
        throw new NotMeasurable("headless, this browser restores no tab of the session before");
      }
      page = await chrome.attach(found.id);
    }
    await page.front();
    await ready();
    await settles("/ /item/2", "/item/2");
    await clickWayOut();
    await settles("/", "/", 1500);
    await walk(1, "/ /item/1", "/item/1");
  });

  await check("a duplicated tab keeps its history", async () => {
    if (driver !== "bidi") throw new NotMeasurable("this driver has no command that duplicates a tab");
    await open("", {});
    await push("/item/1");
    await push("/item/2");
    await sleep(1000);
    await page.front();
    const known = (await chrome.listPages()).map((each) => each.id);
    await page.inBrowserWindow("(gBrowser.duplicateTab(gBrowser.selectedTab), true)");
    const id = await waitFor("the duplicate", async () => (await chrome.listPages()).find((each) => !known.includes(each.id) && each.url.includes("#/item/2"))?.id);
    const original = page;
    page = await chrome.attach(id);
    await chrome.closePage(original.id);
    await page.front();
    await ready();
    await settles("/ /item/2", "/item/2");
    const full = await length();
    await clickWayOut();
    await settles("/", "/", 1500);
    expect((await length()) === full, `history.length ${await length()}, was ${full}`);
    await walk(1, "/ /item/1", "/item/1");
  });

  const count = (status) => outcomes.filter((each) => each.status === status).length;
  console.log(`\n${count("pass")} passed, ${count("fail")} failed${count("not") ? `, ${count("not")} not measurable here` : ""}`);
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
