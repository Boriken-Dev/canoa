// Text selected and copied in a browser: a drag over words of a section, a dialog and a panel out in a window of its own, then Ctrl+C;
// Ctrl+A in the part last pressed; a button and a row that still take their press, a field that keeps its caret and copies its own, and what the browser's menu is given
// at a right press. The page is `app/` (build it first) opened with `?copy`.
//
//   cd app && flutter build web --release --no-web-resources-cdn
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node copy.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`) instead of Chrome or Edge over the DevTools protocol (`cdp.mjs`).
// Clicks and keys are the browser's own input. The computer's clipboard is neither read nor written: each window has stand-ins for
// `navigator.clipboard`'s writes and for `document.execCommand("copy")`, and cancels its own `copy` event after reading what it
// would have copied.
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

// In each window: what would be copied is kept and goes nowhere, and what became of a right press is kept, no menu opening.
const STAND_IN = `(() => {
  window.__copied = [];
  navigator.clipboard.writeText = async (text) => { window.__copied.push(text); };
  navigator.clipboard.write = async () => { window.__copied.push("clipboard.write"); };
  const command = document.execCommand.bind(document);
  document.execCommand = (name, ...rest) => {
    if (!/^(copy|cut)$/i.test(name)) return command(name, ...rest);
    window.__copied.push("execCommand " + name);
    return false;
  };
  document.addEventListener("copy", (event) => {
    const field = document.activeElement;
    const inField = field && typeof field.selectionStart === "number" ? field.value.slice(field.selectionStart, field.selectionEnd) : "";
    window.__copied.push("copy event: " + (inField || window.getSelection().toString()));
    event.preventDefault();
  }, true);
  window.addEventListener("contextmenu", (event) => {
    window.__menu = { held: event.defaultPrevented, selected: window.getSelection().toString() };
    event.preventDefault();
  });
})()`;

const work = mkdtempSync(path.join(tmpdir(), "caney-copy-"));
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
  await opener.navigate(`${origin}/index.html?copy`);
  await waitFor("the page", () => opener.run("typeof window.probeCopy === 'function' && Boolean(document.querySelector('flutter-view'))").catch(() => false), 60_000).catch((error) => {
    throw new Error(`${error.message}; the page's console: ${opener.logs.slice(-8).join(" // ")}`);
  });
  // The page's font comes after its first frame.
  await sleep(3000);
  await opener.run(STAND_IN);
  const agent = await opener.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}\n`);

  const state = async () => JSON.parse(await opener.run("window.probeCopy()"));
  const mainView = Number(await opener.run("window.caneyMainView"));
  const at = async (text, view = mainView) => (await waitFor(`"${text}"`, async () => (await state()).texts[text]?.find((each) => each.view === view), 5_000));
  const middle = (rect) => [rect.x + rect.w / 2, rect.y + rect.h / 2];
  async function click(page, x, y, button = "left") {
    await page.front();
    await page.pointer("move", x, y, button);
    await page.pointer("down", x, y, button);
    await sleep(50);
    await page.pointer("up", x, y, button);
    // A press that follows is not the second of a double one.
    await sleep(500);
  }
  async function drag(page, from, to = from) {
    await page.front();
    const [x, y] = [from.x + 1, from.y + from.h / 2];
    await page.pointer("move", x, y);
    await page.pointer("down", x, y);
    await sleep(80);
    for (const [nx, ny] of [[x + 24, y], [to.x + to.w - 1, to.y + to.h / 2]]) {
      await page.pointer("move", nx, ny);
      await sleep(80);
    }
    await page.pointer("up", to.x + to.w - 1, to.y + to.h / 2);
    await sleep(500);
  }
  const copied = (page) => page.run("JSON.stringify(window.__copied)").then(JSON.parse);
  async function copy(page) {
    await page.run("window.__copied = []");
    await page.press("c", { ctrl: true });
    await sleep(500);
    return copied(page);
  }
  const is = async (page, text) => {
    const got = await copy(page);
    expect(got.length === 1 && got[0] === text, `copied ${JSON.stringify(got)}, not ${JSON.stringify(text)}`);
  };

  await check("a drag over two lines of the section and Ctrl+C copy them as two lines", async () => {
    await drag(opener, await at("alpha words here"), await at("bravo words here"));
    await is(opener, "alpha words here\nbravo words here");
  });

  await check("a right press on the selected words hands them to the browser's menu", async () => {
    await opener.run("window.__menu = undefined");
    await click(opener, ...middle(await at("alpha words here")), "right");
    const menu = await waitFor("the browser's menu", () => opener.run("window.__menu && JSON.stringify(window.__menu)"), 5_000).then(JSON.parse);
    // Firefox on Windows reads a selection out with that system's line ends.
    expect(!menu.held && menu.selected.replaceAll("\r", "") === "alpha words here\nbravo words here", JSON.stringify(menu));
    await opener.press("Escape");
  });

  await check("a right press on the words of a MenuArea opens the app's menu and keeps the browser's away", async () => {
    await opener.run("window.__menu = undefined");
    await click(opener, ...middle(await at("menu words here")), "right");
    await at("Rename");
    const menu = await opener.run("window.__menu && JSON.stringify(window.__menu)");
    expect(!menu || JSON.parse(menu).held, `the browser's menu would have opened: ${menu}`);
    await opener.press("Escape");
    await sleep(500);
  });

  await check("a button and a row take their press, and a drag over the row's words copies them and presses nothing", async () => {
    await click(opener, ...middle(await at("Press me")));
    await click(opener, ...middle(await at("a row to press")));
    let now = await state();
    expect(now.pressed === 1 && now.row === 1, `pressed ${now.pressed}, row ${now.row}`);
    await drag(opener, await at("a row to press"));
    await is(opener, "a row to press");
    now = await state();
    expect(now.row === 1, "the drag pressed the row");
  });

  await check("a field keeps its caret, and its Ctrl+C is the field's", async () => {
    await click(opener, ...middle((await state()).field));
    await waitFor("the field's focus", async () => (await state()).focus);
    await opener.insertText("ab");
    await waitFor("the text", async () => (await state()).typed === "ab");
    await opener.press("ArrowLeft");
    await opener.insertText("x");
    await waitFor("the text at the caret", async () => (await state()).typed === "axb");
    await opener.press("ArrowLeft", { shift: true });
    await sleep(300);
    const got = await copy(opener);
    expect(got.length > 0 && got.every((each) => each === "x" || each === "copy event: x"), `copied ${JSON.stringify(got)}`);
    expect((await state()).focus, "the field lost its focus");
  });

  await check("a drag over words of a dialog copies them", async () => {
    await click(opener, ...middle(await at("Open dialog")));
    const words = await at("dialog words here");
    await sleep(500); // it grows as it opens
    await drag(opener, await at("dialog words here"));
    expect(words, "no words");
    await is(opener, "dialog words here");
    await opener.press("Escape");
    await waitFor("the dialog to go", async () => !(await state()).texts["dialog words here"]);
    await sleep(300);
  });

  await check("a press in another part, then Ctrl+A and Ctrl+C, copy that part and no other", async () => {
    await click(opener, ...middle(await at("panel words here")));
    await opener.press("a", { ctrl: true });
    await sleep(300);
    await is(opener, "panel words here");
    await click(opener, ...middle(await at("bravo words here")));
    await opener.press("a", { ctrl: true });
    await sleep(300);
    const got = await copy(opener);
    expect(got.length === 1 && got[0].startsWith("alpha words here\nbravo words here") && !got[0].includes("panel words"), `copied ${JSON.stringify(got)}`);
  });

  await check("a drag over words of a panel out in a window copies them there", async () => {
    const before = (await chrome.listPages()).map((each) => each.id);
    await click(opener, ...middle(await at("Open window")));
    const id = await waitFor("the window", async () => (await chrome.listPages()).find((each) => !before.includes(each.id))?.id);
    const page = await chrome.attach(id);
    const words = await waitFor("the panel in the window", async () => (await state()).texts["panel words here"]?.find((each) => each.view !== mainView));
    await sleep(1500);
    await page.run(STAND_IN);
    await opener.run("window.__copied = []");
    await drag(page, words);
    await page.run("window.__copied = []");
    await page.press("c", { ctrl: true });
    await sleep(500);
    const [there, here] = [await copied(page), await copied(opener)];
    expect(there.length === 1 && there[0] === "panel words here" && here.length === 0, `in the window ${JSON.stringify(there)}, in the page ${JSON.stringify(here)}`);
  });

  await check("no element of the page is made for a selection", async () => {
    const views = await opener.run("document.querySelectorAll('flt-platform-view').length");
    expect(views === 0, `${views} platform views`);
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
