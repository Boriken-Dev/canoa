// The clipboard of every kind (`clipboardWatch`, `readClipboard`, `writeClipboard`) in the page and in a window of the app. The page is
// `app/` with `?clipboard` (build it first).
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node clipboard.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`) instead of Chrome or Edge over the DevTools protocol (`cdp.mjs`).
// It writes and reads the browser's clipboard. Run it on Linux with no display, where a browser that turns out not to be headless has
// nobody's to touch.
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";

const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_DRIVER: driver = "cdp" } = process.env;
const { launch } = await import(driver === "bidi" ? "./bidi.mjs" : "./cdp.mjs");
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
if (process.platform !== "linux" || process.env.DISPLAY || process.env.WAYLAND_DISPLAY) {
  console.log("FAILED: only on Linux with no display, so that no person's clipboard is touched");
  process.exit(2);
}
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };
const root = path.resolve(pageDir);
const server = http.createServer((request, response) => {
  if (request.url === "/another-site") {
    response.writeHead(200, { "content-type": "text/html" }).end("<!doctype html><title>another site</title>");
    return;
  }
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

const work = mkdtempSync(path.join(tmpdir(), "caney-clipboard-"));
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
  const probe = async () => JSON.parse(await page.run("window.probeClipboard()"));
  // Clicks a box and gives the first line heard after it that begins with `answer`.
  async function click(target, view, name, answer) {
    const from = (await probe()).heard.length;
    const rect = await waitFor(`the box ${name}`, async () => (await probe()).views[view]?.[name]);
    const [x, y] = [Math.round(rect.x + rect.w / 2), Math.round(rect.y + rect.h / 2)];
    await target.front();
    await sleep(150);
    await target.pointer("move", x, y);
    await target.pointer("down", x, y);
    await target.pointer("up", x, y);
    if (!answer) return "";
    return waitFor(`"${answer}"`, async () => (await probe()).heard.slice(from).find((line) => line.startsWith(answer)));
  }
  // What the page's own script puts there, past caney, as another page would.
  const others = (target, parts) => target.run(`(async () => {
    const parts = ${JSON.stringify(parts)};
    await navigator.clipboard.write([new ClipboardItem(Object.fromEntries(Object.entries(parts).map(([type, text]) => [type, new Blob([text], { type })])))]);
    return true;
  })()`, { gesture: true });
  const text = (target) => target.run("navigator.clipboard.readText()", { gesture: true });

  await page.navigate(`${origin}/?clipboard`);
  await waitFor("the page", async () => (await page.run("typeof window.probeClipboard === 'function'")) && Object.keys((await probe()).views).length === 1, 60_000);
  await chrome.allowClipboard(origin);
  const agent = await page.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}\n`);
  const main = Object.keys((await probe()).views)[0];
  const before = new Set(await chrome.pageIds());
  await click(page, main, "open");
  const popupId = await waitFor("the window", async () => (await chrome.pageIds()).find((each) => !before.has(each)));
  const popup = await chrome.attach(popupId);
  const second = await waitFor("the window's view", async () => Object.keys((await probe()).views).find((each) => each !== main));
  const chromium = driver === "cdp";
  const told = await page.run("'onclipboardchange' in navigator.clipboard");

  await check(`a change is told where the browser tells one: ${told}`, async () => {
    expect((await probe()).watched === told, `watched is ${(await probe()).watched}`);
    if (!chromium) expect(!told, "this browser tells of changes now: check them too");
  });
  for (const [where, target, view] of [["the page", page, main], ["a window", popup, second]]) {
    await check(`${where}: what others copied is read`, async () => {
      await target.front();
      const from = (await probe()).heard.length;
      await others(target, { "text/plain": "theirs", "text/html": "<i>theirs</i>" });
      if (told && target === page) {
        const news = await waitFor("the news", async () => (await probe()).heard.slice(from).find((line) => line.startsWith("news")));
        expect(news === "news text,html private null", news);
      }
      const read = await click(target, view, "read", "read");
      expect(read.startsWith("read text theirs html ") && read.includes("<i>theirs</i>") && read.endsWith("picture null private null large -"), read);
      const small = await click(target, view, "small", "read");
      expect(small.startsWith("read text theirs html null") && small.endsWith("large html"), small);
    });
    await check(`${where}: a write of text, HTML and a picture`, async () => {
      const wrote = await click(target, view, "write", "wrote");
      expect(wrote === "wrote -", wrote);
      const read = await click(target, view, "read", "read");
      expect(read.startsWith("read text año html ") && read.includes("<b>ñ</b>") && read.includes("picture [137, 80, 78, 71]"), read);
      if (told) {
        await sleep(700);
        const last = (await probe()).heard.filter((line) => line.startsWith("news")).at(-1);
        expect(last === "news own", `${last}: the app's own were told as another's`);
      }
    });
    await check(`${where}: contents for later are said to be unavailable, and not fetched`, async () => {
      const wrote = await click(target, view, "later", "wrote");
      expect(wrote === "wrote unavailable never - later picture", wrote);
      expect((await probe()).fetched === (view === main ? 0 : 1), "they were fetched");
      expect((await text(target)) === "año", "the clipboard was changed");
    });
    await check(`${where}: ... unless asked for at once: the click still counts when they are there`, async () => {
      const wrote = await click(target, view, "now", "wrote");
      expect(wrote === "wrote picture", wrote);
      const read = await click(target, view, "read", "read");
      expect(read.startsWith("read text beside") && read.includes("picture [137, 80, 78, 71]"), read);
      expect((await probe()).fetched === (view === main ? 1 : 2), "not fetched once");
    });
    await check(`${where}: files and nothing at all leave the clipboard as it was`, async () => {
      const files = await click(target, view, "files", "wrote");
      expect(files === "wrote unavailable never files later -", files);
      const nothing = await click(target, view, "nothing", "wrote");
      expect(nothing === "wrote refused", nothing);
      expect((await text(target)) === "beside", "the clipboard was changed");
    });
    await check(`${where}: a kind that gives nothing is left out, the others are there`, async () => {
      const wrote = await click(target, view, "some", "wrote");
      expect(wrote === "wrote -", wrote);
      const read = await click(target, view, "read", "read");
      expect(read.startsWith("read text the text html null picture null"), read);
    });
    await check(`${where}: what is copied while a write waits for its contents stays`, async () => {
      const from = (await probe()).heard.length;
      await click(target, view, "slow", "slow");
      await click(target, view, "write", "wrote");
      const wrote = await waitFor("both answers", async () => {
        const lines = (await probe()).heard.slice(from).filter((line) => line.startsWith("wrote"));
        return lines.length === 2 && lines;
      });
      expect(wrote.includes("wrote -") && wrote.includes("wrote refused"), wrote.join(", "));
      await sleep(500);
      expect((await text(target)) === "año", "the older one took its place");
    });
  }
  if (chromium) {
    await check("a read the person does not allow is refused", async () => {
      await chrome.setClipboardRead(origin, "denied");
      const read = await click(page, main, "read", "read");
      expect(read === "read refused", read);
    });
  }
  // What another site copied: Firefox asks the person, with a menu at the pointer. Chromium asks for a leave for the whole site; headless
  // it refuses where it would ask.
  const site = await chrome.newPage(`http://localhost:${server.address().port}/another-site`, { window: true });
  await waitFor("another site", () => site.run("document.title === 'another site'"));
  for (const [where, target, view] of [["the page", page, main], ["a window", popup, second]]) {
    for (const [box, given, refused, unanswered] of [["text", "text ", "text, refused", "text, unanswered"], ["read", "read text ", "read refused", "read unanswered"]]) {
      if (chromium) {
        await check(`${where}, ${box}: with the question still to be asked it is answered`, async () => {
          await chrome.setClipboardRead(origin, "prompt");
          const read = await click(target, view, box, box);
          expect(read === refused, read);
        });
        continue;
      }
      let words;
      const ask = async (name) => {
        words = `${name} in ${where} by ${box}`;
        await site.front();
        await site.run(`navigator.clipboard.writeText(${JSON.stringify(words)})`, { gesture: true });
        const from = (await probe()).heard.length;
        await click(target, view, box);
        const heard = async () => (await probe()).heard.slice(from);
        await waitFor("the browser's question", () => target.pasteQuestion()).catch(async (error) => {
          throw new Error(`${error.message}; the app heard: ${(await heard()).join(", ") || "nothing"}; the menu: ${await target.pasteQuestion("state")}`);
        });
        return heard;
      };
      const isGiven = (lines) => lines.length === 1 && lines[0].startsWith(given + words);
      await check(`${where}, ${box}: the browser's question closed is a refusal at once, and the next press asks again`, async () => {
        const first = await ask("closed");
        await target.pasteQuestion("close");
        await waitFor("the refusal", async () => (await first()).length === 1, 2000);
        expect((await first())[0] === refused, (await first()).join(", "));
        const second = await ask("again");
        await target.pasteQuestion("press");
        await waitFor("the text", async () => (await second()).length > 0, 3000);
        expect(isGiven(await second()), (await second()).join(", "));
      });
      await check(`${where}, ${box}: who takes eight seconds over the question is given it`, async () => {
        const heard = await ask("slowly");
        await sleep(8000);
        expect((await heard()).length === 0, `answered already: ${await heard()}`);
        await target.pasteQuestion("press");
        await waitFor("the text", async () => (await heard()).length > 0, 3000);
        expect(isGiven(await heard()), (await heard()).join(", "));
      });
      await check(`${where}, ${box}: left alone it ends, nothing comes late, and the next press works`, async () => {
        const heard = await ask("left alone");
        await waitFor("the end", async () => (await heard()).length > 0, 35_000);
        expect(await target.pasteQuestion("press"), "the question had gone");
        await sleep(1000);
        expect((await heard()).join() === unanswered, (await heard()).join(", "));
        const next = await ask("after it");
        await target.pasteQuestion("press");
        await waitFor("the text", async () => (await next()).length > 0, 3000);
        expect(isGiven(await next()), (await next()).join(", "));
      });
    }
  }
  await check("nothing was said on the console", async () => {
    const said = page.logs.filter((line) => !line.startsWith("debug:") && !line.includes("CPU-only rendering"));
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
