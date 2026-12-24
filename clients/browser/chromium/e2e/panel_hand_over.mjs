// The side panel handing its conversation to the full page, in a real browser: the real extension with the packaged UI, a host that
// canoa serves with the scripted agent, a draft and a file in the panel's conversation, and then what each end holds.
//
//   CANOA_E2E_BROWSER=path/to/edge CANOA_E2E_HOST_URL=ws://127.0.0.1:PORT CANOA_E2E_HOST_PEER=sha256:... \
//     CANOA_E2E_ACCEPT=path/to/canoa [CANOA_E2E_SHOTS=dir] node e2e/panel_hand_over.mjs
//
// The extension's UI must be built first (`python app/tool/build.py chromium`), which writes clients/browser/chromium/ui. The host is
// as host.mjs takes it: its agent echoes a prompt as `echo: TEXT` (canoa's stdio_agent example), and the browser's key is paired
// by `canoa accept`. The browser is headless and muted; the UI is the Flutter app's accessibility tree, switched on by the run.
//
// Two things are shown:
//
// 1. A conversation with a draft and a file moves to the full page: the page holds the draft and the file, and the panel holds
//    neither and says where it went.
// 2. A full page closed before it takes the conversation leaves the panel as it was: the draft is still there, and it says why.
//
// The host must serve more than one connection at a time (the page and the panel are two clients of it); on a host of one client the
// hand-over is refused with its reason and the panel keeps the conversation, which this run reports instead of passing.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { findCanoaWorker, lastCall, Session } from "./cdp.mjs";
import { appReady, fields, press, said, typeInto } from "./signin_app.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const extension = path.resolve(here, "..");
const browser = process.env.CANOA_E2E_BROWSER;
const hostUrl = process.env.CANOA_E2E_HOST_URL;
const hostPeer = process.env.CANOA_E2E_HOST_PEER;
const accept = process.env.CANOA_E2E_ACCEPT;
if (!browser || !hostUrl || !hostPeer) throw new Error("set CANOA_E2E_BROWSER, CANOA_E2E_HOST_URL and CANOA_E2E_HOST_PEER");
if (!existsSync(path.join(extension, "ui", "index.html"))) throw new Error("build the UI first: python app/tool/build.py chromium");

const work = mkdtempSync(path.join(tmpdir(), "canoa-e2e-handover-"));
const profile = path.join(work, "profile");
const unpacked = path.join(work, "extension");
cpSync(extension, unpacked, { recursive: true, filter: (from) => !/(node_modules|[/\\]e2e|\.test\.mjs)/.test(path.relative(extension, from) || "x") });
const manifest = JSON.parse(readFileSync(path.join(unpacked, "manifest.json"), "utf8"));
manifest.host_permissions = ["http://127.0.0.1/*"];
delete manifest.side_panel;
writeFileSync(path.join(unpacked, "manifest.json"), JSON.stringify(manifest));
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const sample = path.join(work, "notes.txt");
writeFileSync(sample, "a file for the conversation\n");

const chrome = spawn(browser, [
  "--headless=new", "--mute-audio", `--user-data-dir=${profile}`, "--remote-debugging-port=0", "--no-first-run", "--no-default-browser-check",
  `--load-extension=${unpacked}`, `--disable-extensions-except=${unpacked}`,
  "--disable-features=DisableLoadExtensionCommandLineSwitch", "about:blank",
], { stdio: "ignore" });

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

  // The host's entry, added the way the agents window adds one, and the browser's key paired on the host.
  const agents = await open(`chrome-extension://${id}/acp-request.html?manage=1`);
  await waitFor("the agents window", () => agents.run("document.readyState === 'complete' && typeof chrome?.runtime?.sendMessage === 'function'"));
  const added = await agents.run(`chrome.runtime.sendMessage({ acp: "add", agent: { label: "Host agent", url: ${JSON.stringify(hostUrl)}, peer: ${JSON.stringify(hostPeer)}, method: "noise" } })`);
  assert.ok(!added?.error, JSON.stringify(added));
  const browserId = await waitFor("the browser's id", () => agents.run('import("./acp-dial.js").then((dial) => dial.ownPeerId("noise"))'));
  if (accept) execFileSync(accept, ["accept", browserId], { encoding: "utf8" });
  else console.log(`pair ${browserId} on the host within a minute`);

  const panelUrl = `chrome-extension://${id}/ui/index.html?view=panel&mode=chat`;
  const pageUrl = `chrome-extension://${id}/ui/index.html?view=full`;
  const fullPages = async () => (await targets()).filter((item) => item.type === "page" && item.url.startsWith(pageUrl));

  // A conversation in the panel with a sent message, then a draft and a file.
  const startConversation = async () => {
    const panel = await open(panelUrl);
    await appReady(panel);
    await waitFor("the panel's message field", async () => (await fields(panel)).length > 0, 60_000);
    await typeInto(panel, (await fields(panel))[0], "hello");
    await press(panel, "Send");
    await waitFor("the agent's answer", async () => (await said(panel)).some((words) => words.includes("echo: hello")), 60_000);
    await typeInto(panel, (await fields(panel))[0], "a draft the person is still writing");
    // The file goes in through the composer's file input, as the browser's own file chooser would put it.
    await panel.call("DOM.enable");
    const { root } = await panel.call("DOM.getDocument");
    const found = await panel.call("DOM.querySelector", { nodeId: root.nodeId, selector: "input[type=file]" }).catch(() => ({ nodeId: 0 }));
    if (found.nodeId) await panel.call("DOM.setFileInputFiles", { files: [sample], nodeId: found.nodeId });
    return panel;
  };

  await check("a conversation with a draft and a file moves to the full page, and the panel no longer holds it", async () => {
    const panel = await startConversation();
    await shoot(panel, "panel_before");
    await press(panel, "Open in a full page");
    const full = await waitFor("the full page", async () => (await fullPages())[0], 30_000);
    const page = new Session(full.webSocketDebuggerUrl);
    await page.call("Runtime.enable");
    await appReady(page);
    // The address no longer carries the link's name, as the page took it out at once.
    await waitFor("the name out of the address", async () => !(await page.run("location.href")).includes("link="));
    await waitFor("the draft on the page", async () => (await said(page)).some((words) => words.includes("a draft the person is still writing")) || (await page.run("[...document.querySelectorAll('textarea,input')].some((node) => node.value.includes('a draft the person is still writing'))")), 60_000);
    await waitFor("the file on the page", async () => (await said(page)).some((words) => words.includes("notes.txt")), 30_000);
    await waitFor("the panel to let go", async () => (await said(panel)).some((words) => /full page/i.test(words)), 30_000);
    assert.ok(!(await panel.run("[...document.querySelectorAll('textarea,input')].some((node) => node.value.includes('a draft the person is still writing'))")), "the panel still holds the draft");
    assert.ok(!(await said(panel)).some((words) => words.includes("notes.txt")), "the panel still holds the file");
    await shoot(page, "page_after");
    await shoot(panel, "panel_after");
    await page.call("Page.close").catch(() => {});
    await panel.call("Page.close").catch(() => {});
  });

  await check("a full page closed before it takes the conversation leaves the panel as it was", async () => {
    const panel = await startConversation();
    // The page the click opens is closed the moment it exists, before it can connect and take the offer.
    const closer = setInterval(async () => {
      for (const full of await fullPages()) await fetch(`http://127.0.0.1:${debug}/json/close/${full.id}`).catch(() => {});
    }, 50);
    try {
      await press(panel, "Open in a full page");
      await waitFor("the panel's reason", async () => (await said(panel)).some((words) => /not open|could not|didn't|did not/i.test(words)), 90_000);
    } finally {
      clearInterval(closer);
    }
    assert.ok(await panel.run("[...document.querySelectorAll('textarea,input')].some((node) => node.value.includes('a draft the person is still writing'))"), "the panel lost its draft");
    await shoot(panel, "panel_refused");
    await panel.call("Page.close").catch(() => {});
  });
  exitCode = results.some((line) => line.startsWith("FAIL")) ? 1 : 0;
} catch (error) {
  console.log(`ABORTED: ${error.stack ?? error}`);
} finally {
  clearTimeout(watchdog);
  chrome.kill();
  await sleep(500);
  rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
}
console.log(exitCode === 0 ? "PASS" : "FAILED");
process.exit(exitCode);
