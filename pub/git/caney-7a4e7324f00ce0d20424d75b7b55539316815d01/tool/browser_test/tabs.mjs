// A tab strip and a link in a browser: the right button opens the app's menu and not the browser's own beside it, an entry of the menu opens a
// window from that very click, a drag moves a tab, the middle button closes one, and a link's address opens in a new tab at its route.
// The page is `app/` (build it first) opened with `?tabs`.
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node tabs.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`) instead of Chrome or Edge over the DevTools protocol (`cdp.mjs`).
// Clicks and keys are the browser's own input.
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";

const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_DRIVER: driver = "cdp" } = process.env;
const { launch } = await import(driver === "bidi" ? "./bidi.mjs" : "./cdp.mjs");
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };
const server = http.createServer((request, response) => {
  const name = decodeURIComponent(new URL(request.url, "http://x").pathname).replace(/^\/+/, "") || "index.html";
  const file = path.join(path.resolve(pageDir), name);
  const body = file.startsWith(path.resolve(pageDir)) && existsSync(file) ? readFileSync(file) : null;
  if (!body) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, { "content-type": TYPES[path.extname(name)] ?? "application/octet-stream", "cache-control": "no-store" });
  response.end(body);
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

const work = mkdtempSync(path.join(tmpdir(), "caney-tabs-"));
let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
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
  for (;;) {
    const value = await test();
    if (value) return value;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(100);
  }
}

try {
  chrome = await launch({ path: browser, profile: path.join(work, "profile") });
  const opener = await chrome.newPage();
  await opener.front();
  await opener.navigate(`${origin}/index.html?tabs`);
  await waitFor("the page", () => opener.run("typeof window.probeTabs === 'function' && Boolean(document.querySelector('flutter-view'))").catch(() => false), 60_000).catch((error) => {
    throw new Error(`${error.message}; the page's console: ${opener.logs.slice(-8).join(" // ")}`);
  });
  await sleep(1500);
  const agent = await opener.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}\n`);

  const state = async () => JSON.parse(await opener.run("window.probeTabs()"));
  const place = (text) => waitFor(`"${text}"`, async () => (await state()).texts[text], 5_000);
  const centre = (rect) => [rect.x + rect.w / 2, rect.y + rect.h / 2];
  async function click(text, button) {
    const [x, y] = centre(await place(text));
    await opener.front();
    await opener.pointer("move", x, y, button);
    await opener.pointer("down", x, y, button);
    await sleep(120); // A person's button is down for some frames: the menu is drawn before the release on one system and after on another.
    await opener.pointer("up", x, y, button);
    await sleep(200);
  }
  const pageIds = async () => (await chrome.listPages()).map((each) => each.id);
  const opened = async (before) => waitFor("the new page", async () => (await pageIds()).find((each) => !before.includes(each)), 8_000);
  const order = async () => {
    const { texts } = await state();
    return ["one", "two", "three", "four"].filter((id) => texts[`Tab ${id}`]).sort((a, b) => texts[`Tab ${a}`].x - texts[`Tab ${b}`].x).join(" ");
  };
  // Each contextmenu event of the document, and whether the page kept the browser's own menu away.
  await opener.run(`(() => {
    window.menus = [];
    window.addEventListener("contextmenu", (event) => window.menus.push(event.defaultPrevented));
  })()`);
  const menus = () => opener.run("window.menus.splice(0)");

  await check("the right button on a tab, on a link and on a row with a menu opens the app's menu and not the browser's", async () => {
    for (const [text, entry] of [["Tab two", "To a window"], ["Run 3", "Copy the address"], ["Host 7", "Stop"]]) {
      await click(text, "right");
      await place(entry);
      const seen = await menus();
      expect(seen.length === 1 && seen[0], `on ${text} the page saw ${JSON.stringify(seen)}`);
      await opener.press("Escape");
      await waitFor("the menu to go", async () => !(await state()).texts[entry], 5_000);
    }
  });

  await check("the browser's own menu is left alone elsewhere, and on text that can be selected in a row's area", async () => {
    for (const text of ["nothing here", "a note to select"]) {
      await click(text, "right");
      const seen = await menus();
      expect(seen.length === 1 && !seen[0], `on ${text} the page saw ${JSON.stringify(seen)}`);
      expect(!(await state()).texts.Stop, `the app's menu opened on ${text}`);
      await opener.press("Escape");
    }
  });

  await check("Shift+F10 and the menu key open the menu of the row that has the focus, and not the browser's", async () => {
    await click("Host 7");
    expect((await state()).did.at(-1) === "host", JSON.stringify((await state()).did));
    await menus();
    for (const [key, held] of [["F10", { shift: true }], ...(driver === "bidi" ? [] : [["ContextMenu", {}]])]) {
      for (let steps = 0; !(await state()).texts.Stop && steps < 16; steps++) {
        await opener.press("Tab");
        await opener.press(key, held);
        await sleep(250);
        if ((await state()).texts.Rename || (await state()).texts["To a window"] || (await state()).texts["Copy the address"]) await opener.press("Escape");
        await sleep(100);
      }
      await place("Stop");
      const seen = await menus();
      expect(seen.every((each) => each), `with ${key} the page saw ${JSON.stringify(seen)}`);
      const { texts } = await state();
      expect(texts.Stop.y > texts["Host 7"].y, "the menu is not under the row");
      await opener.press("Escape");
      await waitFor("the menu to go", async () => !(await state()).texts.Stop, 5_000);
    }
  });

  await check("an entry of a tab's menu opens a window from the click", async () => {
    const before = await pageIds();
    await click("Tab two", "right");
    await click("To a window");
    const id = await opened(before);
    expect((await state()).did.at(-1) === "window two", JSON.stringify((await state()).did));
    await chrome.closePage(id);
  });

  await check("a drag moves a tab, and the middle button closes one", async () => {
    const [x, y] = centre(await place("Tab one"));
    const [to] = centre(await place("Tab three"));
    await opener.pointer("move", x, y);
    await opener.pointer("down", x, y);
    for (let i = 1; i <= 10; i++) {
      await opener.pointer("move", x + ((to + 20 - x) * i) / 10, y);
      await sleep(30);
    }
    await opener.pointer("up", to + 20, y);
    await waitFor("the new order", async () => (await order()) === "two three one four", 5_000).catch(async (error) => {
      throw new Error(`${error.message}: ${await order()}`);
    });
    await click("Tab three", "middle");
    await waitFor("the tab to be gone", async () => (await order()) === "two one four", 5_000);
  });

  await check("a link opens here by a press, and in a new tab at its route by the middle button and by its menu", async () => {
    await click("Run 3");
    expect((await state()).did.at(-1) === "open", JSON.stringify((await state()).did));
    const { link } = await state();
    expect(link === `${origin}/index.html?tabs#/run/3`, link);
    for (const run of [() => click("Run 3", "middle"), async () => { await click("Run 3", "right"); await click("Open in a new tab"); }]) {
      const before = await pageIds();
      await run();
      const id = await opened(before);
      await chrome.closePage(id);
      await opener.front();
    }
    expect((await state()).did.at(-1) === "open" && (await state()).did.filter((each) => each === "open").length === 1, "it opened here as well");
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
