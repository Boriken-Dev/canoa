// What only a release build shows of a `ShortcutTable`: Flutter's description of an activator is empty there, so chords that
// were told apart by it are one chord. Each shortcut of one table, by `bindings`, by `bind` and by `handler` with a key of its
// `also`, does its own thing; `takenBy` says whose a chord is; and a chord the person changed is the one that runs. The page is
// `app/` (build it first, in release) opened with `?shortcuts`.
//
//   cd app && flutter build web --release --no-web-resources-cdn
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node shortcuts.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`) instead of Chrome or Edge over the DevTools protocol
// (`cdp.mjs`). Keys are the browser's own input.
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

const work = mkdtempSync(path.join(tmpdir(), "caney-shortcuts-"));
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
  const page = await chrome.newPage();
  await page.front();
  await page.navigate(`${origin}/index.html?shortcuts`);
  await waitFor("the page", () => page.run("typeof window.probeShortcuts === 'function' && Boolean(document.querySelector('flutter-view'))").catch(() => false), 60_000).catch((error) => {
    throw new Error(`${error.message}; the page's console: ${page.logs.slice(-8).join(" // ")}`);
  });
  // The focus is taken after the first frames.
  await sleep(3000);
  const agent = await page.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}\n`);

  const probe = async (chords = []) => JSON.parse(await page.run(`window.probeShortcuts(${JSON.stringify(JSON.stringify(chords))})`));
  // What ran at one press of [key]: all of it, after time for a second thing to run too.
  async function ran(key, held = {}) {
    await page.run("window.clearShortcuts()");
    await page.press(key, held);
    await sleep(500);
    return (await probe()).ran.join(" ");
  }
  async function does(key, held, id) {
    const got = await ran(key, held);
    const chord = [...Object.keys(held), key].join("+");
    expect(got === id, `${chord} ran "${got}", not "${id}"`);
  }

  await check("the page is a release build", async () => {
    expect((await probe()).release, "a build with assertions describes its activators, and shows nothing here");
  });

  await check("three shortcuts bound by bindings each do their own thing", async () => {
    await does("e", { ctrl: true }, "edit");
    await does("k", { ctrl: true }, "find");
    await does("b", { ctrl: true }, "bold");
  });

  await check("two shortcuts bound by bind each do their own thing", async () => {
    await does("n", { alt: true }, "next");
    await does("p", { alt: true }, "previous");
  });

  await check("a shortcut bound by handler runs by its chord and by the key of its also", async () => {
    await does("j", { ctrl: true }, "play");
    await does("g", {}, "play");
  });

  await check("a key no shortcut has does nothing", async () => {
    await does("u", { ctrl: true }, "");
    await does("m", { alt: true }, "");
  });

  await check("takenBy says whose a chord is, and nobody's for a free one", async () => {
    const { takenBy } = await probe(["Ctrl+U", "Alt+M", "H", "Ctrl+K", "Alt+P", "Ctrl+J", "G"]);
    const expected = { "Ctrl+U": null, "Alt+M": null, H: null, "Ctrl+K": "find", "Alt+P": "previous", "Ctrl+J": "play", G: "play" };
    expect(JSON.stringify(takenBy) === JSON.stringify(expected), JSON.stringify(takenBy));
  });

  await check("a chord the person changed is the one that runs, and the others are as they were", async () => {
    await page.run(`window.setShortcuts(${JSON.stringify(JSON.stringify({ find: "Ctrl+L", previous: "Alt+O" }))})`);
    await page.front();
    await waitFor("the person's keys", async () => (await probe()).drawn, 5_000);
    await sleep(500);
    await does("k", { ctrl: true }, "");
    await does("l", { ctrl: true }, "find");
    await does("p", { alt: true }, "");
    await does("o", { alt: true }, "previous");
    await does("e", { ctrl: true }, "edit");
    await does("b", { ctrl: true }, "bold");
    await does("n", { alt: true }, "next");
    await does("j", { ctrl: true }, "play");
    const { takenBy } = await probe(["Ctrl+K", "Ctrl+L"]);
    expect(takenBy["Ctrl+K"] === null && takenBy["Ctrl+L"] === "find", JSON.stringify(takenBy));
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
