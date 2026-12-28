// The splash of a page takes the kept mode and look before anything of the app runs: `tool/web/caney_mode.js` and
// `caney_splash.css` as they are, on a page with a mode of its own for the first visit and on one with none, over each
// value the app keeps; then on a page that lists its looks' grounds. Under the content security policy caney gives. No
// build is needed. The system's mode is the browser's.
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
const POLICY = readFileSync(path.join(web, "content_security_policy.txt"), "utf8").trim();
// Listed as `pageWithLookGrounds` writes them: the app's default first.
const LOOKS = {
  plain: { light: "rgb(1, 2, 3)", dark: "rgb(4, 5, 6)" },
  paper: { light: "rgb(250, 240, 230)", dark: "rgb(30, 20, 10)" },
};
const LISTS = new Map([
  ["valid", '[["plain","#010203","#040506"],["paper","#FAF0E6","#1E140A"]]'],
  ["bad JSON", "["],
  ["empty list", "[]"],
  ["object", "{}"],
  ["null", "null"],
  ["missing colours", '[["paper"]]'],
  ["invalid colour", '[["paper","red","#1E140A"]]'],
  ["invalid second entry", '[["paper","#FAF0E6","#1E140A"],null]'],
]);

const server = http.createServer((request, response) => {
  const url = new URL(request.url, "http://x");
  const name = url.pathname.slice(prefix.length);
  if (url.pathname === prefix) {
    const own = url.searchParams.get("own");
    const list = LISTS.get(url.searchParams.get("looks"));
    const looks = list === undefined ? "" : `<meta name="caney-looks" content='${list}'>`;
    response.writeHead(200, { "content-type": "text/html", "cache-control": "no-store", "content-security-policy": POLICY });
    response.end(`<!doctype html>
<html lang="en"${own ? ` data-caney-mode="${own}"` : ""}>
<head><base href="${prefix}"><meta charset="UTF-8">${looks}<script src="watch-errors.js"></script><script src="caney_mode.js"></script><link rel="stylesheet" href="caney_splash.css"></head>
<body><div id="caney-splash"></div></body>
</html>`);
    return;
  }
  if (name === "watch-errors.js") {
    response.writeHead(200, { "content-type": TYPES[".js"] });
    response.end('window.paintErrors = []; window.addEventListener("error", (event) => paintErrors.push(event.message));');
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
}, 240_000);

try {
  running = await launch({ path: browser, profile: path.join(work, "profile") });
  const page = await running.newPage();
  let visit = 0;
  async function load(own, looks = "") {
    const address = `${origin}${prefix}?own=${own ?? ""}&looks=${encodeURIComponent(looks)}&visit=${++visit}`;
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
  const keep = (name, value) =>
    page.run(value === null ? `localStorage.removeItem('caney.${name}:${prefix}')` : `localStorage.setItem('caney.${name}:${prefix}', ${JSON.stringify(value)})`);
  const grounds = async () =>
    JSON.parse(await page.run("JSON.stringify([document.getElementById('caney-splash'), document.body].map((of) => getComputedStyle(of).backgroundColor))"));
  function judge(what, seen, expected, errors = []) {
    const ok = errors.length === 0 && seen.every((ground) => ground === expected);
    ok ? passed++ : failed++;
    console.log(`${ok ? "ok  " : "FAIL"} ${what}: ${[...seen, ...errors].join(" and ")}`);
  }
  // What is kept as the look, and the listed one it is then drawn as: what is not listed is as nothing.
  const looks = [
    [null, "plain"],
    ["plain", "plain"],
    ["paper", "paper"],
    ["gone", "plain"],
    ["#FF0000", "plain"],
    ["__proto__", "plain"],
  ];
  for (const mode of [null, "light", "dark", "system"]) {
    for (const [kept, look] of looks) {
      await keep("mode", mode);
      await keep("look", kept);
      await load(null, "valid");
      judge(`a page that lists its looks, ${mode ?? "no"} mode and ${kept ?? "no"} look kept`, await grounds(), LOOKS[look][mode === "light" || mode === "dark" ? mode : system]);
    }
  }
  // The page's own mode, before anything is kept.
  await keep("mode", null);
  await keep("look", "paper");
  for (const own of ["light", "dark"]) {
    await load(own, "valid");
    judge(`a listed look on a page whose own mode is ${own}`, await grounds(), LOOKS.paper[own]);
  }
  await load(null);
  judge("a page that lists no looks, a look kept", await grounds(), GROUNDS[system]);

  for (const list of LISTS.keys()) {
    if (list === "valid") continue;
    await load("light", list);
    const errors = JSON.parse(await page.run("JSON.stringify(window.paintErrors)"));
    judge(list, await grounds(), GROUNDS.light, errors);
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
