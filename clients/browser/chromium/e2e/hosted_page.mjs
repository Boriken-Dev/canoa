// End-to-end checks for the web app served by `canoa portal`, driven in headless Chromium through Flutter's accessibility tree:
//
// 1. A chat with no workspace chosen sends its first message: the host makes a scratch folder inside the entry's working roots,
//    the scripted agent answers, and nothing asks for a folder. Read the folder on the host's disk.
// 2. One row for each live entry: with one entry running, the list of agents (and of hosts) shows it once, before and after a
//    reload, and after the host was stopped and started.
// 3. Pairing for the first time by the unmodified web client through the portal: a fresh browser profile with no key signs in and
//    reaches the control channel by the method the host is served with (Noise, unless CANOA_E2E_METHOD says webcrypto); with
//    CANOA_E2E_PEERS_CMD the host lists its key of that method as accepted, once, and none of the other method; a second
//    profile is another key.
// 4. A file chosen with the real file picker (answered through CDP, `Page.setInterceptFileChooserDialog`) arrives at the agent
//    whole, under the page policy the portal sends as shipped: no request is refused by it (watch `Log` and `Audits` for CSP
//    reports), text and a picture.
//
//   CANOA_E2E_BROWSER=path/to/chrome CANOA_E2E_PORTAL=http://localhost:PORT CANOA_E2E_USER=name CANOA_E2E_PASSWORD=secret \
//   CANOA_E2E_ROOT=/home/name/projects CANOA_E2E_STOP_HOST="..." CANOA_E2E_START_HOST="..." \
//   [CANOA_E2E_ENTRY=scripted] [CANOA_E2E_PEERS_CMD="..."] [CANOA_E2E_AGENT_LOG=/path/to/stdin.jsonl] \
//   [CANOA_E2E_METHOD=noise|webcrypto] [CANOA_E2E_REPEATS=3] node e2e/hosted_page.mjs
//
// The password is read from the environment and never printed.
import { execSync, spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { deflateSync } from "node:zlib";

import { lastCall, Session } from "./cdp.mjs";
import { appReady, press, said, sayingText, seeing, seeingField, signInByPassword } from "./signin_app.mjs";

const need = (name) => {
  const value = process.env[name];
  if (!value) throw new Error(`set ${name}`);
  return value;
};
const browser = need("CANOA_E2E_BROWSER");
const portal = need("CANOA_E2E_PORTAL");
const user = need("CANOA_E2E_USER");
const password = need("CANOA_E2E_PASSWORD");
const workingRoot = need("CANOA_E2E_ROOT");
const stopHost = need("CANOA_E2E_STOP_HOST");
const startHost = need("CANOA_E2E_START_HOST");
const entry = process.env.CANOA_E2E_ENTRY ?? "scripted";
const peersCmd = process.env.CANOA_E2E_PEERS_CMD;
const agentLog = process.env.CANOA_E2E_AGENT_LOG;
const method = process.env.CANOA_E2E_METHOD ?? "noise";
if (!["noise", "webcrypto"].includes(method)) throw new Error(`CANOA_E2E_METHOD is noise or webcrypto, not ${method}`);
const repeats = Number(process.env.CANOA_E2E_REPEATS ?? "3");

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const work = mkdtempSync(path.join(tmpdir(), "canoa-hosted-page-e2e-"));
const results = [];
// What the page under test says, for the report of a failed step.
let onScreen = null;

async function check(name, run) {
  const before = results.length;
  try {
    await run();
    results.push(`ok   ${name}`);
  } catch (error) {
    results.push(`FAIL ${name}: ${String(error.stack ?? error.message).slice(0, 900)}`);
    const words = await onScreen?.().catch(() => null);
    if (words) results.push(`     on the screen: ${words.join(" | ").slice(0, 1500)}`);
  }
  for (const line of results.slice(before)) console.log(line);
}

async function waitFor(what, test, ms = 30_000) {
  const until = Date.now() + ms;
  for (;;) {
    let value;
    try {
      value = await test();
    } catch {
      value = null;
    }
    if (value) return value;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(200);
  }
}

const RECORD = `window.__refused = [];
  document.addEventListener("securitypolicyviolation", (event) => window.__refused.push(event.violatedDirective + " " + event.blockedURI));`;

const browsers = [];
async function launchProfile(tag) {
  const profile = mkdtempSync(path.join(work, `profile-${tag}-`));
  const child = spawn(browser, [
    "--headless=new", "--mute-audio", `--user-data-dir=${profile}`, "--remote-debugging-port=0", "--no-first-run", "--no-default-browser-check",
    "--window-size=1280,800", "about:blank",
  ], { stdio: "ignore" });
  const handle = { child, profile, sessions: [] };
  browsers.push(handle);
  const debug = await waitFor(`the browser (${tag})`, () => {
    try {
      return readFileSync(path.join(profile, "DevToolsActivePort"), "utf8").split("\n")[0];
    } catch {
      return null;
    }
  });
  handle.open = async (url) => {
    const made = await (await fetch(`http://127.0.0.1:${debug}/json/new?about:blank`, { method: "PUT" })).json();
    const page = new Session(made.webSocketDebuggerUrl);
    handle.sessions.push(page);
    const closeSocket = page.close.bind(page);
    page.close = () => {
      closeSocket();
      fetch(`http://127.0.0.1:${debug}/json/close/${made.id}`).catch(() => {});
    };
    page.requests = [];
    page.sockets = [];
    page.statuses = [];
    page.cspReports = [];
    page.socket.addEventListener("message", (event) => {
      const message = JSON.parse(event.data);
      if (message.method === "Network.requestWillBeSent") page.requests.push(`${message.params.request.method} ${new URL(message.params.request.url).pathname}`);
      if (message.method === "Network.responseReceived") page.statuses.push(`${new URL(message.params.response.url).pathname} ${message.params.response.status}`);
      if (message.method === "Network.webSocketCreated") page.sockets.push(new URL(message.params.url).pathname);
      if (message.method === "Log.entryAdded") {
        const { source, level, text } = message.params.entry;
        if (source === "security" || /content security policy|violates the following|refused to/i.test(text)) {
          page.cspReports.push(`Log(${source}/${level}): ${text}`);
        }
      }
      if (message.method === "Audits.issueAdded") {
        const { code, details } = message.params.issue;
        if (code === "ContentSecurityPolicyIssue") {
          page.cspReports.push(`Audits(${code}): ${JSON.stringify(details?.contentSecurityPolicyIssueDetails ?? details)}`);
        }
      }
    });
    await page.call("Page.enable");
    await page.call("DOM.enable");
    await page.call("Network.enable");
    await page.call("Runtime.enable");
    await page.call("Log.enable");
    await page.call("Audits.enable");
    await page.call("Page.addScriptToEvaluateOnNewDocument", { source: RECORD });
    await page.call("Page.navigate", { url });
    return page;
  };
  handle.close = async () => {
    for (const page of handle.sessions) {
      try {
        page.close();
      } catch {}
    }
    child.kill();
    await sleep(800);
  };
  return handle;
}

const pointer = async (page, x, y) => {
  for (const type of ["mouseMoved", "mousePressed", "mouseReleased"]) {
    await page.call("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: type === "mousePressed" ? 1 : 0, clickCount: 1 });
  }
};

async function signInAndOpenApp(page) {
  await appReady(page);
  await seeingField(page, "Account");
  await signInByPassword(page, user, password);
  await waitFor("the portal session", async () => (await page.run(`fetch('/portal/session').then((r) => r.status)`).catch(() => 0)) === 200, 60_000);
  await waitFor("the app's own screen", async () => {
    try {
      return (await page.run("Boolean(document.querySelector('flutter-view, flt-glass-pane'))")) && !(await page.run("document.querySelector('input[aria-label=Account]')"));
    } catch {
      return false;
    }
  }, 60_000);
  await appReady(page);
  await waitFor("the app's main shell", async () => {
    const text = await sayingText(page);
    return text.includes(`Signed in as ${user}`) || text.includes(`Message ${entry}`);
  }, 60_000);
}

async function waitComposer(page) {
  return waitFor("the composer text field", () => page.run(`(() => {
    const fields = [...document.querySelectorAll('input[data-semantics-role=text-field], textarea[data-semantics-role=text-field]')];
    const field = fields.find((node) => {
      const label = node.getAttribute('aria-label') || node.getAttribute('placeholder') || '';
      const rect = node.getBoundingClientRect();
      return label.startsWith('Message ') && rect.width > 0 && rect.height > 0;
    });
    if (!field) return null;
    const rect = field.getBoundingClientRect();
    return { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2, label: field.getAttribute('aria-label') || field.getAttribute('placeholder') };
  })()`), 30_000);
}

async function typeComposerAndSend(page, text) {
  for (let attempt = 0; attempt < 4; attempt++) {
    const box = await waitComposer(page);
    await pointer(page, box.x, box.y);
    await waitFor("the composer to hold focus", () => page.run(`(() => {
      const el = document.activeElement;
      if (!el) return false;
      const label = el.getAttribute('aria-label') || el.getAttribute('placeholder') || '';
      return label.startsWith('Message ');
    })()`), 5_000);
    await page.run("document.activeElement.select()");
    await page.call("Input.insertText", { text });
    await sleep(200);
    if ((await page.run("document.activeElement.value")) === text) {
      await press(page, "Send");
      return;
    }
  }
  throw new Error("the composer field did not take its text");
}

// An open picker hides the rest of the page from the next step. It takes the keyboard a moment after it is drawn, so an Escape
// sent at once can be lost: it is sent until the picker is gone.
async function closePicker(page) {
  let sent = 0;
  await waitFor("the picker closed by Escape", async () => {
    if (!(await said(page)).includes("Favourites")) return true;
    sent += 1;
    for (const type of ["keyDown", "keyUp"]) {
      await page.call("Input.dispatchKeyEvent", { type, key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 });
    }
    await sleep(300);
    return false;
  }, 5_000);
  if (sent > 1) console.log(`     the picker took ${sent} Escapes`);
}

async function startFreshChat(page) {
  await press(page, "New session");
  await waitComposer(page);
}

async function allText(page) {
  return page.run(`[...document.querySelectorAll('flt-semantics, input, textarea')].map((node) => {
    if (node.tagName === 'INPUT' || node.tagName === 'TEXTAREA') return (node.value || node.getAttribute('aria-label') || '').trim();
    return (node.getAttribute('aria-label') || [...node.childNodes].filter((c) => c.nodeType === 3 || c.tagName === 'SPAN').map((c) => c.textContent).join('')).trim();
  }).filter(Boolean)`).then((lines) => lines.flatMap((l) => l.split('\n').map((s) => s.trim()).filter(Boolean)));
}

async function debugSemantics(page) {
  return page.run(`(() => {
    const childText = (node) => [...node.childNodes].filter((c) => c.nodeType === 3 || c.tagName === 'SPAN').map((c) => c.textContent).join('');
    return JSON.stringify([...document.querySelectorAll('flt-semantics, input, textarea')].map((n) => ({
      tag: n.tagName,
      role: n.getAttribute('role') || '',
      rect: (() => { const r = n.getBoundingClientRect(); return [Math.round(r.x), Math.round(r.y), Math.round(r.width), Math.round(r.height)]; })(),
      val: (n.value || n.getAttribute('aria-label') || childText(n)).trim().slice(0, 120)
    })).filter((x) => x.val));
  })()`).catch(() => "?");
}

// The id of the page's key of the method the host is served with. A page may also make a key of the other method, which the host
// must not have taken.
async function pairedKey(page, name) {
  const host = await page.run("fetch('/canoa.cfg').then((answer) => answer.text())");
  const served = /^\s*"?method"?\s*[:=]\s*"(\w+)"/m.exec(host)?.[1];
  if (served !== method) throw new Error(`the host is served with ${served}, not ${method}`);
  const keys = await peerKeys(page);
  const other = method === "noise" ? "webcrypto" : "noise";
  if (!keys[method]?.startsWith("sha256:")) throw new Error(`${name} has no ${method} key: ${JSON.stringify(keys)}`);
  const accepted = (key) => listHostPeers()?.filter((line) => line.includes(key) && line.includes("accepted")).length;
  const taken = accepted(keys[method]);
  if (taken !== undefined && taken !== 1) throw new Error(`the host accepted ${name}'s ${method} key ${taken} times`);
  if (keys[other] && accepted(keys[other])) throw new Error(`the host accepted ${name}'s ${other} key, not only its ${method} one`);
  return keys[method];
}

async function peerKeys(page) {
  return page.run(`(async () => {
    const readStore = (dbName) => new Promise((resolve) => {
      try {
        const open = indexedDB.open(dbName, 1);
        open.onupgradeneeded = () => { open.transaction.abort(); };
        open.onsuccess = () => {
          const db = open.result;
          if (!db.objectStoreNames.contains('keys')) { db.close(); return resolve(null); }
          const req = db.transaction('keys', 'readonly').objectStore('keys').get('default');
          req.onsuccess = () => { db.close(); resolve(req.result?.peerId ?? null); };
          req.onerror = () => { db.close(); resolve(null); };
        };
        open.onerror = () => resolve(null);
      } catch { resolve(null); }
    });
    return { noise: await readStore('dev.boriken.canoa.peer-noise'), webcrypto: await readStore('dev.boriken.canoa.peer') };
  })()`);
}

async function assertNoCsp(page, label) {
  const domRefused = await page.run("window.__refused").catch(() => []);
  const all = [...page.cspReports, ...domRefused];
  if (all.length) throw new Error(`${label} CSP violations: ${all.join(" | ")}`);
}

// Builds a valid uncompressed/deflated RGBA PNG in pure Node so Step 4 attaches a real picture without external fixtures.
function makePng(width, height, r, g, b, a = 255) {
  const crcTable = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
    crcTable[n] = c >>> 0;
  }
  const crc32 = (buf) => {
    let c = 0xffffffff;
    for (const byte of buf) c = crcTable[(c ^ byte) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const chunk = (type, data) => {
    const head = Buffer.alloc(4);
    head.writeUInt32BE(data.length, 0);
    const kind = Buffer.from(type, "ascii");
    const tail = Buffer.alloc(4);
    tail.writeUInt32BE(crc32(Buffer.concat([kind, data])), 0);
    return Buffer.concat([head, kind, data, tail]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  const raw = Buffer.alloc(height * (1 + width * 4));
  for (let y = 0; y < height; y++) {
    const row = y * (1 + width * 4);
    raw[row] = 0;
    for (let x = 0; x < width; x++) {
      const px = row + 1 + x * 4;
      raw[px] = (r + x) & 0xff;
      raw[px + 1] = (g + y) & 0xff;
      raw[px + 2] = b & 0xff;
      raw[px + 3] = a;
    }
  }
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk("IHDR", ihdr),
    chunk("IDAT", deflateSync(raw)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

function listHostPeers() {
  if (!peersCmd) return null;
  const out = execSync(peersCmd, { encoding: "utf8" });
  return out.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
}

function countExact(lines, wanted) {
  return lines.filter((line) => line === wanted).length;
}

function sliceBetween(lines, start, end) {
  const from = lines.indexOf(start);
  if (from < 0) return null;
  const rest = lines.slice(from + 1);
  const to = end ? rest.indexOf(end) : -1;
  return to < 0 ? rest : rest.slice(0, to);
}

function readAgentPrompts() {
  if (!agentLog) return [];
  try {
    return readFileSync(agentLog, "utf8")
      .split(/\r?\n/)
      .filter(Boolean)
      .map((line) => JSON.parse(line))
      .filter((msg) => msg.method === "session/prompt");
  } catch {
    return [];
  }
}

const escapeRe = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log(`FAILED: timed out at ${lastCall()}`);
  for (const b of browsers) b.child?.kill();
  process.exit(1);
}, 600_000);

try {
  // Primary profile used for Steps 1, 2, 4 (reusing the signed-in session across repeats after Step 3 tests fresh profiles).
  const mainBrowser = await launchProfile("main");
  const mainPage = await mainBrowser.open(`${portal}/`);
  onScreen = () => said(mainPage);
  await signInAndOpenApp(mainPage);
  await waitFor("main profile control channel", () => mainPage.requests.includes("POST /portal/pair") && mainPage.sockets.includes("/portal/ws/control"), 45_000);

  // Step 1: A chat with no workspace chosen sends its first message: the host makes a scratch folder inside the entry's working roots,
  // the scripted agent answers, and nothing asks for a folder. Read the folder on the host's disk.
  const seenScratch = new Set();
  for (let run = 1; run <= repeats; run++) {
    await check(`step 1 (run ${run}/${repeats}): chat with no workspace sends first message, makes scratch folder inside working roots`, async () => {
      await press(mainPage, "Conversations");
      if (run > 1) await startFreshChat(mainPage);
      await waitComposer(mainPage);
      const before = await sayingText(mainPage);
      if (before.includes("Choose a workspace") || before.includes("Choose its workspace")) {
        throw new Error(`unexpected workspace prompt before sending: ${before.slice(0, 400)}`);
      }
      await typeComposerAndSend(mainPage, "Cwd");
      const pattern = new RegExp(`cwd: (${escapeRe(workingRoot)}/Canoa/scratch/app/[A-Za-z0-9-]+)`);
      const matched = await waitFor("scripted agent Cwd answer", async () => {
        const text = await sayingText(mainPage);
        if (/Choose its workspace|Open workspace|folder dialog/i.test(text)) throw new Error(`asked for a folder: ${text}`);
        return text.match(pattern);
      }, 30_000).catch(async (err) => {
        const now = await sayingText(mainPage).catch(() => "?");
        throw new Error(`${err.message}; screen=${JSON.stringify(now.slice(0, 800))}; logs=${JSON.stringify(mainPage.logs.slice(-10))}`);
      });
      const scratchFolder = matched[1];
      if (seenScratch.has(scratchFolder)) throw new Error(`reused scratch folder ${scratchFolder}`);
      seenScratch.add(scratchFolder);
      const st = statSync(scratchFolder);
      if (!st.isDirectory()) throw new Error(`${scratchFolder} is not a directory on disk`);
      if ((st.mode & 0o777) !== 0o700) throw new Error(`${scratchFolder} mode is ${(st.mode & 0o777).toString(8)}, expected 700`);
    });
  }

  // Step 2: One row for each live entry: with one entry running, the list of agents (and of hosts) shows it once,
  // before and after a reload, and after the host was stopped and started.
  async function verifySingleEntryOnce(page, phaseLabel) {
    // 1) Hosts section: one host row ("Serves this page"), and one agent row under "Served agents".
    await press(page, "Hosts");
    await seeing(page, "Hosts of Canoa", 20_000);
    await seeing(page, "Serves this page", 20_000);
    await seeing(page, "Served agents", 20_000);
    let lines = (await said(page)).flatMap((l) => l.split("\n"));
    const hostsBlock = sliceBetween(lines, "Hosts of Canoa", "Environments") ?? lines;
    const hostKindCount = countExact(hostsBlock, "Serves this page");
    if (hostKindCount !== 1) throw new Error(`${phaseLabel}: expected 1 host row ('Serves this page'), got ${hostKindCount}: ${lines.join(" | ")}`);
    const servedBlock = sliceBetween(lines, "Served agents", "Capabilities");
    if (!servedBlock) throw new Error(`${phaseLabel}: missing Served agents block in Hosts`);
    const hostedInHosts = countExact(servedBlock, entry);
    if (hostedInHosts !== 1) throw new Error(`${phaseLabel}: expected ${entry} once under Served agents, got ${hostedInHosts}: ${JSON.stringify(servedBlock)}`);

    // 2) Settings -> Sources: entry appears once under Sources.
    await press(page, "Settings");
    await seeing(page, "Sources", 20_000);
    await press(page, "Sources");
    lines = await waitFor("Sources page in Settings", async () => {
      const current = await allText(page);
      const srcIdx = current.lastIndexOf("Sources");
      const addIdx = srcIdx >= 0 ? current.indexOf("Add a source", srcIdx + 1) : -1;
      return addIdx > srcIdx ? current : null;
    }, 20_000).catch(async (err) => {
      const now = await allText(page).catch(() => []);
      throw new Error(`${err.message}; lines=${JSON.stringify(now.slice(-20))}`);
    });
    const srcIdx = lines.lastIndexOf("Sources");
    const addIdx = lines.indexOf("Add a source", srcIdx + 1);
    const sourcesBlock = srcIdx >= 0 && addIdx > srcIdx ? lines.slice(srcIdx + 1, addIdx) : null;
    if (!sourcesBlock) throw new Error(`${phaseLabel}: missing Sources block in Settings: ${lines.join(" | ")}`);
    const hostedInSources = countExact(sourcesBlock, entry);
    if (hostedInSources !== 1) throw new Error(`${phaseLabel}: expected ${entry} once in Settings -> Sources, got ${hostedInSources}: ${JSON.stringify(sourcesBlock)}`);

    // 3) Composer's source picker (list of agents to start from).
    await press(page, "Conversations");
    await startFreshChat(page);
    await press(page, entry);
    try {
      await seeing(page, "Favourites", 20_000);
      const rawNodes = await said(page);
      const pickerNodes = sliceBetween(rawNodes, "Favourites", "Sources in Settings…");
      if (!pickerNodes) throw new Error(`${phaseLabel}: missing picker list in ${JSON.stringify(rawNodes)}`);
      // Tooltip defaults to displayName on a healthy tile, so one tile's merged semantics label is either `entry` or `entry\nentry`.
      const hostedInPicker = pickerNodes.filter((node) => node === entry || node === `${entry}\n${entry}`).length;
      if (hostedInPicker !== 1 || pickerNodes.length !== 1) {
        throw new Error(`${phaseLabel}: expected ${entry} once in source picker, got ${hostedInPicker} of ${pickerNodes.length}: ${JSON.stringify(pickerNodes)}`);
      }
    } finally {
      await closePicker(page);
    }
  }

  for (let run = 1; run <= repeats; run++) {
    await check(`step 2 (run ${run}/${repeats}): one row for each live entry before reload, after reload, and after host stop/start`, async () => {
      await verifySingleEntryOnce(mainPage, `run ${run} before reload`);

      await mainPage.call("Page.reload");
      await appReady(mainPage);
      await waitFor("app after reload", async () => (await sayingText(mainPage)).includes(`Signed in as ${user}`), 45_000);
      await verifySingleEntryOnce(mainPage, `run ${run} after reload`);

      execSync(stopHost, { stdio: "ignore" });
      execSync(startHost, { stdio: "ignore" });
      await sleep(2000);
      await verifySingleEntryOnce(mainPage, `run ${run} open page after stop/start`);

      await mainPage.call("Page.reload");
      await appReady(mainPage);
      await waitFor("app after stop/start reload", async () => (await sayingText(mainPage)).includes(`Signed in as ${user}`), 45_000);
      await verifySingleEntryOnce(mainPage, `run ${run} reloaded after stop/start`);
    });
  }

  // Step 3: Pairing for the first time by the unmodified web client through the portal:
  // a fresh browser profile with no key signs in and reaches the control channel;
  // its key is then listed as paired, once; a second profile is another key.
  for (let run = 1; run <= repeats; run++) {
    await check(`step 3 (run ${run}/${repeats}): fresh profiles pair by ${method} through portal and list once each as distinct keys`, async () => {
      let b1;
      let b2;
      try {
        b1 = await launchProfile(`p1-r${run}`);
        const p1 = await b1.open(`${portal}/`);
        await signInAndOpenApp(p1);
        await waitFor("p1 pair and control", () => p1.requests.includes("POST /portal/pair") && p1.sockets.filter((s) => s === "/portal/ws/control").length >= 2, 45_000);
        if (p1.requests.filter((r) => r === "POST /portal/pair").length !== 1) throw new Error(`p1 paired ${p1.requests.filter((r) => r === "POST /portal/pair").length} times`);
        const peer1 = await pairedKey(p1, "p1");
        await assertNoCsp(p1, `step3 p1 run ${run}`);

        // Verify listed as paired once in Hosts -> Hosting -> Keys that may connect, and on host disk.
        await press(p1, "Hosts");
        await seeing(p1, "Hosting", 20_000);
        await p1.call("Input.dispatchMouseEvent", { type: "mouseWheel", x: 700, y: 400, deltaX: 0, deltaY: 900 });
        await sleep(400);
        await p1.call("Input.dispatchMouseEvent", { type: "mouseWheel", x: 700, y: 400, deltaX: 0, deltaY: 900 });
        await seeing(p1, "Keys that may connect", 15_000);
        const lines1 = await waitFor("keys list loaded (p1)", async () => {
          const flat = await allText(p1);
          if (flat.some((l) => l.startsWith("Paired") || l.startsWith("Waiting") || l === "No keys yet." || l.startsWith("The keys could not be read"))) {
            return flat;
          }
          return null;
        }, 15_000).catch(async (err) => {
          throw new Error(`${err.message}; dom=${await debugSemantics(p1)}; logs=${JSON.stringify(p1.logs.slice(-12))}`);
        });
        const count1 = countExact(lines1, peer1);
        if (count1 !== 1) throw new Error(`expected peer1 (${peer1}) once in UI, got ${count1}: ${JSON.stringify(lines1)}`);
        if (peersCmd) {
          const disk1 = listHostPeers();
          const diskCount1 = disk1.filter((line) => line.includes(peer1) && line.includes("accepted")).length;
          if (diskCount1 !== 1) throw new Error(`expected peer1 (${peer1}) accepted once on disk, got ${diskCount1}: ${JSON.stringify(disk1)}`);
        }
        await b1.close();
        b1 = null;

        b2 = await launchProfile(`p2-r${run}`);
        const p2 = await b2.open(`${portal}/`);
        await signInAndOpenApp(p2);
        await waitFor("p2 pair and control", () => p2.requests.includes("POST /portal/pair") && p2.sockets.filter((s) => s === "/portal/ws/control").length >= 2, 45_000);
        if (p2.requests.filter((r) => r === "POST /portal/pair").length !== 1) throw new Error(`p2 paired ${p2.requests.filter((r) => r === "POST /portal/pair").length} times`);
        const peer2 = await pairedKey(p2, "p2");
        if (peer2 === peer1) throw new Error(`second profile reused first profile's key ${peer1}`);
        await assertNoCsp(p2, `step3 p2 run ${run}`);

        await press(p2, "Hosts");
        await seeing(p2, "Hosting", 20_000);
        await p2.call("Input.dispatchMouseEvent", { type: "mouseWheel", x: 700, y: 400, deltaX: 0, deltaY: 900 });
        await sleep(400);
        await p2.call("Input.dispatchMouseEvent", { type: "mouseWheel", x: 700, y: 400, deltaX: 0, deltaY: 900 });
        await seeing(p2, "Keys that may connect", 15_000);
        const keysBlock2 = await waitFor("keys list loaded (p2)", async () => {
          const flat = await allText(p2);
          if (flat.some((l) => l.startsWith("Paired") || l.startsWith("Waiting") || l === "No keys yet." || l.startsWith("The keys could not be read"))) {
            return flat;
          }
          return null;
        }, 15_000).catch(async (err) => {
          throw new Error(`${err.message}; dom=${await debugSemantics(p2)}; logs=${JSON.stringify(p2.logs.slice(-12))}`);
        });
        if (countExact(keysBlock2, peer1) !== 1 || countExact(keysBlock2, peer2) !== 1) {
          throw new Error(`expected peer1 & peer2 once each in UI, got: ${JSON.stringify(keysBlock2)}`);
        }
        if (peersCmd) {
          const disk2 = listHostPeers();
          const diskCount1 = disk2.filter((line) => line.includes(peer1) && line.includes("accepted")).length;
          const diskCount2 = disk2.filter((line) => line.includes(peer2) && line.includes("accepted")).length;
          if (diskCount1 !== 1 || diskCount2 !== 1) {
            throw new Error(`expected peer1 & peer2 accepted once on disk, got: ${JSON.stringify(disk2)}`);
          }
        }
      } finally {
        if (b1) await b1.close();
        if (b2) await b2.close();
      }
    });
  }

  // Step 4: A file chosen with the real file picker (answered through CDP, Page.setInterceptFileChooserDialog)
  // arrives at the agent whole, under the page policy the portal sends as shipped: no request is refused by it
  // (watch Log and Audits for CSP reports), text and a picture.
  await mainPage.call("Page.setInterceptFileChooserDialog", { enabled: true });
  for (let run = 1; run <= repeats; run++) {
    await check(`step 4 (run ${run}/${repeats}): real file picker text and picture arrive whole under shipped CSP`, async () => {
      mainPage.cspReports.length = 0;
      await mainPage.run("window.__refused = []");
      await press(mainPage, "Conversations");
      await startFreshChat(mainPage);

      const textName = `note-${run}.txt`;
      const textContent = `Hosted page file picker run ${run}.\nSecond line with UTF-8: áéíóú.\n`;
      const textPath = path.join(work, textName);
      writeFileSync(textPath, textContent, "utf8");

      const pngName = `pic-${run}.png`;
      const pngBytes = makePng(16, 16, 20 * run, 120, 210);
      const pngPath = path.join(work, pngName);
      writeFileSync(pngPath, pngBytes);

      const pickOne = async (filePath, expectedName) => {
        const chooser = mainPage.expect("Page.fileChooserOpened", 15_000);
        await press(mainPage, "Add to the message");
        await seeing(mainPage, "Add files or images…", 10_000);
        await press(mainPage, "Add files or images…");
        const opened = await chooser;
        if (!opened?.backendNodeId) throw new Error(`fileChooserOpened missing backendNodeId: ${JSON.stringify(opened)}`);
        await mainPage.call("DOM.setFileInputFiles", { files: [filePath], backendNodeId: opened.backendNodeId });
        const chipState = await waitFor(`chip ${expectedName}`, async () => {
          const text = await sayingText(mainPage);
          if (text.includes(`Remove ${expectedName}`) || text.includes(expectedName)) return { ok: true };
          return null;
        }, 20_000);
        if (!chipState?.ok) throw new Error(`chip ${expectedName} did not appear`);
      };

      await pickOne(textPath, textName);
      await pickOne(pngPath, pngName);

      const promptsBefore = readAgentPrompts().length;
      await typeComposerAndSend(mainPage, "Verbatim");
      const reply = await waitFor("scripted agent Verbatim reply", async () => {
        const text = await sayingText(mainPage);
        // The host may add blocks of its own; what the person attached is read from the agent's log below.
        if (/blocks=\d+ text=Verbatim/.test(text)) return { ok: true };
        const m = text.match(/Error: [^\n]*(?:Message not accepted|Unsupported|Not started)[^\n]*/);
        if (m) return { err: m[0] };
        return null;
      }, 30_000).catch(async (err) => {
        const now = await sayingText(mainPage).catch(() => "?");
        throw new Error(`${err.message}; screen=${JSON.stringify(now.slice(0, 800))}; logs=${JSON.stringify(mainPage.logs.slice(-10))}`);
      });
      if (reply.err) throw new Error(`send failed in UI: ${reply.err}`);

      if (agentLog) {
        const promptsAfter = await waitFor("agent prompt in log", () => {
          const all = readAgentPrompts();
          return all.length > promptsBefore ? all : null;
        }, 10_000);
        const promptBlocks = promptsAfter.at(-1).params.prompt;
        const textArrived = promptBlocks.some((b) =>
          (b.type === "text" && b.text === textContent) ||
          (b.type === "resource" && b.resource?.text === textContent) ||
          (b.type === "resource_link" && b.uri?.startsWith("file://") && readFileSync(new URL(b.uri)).equals(Buffer.from(textContent, "utf8")))
        );
        if (!textArrived) throw new Error(`text file did not arrive whole at agent: ${JSON.stringify(promptBlocks).slice(0, 600)}`);
        const imgBlock = promptBlocks.find((b) => b.type === "image");
        if (!imgBlock || imgBlock.mimeType !== "image/png" || !Buffer.from(imgBlock.data, "base64").equals(pngBytes)) {
          throw new Error(`picture did not arrive whole at agent: ${JSON.stringify({ found: Boolean(imgBlock), mime: imgBlock?.mimeType, bytes: imgBlock?.data?.length })}`);
        }
      }

      await sleep(500);
      await assertNoCsp(mainPage, `step4 run ${run}`);
    });
  }

  exitCode = results.every((line) => line.startsWith("ok")) ? 0 : 1;
} catch (error) {
  console.log(`FAILED: ${error.stack ?? error.message}`);
} finally {
  clearTimeout(watchdog);
  for (const b of browsers) {
    try { await b.close(); } catch {}
  }
  await sleep(1000);
  rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
}
console.log(exitCode === 0 ? "PASSED" : "FAILED");
process.exit(exitCode);
