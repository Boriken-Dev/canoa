// Canoa's settings forms, drawn by guatiao's own widgets, in a real browser against `canoa serve --web`: the WebAssembly module that
// carries guatiao's functions is fetched by the page, the forms are filled through the page's accessibility tree, and what the host
// wrote is read back from canoa.cfg and the home folder.
//
//  - when the module is fetched (relative to the first frame and to the click on Settings), its size on the wire and how long the
//    first form took to appear;
//  - an optional switch (General, Power), a text that is needed, a text that is not, a number with limits, a secret and a list of texts
//    (Notifications, Add a notifier), and a mailbox's password left alone when it is edited (Mail): what was typed is what canoa.cfg
//    holds, `[redacted]` and a secret's text are never written, an invalid number and an empty needed field are refused at the field;
//  - a list of texts and a list of entries in a profile (the profile editor's Network item): saved, shown again unchanged, and saved
//    again byte for byte;
//  - with the module's address blocked a form says in words that it cannot be drawn, and draws once the address answers and the page is
//    opened again.
//
//   CANOA_E2E_BROWSER=path/to/chrome CANOA_E2E_HOST=path/to/canoa CANOA_E2E_WEB=app/build/web [CANOA_E2E_SHOT=<dir>] [CANOA_E2E_BRIGHTNESS=light] node e2e/settings_forms.mjs
//
// In Firefox, CANOA_E2E_FIREFOX=path/to/firefox and CANOA_E2E_BIDI=<caney>/tool/browser_test/bidi.mjs stand in for CANOA_E2E_BROWSER
// (`firefox_driver.mjs` answers the calls the run makes over WebDriver BiDi): the same steps, with what Firefox reports on the wire.
//
// The page is the app's English one at 1280 x 800. The host keeps secrets in memory (`CANOA_CREDENTIAL_STORE=memory`), so nothing is
// written to the person's own credential store. The page's key is admitted by the host on this computer (`office_local`) and then
// marked as one of its owner's devices (`canoa own`), which is what lets the page read and change settings.
import { execFileSync, spawn } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import readline from "node:readline";

import { lastCall } from "./cdp.mjs";
import { startFirefox } from "./firefox_driver.mjs";
import { appReady, fields, press, said, sayingText, sleep, startBrowser as startChromium, typeInto, waitFor } from "./signin_app.mjs";

const { CANOA_E2E_FIREFOX: firefox, CANOA_E2E_HOST: hostProgram, CANOA_E2E_WEB: web, CANOA_E2E_SHOT: shots } = process.env;
const browserProgram = firefox ?? process.env.CANOA_E2E_BROWSER;
const startBrowser = firefox ? startFirefox : startChromium;
if (!browserProgram || !hostProgram || !web) throw new Error("set CANOA_E2E_BROWSER (or CANOA_E2E_FIREFOX), CANOA_E2E_HOST and CANOA_E2E_WEB");

const work = mkdtempSync(path.join(tmpdir(), "canoa-forms-e2e-"));
const site = path.join(work, "site");
cpSync(web, site, { recursive: true });
if (shots) mkdirSync(shots, { recursive: true });
const configFile = path.join(work, "canoa.cfg");
const home = path.join(work, "home");
const env = { ...process.env, AGENTIC_PEER_HOME: home, CANOA_LOG: "info", CANOA_CREDENTIAL_STORE: "memory" };

const results = [];
const numbers = {};
async function check(name, run) {
  try {
    await run();
    results.push(`ok   ${name}`);
  } catch (error) {
    results.push(`FAIL ${name}: ${String(error.message).slice(0, 900)}`);
  }
  console.log(results.at(-1));
}
const expect = (condition, why) => {
  if (!condition) throw new Error(why);
};

// ---- the host ------------------------------------------------------------------------------------------------------------------

writeFileSync(configFile, ['[host.control]', 'listen = "127.0.0.1:0"', "[host.web]", 'dir = "site"', 'listen = "127.0.0.1:0"', "office = true", "office_local = true", "", ...(process.env.CANOA_E2E_BRIGHTNESS ? ["[appearance]", `brightness = "${process.env.CANOA_E2E_BRIGHTNESS}"`, ""] : [])].join("\n"));
const host = spawn(hostProgram, ["serve", "--config", configFile, "--method", "noise", "--until-stdin-closes"], { env, stdio: ["pipe", "pipe", "pipe"] });
const admitted = [];
const hostLines = [];
readline.createInterface({ input: host.stderr }).on("line", (line) => {
  hostLines.push(line);
  const found = /was admitted: its key is accepted id=(sha256:[0-9a-f]+)/.exec(line);
  if (found) admitted.push(found[1]);
});
const hostSaid = readline.createInterface({ input: host.stdout })[Symbol.asyncIterator]();

// ---- the page --------------------------------------------------------------------------------------------------------------------

/** What the host wrote: canoa.cfg, and the text of the table or inline value that starts at `header`. */
const configText = () => readFileSync(configFile, "utf8");
const tableOf = (text, header) => {
  const start = text.indexOf(`[${header}]`);
  if (start < 0) return null;
  const rest = text.slice(start + header.length + 2);
  const next = rest.search(/^\[/m);
  return next < 0 ? rest : rest.slice(0, next);
};

/** Every text file under `folder` by its path, to see which one a save wrote. */
function snapshot(folder) {
  const files = new Map();
  const visit = (dir) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const file = path.join(dir, entry.name);
      if (entry.isDirectory()) visit(file);
      else if (statSync(file).size < 200_000 && !/\.(sqlite3|wasm|png|lock|holder)/.test(entry.name) && !/-(shm|wal)$/.test(entry.name)) {
        try {
          files.set(path.relative(folder, file), readFileSync(file, "utf8"));
        } catch {
          // A file the host holds open.
        }
      }
    }
  };
  visit(folder);
  return files;
}
const changedSince = (before, after) => [...after].filter(([name, text]) => before.get(name) !== text).map(([name, text]) => ({ name, text }));

let browser;
let owned = false;
const pages = [];
/** A page of the app on the host, its key admitted and marked as the owner's device, with Edge's console and network recorded. */
async function openApp({ blocked = [] } = {}) {
  browser ??= await startBrowser(browserProgram, { width: 1280, height: 800 });
  const page = await browser.open(null);
  const net = { navigation: 0, requests: new Map(), refused: [], failed: [] };
  page.net = net;
  page.socket.addEventListener("message", (event) => {
    const { method, params } = JSON.parse(event.data);
    if (method === "Network.requestWillBeSent") net.requests.set(params.requestId, { url: params.request.url, start: params.wallTime * 1000, mono: params.timestamp });
    if (method === "Network.responseReceived") Object.assign(net.requests.get(params.requestId) ?? {}, { status: params.response.status, headers: Object.fromEntries(Object.entries(params.response.headers).map(([key, value]) => [key.toLowerCase(), value])), type: params.type });
    if (method === "Network.loadingFinished") {
      const request = net.requests.get(params.requestId);
      if (request) Object.assign(request, { wire: params.encodedDataLength, end: request.start + (params.timestamp - request.mono) * 1000 });
    }
    if (method === "Network.loadingFailed") net.failed.push(`${net.requests.get(params.requestId)?.url ?? params.requestId} ${params.errorText}`);
  });
  await page.call("Page.addScriptToEvaluateOnNewDocument", { source: "window.addEventListener('flutter-first-frame', () => { window.__firstFrameAt = Date.now(); }, { capture: true, once: true });" });
  if (blocked.length) await page.call("Network.setBlockedURLs", { urls: blocked });
  // Every load fetches what it needs: the module's size on the wire and when it is asked for are what a first visit sees.
  await page.call("Network.setCacheDisabled", { cacheDisabled: true });
  if (!owned) {
    await page.call("Page.navigate", { url: `${webUrl}/` });
    await waitFor("the host to admit the page's key", () => admitted.length > 0, 60_000);
    execFileSync(hostProgram, ["own", admitted.at(-1)], { env, encoding: "utf8" });
    owned = true;
    // What the first load was still fetching (the module, after its first frame) would count as the next load's: it is ended first.
    await page.call("Page.navigate", { url: "about:blank" });
    await sleep(1000);
  }
  net.requests.clear();
  net.navigation = Date.now();
  await page.call("Page.navigate", { url: `${webUrl}/` });
  await waitFor("Flutter's view", () => page.run("Boolean(document.querySelector('flutter-view, flt-glass-pane'))"), 60_000);
  net.view = Date.now();
  await waitFor("the first frame", () => page.run("window.__firstFrameAt ?? null"), 60_000);
  net.frame = await page.run("window.__firstFrameAt");
  await appReady(page);
  pages.push(page);
  return page;
}

const pointer = async (page, x, y) => {
  for (const type of ["mouseMoved", "mousePressed", "mouseReleased"]) {
    await page.call("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: type === "mousePressed" ? 1 : 0, clickCount: 1 });
  }
};
const wheel = (page, x, y, deltaY) => page.call("Input.dispatchMouseEvent", { type: "mouseWheel", x, y, deltaX: 0, deltaY });
const picture = async (page, name) => {
  if (shots) writeFileSync(path.join(shots, `${name}.png`), Buffer.from((await page.call("Page.captureScreenshot", { format: "png" })).data, "base64"));
};

/** The labelled nodes of the accessibility tree with their boxes and states. */
const nodes = (page) => page.run(`[...document.querySelectorAll('flt-semantics')].map((node) => {
  const rect = node.getBoundingClientRect();
  const words = (node.getAttribute('aria-label') || [...node.childNodes].filter((child) => child.nodeType === 3 || child.tagName === 'SPAN').map((child) => child.textContent).join('')).trim();
  return { words, x: rect.x, y: rect.y, width: rect.width, height: rect.height, role: node.getAttribute('role') || '', checked: node.getAttribute('aria-checked'), pressed: node.getAttribute('aria-pressed') };
}).filter((node) => node.words)`);
// A button that shares its words with a heading (a dialog's title and its button) is the one that is pressed, and the one in front is the last drawn.
const nodeNamed = async (page, label) => {
  const named = (await nodes(page)).filter((node) => node.words === label || node.words.split("\n").includes(label));
  return named.filter((node) => node.role === "button").at(-1) ?? named[0];
};

/** Scrolls what is under (x, y) until the control named `label` is inside the window, then returns it. */
async function reveal(page, label, at = [800, 450]) {
  for (let step = 0; step < 30; step++) {
    const node = await nodeNamed(page, label);
    if (node && node.y >= 70 && node.y + node.height <= 790) return node;
    const toward = node && node.y < 90 ? -300 : 300;
    await wheel(page, at[0], at[1], toward);
    await sleep(250);
  }
  throw new Error(`the control ${JSON.stringify(label)} did not come into view; the screen says ${JSON.stringify((await said(page)).slice(0, 40))}`);
}
const pressing = async (page, label, at) => {
  const node = await reveal(page, label, at);
  // The place a screen reader is told of is wider than a switch or a header that answers the mouse, and a browser may give a press to what is
  // drawn under the pointer (Firefox always, the others when the button is up late): the press goes near its start, where the control is.
  await pointer(page, node.x + Math.min(25, node.width / 2), node.y + node.height / 2);
  await sleep(500);
};
/** The full label of the text field whose first line (without " (required)") is `name`. */
const fieldNamed = async (page, name) => {
  const found = (await fields(page)).find((label) => label && label.split("\n")[0].replace(/ \(required\)$/, "") === name);
  if (!found) throw new Error(`no field ${JSON.stringify(name)}; the fields are ${JSON.stringify(await fields(page))}`);
  return found;
};
async function typing(page, name, text, at = [800, 450]) {
  const where = (label) => `(() => { const node = [...document.querySelectorAll('input[data-semantics-role=text-field], textarea[data-semantics-role=text-field]')].find((n) => n.getAttribute('aria-label') === ${JSON.stringify(label)}); if (!node) return null; const r = node.getBoundingClientRect(); return { y: r.y, height: r.height }; })()`;
  let label;
  for (let step = 0; step < 30; step++) {
    // A list draws what is near the window only, so a field far below is found by scrolling toward it.
    label = (await fields(page)).find((each) => each && each.split("\n")[0].replace(/ \(required\)$/, "") === name);
    const box = label ? await page.run(where(label)) : null;
    if (box && box.y >= 70 && box.y + box.height <= 760) break;
    await wheel(page, at[0], at[1], box && box.y < 70 ? -300 : 300);
    await sleep(250);
    label = null;
  }
  if (!label) throw new Error(`no field ${JSON.stringify(name)}; the fields are ${JSON.stringify(await fields(page))}`);
  await typeInto(page, label, text).catch(async (error) => {
    throw new Error(`${error.message}; the fields are ${JSON.stringify(await fields(page))}, the focus is in ${JSON.stringify(await page.run("[document.activeElement.tagName, document.activeElement.getAttribute('aria-label'), document.activeElement.value]"))}`);
  });
}
const settingsButton = [28, 720];
async function openSettings(page, section) {
  await pointer(page, ...settingsButton);
  await waitFor("Settings", async () => ((await fields(page)).includes("Search settings") ? true : null), 20_000);
  if (section) {
    await pressing(page, section, [187, 500]);
    await sleep(800);
  }
}
async function seeing(page, text, ms = 20_000) {
  await waitFor(`the screen to say ${JSON.stringify(text)}`, async () => ((await sayingText(page)).includes(text) ? true : null), ms).catch(async (error) => {
    throw new Error(`${error.message}; it says ${JSON.stringify((await said(page)).slice(0, 60)).slice(0, 700)}`);
  });
}
/** Waits for a dialog named `title`: a node with the role dialog and that aria-label, and an h2 with the same words. */
async function dialogNamed(page, title, ms = 20_000) {
  const named = `(() => { const title = ${JSON.stringify(title)}; const dialog = [...document.querySelectorAll('[role=dialog]')].some((n) => (n.getAttribute('aria-label') || '').trim() === title); const heading = [...document.querySelectorAll('h2')].some((n) => n.textContent.trim() === title); return dialog && heading; })()`;
  await waitFor(`a dialog named ${JSON.stringify(title)}`, async () => ((await page.run(named)) ? true : null), ms).catch(async (error) => {
    throw new Error(`${error.message}; the dialogs are ${JSON.stringify(await page.run("[...document.querySelectorAll('[role=dialog]')].map((n) => n.getAttribute('aria-label'))").catch(() => "?"))}`);
  });
}
const closeDialog = async (page) => {
  await pressing(page, "Cancel");
  await sleep(500);
};

// ---- start ----------------------------------------------------------------------------------------------------------------------

let webUrl;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log(`FAILED: the run took too long, at: ${lastCall()}`);
  process.exit(1);
}, 900_000);
try {
  while (!webUrl) {
    const line = (await hostSaid.next()).value;
    if (line === undefined) throw new Error("the host ended before it named the site");
    webUrl = JSON.parse(line).web;
  }

  // ---- the module and the first form ------------------------------------------------------------------------------------------
  const first = await openApp();
  let firstForm;
  await check("the module is fetched after the first frame, and the first form draws once it has", async () => {
    // A request the browser made and dropped before an answer (a redirect-less duplicate it sends for a script's fetch) has no status.
    const wasmOf = () => [...first.net.requests.values()].filter((request) => /guatiao[^/]*\.wasm$/.test(new URL(request.url).pathname) && request.status !== undefined);
    const clicked = Date.now();
    await pointer(first, ...settingsButton);
    await seeing(first, "Keep this computer awake while a turn runs", 30_000);
    firstForm = Date.now();
    await waitFor("the module's request to finish", () => wasmOf().length && wasmOf().every((request) => request.end !== undefined), 10_000).catch(() => {
      throw new Error(`the module's requests are ${JSON.stringify([...first.net.requests.values()].filter((request) => /guatiao/.test(request.url)).map((request) => ({ url: request.url, status: request.status, end: request.end })))}`);
    });
    const [module] = wasmOf();
    expect(module.status === 200, `the module answered ${module.status}`);
    numbers.module = {
      address: new URL(module.url).pathname,
      requestedMsAfterFirstFrame: Math.round(module.start - first.net.frame),
      requestedMsAfterClickOnSettings: Math.round(module.start - clicked),
      finishedMsAfterRequest: Math.round(module.end - module.start),
      wireBytes: module.wire,
      encoding: module.headers["content-encoding"] ?? "none",
      length: module.headers["content-length"] ?? null,
      firstFrameMsAfterNavigation: first.net.frame - first.net.navigation,
      firstFormMsAfterClickOnSettings: firstForm - clicked,
      firstFormMsAfterModuleFinished: Math.round(firstForm - module.end),
    };
    // The page's own program is all there before the module is asked for, so the two do not share the connection (the parts of it that
    // a section loads when it is first opened come later, as they are used).
    const scripts = [...first.net.requests.values()].filter((request) => /\/main\.dart[^/.]*\.[0-9a-f]+\.js$|\/main\.dart\.js$/.test(new URL(request.url).pathname));
    expect(scripts.length > 0 && scripts.every((request) => request.end <= module.start), `the module was asked for while ${scripts.filter((request) => request.end > module.start).map((request) => `${new URL(request.url).pathname} (${Math.round(request.end - module.start)} ms after)`)} was still arriving`);
    numbers.module.scriptsFinishedMsBeforeRequest = Math.round(module.start - Math.max(...scripts.map((request) => request.end)));
    expect(first.net.failed.length === 0, `requests failed: ${first.net.failed.join("; ")}`);
    await picture(first, "general-power");
  });

  // ---- an optional switch (General, Power) ------------------------------------------------------------------------------------
  await check("the optional switch of General's Power form is saved as it was set", async () => {
    const before = snapshot(work);
    const label = "Keep this computer awake while a turn runs";
    const switchBefore = await nodeNamed(first, label);
    expect(switchBefore, "no switch");
    await pressing(first, label);
    const switchAfter = await nodeNamed(first, label);
    expect(switchAfter.checked !== switchBefore.checked, `the switch did not change (${switchBefore.checked} -> ${switchAfter.checked})`);
    await pressing(first, "Save");
    await waitFor("the host to write the setting", () => changedSince(before, snapshot(work)).some((file) => file.name === "canoa.cfg"), 15_000);
    const written = changedSince(before, snapshot(work)).find((file) => file.name === "canoa.cfg").text;
    numbers.power = written.split("\n").filter((line) => /awake/i.test(line));
    expect(/awake\s*=\s*true/.test(written), `canoa.cfg does not say awake = true: ${JSON.stringify(numbers.power)}`);
  });

  // ---- a notifier: a text that is needed, one that is not, a secret, a switch and a number with limits ----------------------------
  await check("a notifier's form refuses what is wrong at the field, and writes exactly what was typed", async () => {
    await openSettings(first, "Notifications");
    await pressing(first, "Add notifier");
    // The dialog is caney's and is named by its title: the dialog's own aria-label, and an h2 in it.
    await dialogNamed(first, "Add a notifier");
    await seeing(first, "Sends each notice");
    await pressing(first, "Kind");
    await pressing(first, "Phone (ntfy)");
    await typing(first, "Name", "phone");
    // A needed text left empty.
    await pressing(first, "Add");
    await sleep(700);
    const refusedEmpty = (await said(first)).filter((line) => /require|need|fill|enter a value|empty|missing/i.test(line));
    numbers.emptyNeeded = refusedEmpty;
    expect(refusedEmpty.length > 0, `an empty needed Topic was not refused at the field; the dialog says ${JSON.stringify((await said(first)).slice(-12))}`);
    numbers.topicAfterRefusal = await first.run(`(() => { const node = [...document.querySelectorAll('input[data-semantics-role=text-field]')].find((n) => (n.getAttribute('aria-label') || '').startsWith('Topic')); return node ? { label: node.getAttribute('aria-label'), invalid: node.getAttribute('aria-invalid'), described: node.getAttribute('aria-describedby'), description: node.getAttribute('aria-description') } : null; })()`);
    expect(!configText().includes("[notifications.notifiers.phone]"), "an empty topic was written");
    await picture(first, "notifier-refused-empty");
    await typing(first, "Topic", "ana-alerts", [640, 450]);
    await typing(first, "Server", "http://127.0.0.1:9", [640, 450]);
    await typing(first, "Token", "tk_ana_secret", [640, 450]);
    // The switch is at the edge of what the dialog shows, where a press misses it.
    await wheel(first, 640, 450, 300);
    await sleep(300);
    await pressing(first, "Redact", [640, 450]);
    // Firefox clicks what is drawn under the pointer, and the row is below what the dialog shows until it is scrolled.
    for (let tries = 0; tries < 4 && !(await fields(first)).some((label) => label?.startsWith("Time to answer")); tries++) {
      await wheel(first, 640, 450, 300);
      await pressing(first, "Advanced", [640, 450]);
      await sleep(500);
    }
    await typing(first, "Time to answer", "12", [640, 450]);
    await pressing(first, "Add");
    await waitFor("the notifier in canoa.cfg", () => configText().includes("[notifications.notifiers.phone]"), 15_000);
    const written = configText();
    numbers.notifier = `${tableOf(written, "notifications.notifiers.phone")}${tableOf(written, "notifications.notifiers.phone.settings")}`;
    for (const wanted of ["ntfy", "ana-alerts", "http://127.0.0.1:9", "12"]) expect(numbers.notifier.includes(wanted), `canoa.cfg lacks ${wanted}: ${numbers.notifier}`);
    expect(/redact\s*=\s*true/.test(numbers.notifier), `the Redact choice was not written as true: ${numbers.notifier}`);
    expect(!written.includes("[redacted]"), "[redacted] was written");
    expect(!written.includes("tk_ana_secret"), "the token's text was written to canoa.cfg");
  });

  // ---- an exporter: a number with limits and a text that may be left empty ----------------------------------------------------------
  await check("a number below its limit is refused at the field, and the exporter is written as typed", async () => {
    await openSettings(first, "Telemetry");
    await pressing(first, "Add exporter", [800, 450]);
    await seeing(first, "Where it sends");
    await typing(first, "Name", "ana-files", [640, 450]);
    await typing(first, "Keep days", "0", [640, 450]);
    await pressing(first, "Add exporter", [640, 450]);
    await sleep(700);
    numbers.keepDaysZero = await first.run(`(() => { const node = [...document.querySelectorAll('input[data-semantics-role=text-field]')].find((n) => (n.getAttribute('aria-label') || '').startsWith('Keep days')); return node ? node.getAttribute('aria-description') : null; })()`);
    expect(/least 1|at least/.test(numbers.keepDaysZero ?? ""), `the field does not say its limit: ${numbers.keepDaysZero}`);
    expect(!/\[host\.telemetry\.exporters/.test(configText()), "0 days was written");
    expect((await sayingText(first)).includes("Where it sends"), "the dialog closed on 0 days");
    await picture(first, "exporter-refused-limit");
    await typing(first, "Keep days", "7", [640, 450]);
    await typing(first, "Folder", "D:/ana/telemetry", [640, 450]);
    await pressing(first, "Add exporter", [640, 450]);
    await waitFor("the exporter in canoa.cfg", () => /\[host\.telemetry\.exporters\.ana-files\]/.test(configText()), 15_000);
    numbers.exporter = `${tableOf(configText(), "host.telemetry.exporters.ana-files")}${tableOf(configText(), "host.telemetry.exporters.ana-files.settings")}`;
    for (const wanted of ["7", "D:/ana/telemetry"]) expect(numbers.exporter.includes(wanted), `canoa.cfg lacks ${wanted}: ${numbers.exporter}`);
    expect(!configText().includes("[redacted]"), "[redacted] was written");
  });

  // ---- a mailbox: a password the host holds, left alone --------------------------------------------------------------------------
  await check("a mailbox's password is kept by the host, and editing the mailbox without touching it keeps it and writes no placeholder", async () => {
    await openSettings(first, "Mail");
    await seeing(first, "Add mailbox");
    expect(!(await sayingText(first)).includes("its schema is not a schema of an object"), "the Mail page says its schema is not a schema of an object");
    await pressing(first, "Add mailbox");
    await seeing(first, "Add mailbox");
    await typing(first, "Name", "ana");
    await typing(first, "Server", "https://mail.example.com/EWS/Exchange.asmx", [640, 450]);
    await typing(first, "Email address", "ana@example.com", [640, 450]);
    await typing(first, "User name", "EXAMPLE\\ana", [640, 450]);
    await typing(first, "Password", "pw_ana_secret", [640, 450]);
    await pressing(first, "Add");
    await waitFor("the mailbox in canoa.cfg", () => /\[host\.services\.mail\.accounts\.ana\]/.test(configText()), 15_000);
    const written = tableOf(configText(), "host.services.mail.accounts.ana");
    numbers.mailbox = written;
    for (const wanted of ["ews", "https://mail.example.com/EWS/Exchange.asmx", "ana@example.com"]) expect(written.includes(wanted), `canoa.cfg lacks ${wanted}: ${written}`);
    expect(/user\s*=\s*(?:'EXAMPLE\\ana'|"EXAMPLE\\\\ana")/.test(written), `the user name is not EXAMPLE\\ana: ${written}`);
    expect(!configText().includes("pw_ana_secret") && !configText().includes("[redacted]"), "a password or a placeholder was written to canoa.cfg");
    await picture(first, "mail-added");
    const before = configText();
    await pressing(first, "Edit");
    await seeing(first, "Leave a secret empty to keep the one saved");
    await picture(first, "mail-edit");
    await pressing(first, "Save");
    await sleep(1500);
    expect(configText() === before, `editing without a change rewrote canoa.cfg:\n${before}\n----\n${configText()}`);
    expect(!configText().includes("[redacted]"), "[redacted] was written");
    expect((await sayingText(first)).includes("password stored"), "the mailbox no longer says its password is stored");
  });

  // ---- a profile: a list of texts and a list of entries -------------------------------------------------------------------------------
  await check("a profile's list of texts and list of entries are saved as typed, shown again unchanged and saved again as they were", async () => {
    await openSettings(first, "Profiles");
    await pressing(first, "Edit");
    await seeing(first, "Edit default");
    const before = snapshot(work);
    await typing(first, "Hosts that go direct", "localhost\n*.example.com\n10.0.0.1", [800, 450]);
    await pressing(first, "Add to Hosts that get a client certificate", [800, 450]);
    await typing(first, "Hosts", "*.example.com", [800, 450]);
    await picture(first, "profile-network");
    await pressing(first, "Save", [800, 450]);
    await waitFor("the profile to be written", () => changedSince(before, snapshot(work)).some((file) => /example\.com/.test(file.text)), 15_000);
    const wrote = changedSince(before, snapshot(work)).filter((file) => /example\.com/.test(file.text));
    expect(wrote.length === 1, `the files written are ${JSON.stringify(changedSince(before, snapshot(work)).map((file) => file.name))}`);
    numbers.profile = { file: wrote[0].name, text: wrote[0].text.slice(0, 600) };
    for (const wanted of ["localhost", "*.example.com", "10.0.0.1"]) expect(wrote[0].text.includes(wanted), `the profile lacks ${wanted}: ${wrote[0].text}`);
    expect(!wrote[0].text.includes("[redacted]"), "[redacted] was written");
    // Open it again and save it again: nothing changes.
    // Firefox keeps the places of what the form it closed had moved when the list is drawn again, so the page is made again first.
    if (firefox) {
      await pressing(first, "Appearance", [187, 500]);
      await pressing(first, "Profiles", [187, 500]);
    }
    await pressing(first, "Edit", [800, 450]);
    await seeing(first, "Edit default");
    const again = snapshot(work);
    await pressing(first, "Save", [800, 450]);
    await sleep(1500);
    const after = snapshot(work);
    expect(after.get(wrote[0].name) === again.get(wrote[0].name), `saving the loaded profile again changed it:\n${again.get(wrote[0].name)}\n----\n${after.get(wrote[0].name)}`);
  });

  // ---- the module's address blocked --------------------------------------------------------------------------------------------------
  await check("with the module's address blocked a form says in words that it cannot be drawn, and draws once the address answers", async () => {
    const page = await openApp({ blocked: ["*guatiao*"] });
    await pointer(page, ...settingsButton);
    await seeing(page, "could not load the part that draws these settings", 30_000);
    numbers.blockedWords = (await said(page)).filter((line) => /draws these settings/.test(line));
    await picture(page, "module-blocked");
    expect(numbers.blockedWords.some((line) => /Reload the page/.test(line)), `the words do not say what to do: ${numbers.blockedWords}`);
    await page.call("Network.setBlockedURLs", { urls: [] });
    await pressing(page, "Appearance", [187, 500]);
    await sleep(1000);
    await pressing(page, "General", [187, 500]);
    await seeing(page, "Keep this computer awake while a turn runs", 30_000);
    await picture(page, "module-unblocked");
  });

  exitCode = results.every((line) => line.startsWith("ok")) ? 0 : 1;
  console.log(`numbers: ${JSON.stringify(numbers, null, 1)}`);
} catch (error) {
  console.log(`FAILED: ${error.stack ?? error.message}`);
} finally {
  clearTimeout(watchdog);
  for (const page of pages) {
    try {
      page.close();
    } catch {
      // Already closed.
    }
  }
  await browser?.close();
  host.stdin.end();
  await sleep(1500);
  host.kill();
  if (exitCode !== 0 && process.env.CANOA_E2E_KEEP !== "1") console.log(`host log: ${hostLines.filter((line) => /WARN|ERROR/.test(line)).slice(-10).join("\n")}`);
  rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
}
console.log(exitCode === 0 ? "PASSED" : "FAILED");
process.exit(exitCode);
