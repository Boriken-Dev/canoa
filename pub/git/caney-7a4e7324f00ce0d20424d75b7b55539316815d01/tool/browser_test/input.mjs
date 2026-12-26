// The system's keys, the pointer's lock and a picture as the pointer (`package:caney/input.dart`), in the page and in a window of the
// app. The page is `app/` with `?input` (build it first).
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node input.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`) instead of Chrome or Edge over the DevTools protocol
// (`cdp.mjs`). Clicks, moves and keys are the browser's own input, which no operating system had first: that Alt+Tab reaches the page and
// not the system is not seen here, only that the browser granted the keys to the right document.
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

const work = mkdtempSync(path.join(tmpdir(), "caney-input-"));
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
  const probe = async () => JSON.parse(await page.run("window.probeInput()"));
  const viewOf = async (view) => (await probe()).views[view];
  const middle = async (view, name) => {
    const rect = await waitFor(`the box ${name}`, async () => (await viewOf(view))?.boxes[name]);
    return [Math.round(rect.x + rect.w / 2), Math.round(rect.y + rect.h / 2)];
  };
  async function click(target, view, name) {
    const [x, y] = await middle(view, name);
    await target.front();
    await sleep(150);
    await target.pointer("move", x, y);
    await target.pointer("down", x, y);
    await target.pointer("up", x, y);
  }
  const keysAre = (value) => waitFor(`the keys to be ${value}`, async () => (await probe()).keys === value);
  const lockedIs = (view, value) => waitFor(`the lock of view ${view} to be ${value}`, async () => (await viewOf(view)).locked === value);
  const chord = (target) => target.press("Escape", { ctrl: true, alt: true, shift: true });
  const locks = (target) => target.run("document.pointerLockElement !== null && document.pointerLockElement.localName === 'flutter-view'");
  const cursor = (target) => target.run("document.querySelector('flutter-view').style.cursor");

  await page.navigate(`${origin}/?input`);
  await waitFor("the page", async () => (await page.run("typeof window.probeInput === 'function'")) && Object.keys((await probe()).views).length === 1, 60_000);
  const agent = await page.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}\n`);
  const main = Object.keys((await probe()).views)[0];
  const before = new Set(await chrome.pageIds());
  await click(page, main, "open");
  const popupId = await waitFor("the window", async () => (await chrome.pageIds()).find((each) => !before.has(each)));
  const popup = await chrome.attach(popupId);
  const second = await waitFor("the window's view", async () => Object.keys((await probe()).views).find((each) => each !== main));
  const chromium = driver === "cdp";

  for (const [where, target, view] of [["the page", page, main], ["a window", popup, second]]) {
    if (chromium) {
      await check(`${where}: the keys need full screen, and are held there while the focus is inside`, async () => {
        await click(target, view, "keys");
        await sleep(300);
        expect((await probe()).keys === "needsFullScreen", `the keys are ${(await probe()).keys}`);
        await click(target, view, "full");
        await keysAre("held");
      });
      await check(`${where}: keys of the system's come to the app`, async () => {
        // The key-up of an Escape that left full screen never comes: the app is told of it at the next one.
        await target.press("Escape");
        await sleep(300);
        const from = (await viewOf(view)).heard.length;
        await target.press("Tab", { alt: true });
        await target.press("Escape");
        const heard = await waitFor("the keys", async () => {
          const now = (await viewOf(view)).heard.slice(from);
          return now.length >= 6 ? now : null;
        });
        const want = ["down Alt Left", "down Tab", "up Tab", "up Alt Left", "down Escape", "up Escape"];
        expect(JSON.stringify(heard) === JSON.stringify(want), JSON.stringify(heard));
        expect((await probe()).keys === "held", "the keys were let go of");
      });
      await check(`${where}: Ctrl+Alt+Shift+Escape gives them back, and a click holds them again`, async () => {
        const from = (await viewOf(view)).heard.length;
        await chord(target);
        await waitFor("the keys to be given back", async () => (await probe()).keys !== "held");
        expect(!(await viewOf(view)).heard.slice(from).includes("down Escape"), "the app got the chord's Escape");
        await sleep(500);
        // With the keys given back the Escape is the browser's, which may leave full screen for it.
        const full = await target.run("document.fullscreenElement !== null");
        expect((await probe()).keys === (full ? "free" : "needsFullScreen"), `${full ? "" : "not "}full screen, and the keys are ${(await probe()).keys}`);
        await click(target, view, full ? "keys" : "full");
        await keysAre("held");
      });
      await check(`${where}: they go with the focus and come back with it`, async () => {
        await click(target, view, "plain");
        await keysAre("free");
        await click(target, view, "keys");
        await keysAre("held");
      });
      await check(`${where}: F11 stays the browser's: it leaves full screen, and the keys are the system's`, async () => {
        const from = (await viewOf(view)).heard.length;
        await target.press("F11");
        await keysAre("needsFullScreen");
        expect((await viewOf(view)).heard.length === from, "the app got it");
      });
    } else {
      await check(`${where}: this browser gives no app the keys, and it says so`, async () => {
        await click(target, view, "keys");
        await sleep(300);
        expect((await probe()).keys === "unavailable", `the keys are ${(await probe()).keys}`);
      });
    }

    await check(`${where}: a click locks the pointer, on the view's own element and document`, async () => {
      await click(target, view, "lock");
      await lockedIs(view, true);
      expect(await locks(target), "the document has no locked pointer");
      expect(!(await locks(target === page ? popup : page)), "the other document has one too");
    });
    await check(`${where}: the pointer's motion is told`, async () => {
      const [x, y] = await middle(view, "lock");
      let step = 0;
      await waitFor("a motion", async () => {
        await target.pointer("move", x + (step = 10 - step), y - 5);
        await sleep(100);
        return (await viewOf(view)).motions.length > 0;
      });
      // The driver's moves are to places, and Firefox puts a locked pointer back in the middle between them: how far is not known there.
      if (!chromium) return;
      await target.pointer("move", x + 10, y - 5);
      await sleep(200);
      const from = (await viewOf(view)).motions.length;
      await target.pointer("move", x + 30, y - 5);
      await target.pointer("move", x + 30, y - 12);
      const moved = await waitFor("two motions", async () => {
        const now = (await viewOf(view)).motions.slice(from);
        return now.length >= 2 ? now : null;
      });
      expect(JSON.stringify(moved) === "[[20,0],[0,-7]]", `it was told ${JSON.stringify(moved)}`);
    });
    await check(`${where}: Ctrl+Alt+Shift+Escape gives the pointer back`, async () => {
      await chord(target);
      await lockedIs(view, false);
      expect(!(await locks(target)), "the document still has it");
      const [x, y] = await middle(view, "plain");
      const from = (await viewOf(view)).motions.length;
      await target.pointer("move", x, y);
      await sleep(300);
      expect((await viewOf(view)).motions.length === from, "a motion was told after it");
    });
    await check(`${where}: the browser's own end of the lock is heard`, async () => {
      // Chromium refuses a lock for a while after an Escape ended one.
      await sleep(1500);
      await click(target, view, "lock");
      await lockedIs(view, true);
      await target.run("document.exitPointerLock()");
      await lockedIs(view, false);
    });
    await check(`${where}: the lock ends as the focus leaves`, async () => {
      await click(target, view, "lock");
      await lockedIs(view, true);
      await page.run(`window.inputFocus(${view})`);
      await lockedIs(view, false);
      expect(!(await locks(target)), "the document still has it");
    });

    await check(`${where}: the pointer is the picture over its place, and its own outside`, async () => {
      await target.front();
      await sleep(150);
      await page.run("window.inputPicture('red')");
      await target.pointer("move", ...(await middle(view, "picture")));
      const red = await waitFor("the picture", async () => {
        const now = await cursor(target);
        return now.includes("data:image/png") ? now : null;
      });
      expect(/ 4 6, default$/.test(red), `its hot spot: ${red.slice(-40)}`);
      await page.run("window.inputPicture('dense')");
      const dense = await waitFor("the other picture", async () => {
        const now = await cursor(target);
        return now !== red && now.includes("data:image/png") ? now : null;
      });
      expect(/ 2 3, default$/.test(dense), `its hot spot: ${dense.slice(-40)}`);
      expect(/2(x|dppx)\)/.test(dense), `its density: ${dense.slice(-40)}`);
      const url = dense.match(/data:image\/png;base64,[^"')]+/)[0];
      const said = await target.run(`(async () => {
        const image = new Image();
        image.src = ${JSON.stringify(url)};
        await image.decode();
        const canvas = document.createElement("canvas");
        canvas.width = image.width;
        canvas.height = image.height;
        const context = canvas.getContext("2d");
        context.drawImage(image, 0, 0);
        return [image.width, image.height, ...context.getImageData(9, 9, 1, 1).data].join(" ");
      })()`);
      expect(said === "48 48 0 0 255 128", `the picture is ${said}`);
      await target.pointer("move", ...(await middle(view, "plain")));
      await waitFor("the pointer of its own", async () => !(await cursor(target)).includes("data:"));
    });
    await check(`${where}: one larger than a browser takes is drawn, with the pointer hidden`, async () => {
      await page.run("window.inputPicture('large')");
      await target.pointer("move", ...(await middle(view, "picture")));
      await waitFor("the pointer to be hidden", async () => (await cursor(target)) === "none");
      await page.run("window.inputPicture('red')");
      await waitFor("the picture", async () => (await cursor(target)).includes("data:image/png"));
    });
  }

  await check("a window that closes with the pointer and the keys leaves nothing held", async () => {
    await click(popup, second, "keys");
    if (chromium) {
      await click(popup, second, "full");
      await keysAre("held");
    }
    await click(popup, second, "lock");
    await lockedIs(second, true);
    await chrome.closePage(popupId);
    await waitFor("the window's view to go", async () => Object.keys((await probe()).views).length === 1);
    await keysAre(chromium ? "needsFullScreen" : "unavailable");
    await click(page, main, "lock");
    await lockedIs(main, true);
    await chord(page);
    await lockedIs(main, false);
  });
  await check("nothing was said on the console", async () => {
    const said = page.logs.filter((line) => !line.startsWith("debug:"));
    expect(said.length === 0, said.join(" // "));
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
