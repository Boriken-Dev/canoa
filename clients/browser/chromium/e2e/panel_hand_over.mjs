// The side panel's link to a full page, in a real browser: the real extension with the packaged UI, the Canoa of this computer reached
// the way the panel reaches it (the native messaging host, over the proven link), a conversation with a draft in the panel, and then
// what each end holds.
//
//   CANOA_E2E_BROWSER=path/to/chromium CANOA_E2E_HOST=path/to/canoa CANOA_E2E_AGENT=path/to/stdio_agent \
//     [CANOA_E2E_NATIVE_BROWSER=edge|chrome|chromium] [CANOA_E2E_SHOTS=dir] node e2e/panel_hand_over.mjs
//
// The extension's UI must be built first (`python app/tool/build.py chromium`), which writes clients/browser/chromium/ui. Like
// e2e/local.mjs, it starts `canoa serve` on a home of the run's own (`AGENTIC_PEER_HOME`), registers the native messaging host for the
// run and removes it (a run refuses to start when `dev.boriken.canoa` is already registered, so a person's registration is never
// replaced), and pairs the browser's key by the PIN the host's computer shows. On Linux the host refuses to open its door when a
// directory on the way to its socket can be written by others, so TMPDIR (where the run puts its home) must not be under /tmp and the
// umask must be 022. The browser is headless and muted; the UI is the Flutter app's accessibility tree, switched on by the run.
//
// What the panel offers in this build is a preview conversation (it has no agent source of its own, and its composer takes no files),
// which no host holds: there is nothing for a full page to take, so the link opens the page as it always did. That is what is shown:
// the page opens without a link name in its address, a reload of it is an ordinary page, and the panel keeps its draft and does not say
// the conversation moved. A conversation a host holds, with its draft and files, moving and the panel letting go, is run by the
// widget tests (`hand_over_test.dart`, `hand_over_page_test.dart`) and not here.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { findCanoaWorker, lastCall, Session } from "./cdp.mjs";
import { appReady, control, fields, press, said, typeInto } from "./signin_app.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const extension = path.resolve(here, "..");
const browser = process.env.CANOA_E2E_BROWSER;
const canoa = process.env.CANOA_E2E_HOST;
const agent = process.env.CANOA_E2E_AGENT;
const nativeBrowser = process.env.CANOA_E2E_NATIVE_BROWSER ?? "edge";
if (!browser || !canoa || !agent) throw new Error("set CANOA_E2E_BROWSER, CANOA_E2E_HOST and CANOA_E2E_AGENT");
if (!existsSync(path.join(extension, "ui", "index.html"))) throw new Error("build the UI first: python app/tool/build.py chromium");

const work = mkdtempSync(path.join(tmpdir(), "canoa-e2e-handover-"));
const profile = path.join(work, "profile");
const home = path.join(work, "home");
const config = path.join(work, "canoa.cfg");
mkdirSync(home);
// The folders the host makes for sessions of the extension's own pages go in the run's own Documents.
const env = { ...process.env, AGENTIC_PEER_HOME: home, XDG_DOCUMENTS_DIR: path.join(work, "documents") };
const run = (args, options = {}) => execFileSync(canoa, args, { encoding: "utf8", env, ...options });
writeFileSync(config, `[host.agents.scripted]\nprogram = ${JSON.stringify(agent)}\ntitle = "Scripted"\n`);
const unpacked = path.join(work, "extension");
cpSync(extension, unpacked, { recursive: true, filter: (from) => !/(node_modules|[/\\]e2e|\.test\.mjs)/.test(path.relative(extension, from) || "x") });
const manifest = JSON.parse(readFileSync(path.join(unpacked, "manifest.json"), "utf8"));
manifest.host_permissions = ["http://127.0.0.1/*"];
delete manifest.side_panel;
writeFileSync(path.join(unpacked, "manifest.json"), JSON.stringify(manifest));
let host;
let registered = false;
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

// A person's own registration is never replaced.
if (JSON.parse(run(["native", "status"])).registered.length) throw new Error("dev.boriken.canoa is already registered: remove it first (canoa native uninstall)");
const serve = ["serve", "--config", config, "--local-sources", "--method", "noise"];
host = spawn(canoa, serve, { env, stdio: ["pipe", "pipe", "ignore"] });
let hostSaid = "";
host.stdout.on("data", (chunk) => {
  hostSaid += chunk;
});
for (let waited = 0; !hostSaid.includes('"ready"'); waited += 100) {
  if (waited > 30_000) throw new Error("timed out waiting for the host to be ready");
  await sleep(100);
}
// Chromium on Linux and macOS reads native hosts from the folder it is started with, so the run says which.
run(["native", "install", "--browser", nativeBrowser, "--profile", profile, "--launch", canoa, "--", ...serve]);
registered = true;

const chrome = spawn(browser, [
  "--headless=new", "--mute-audio", `--user-data-dir=${profile}`, "--remote-debugging-port=0", "--no-first-run", "--no-default-browser-check",
  `--load-extension=${unpacked}`, `--disable-extensions-except=${unpacked}`,
  "--disable-features=DisableLoadExtensionCommandLineSwitch", "about:blank",
], { stdio: "ignore", env });

let debug;
const targets = async () => (await fetch(`http://127.0.0.1:${debug}/json/list`)).json();
async function waitFor(what, test, ms = 20_000) {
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
    await sleep(150);
  }
}
const results = [];
async function check(name, run) {
  try {
    await run();
    results.push(`ok   ${name}`);
  } catch (error) {
    results.push(`FAIL ${name}: ${String(error.message).slice(0, 600)}`);
  }
  console.log(results.at(-1));
}

let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log(`FAILED: the run took too long, at: ${lastCall()}`);
  chrome.kill();
  host?.kill();
  try {
    run(["native", "uninstall", "--profile", profile]);
  } catch {
    // Nothing was registered.
  }
  process.exit(1);
}, 420_000);
try {
  debug = await waitFor("the browser", () => {
    try {
      return readFileSync(path.join(profile, "DevToolsActivePort"), "utf8").split("\n")[0];
    } catch {
      return null;
    }
  }, 30_000);
  const worker = await waitFor("the extension's service worker", async () => findCanoaWorker(await targets()), 20_000);
  const sw = new Session(worker.webSocketDebuggerUrl);
  await waitFor("the extension's APIs", async () => (await sw.run("typeof chrome")) === "object");
  const id = new URL(worker.url).hostname;
  const open = async (url) => {
    const made = await (await fetch(`http://127.0.0.1:${debug}/json/new?${encodeURIComponent(url)}`, { method: "PUT" })).json();
    const session = new Session(made.webSocketDebuggerUrl);
    await session.call("Runtime.enable");
    await session.call("Page.enable");
    return session;
  };
  const shoot = async (session, name) => {
    if (!process.env.CANOA_E2E_SHOTS) return;
    mkdirSync(process.env.CANOA_E2E_SHOTS, { recursive: true });
    const { data } = await session.call("Page.captureScreenshot", { format: "png" });
    writeFileSync(path.join(process.env.CANOA_E2E_SHOTS, `${name}.png`), Buffer.from(data, "base64"));
  };

  // The host's computer shows a PIN once, which the person types into the browser: the panel's own way of pairing (`canoa pair --native`).
  const options = await open(`chrome-extension://${id}/permissions.html`);
  await waitFor("the options page", () => options.run("typeof chrome?.runtime?.sendMessage === 'function'"));
  const ask = (type, extra = {}) => options.run(`chrome.runtime.sendMessage(${JSON.stringify({ type, ...extra })})`);
  const view = await ask("canoa.host.status");
  assert.equal(view.state, "running", JSON.stringify(view));
  const pairing = spawn(canoa, ["pair", "--native", "--method", "noise"], { env, stdio: ["pipe", "pipe", "ignore"] });
  let line = "";
  pairing.stdout.on("data", (chunk) => {
    line += chunk;
  });
  const shown = JSON.parse(await waitFor("the PIN", () => (line.includes("\n") ? line.split("\n")[0] : null), 15_000));
  const paired = await ask("canoa.host.pair", { pin: shown.pin });
  assert.equal(paired.paired, true, JSON.stringify(paired));
  await waitFor("pairing to end", () => pairing.exitCode !== null, 15_000);
  await options.call("Page.close").catch(() => {});

  const panelUrl = `chrome-extension://${id}/ui/index.html?view=panel&mode=chat`;
  const pageUrl = `chrome-extension://${id}/ui/index.html?view=full`;
  const fullPages = async () => (await targets()).filter((item) => item.type === "page" && item.url.startsWith(pageUrl));
  const DRAFT = "a draft the person is still writing";
  // In the narrow panel the header's actions are in its More menu.
  const openInFullPage = async (panel) => {
    if (!(await control(panel, "Open in a full page"))) await press(panel, "More");
    await press(panel, "Open in a full page");
  };
  const holds = (session, text) => session.run(`[...document.querySelectorAll('textarea,input')].some((node) => node.value.includes(${JSON.stringify(text)}))`);
  const hasWords = async (session, text) => (await said(session)).some((words) => words.includes(text));

  // A conversation in the panel (the preview one a panel with no agent offers: what is said is not sent to an agent, and its composer
  // offers no files), with a message said, then a draft.
  // The screen's tree is read before its fields, so the field is the one the screen has now.
  const composer = (panel) =>
    waitFor("the panel's message field", async () => {
      await said(panel);
      return (await fields(panel))[0];
    }, 60_000);
  const startConversation = async () => {
    const panel = await open(panelUrl);
    await appReady(panel);
    await press(panel, "Sessions");
    await press(panel, "New conversation");
    await typeInto(panel, await composer(panel), "hello");
    await press(panel, "Send");
    await waitFor("the message in the conversation", async () => hasWords(panel, "Preview only"), 30_000);
    await typeInto(panel, await composer(panel), DRAFT);
    return panel;
  };

  await check("a preview conversation opens the full page as an ordinary page, and the panel keeps its draft", async () => {
    const panel = await startConversation();
    await shoot(panel, "panel_before");
    await openInFullPage(panel);
    const full = await waitFor("the full page", async () => (await fullPages())[0], 30_000);
    const page = new Session(full.webSocketDebuggerUrl);
    await page.call("Runtime.enable");
    await appReady(page);
    assert.ok(!(await page.run("location.href")).includes("link="), "the page's address holds a link name");
    await shoot(page, "page_opened");
    // Nothing was handed over: the panel still holds what was written and does not say it moved.
    await sleep(3000);
    assert.ok(await holds(panel, DRAFT), "the panel lost its draft");
    assert.ok(!(await hasWords(panel, "This conversation is now in a full page.")), "the panel says the conversation moved");
    await shoot(panel, "panel_after");
    // A reload of the page is an ordinary page: the same address, the app drawn.
    await page.call("Page.reload");
    await appReady(page);
    assert.ok(!(await page.run("location.href")).includes("link="), "the reloaded address holds a link name");
    await waitFor("the reloaded page to be the app's", async () => (await said(page)).length > 0, 30_000);
    assert.ok(await holds(panel, DRAFT), "the panel lost its draft when the page reloaded");
    await page.call("Page.close").catch(() => {});
    await panel.call("Page.close").catch(() => {});
  });
  exitCode = results.some((line) => line.startsWith("FAIL")) ? 1 : 0;
} catch (error) {
  console.log(`ABORTED: ${error.stack ?? error}`);
} finally {
  clearTimeout(watchdog);
  chrome.kill();
  if (registered) {
    try {
      run(["native", "uninstall", "--profile", profile]);
    } catch {
      // Nothing else was registered by the run.
    }
  }
  host?.kill();
  await sleep(500);
  rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
}
console.log(exitCode === 0 ? "PASS" : "FAILED");
process.exit(exitCode);
