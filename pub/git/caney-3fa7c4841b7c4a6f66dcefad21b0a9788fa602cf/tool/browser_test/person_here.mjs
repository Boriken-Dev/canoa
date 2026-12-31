// How long nobody touched the page, and what `WhenAway` makes of it (`package:caney/person_here.dart`), in the page and in a window of the app.
// The page is `app/` with `?person` (build it first).
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node person_here.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`) instead of Chrome or Edge over the DevTools protocol (`cdp.mjs`).
// Motions, clicks and keys are the browser's own input.
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";

const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_DRIVER: driver = "cdp" } = process.env;
const { launch } = await import(driver === "bidi" ? "./bidi.mjs" : "./cdp.mjs");
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };
const root = path.resolve(pageDir);
const server = http.createServer((request, response) => {
  const name = decodeURIComponent(new URL(request.url, "http://x").pathname).replace(/^\/+/, "") || "index.html";
  const file = path.join(root, name);
  if (!file.startsWith(root) || !existsSync(file) || !statSync(file).isFile()) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, { "content-type": TYPES[path.extname(name)] ?? "application/octet-stream", "cache-control": "no-store" });
  response.end(readFileSync(file));
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

const work = mkdtempSync(path.join(tmpdir(), "caney-person-"));
let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  process.exit(1);
}, 180_000);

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
  await page.navigate(`${origin}/?person`);
  await waitFor("the page", async () => (await page.run("typeof window.probePerson")) === "function", 60_000);
  const probe = async () => JSON.parse(await page.run("window.probePerson()"));
  await waitFor("the first answer", async () => (await probe()).said.length >= 0, 60_000);
  const agent = await page.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}\n`);

  let at = 300;
  const move = (target) => target.pointer("move", ++at, 350);
  /** The person has just moved the pointer, and is there. */
  async function here(target = page) {
    await move(target);
    await waitFor("the person to be there", async () => {
      const { said, untouched } = await probe();
      return untouched < 900 && (said.length === 0 || said.at(-1) === "back");
    }, 5_000);
  }
  const saidSince = async (count) => (await probe()).said.slice(count).join(" ");
  const count = async () => (await probe()).said.length;
  /** Nothing is said before the page itself counts 5 seconds, however slow this computer and the driver are; then it is, once. */
  async function leaves(since) {
    for (let seen = await probe(); seen.untouched < 5_000; seen = await probe()) {
      expect(seen.said.length === since, `after ${seen.untouched} ms it said ${seen.said.slice(since)}`);
      await sleep(100);
    }
    await sleep(6_000);
    expect((await saidSince(since)) === "untouched", `it said ${await saidSince(since)}`);
  }

  await check("the page tells its own idle time alone, and says so", async () => {
    const { reach, events } = await probe();
    expect(reach.join() === "app,false,false", `it says ${reach}`);
    expect(events.length === 0, `it told ${events}`);
  });

  const before = new Set(await chrome.pageIds());
  await here();
  // The button is where a screen reader finds it.
  const rect = JSON.parse(await waitFor("the button", () => page.run(`(() => {
    const found = [];
    const visit = (root) => {
      for (const each of root.querySelectorAll("*")) {
        if (each.shadowRoot) visit(each.shadowRoot);
        if (each.tagName.toLowerCase().startsWith("flt-semantics") && each.getAttribute("role") === "button" && ((each.getAttribute("aria-label") ?? "") + each.textContent).includes("Open window")) {
          const { x, y, width, height } = each.getBoundingClientRect();
          found.push({ x: x + width / 2, y: y + height / 2 });
        }
      }
    };
    visit(document);
    return found.length ? JSON.stringify(found[0]) : null;
  })()`)));
  for (const type of ["move", "down", "up"]) await page.pointer(type, Math.round(rect.x), Math.round(rect.y));
  const id = await waitFor("the window", async () => (await chrome.pageIds()).find((each) => !before.has(each)));
  const popup = await chrome.attach(id);
  await waitFor("the window's view", () => popup.run("document.querySelector('flutter-view') !== null"));

  for (const [where, target] of [["the page", page], ["a window", popup]]) {
    await target.front();
    await check(`${where}: the time without a touch grows, and a motion, a press and a key end it`, async () => {
      const acts = {
        "a motion": () => move(target),
        "a press": async () => {
          await target.pointer("down", at, 350);
          await target.pointer("up", at, 350);
        },
        "a key": () => target.press("a"),
      };
      for (const [name, act] of Object.entries(acts)) {
        await here(target);
        const first = (await probe()).untouched;
        await sleep(1_000);
        const then = (await probe()).untouched;
        expect(then >= first + 900 && then < 10_000, `it went from ${first} to ${then} ms`);
        await act();
        const after = (await probe()).untouched;
        expect(after < 900, `after ${name} it is ${after} ms`);
      }
    });
    await check(`${where}: a pointer that rests and an event a script makes are no touch`, async () => {
      await here(target);
      await sleep(1_000);
      await target.pointer("move", at, 350);
      await target.run("void window.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', code: 'KeyA' }))");
      const { untouched } = await probe();
      expect(untouched >= 900, `it is ${untouched} ms`);
    });
    await check(`${where}: away after 5 seconds, once, and back at a touch`, async () => {
      await here(target);
      const since = await count();
      await leaves(since);
      await target.press("b");
      await sleep(200);
      expect((await saidSince(since)) === "untouched back", `it said ${await saidSince(since)}`);
    });
  }

  await check("the page: a pointer that is locked, and so stays where it is, is heard by its movement", async () => {
    await page.front();
    await here();
    await page.pointer("down", at, 350);
    await page.pointer("up", at, 350);
    // Without caney's area: a page may lock the pointer by itself.
    await page.run("document.querySelector('flutter-view').requestPointerLock()?.catch?.(() => {}), 0", { gesture: true });
    await waitFor("the lock", () => page.run("document.pointerLockElement !== null"), 5_000);
    await page.run(`(() => {
      window.lockedAt = [];
      window.addEventListener("pointermove", (event) => window.lockedAt.push([event.screenX, event.screenY, event.movementX, event.movementY]), true);
    })()`);
    await sleep(500);
    await page.pointer("move", at + 40, 370);
    await sleep(1_000);
    await page.pointer("move", at + 90, 390);
    const { untouched } = await probe();
    const seen = JSON.parse(await page.run("JSON.stringify(window.lockedAt)"));
    await page.run("document.exitPointerLock()");
    await waitFor("the pointer to be free", () => page.run("document.pointerLockElement === null"));
    console.log(`     motions told while locked, as screenX, screenY, movementX, movementY: ${JSON.stringify(seen)}`);
    expect(untouched < 900, `it is ${untouched} ms`);
  });

  await check("a page behind another is not away for that, and by its own touches it is", async () => {
    await page.front();
    const other = await chrome.newPage();
    await page.front();
    await here();
    const since = await count();
    await other.front();
    await leaves(since);
    await page.front();
    await move(page);
    await sleep(200);
    expect((await saidSince(since)) === "untouched back", `it said ${await saidSince(since)}`);
  });
  await check("a clock that went on for an hour is told at the first touch, before any timer, and that touch is the coming back", async () => {
    await here();
    const since = await count();
    await page.run("(() => { const now = Date.now; Date.now = () => now.call(Date) + 3_600_000; })()");
    await move(page);
    expect((await saidSince(since)) === "untouched back", `it said ${await saidSince(since)}`);
  });
  await check("a window that closes leaves the page as it was", async () => {
    await popup.run("window.close()").catch(() => {});
    await waitFor("the window to go", async () => !(await chrome.pageIds()).includes(id));
    await sleep(1_000);
    await here();
    expect((await probe()).untouched < 900, "the page's own touches are not heard");
  });
  await check("nothing was asked of the person, and nothing said on the console", async () => {
    const said = page.logs.filter((line) => !line.startsWith("debug:") && !line.includes("CPU-only rendering"));
    expect(said.length === 0, said.join(" // "));
  });

  const passed = (status) => outcomes.filter((each) => each.status === status).length;
  console.log(`\n${passed("pass")} passed, ${passed("fail")} failed`);
  exitCode = passed("fail") === 0 ? 0 : 1;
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
