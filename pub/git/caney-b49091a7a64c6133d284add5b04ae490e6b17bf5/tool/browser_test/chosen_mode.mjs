// The splash of a page takes the kept mode before anything of the app runs: `tool/web/caney_mode.js` and
// `caney_splash.css` as they are, on a page with a mode of its own for the first visit and on one with none, over each
// value the app keeps. No build is needed. The system's mode is the browser's.
//
//   CANEY_BROWSER=path/to/chrome node chosen_mode.mjs
//
// `CANEY_DRIVER` is as in `first_paint.mjs`. The exit code is 1 when any item failed.
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const DRIVERS = { cdp: "./cdp.mjs", bidi: "./bidi.mjs", webdriver: "./webdriver.mjs" };
const { CANEY_BROWSER: browser, CANEY_DRIVER: driver = "cdp" } = process.env;
if (!DRIVERS[driver]) throw new Error(`unknown CANEY_DRIVER: ${driver}`);
if (!browser) throw new Error("set CANEY_BROWSER");
const { launch } = await import(DRIVERS[driver]);
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const prefix = "/some/prefix/";
const web = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "web");
const TYPES = { ".js": "text/javascript", ".css": "text/css" };
const GROUNDS = { light: "rgb(246, 248, 248)", dark: "rgb(16, 24, 32)" };

const server = http.createServer((request, response) => {
  const url = new URL(request.url, "http://x");
  const name = url.pathname.slice(prefix.length);
  if (url.pathname === prefix) {
    const own = url.searchParams.get("own");
    response.writeHead(200, { "content-type": "text/html", "cache-control": "no-store" });
    response.end(`<!doctype html>
<html lang="en"${own ? ` data-caney-mode="${own}"` : ""}>
<head><base href="${prefix}"><meta charset="UTF-8"><script src="caney_mode.js"></script><link rel="stylesheet" href="caney_splash.css"></head>
<body><div id="caney-splash"></div></body>
</html>`);
    return;
  }
  if (name !== "caney_mode.js" && name !== "caney_splash.css") {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, { "content-type": TYPES[path.extname(name)], "cache-control": "no-store" });
  response.end(readFileSync(path.join(web, name)));
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

const work = mkdtempSync(path.join(tmpdir(), "caney-chosen-mode-"));
let running;
let failed = 0;
let passed = 0;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  process.exit(1);
}, 120_000);

try {
  running = await launch({ path: browser, profile: path.join(work, "profile") });
  const page = await running.newPage();
  let visit = 0;
  async function load(own) {
    const address = `${origin}${prefix}?own=${own ?? ""}&visit=${++visit}`;
    await page.navigate(address);
    const there = `location.href === ${JSON.stringify(address)} && document.readyState === 'complete'`;
    for (let i = 0; i < 100 && !(await page.run(there).catch(() => false)); i++) await sleep(100);
  }
  await load(null);
  const system = (await page.run("matchMedia('(prefers-color-scheme: dark)').matches")) ? "dark" : "light";
  console.log(`the system's mode is ${system}`);
  // What is kept, and the mode the page is then marked with for a page whose own is [own].
  const cases = [
    [null, (own) => own],
    ["light", () => "light"],
    ["dark", () => "dark"],
    ["system", () => null],
    ["dim", (own) => own],
  ];
  for (const own of [null, "dark", "light"]) {
    for (const [kept, expected] of cases) {
      await page.run(kept === null ? `localStorage.removeItem('caney.mode:${prefix}')` : `localStorage.setItem('caney.mode:${prefix}', '${kept}')`);
      await load(own);
      const seen = JSON.parse(await page.run("JSON.stringify({ mode: document.documentElement.getAttribute('data-caney-mode'), ground: getComputedStyle(document.getElementById('caney-splash')).backgroundColor })"));
      const mode = expected(own);
      const ok = seen.mode === mode && seen.ground === GROUNDS[mode ?? system];
      ok ? passed++ : failed++;
      console.log(`${ok ? "ok  " : "FAIL"} a page with ${own ?? "no"} mode of its own, ${kept ?? "nothing"} kept: ${seen.mode} on ${seen.ground}`);
    }
  }
  console.log(`\n${passed} ok, ${failed} failed`);
  await page.close();
} catch (error) {
  failed++;
  console.log(`FAILED: ${error.stack ?? error}`);
} finally {
  clearTimeout(watchdog);
  await running?.kill();
  server.close();
  await sleep(500);
  try {
    rmSync(work, { recursive: true, force: true });
  } catch {
    // The browser may still hold its profile; the folder is in the temporary directory.
  }
  console.log(failed === 0 ? "DONE" : "FAILED");
  process.exit(failed === 0 ? 0 : 1);
}
