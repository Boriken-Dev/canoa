// A tree in a browser: the arrow opens and a press chooses, the keys go through the rows, what is asked for comes, fails and is asked for
// again, 50,000 rows open, a row is dragged out, and what the browser computes for a screen reader of the rows' roles and names. The page is
// `app/` (build it first) opened with `?tree`.
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node item_tree.mjs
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

const work = mkdtempSync(path.join(tmpdir(), "caney-item-tree-"));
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
  await opener.navigate(`${origin}/index.html?tree`);
  await waitFor("the page", () => opener.run("typeof window.probeTree === 'function' && Boolean(document.querySelector('flutter-view'))").catch(() => false), 60_000).catch((error) => {
    throw new Error(`${error.message}; the page's console: ${opener.logs.slice(-8).join(" // ")}`);
  });
  await sleep(1500);
  const agent = await opener.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}\n`);

  const state = async () => JSON.parse(await opener.run("window.probeTree()"));
  const texts = async (text) => (await state()).texts[text];
  async function clickAt(rect, button) {
    await opener.front();
    const [x, y] = [rect.x + rect.w / 2, rect.y + rect.h / 2];
    await opener.pointer("move", x, y, button);
    await opener.pointer("down", x, y, button);
    await opener.pointer("up", x, y, button);
  }
  const drawn = (text) => waitFor(`"${text}"`, () => texts(text), 5_000);
  const gone = (text) => waitFor(`"${text}" to go`, async () => !(await texts(text)), 5_000);
  const chosen = (text) => waitFor(`"${text}" to be chosen`, async () => (await state()).chosen.at(-1) === text, 5_000);

  await check("the arrow opens a folder, which says that it is on its way and then shows what came; nothing is chosen", async () => {
    await clickAt((await state()).arrows[0]);
    await drawn("Loading…");
    await drawn("main.dart");
    await gone("Loading…");
    const now = await state();
    expect(now.chosen.length === 0, JSON.stringify(now.chosen));
    expect(JSON.stringify(now.asked) === '["src/"]', JSON.stringify(now.asked));
  });

  await check("a press chooses and opens nothing; Left goes out and closes, Right opens and goes in", async () => {
    await clickAt(await texts("lib/"));
    await chosen("lib/");
    expect((await state()).asked.length === 1, "the press opened it");
    await clickAt(await texts("app.dart"));
    await chosen("app.dart");
    await opener.press("ArrowLeft");
    await opener.press("Enter");
    await chosen("src/");
    await opener.press("ArrowLeft");
    await gone("main.dart");
    await opener.press("ArrowRight");
    await drawn("main.dart");
    expect((await state()).asked.length === 1, "it was asked for again");
    await opener.press("ArrowRight");
    await opener.press("Enter");
    await chosen("main.dart");
  });

  await check("a second press on a row opens it, and on an arrow opens nothing", async () => {
    const at = await texts("readme");
    await clickAt(at);
    await clickAt(at);
    await waitFor("the row to be opened", async () => (await state()).opened.length === 1, 5_000);
    expect((await state()).chosen.filter((each) => each === "readme").length === 1, "it was chosen twice");
    const { arrows } = await state();
    await clickAt(arrows.at(-1));
    await clickAt(arrows.at(-1));
    await sleep(500);
    expect((await state()).opened.length === 1, "a press on the arrow opened something");
    await clickAt(await texts("main.dart"));
    await chosen("main.dart");
  });

  await check("typing goes to the row that begins so; an empty folder and one that fails say so, and Enter asks again", async () => {
    for (const letter of "lib") await opener.press(letter);
    await opener.press("ArrowRight");
    await drawn("Nothing here");
    await opener.press("ArrowDown");
    await opener.press("ArrowDown");
    await opener.press("ArrowRight");
    const failed = "This could not be read: Bad state: no such folder";
    await drawn(failed);
    await opener.press("ArrowDown");
    await opener.press("Enter");
    await drawn("Loading…");
    await drawn(failed);
    const { asked } = await state();
    expect(asked.filter((each) => each === "broken/").length === 2, JSON.stringify(asked));
    await opener.press("ArrowLeft");
    await opener.press("ArrowLeft");
    await gone(failed);
  });

  await check("50,000 rows open and close, and the end is reached, with those in view built", async () => {
    await opener.press("ArrowDown");
    const before = (await state()).built;
    await opener.press("ArrowRight");
    await drawn("n0");
    const opened = (await state()).built - before;
    await opener.press("End");
    await drawn("readme");
    await drawn("n49999");
    const all = (await state()).built - before;
    console.log(`     ${opened} rows built to open, ${all} with the way to the end`);
    expect(opened < 200 && all < 600, `${opened} and ${all} rows were built`);
    await opener.press("ArrowUp");
    await opener.press("ArrowLeft");
    await opener.press("ArrowLeft");
    await gone("n0");
    await drawn("src/");
  });

  await check("a row is dragged out with the mouse", async () => {
    // The rows come to rest after what was closed.
    await sleep(500);
    const from = await texts("readme");
    const [x, y] = [from.x + 10, from.y + from.h / 2];
    await opener.pointer("move", x, y);
    await opener.pointer("down", x, y);
    for (const at of [40, 200, 500]) await opener.pointer("move", x + at, y);
    await opener.pointer("up", x + 500, y);
    await drawn("dropped readme");
  });

  await check("typing in a field filters the tree, which says that not all was searched, and gives back what was open", async () => {
    await clickAt((await state()).field);
    for (const letter of "main") await opener.press(letter);
    await gone("readme");
    await drawn("main.dart");
    await drawn("Only what was opened before is searched");
    for (const _ of "main") await opener.press("Backspace");
    await drawn("readme");
    await drawn("app.dart");
  });

  for (const rows of [200, 50_000]) {
    await check(`with ${rows} rows open a key, an opened folder and each letter of the filter answer; how long their frames take is printed`, async () => {
      await opener.navigate(`${origin}/index.html?tree&open=${rows}`);
      await waitFor("the page with its rows", () => texts("x1").catch(() => false), 60_000);
      await sleep(1500);
      // Three rounds, for what the browser has compiled by then; the frames' times come in lots, about one a second.
      const times = {};
      const longest = async (what, run) => {
        await sleep(1200);
        const before = (await state()).frames.length;
        await run();
        await sleep(1200);
        (times[what] ??= []).push(Math.max(...(await state()).frames.slice(before)).toFixed(1));
      };
      for (let round = 0; round < 3; round++) {
        await clickAt(await texts("few"));
        await longest("an arrow key", () => opener.press("ArrowDown"));
        await opener.press("ArrowUp");
        await longest("closing a folder of two", async () => {
          await opener.press("ArrowLeft");
          await gone("x1");
        });
        await longest("opening it", async () => {
          await opener.press("ArrowRight");
          await drawn("x1");
        });
        await clickAt((await state()).field);
        for (const text of ["1", "19", "199"]) {
          await longest(`the filter "${text}"`, async () => {
            await opener.press(text.at(-1));
            await drawn(`n${text}`);
          });
        }
        for (const _ of "19") await opener.press("Backspace");
        await drawn("n1");
        await longest("the filter emptied", async () => {
          await opener.press("Backspace");
          await drawn("x1");
        });
      }
      for (const [what, all] of Object.entries(times)) console.log(`     ${rows} rows, ${what}: the longest frame ${all.join(", ")} ms`);
    });
  }

  await check("children without an end stop far down in a release build, and the page goes on", async () => {
    await opener.navigate(`${origin}/index.html?tree&endless`);
    await waitFor("the page with children without an end", () => texts("e").catch(() => false), 60_000);
    await clickAt({ x: 100, y: 120, w: 10, h: 10 });
    await chosen("e");
    await clickAt({ x: 100, y: 220, w: 10, h: 10 });
    // All its rows have one id: a second press may be the second on that row, which opens it.
    await waitFor("another press to be heard", async () => { const now = await state(); return now.chosen.length + now.opened.length === 2; }, 5_000);
  });

  await check("the browser tells a screen reader a list, its items, and each row's button by name, level, place and state", async () => {
    await opener.navigate(`${origin}/index.html?tree`);
    await waitFor("the page again", () => opener.run("typeof window.probeTree === 'function' && Boolean(document.querySelector('flt-semantics-placeholder'))").catch(() => false), 60_000);
    await sleep(1000);
    await opener.front();
    // A click on the engine's placeholder is how a screen reader turns semantics on in a browser.
    await opener.run("document.querySelector('flt-semantics-placeholder').click()");
    await waitFor("the list", async () => (await opener.countNamed("list", "Files")) === 1);
    const told = (role, name) => waitFor(`the ${role} "${name}"`, async () => (await opener.countNamed(role, name)) === 1, 5_000);
    await told("button", "src/, level 1, 1 of 5, closed");
    await told("button", "readme, level 1, 5 of 5");
    await told("button", "Open src/");
    expect(await opener.run("document.querySelectorAll('[role=list] [role=listitem]').length") === 5, "not five items in the list");
    expect(await opener.run("document.querySelectorAll('[role=listitem] [aria-expanded=false]').length") === 4, "the arrows do not say that they are closed");
    await clickAt((await state()).arrows[0]);
    await told("button", "src/, level 1, 1 of 5, open");
    await told("button", "parts/, level 2, 3 of 3, closed");
    const nameless = await opener.run("[...document.querySelectorAll('[role=listitem] [role=button], [role=listitem] [tabindex]')].filter((each) => !(each.getAttribute('aria-label') || each.textContent).trim()).length");
    expect(nameless === 0, `${nameless} stops have no name`);
    const focused = () => opener.run("document.activeElement?.getAttribute('aria-label') || document.activeElement?.textContent || ''");
    const at = (name) => waitFor(`${name} to have the page's focus`, async () => (await focused()).startsWith(name), 5_000).catch(async (error) => {
      throw new Error(`${error.message}: ${await focused()}`);
    });
    await at("src/");
    await opener.press("ArrowDown");
    await at("main.dart, level 2, 1 of 3");
    await opener.press("Enter");
    await waitFor("the row to be the current one", () => opener.run("document.querySelector('[aria-current=true]') !== null"), 5_000);
    // As a screen reader presses: a click without a pointer.
    await opener.run("[...document.querySelectorAll('[role=button]')].find((each) => (each.getAttribute('aria-label') || each.textContent).startsWith('Close src/')).click()");
    await told("button", "src/, level 1, 1 of 5, closed");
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
