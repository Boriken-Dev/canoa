// A terminal in a browser, in the page and in a window at once, first as the page is and then with semantics on, as a screen reader has it:
// letters, an input method's text and pastes reach the program of the terminal that has the keyboard and no other, copies reach the
// clipboard, the app's keys and the right button's menu are not the browser's, and the search and a link work in both. The page is `app/` (build it first) opened with
// `?terminal`.
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node terminal.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`) instead of Chrome or Edge over the DevTools protocol (`cdp.mjs`).
// Clicks and keys are the browser's own input. A headless browser has a clipboard of its own, so the person's is not touched.
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";

const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_DRIVER: driver = "cdp" } = process.env;
const { launch } = await import(driver === "bidi" ? "./bidi.mjs" : "./cdp.mjs");
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };
let linked = 0;
const server = http.createServer((request, response) => {
  const name = decodeURIComponent(new URL(request.url, "http://x").pathname).replace(/^\/+/, "") || "index.html";
  if (name === "linked.html") {
    linked++;
    response.writeHead(200, { "content-type": "text/html" }).end("<title>linked</title>");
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
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

const work = mkdtempSync(path.join(tmpdir(), "caney-terminal-"));
let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  process.exit(1);
}, 420_000);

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

const PASTED = "echo pasted";
const LINES = "echo one\r\necho two\r\n";
const copyRequest = (text) => `\x1b]52;c;${Buffer.from(text).toString("base64")}\x07`;

try {
  chrome = await launch({ path: browser, profile: path.join(work, "profile") });
  for (const semantics of [false, true]) {
    const page = await chrome.newPage();
    await page.front();
    await page.navigate(`${origin}/index.html?terminal`);
    await waitFor("the page", () => page.run("typeof window.probeTerminals === 'function'").catch(() => false), 60_000).catch((error) => {
      throw new Error(`${error.message}; the page's console: ${page.logs.slice(-8).join(" // ")}`);
    });
    await sleep(1500);
    if (!semantics) {
      const agent = await page.run("navigator.userAgent");
      console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}\n`);
    } else {
      await page.run("document.querySelector('flt-semantics-placeholder').click()");
      await waitFor("the semantics tree", () => page.run("document.querySelectorAll('flt-semantics').length > 3"));
    }
    const probe = async () => JSON.parse(await page.run("window.probeTerminals()"));
    const first = Object.keys(await probe())[0];
    const middle = (rect) => [rect.x + rect.w / 2, rect.y + rect.h / 2];
    async function click(target, [x, y], button) {
      await target.front();
      await sleep(100);
      await target.pointer("move", x, y, button);
      await target.pointer("down", x, y, button);
      await target.pointer("up", x, y, button);
    }
    const before = new Set(await chrome.pageIds());
    await click(page, middle((await probe())[first].texts.open));
    const popup = await chrome.attach(await waitFor("the window", async () => (await chrome.pageIds()).find((each) => !before.has(each))));
    const second = await waitFor("the window's terminal", async () => Object.keys(await probe()).find((each) => each !== first));
    await sleep(1000);

    for (const [where, target, view, other] of [["the page", page, first, second], ["a window", popup, second, first], ["the page again", page, first, second]]) {
      const label = (text) => `${where}${semantics ? ", semantics on" : ""}: ${text}`;
      const state = async () => (await probe())[view];
      const set = (what, each = view) => page.run(`window.terminalSet(${each}, ${JSON.stringify(what)})`);
      const print = (text) => page.run(`window.terminalPrint(${view}, ${JSON.stringify(text)})`);
      const button = (text) => waitFor(`"${text}" to be drawn`, async () => (await state()).texts[text], 5_000);
      /** What was typed since the last time is [text], and the other terminal got none of it. */
      async function typed(text) {
        await waitFor(`${JSON.stringify(text)} to be typed`, async () => (await state()).typed === text, 5_000).catch(async (error) => {
          throw new Error(`${error.message}: ${JSON.stringify((await state()).typed)}`);
        });
        await sleep(200);
        const all = await probe();
        expect(all[view].typed === text, `then ${JSON.stringify(all[view].typed)}`);
        expect(all[other].typed === "", `the other terminal got ${JSON.stringify(all[other].typed)}`);
        await set("fresh");
      }
      async function enter() {
        const { box } = await state();
        await click(target, [box.x + box.w / 2, box.y + box.h - 40]);
        await waitFor("the terminal to have the keyboard", async () => (await state()).focused, 5_000);
        await sleep(300);
        await set("fresh");
        await set("fresh", other);
      }
      // The clipboard is the browser's; the page writes and reads it as a click's own.
      const setClipboard = async (text) => {
        await target.run(`navigator.clipboard.writeText(${JSON.stringify(text)})`, { gesture: true });
      };
      const allow = (state) => chrome.setClipboardRead(origin, state).catch(() => {});
      const readClipboard = async () => {
        await allow("granted");
        const text = await target.run("navigator.clipboard.readText()", { gesture: true });
        await allow("denied");
        return text;
      };
      await allow("denied");

      await check(label("letters and Enter"), async () => {
        await enter();
        for (const key of ["l", "s"]) await target.press(key);
        await target.press("Enter");
        await typed("ls\r");
        await target.insertText("\u00e9");
        await typed("\u00e9");
        await print("\x1b[2J\x1b[3J\x1b[H" + "a line\r\n".repeat(100));
        await sleep(1000);
        await enter();
        await target.insertText("\u00e9");
        await typed("\u00e9");
      });
      await check(label("text of an input method, once it is chosen"), async () => {
        await enter();
        await target.compose("ni", 2);
        await sleep(300);
        await typed("");
        await target.insertText("\u4f60");
        await typed("\u4f60");
      });
      await check(label("Ctrl+V and Ctrl+Shift+V paste, with no leave to read the clipboard"), async () => {
        await enter();
        await setClipboard(PASTED);
        await target.press("v", { ctrl: true });
        await typed(PASTED);
        await target.press("v", { ctrl: true, shift: true });
        await typed(PASTED);
      });
      await check(label("lines that would run are asked about, and the keyboard comes back"), async () => {
        await enter();
        await setClipboard(LINES);
        await target.press("v", { ctrl: true });
        await button("Paste");
        await sleep(300);
        await typed("");
        await target.press("Enter");
        await waitFor("the question to go", async () => !(await state()).texts.Paste, 5_000);
        await sleep(300);
        await target.press("a");
        await typed("a");
        await target.press("v", { ctrl: true });
        await click(target, middle(await button("Paste")));
        await typed("echo one\recho two\r");
        await sleep(300);
        await target.press("b");
        await typed("b");
      });
      await check(label("a key held repeats, and one that answered a question does not go on into the program"), async () => {
        await enter();
        await target.press("Backspace", { repeats: 3 });
        await typed("\x7f\x7f\x7f\x7f");
        await setClipboard(LINES);
        await target.press("v", { ctrl: true });
        await button("Paste");
        await sleep(300);
        await target.press("Enter", { repeats: 5 });
        await waitFor("the question to go", async () => !(await state()).texts.Paste, 5_000);
        await typed("");
        await target.press("Enter");
        await typed("\r");
      });
      await check(label("Ctrl+C copies what is selected, and interrupts where nothing is"), async () => {
        await enter();
        await print("\x1b[2J\x1b[3J\x1b[Hto be copied");
        await setClipboard("before");
        await set("all");
        await waitFor("the selection", async () => (await state()).selection === "to be copied", 5_000);
        const windows = await target.run("navigator.platform.startsWith('Win')");
        if (windows) await target.press("c", { ctrl: true });
        else await target.press("c", { ctrl: true, shift: true });
        await sleep(500);
        expect(await readClipboard() === "to be copied", `the clipboard has ${JSON.stringify(await readClipboard())}`);
        await typed("");
        await target.press("c", { ctrl: true });
        await typed("\x03");
      });
      await check(label("a program's copy waits for a press"), async () => {
        await enter();
        await setClipboard("before");
        await print(copyRequest("from the program"));
        await button("Copy");
        await sleep(800);
        expect(await readClipboard() === "before", "it was copied without a press");
        await target.press("a");
        await typed("a");
        await click(target, middle(await button("Copy")));
        await sleep(500);
        expect(await readClipboard() === "from the program", `the clipboard has ${JSON.stringify(await readClipboard())}`);
      });
      await check(label("the app's key runs once in the app"), async () => {
        await enter();
        const had = (await state()).palette;
        await target.press("k", { ctrl: true });
        await waitFor("the key to run", async () => (await state()).palette === had + 1, 5_000);
        await typed("");
      });
      await check(label("the right button opens the terminal's menu and not the browser's"), async () => {
        await enter();
        await target.run("if (!window.menus) window.addEventListener('contextmenu', (event) => window.menus.push(event.defaultPrevented)); window.menus = []");
        const { box } = await state();
        await click(target, middle(box), "right");
        const all = await button("Select all");
        const seen = await target.run("window.menus.splice(0)");
        expect(seen.length === 1 && seen[0], `the page saw ${JSON.stringify(seen)}`);
        await click(target, middle(all));
        await waitFor("the selection", async () => (await state()).selection !== null, 5_000);
        await sleep(300);
        await target.press("a");
        await typed("a");
      });
      await check(label("the search takes the keyboard, and gives it back with what it found selected"), async () => {
        await enter();
        await print("\x1b[2J\x1b[3J\x1b[Hone needle\r\ntwo needles\r\n");
        await target.press("f", { ctrl: true, shift: true });
        await waitFor("the field to have the keyboard", async () => !(await state()).focused, 5_000);
        await sleep(500);
        for (const key of "needle") await target.press(key);
        await button("2 of 2");
        await target.press("Enter");
        await button("1 of 2");
        await target.press("Escape");
        await waitFor("the keyboard to come back", async () => (await state()).focused, 5_000);
        expect((await state()).selection === "needle", `selected: ${JSON.stringify((await state()).selection)}`);
        await sleep(300);
        await typed("");
        await target.press("a");
        await typed("a");
      });
      await check(label("the size's keys are the terminal's and not the browser's zoom"), async () => {
        await enter();
        const ratio = await target.run("devicePixelRatio");
        await target.press("=", { ctrl: true });
        await waitFor("the text to be larger", async () => (await state()).fontSize === 14, 5_000);
        await target.press("0", { ctrl: true });
        await waitFor("the text to be as before", async () => (await state()).fontSize === 13, 5_000);
        expect(await target.run("devicePixelRatio") === ratio, "the browser zoomed");
        await typed("");
      });
      await check(label("a link's own address is shown, and opened in a tab from the menu"), async () => {
        await enter();
        const address = `${origin}/linked.html`;
        await print(`\x1b[2J\x1b[3J\x1b[H\x1b]8;;${address}\x07https://bank.example/ is what this says\x1b]8;;\x07`);
        await sleep(300);
        const { box } = await state();
        const at = [box.x + 60, box.y + 14];
        await target.pointer("move", ...at);
        await button(address);
        const known = new Set(await chrome.pageIds());
        await click(target, at, "right");
        await click(target, middle(await button("Open the link to 127.0.0.1")));
        const tab = await waitFor("a tab", async () => (await chrome.pageIds()).find((each) => !known.has(each)), 5_000);
        await waitFor("its address", () => linked > 0, 5_000);
        linked = 0;
        await chrome.closePage(tab);
        await target.front();
      });
      await check(label("one that takes no input gets none, and types again after"), async () => {
        await enter();
        await set("watch");
        await target.press("a");
        await target.press("Enter");
        await sleep(300);
        await typed("");
        await set("take");
        await sleep(300);
        await target.press("a");
        await target.press("Enter");
        await typed("a\r");
      });
    }
    await chrome.closePage(await popup.id).catch(() => {});
    await chrome.closePage(page.id).catch(() => {});
  }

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
