// A file copied in a Mac's Finder and pasted in a browser with the paste key (Cmd+V): what the paste event holds, and what a
// `FilePasteArea` makes of it, in the page and in a window of the app. Finder puts the name of each file beside it as text.
//
//   cd app && flutter build web --release --no-web-resources-cdn
//   CANEY_BROWSER=path/to/browser CANEY_PAGE=app/build/web [CANEY_DRIVER=bidi|webdriver] node mac_paste.mjs
//
// Run it on a Mac, in the session of the person at the screen: the browser has windows there, since a headless one keeps a clipboard
// of its own. The clipboard is the system's, filled as Finder fills it (an item for each file, with its `public.file-url`
// and its name as `public.utf8-plain-text`) but not by Finder, which a script may command only with the person's leave. The text
// that was on the clipboard is put back at the end. The key is the driver's: over the DevTools protocol it carries the `paste` command, as a
// Mac's menu gives it. The exit code is 1 when any case failed.
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";

const DRIVERS = { cdp: "./cdp.mjs", bidi: "./bidi.mjs", webdriver: "./webdriver.mjs" };
const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_DRIVER: driver = "cdp" } = process.env;
if (!DRIVERS[driver]) throw new Error(`unknown CANEY_DRIVER: ${driver}`);
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
if (process.platform !== "darwin") throw new Error("this runs on a Mac");
const { launch } = await import(DRIVERS[driver]);
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };
const root = path.resolve(pageDir);
const server = http.createServer((request, response) => {
  const name = decodeURIComponent(new URL(request.url, "http://x").pathname).replace(/^\/+/, "") || "index.html";
  const file = path.join(root, name);
  if (!file.startsWith(root) || !existsSync(file)) return response.writeHead(404).end();
  response.writeHead(200, { "content-type": TYPES[path.extname(name)] ?? "application/octet-stream", "cache-control": "no-store" }).end(readFileSync(file));
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

const work = realpathSync(mkdtempSync(path.join(tmpdir(), "caney-mac-paste-")));
const inputs = path.join(work, "inputs");
mkdirSync(inputs);
const file = (name, text) => {
  writeFileSync(path.join(inputs, name), text);
  return { name, text, path: path.join(inputs, name) };
};
const NOTE = file("a note.txt", "a note");
const OTHER = file("other.txt", "another note");
const ACCENTS = file("Ñandú.txt".normalize("NFD"), "a name with accents");

const FILL = `
ObjC.import("AppKit");
function run([json]) {
  const { files, text } = JSON.parse(json);
  const board = $.NSPasteboard.generalPasteboard;
  board.clearContents;
  const items = files.map((each) => {
    const item = $.NSPasteboardItem.alloc.init;
    item.setStringForType($.NSURL.fileURLWithPath(each.path).absoluteString, "public.file-url");
    if (text === null) item.setStringForType(each.label ?? each.name, "public.utf8-plain-text");
    return item;
  });
  if (text !== null) {
    const item = items[0] ?? $.NSPasteboardItem.alloc.init;
    item.setStringForType(text, "public.utf8-plain-text");
    if (items.length === 0) items.push(item);
  }
  return board.writeObjects($(items)) ? "filled" : "refused";
}`;
/** Puts [files] on the clipboard, each with its name as text, or with [text] in place of the names. */
function fill(files, text = null) {
  const answer = execFileSync("osascript", ["-l", "JavaScript", "-e", FILL, JSON.stringify({ files, text })], { encoding: "utf8" }).trim();
  if (answer !== "filled") throw new Error(`the clipboard was not filled: ${answer}`);
}

async function waitFor(what, test, ms = 20_000) {
  const until = Date.now() + ms;
  for (;;) {
    const value = await test();
    if (value) return value;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(100);
  }
}

let chrome;
let failed = 0;
let passed = 0;
let exitCode = 1;
const before = execFileSync("pbpaste", { encoding: "utf8" });
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  process.exit(1);
}, 600_000);
try {
  chrome = await launch({ path: browser, profile: path.join(work, "profile"), headed: true });
  const opener = await chrome.newPage();
  await opener.front();
  await opener.navigate(`${origin}/index.html?files`);
  await waitFor("the page", () => opener.run("typeof window.probeState === 'function' && Boolean(window.caneyApp) && Boolean(document.querySelector('flutter-view'))").catch(() => false), 90_000);
  await sleep(1500);
  console.log(`${await opener.run("navigator.userAgent")}`);
  const state = async () => JSON.parse(await opener.run("window.probeState()"));
  // The page's functions are called through the window in use: over WebDriver a call in the page brings the page to the front.
  let used = opener;
  const files = async () => JSON.parse(await used.run(`(${used === opener ? "window" : "window.opener"}).probeState()`)).files;
  const call = (text) => used.run(`(${used === opener ? "window" : "window.opener"}).${text}`);
  async function click(page, view, name) {
    const rect = await waitFor(`the ${name}`, async () => (await files()).views[view]?.rects[name]);
    for (const type of ["move", "down", "up"]) await page.pointer(type, rect.x + rect.w / 2, rect.y + rect.h / 2);
    await sleep(400);
  }
  // Hears the event before every listener of the app.
  const LISTEN = `window.__pastes = []; window.addEventListener("paste", (event) => {
    const data = event.clipboardData;
    window.__pastes.push({ trusted: event.isTrusted, types: [...data.types], items: [...data.items].map((each) => each.kind + " " + each.type), files: [...data.files].map((each) => each.name), text: data.getData("text/plain"), list: data.getData("text/uri-list") });
  }, true); void 0`;

  const own = Object.keys((await files()).views)[0];
  await opener.run(LISTEN);
  const wheres = [{ name: "page", page: opener, view: own }];
  const known = await chrome.pageIds();
  await click(opener, own, "open");
  const popup = await chrome.attach(await waitFor("the window", async () => (await chrome.pageIds()).find((id) => !known.includes(id))));
  const view = await waitFor("its view", async () => Object.keys((await state()).files.views).find((id) => id !== own));
  await popup.run(LISTEN);
  wheres.push({ name: "window", page: popup, view });

  /** Pastes what is on the clipboard with the key, and compares what the area was given and what the field got. */
  async function check(what, { given, field, also = false }) {
    for (const where of wheres) {
      used = where.page;
      await where.page.front();
      await sleep(500);
      await call(`probeSet(JSON.stringify({ alsoWithText: ${also} }))`);
      await click(where.page, where.view, "pasteField");
      await waitFor("the field's focus", async () => (await files()).views[where.view].pasteFocus);
      await call("probeFilesReset()");
      await where.page.run("window.__pastes.length = 0; void 0");
      const had = (await files()).views[where.view].pasteField;
      await where.page.press("v", { meta: true });
      await sleep(1200);
      const now = await files();
      const got = now.heard.map((each) => each.files.map((one) => `${one.name.normalize("NFC")}=${one.text}`)).flat();
      const typed = now.views[where.view].pasteField.slice(had.length);
      const event = await where.page.run("JSON.stringify(window.__pastes)");
      const ok = JSON.stringify(got) === JSON.stringify(given.map((each) => `${each.name.normalize("NFC")}=${each.text}`)) && typed === field && JSON.parse(event).length === 1;
      if (ok) passed++;
      else failed++;
      console.log(`${ok ? "ok  " : "FAIL"} ${where.name}: ${what}${ok ? "" : `: given ${JSON.stringify(got)}, the field got ${JSON.stringify(typed)}`}\n       event ${event}`);
    }
  }

  fill([NOTE]);
  await check("a file with its name as text is given, and the field gets nothing", { given: [NOTE], field: "" });
  fill([NOTE, OTHER]);
  // Firefox gives a page the first of several files alone, whatever the page does.
  await check(driver === "bidi" ? "of two files with their names as text the first is given" : "two files with their names as text are given", { given: driver === "bidi" ? [NOTE] : [NOTE, OTHER], field: "" });
  fill([{ ...ACCENTS, label: ACCENTS.name.normalize("NFC") }]);
  await check("a file with accents in its name, written composed as text, is given", { given: [ACCENTS], field: "" });
  fill([ACCENTS]);
  await check("a file with accents in its name, written decomposed as text, is given", { given: [ACCENTS], field: "" });
  fill([NOTE]);
  await check("a file with its name as text is given once where files beside text are wanted too", { given: [NOTE], field: "", also: true });
  fill([], "only words");
  await check("text alone is the field's", { given: [], field: "only words" });
  exitCode = failed === 0 ? 0 : 1;
  console.log(`\n${passed} passed, ${failed} failed`);
} catch (error) {
  console.log(`FAILED: ${error.stack ?? error}`);
} finally {
  clearTimeout(watchdog);
  execFileSync("pbcopy", { input: before });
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
