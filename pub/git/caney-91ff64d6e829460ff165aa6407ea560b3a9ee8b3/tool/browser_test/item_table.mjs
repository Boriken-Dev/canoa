// A table, a row of choices and a command to copy in a browser: the middle button on a row opens a tab from that very click, the keyboard goes
// through the rows and its row is in view, and with semantics on, as a screen reader has it, the page's focus is on that row. The page is
// `app/` (build it first) opened with `?table`.
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node item_table.mjs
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

const work = mkdtempSync(path.join(tmpdir(), "caney-item-table-"));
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
  await opener.navigate(`${origin}/index.html?table`);
  await waitFor("the page", () => opener.run("typeof window.probeTable === 'function' && Boolean(document.querySelector('flutter-view'))").catch(() => false), 60_000).catch((error) => {
    throw new Error(`${error.message}; the page's console: ${opener.logs.slice(-8).join(" // ")}`);
  });
  await sleep(1500);
  const agent = await opener.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}\n`);

  const state = async () => JSON.parse(await opener.run("window.probeTable()"));
  const texts = async (text) => (await state()).texts[text];
  async function clickAt(rect, button) {
    await opener.front();
    const [x, y] = [rect.x + rect.w / 2, rect.y + rect.h / 2];
    await opener.pointer("move", x, y, button);
    await opener.pointer("down", x, y, button);
    await opener.pointer("up", x, y, button);
  }
  // Whether the row [number] is drawn whole inside the list.
  const inView = async (number) => {
    const { texts: all, list } = await state();
    const at = all[`name ${number}`];
    return Boolean(at) && at.y >= list.y && at.y + at.h <= list.y + list.h;
  };
  const pageIds = async () => (await chrome.listPages()).map((each) => each.id);

  await check("a press on a segment chooses it", async () => {
    await clickAt(await texts("Open"));
    await waitFor("the choice", async () => (await state()).show === "open", 5_000);
  });

  await check("the button of a command copies it in the click, and says so", async () => {
    await clickAt((await state()).copy);
    await waitFor("the check mark", async () => (await state()).copied, 5_000);
    await waitFor("the button as it was", async () => !(await state()).copied, 5_000);
  });

  await check("a header asks for the sort, and the rows are drawn in the new order", async () => {
    await clickAt(await texts("Name"));
    await waitFor("the other order", async () => (await inView(59)) && !(await inView(0)), 5_000);
    await clickAt(await texts("Name"));
    await waitFor("the first order", async () => inView(0), 5_000);
    expect(JSON.stringify((await state()).asked) === '["name","name"]', JSON.stringify((await state()).asked));
  });

  await check("the middle button on a row opens a tab, and the row is not opened here", async () => {
    const before = await pageIds();
    await clickAt(await texts("name 2"), "middle");
    const id = await waitFor("the tab", async () => (await pageIds()).find((each) => !before.includes(each)), 8_000);
    expect((await state()).opened.length === 0, "the row was opened in the page as well");
    await chrome.closePage(id);
  });

  await check("a press opens a row, the arrow keys go on from it and their row is in view, Enter opens and Space selects", async () => {
    await clickAt(await texts("name 1"));
    await waitFor("the row to be opened", async () => (await state()).opened.at(-1) === "1", 5_000);
    for (let i = 2; i <= 30; i++) await opener.press("ArrowDown");
    await waitFor("row 30 in view", () => inView(30), 5_000);
    await opener.press("Enter");
    await waitFor("row 30 to be opened", async () => (await state()).opened.at(-1) === "30", 5_000);
    await opener.press(" ");
    await waitFor("row 30 to be selected", async () => JSON.stringify((await state()).selected) === '["30"]', 5_000);
    expect(await opener.run("window.scrollY") === 0, "the browser scrolled the page");
  });

  await check("with a screen reader's semantics on, the page's focus is on the row the keyboard is at, by its name", async () => {
    await opener.navigate(`${origin}/index.html?table`);
    await waitFor("the page again", () => opener.run("typeof window.probeTable === 'function' && Boolean(document.querySelector('flt-semantics-placeholder'))").catch(() => false), 60_000);
    await sleep(1000);
    await opener.front();
    // A click on the engine's placeholder is how a screen reader turns semantics on in a browser.
    await opener.run("document.querySelector('flt-semantics-placeholder').click()");
    await waitFor("the semantics tree", () => opener.run("document.querySelectorAll('flt-semantics').length > 3"));
    const focused = () => opener.run(`(() => {
      const element = document.activeElement;
      return { tag: element?.tagName.toLowerCase() ?? null, role: element?.getAttribute('role') ?? null, label: (element?.getAttribute('aria-label') || element?.textContent || '').trim().slice(0, 60) };
    })()`);
    const at = (name) => waitFor(`${name} to have the page's focus`, async () => (await focused()).label.startsWith(name), 5_000).catch(async (error) => {
      throw new Error(`${error.message}: ${JSON.stringify(await focused())}`);
    });
    let steps = 0;
    while (!(await focused()).label.startsWith("Row 0") && steps++ < 12) {
      await opener.press("Tab");
      await sleep(150);
    }
    await at("Row 0");
    await opener.press("ArrowDown");
    await at("Row 1");
    await opener.press("ArrowUp");
    await at("Row 0");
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
