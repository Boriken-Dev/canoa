// A conversation moving from the extension's side panel to its full page, in a real browser: the real extension with the packaged UI, a
// host's scripted agent, a conversation in the panel with an answered message, a draft and a text file attached, and then what each
// end holds.
//
//   CANOA_E2E_BROWSER=path/to/chromium CANOA_E2E_HOST=path/to/canoa CANOA_E2E_AGENT=path/to/stdio_agent \
//     [CANOA_E2E_NATIVE_BROWSER=edge|chrome|chromium] [CANOA_E2E_NATIVE_NAME=name] [CANOA_E2E_SHOTS=dir] node e2e/panel_hand_over.mjs
//
// The extension's UI must be built first (`python app/tool/build.py chromium`), which writes clients/browser/chromium/ui. The panel gets
// the host's agent the way a person's panel does: the Canoa of this computer, reached over the native messaging host, as e2e/local.mjs.
// The run registers `dev.boriken.canoa` for itself and removes it (it refuses to start when it is already registered, so a person's
// registration is never replaced), and pairs the browser's key by the PIN the host's computer shows. With CANOA_E2E_NATIVE_NAME the run
// registers the host under that name instead, and the copy of the extension it loads looks for that name: a run where the real name is
// someone's. A conversation is started from "New conversation" of the sessions related to the page in front (named in the address,
// `relation=`), and the agent's own window, which asks which agents the chat may use, is answered by the run. On Linux the host refuses
// to open its door when a directory on the way to its socket can be written by others, so TMPDIR (where the run puts its home) must not
// be under /tmp and the umask must be 022.
//
// The browser is headless and muted; the UI is the Flutter app's accessibility tree, switched on by the run. The scripted agent's
// conversations are in a file of the run's own, so the full page's connection finds the one the panel started.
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
const nativeName = process.env.CANOA_E2E_NATIVE_NAME;
if (!browser || !canoa || !agent) throw new Error("set CANOA_E2E_BROWSER, CANOA_E2E_HOST and CANOA_E2E_AGENT");
if (!existsSync(path.join(extension, "ui", "index.html"))) throw new Error("build the UI first: python app/tool/build.py chromium");

const work = mkdtempSync(path.join(tmpdir(), "canoa-e2e-handover-"));
const profile = path.join(work, "profile");
const home = path.join(work, "home");
const config = path.join(work, "canoa.cfg");
const notes = path.join(work, "notes.txt");
mkdirSync(home);
writeFileSync(notes, "the notes ana attached\n");
// The folders the host makes for sessions of the extension's own pages go in the run's own Documents.
// `native install` records what it starts in the person's own canoa.cfg, so CANOA_CONFIG names the run's own.
const env = { ...process.env, AGENTIC_PEER_HOME: home, CANOA_CONFIG: config, XDG_DOCUMENTS_DIR: path.join(work, "documents") };
const run = (args, options = {}) => execFileSync(canoa, args, { encoding: "utf8", env, ...options });
writeFileSync(
  config,
  `[host.agents.scripted]\nprogram = ${JSON.stringify(agent)}\nargs = ["--scripted", ${JSON.stringify(`--state=${path.join(work, "agent-state.json")}`)}]\ntitle = "Scripted"\n`,
);
const unpacked = path.join(work, "extension");
cpSync(extension, unpacked, { recursive: true, filter: (from) => !/(node_modules|[/\\]e2e|\.test\.mjs)/.test(path.relative(extension, from) || "x") });
const manifest = JSON.parse(readFileSync(path.join(unpacked, "manifest.json"), "utf8"));
manifest.host_permissions = ["http://127.0.0.1/*"];
delete manifest.side_panel;
writeFileSync(path.join(unpacked, "manifest.json"), JSON.stringify(manifest));
let host;
let registered = false;
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const named = nativeName ? ["--name", nativeName] : [];
if (nativeName) {
  const file = path.join(unpacked, "acp-dial.js");
  const source = readFileSync(file, "utf8");
  if (!source.includes('NATIVE_HOST = "dev.boriken.canoa";')) throw new Error("acp-dial.js no longer names the native host where the run looks");
  writeFileSync(file, source.replace('NATIVE_HOST = "dev.boriken.canoa";', `NATIVE_HOST = ${JSON.stringify(nativeName)};`));
}
const serve = ["serve", "--config", config, "--local-sources", "--method", "noise"];
if (JSON.parse(run(["native", "status", ...named])).registered.length) {
  throw new Error(`${nativeName ?? "dev.boriken.canoa"} is already registered: remove it first (canoa native uninstall)`);
}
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
run(["native", "install", ...named, "--browser", nativeBrowser, "--profile", profile, "--launch", canoa, "--", ...serve]);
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
    await sleep(100);
  }
}
const results = [];
const times = {};
async function check(name, body) {
  try {
    await body();
    results.push(`ok   ${name}`);
  } catch (error) {
    results.push(`FAIL ${name}: ${String(error.message).slice(0, 700)} (${String(error.stack).split("\n").find((line) => line.includes("panel_hand_over"))?.trim()})`);
  }
  console.log(results.at(-1));
}

let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log(`FAILED: the run took too long, at: ${lastCall()}`);
  chrome.kill();
  host?.kill();
  if (registered) {
    try {
      run(["native", "uninstall", ...named, "--profile", profile]);
    } catch {
      // Nothing was registered.
    }
  }
  process.exit(1);
}, 600_000);
try {
  debug = await waitFor("the browser", () => readFileSync(path.join(profile, "DevToolsActivePort"), "utf8").split("\n")[0], 30_000);
  const worker = await waitFor("the extension's service worker", async () => findCanoaWorker(await targets()), 20_000);
  const sw = new Session(worker.webSocketDebuggerUrl);
  await waitFor("the extension's APIs", async () => (await sw.run("typeof chrome")) === "object");
  const id = new URL(worker.url).hostname;
  const open = async (url, { viewport } = {}) => {
    const made = await (await fetch(`http://127.0.0.1:${debug}/json/new?${encodeURIComponent(url)}`, { method: "PUT" })).json();
    const session = new Session(made.webSocketDebuggerUrl);
    session.targetId = made.id;
    await session.call("Runtime.enable");
    await session.call("Page.enable");
    // The side panel is a narrow, tall pane.
    if (viewport) await session.call("Emulation.setDeviceMetricsOverride", { ...viewport, deviceScaleFactor: 1, mobile: false });
    return session;
  };
  const shoot = async (session, name) => {
    if (!process.env.CANOA_E2E_SHOTS) return;
    mkdirSync(process.env.CANOA_E2E_SHOTS, { recursive: true });
    const { data } = await session.call("Page.captureScreenshot", { format: "png" });
    writeFileSync(path.join(process.env.CANOA_E2E_SHOTS, `${name}.png`), Buffer.from(data, "base64"));
  };

  const options = await open(`chrome-extension://${id}/permissions.html`);
  await waitFor("the options page", () => options.run("typeof chrome?.runtime?.sendMessage === 'function'"));
  const ask = (type, extra = {}) => options.run(`chrome.runtime.sendMessage(${JSON.stringify({ type, ...extra })})`);
  // The host's computer shows a PIN once, which the person types into the browser: the panel's own way of pairing (`canoa pair --native`).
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

  const PANE = { width: 420, height: 800 };
  const panelUrl = `chrome-extension://${id}/ui/index.html?view=panel&mode=chat&relation=${encodeURIComponent("origin:http://example.test")}`;
  const pageUrl = `chrome-extension://${id}/ui/index.html?view=full`;
  const fullPages = async () => (await targets()).filter((item) => item.type === "page" && item.url.startsWith(pageUrl));
  const DRAFT = "a draft the person is still writing";
  const REPLY = "ready to hand over";
  const FILE = "notes.txt";
  // What the panel says where the conversation went: a notice for a moment, and then this line, with the action that brings the page forward.
  const WENT = "This conversation is open in a full page.";
  // In the narrow panel the header's actions are in its More menu.
  const openInFullPage = async (panel) => {
    if (!(await control(panel, "Open in a full page"))) await press(panel, "More");
    await press(panel, "Open in a full page");
  };
  const holds = (session, text) => session.run(`[...document.querySelectorAll('textarea,input:not(.transparentTextEditing)')].some((node) => node.value.includes(${JSON.stringify(text)}))`);
  const hasWords = async (session, text) => (await said(session)).some((words) => words.includes(text));
  const composer = (session) =>
    waitFor("the message field", async () => {
      await said(session);
      return (await fields(session)).find((label) => label && !/search/i.test(label));
    }, 60_000).catch(async (error) => {
      await shoot(session, "no_field");
      throw new Error(`${error.message}; fields ${JSON.stringify(await fields(session))}, it says ${JSON.stringify(await said(session)).slice(0, 400)}, its log ${JSON.stringify(session.logs.slice(-8))}`);
    });

  // The composer's name changes with what it holds and with the state of the turn, so it is asked for again when a try finds it gone.
  const writeMessage = async (session, text) => {
    for (let attempt = 1; ; attempt++) {
      try {
        // A window that opened in front of this one has the focus: the field only holds it in the window that is shown.
        await session.call("Page.bringToFront");
        await typeInto(session, await composer(session), text);
        return;
      } catch (error) {
        if (attempt >= 4) throw error;
        await sleep(500);
      }
    }
  };

  const startedWithout = async (panel) => (await fields(panel)).some((label) => label && /^Message/.test(label));
  // The provider's own window asks which agents the page may use: the run ticks the scripted one, for good.
  const allowScripted = async (panel) => {
    // Once the page is allowed for good the window is not shown again, and the conversation starts at once.
    const window = await waitFor("the provider's window", async () => (await targets()).find((item) => item.url.includes("acp-request.html?ask=")) ?? (await startedWithout(panel) ? "none" : undefined), 30_000);
    if (window === "none") return;
    const view = new Session(window.webSocketDebuggerUrl);
    try {
      try {
        await waitFor("the scripted agent in the window", () => view.run("[...document.querySelectorAll('label.pick')].some((label) => label.textContent.includes('Scripted'))"));
      } catch (error) {
        throw new Error(`${error.message}; the window says ${JSON.stringify(await view.run("document.body.innerText"))}`);
      }
      // The window holds its controls for a moment after it shows and after it takes the focus: a click then does nothing.
      await waitFor("the scripted agent ticked", () => view.run(`(() => {
        const box = [...document.querySelectorAll('label.pick')].find((item) => item.textContent.includes('Scripted')).querySelector('input');
        if (!box.checked && !box.disabled) box.click();
        return box.checked;
      })()`));
      await view.run(`(() => {
        const lifetime = [...document.querySelectorAll('select')].find((select) => [...select.options].some((option) => option.value === 'always'));
        lifetime.value = 'always';
        const cwd = [...document.querySelectorAll('input[type=text]')].find((input) => input.placeholder.startsWith('An absolute path'));
        cwd.value = ${JSON.stringify(work)};
      })()`);
      await waitFor("the Allow button", () => view.run(`(() => {
        const button = [...document.querySelectorAll('button')].find((item) => item.textContent.startsWith('Allow'));
        if (!button || button.disabled) return false;
        button.click();
        return true;
      })()`));
    } finally {
      view.close();
    }
  };

  // The panel is a pane beside the page, always on screen: a window of its own here, since a tab in the same window stops drawing, and
  // so stops showing what happened, when the full page opens in front of it.
  const openPanel = async () => {
    const known = new Set((await targets()).map((item) => item.id));
    await sw.run(`chrome.windows.create({ url: ${JSON.stringify(panelUrl)}, type: "popup", width: ${PANE.width}, height: ${PANE.height}, focused: false }).then(() => true)`);
    const made = await waitFor("the panel's window", async () => (await targets()).find((item) => item.type === "page" && item.url.startsWith(panelUrl) && !known.has(item.id)), 30_000);
    const session = new Session(made.webSocketDebuggerUrl);
    session.targetId = made.id;
    await session.call("Runtime.enable");
    await session.call("Page.enable");
    // Another window opening in front takes the focus of the machine; the panel is still the one a person types in.
    await session.call("Emulation.setFocusEmulationEnabled", { enabled: true });
    return session;
  };

  // A conversation in a panel: started with the agent, a message said and answered, a draft written and a file attached.
  const startConversation = async () => {
    const panel = await openPanel();
    await appReady(panel);
    await press(panel, "New conversation");
    await allowScripted(panel).catch(async (error) => {
      await shoot(panel, "no_ask_window");
      throw new Error(`${error.message}; the panel says ${JSON.stringify(await said(panel)).slice(0, 500)}, its log ${JSON.stringify(panel.logs.slice(-6))}; windows ${JSON.stringify((await targets()).map((item) => item.url.slice(0, 80)))}`);
    });
    await writeMessage(panel, `Say ${REPLY}`);
    await press(panel, "Send");
    await waitFor("the agent's answer", async () => hasWords(panel, REPLY), 60_000);
    // The words of the message and of its answer are both in the tree: the answer is the second.
    await writeMessage(panel, DRAFT);
    await press(panel, "Add to the message");
    // The chooser a click on the menu item opens is the browser's own: the run answers it with the file, as a person's choice.
    await panel.call("DOM.enable");
    await panel.call("Page.setInterceptFileChooserDialog", { enabled: true });
    const chooser = panel.expect("Page.fileChooserOpened", 15_000);
    await press(panel, "Add files or images…");
    const { backendNodeId } = await chooser;
    await panel.call("DOM.setFileInputFiles", { files: [notes], backendNodeId });
    await waitFor("the file in the composer", () => hasWords(panel, FILE), 15_000);
    return panel;
  };
  const tabOf = (urlStart) => sw.run(`chrome.tabs.query({}).then((tabs) => tabs.find((tab) => (tab.url || "").startsWith(${JSON.stringify(urlStart)}))?.id ?? null)`);
  const activeTabs = () => sw.run("chrome.tabs.query({ active: true }).then((tabs) => tabs.map((tab) => tab.id))");
  const attach = async (target) => {
    const page = new Session(target.webSocketDebuggerUrl);
    await page.call("Runtime.enable");
    page.targetId = target.id;
    return page;
  };

  let moved;
  await check("a conversation in the panel moves to the full page with its draft and its file, and the panel says where it went", async () => {
    const panel = await startConversation();
    await shoot(panel, "panel_before");
    const known = new Set((await fullPages()).map((item) => item.id));
    const began = Date.now();
    await openInFullPage(panel);
    const target = await waitFor("the full page", async () => (await fullPages()).find((item) => !known.has(item.id)), 30_000);
    const page = await attach(target);
    await appReady(page);
    // The page shows the conversation, with the draft in its composer and the file attached.
    await waitFor("the page to have the answer", () => hasWords(page, REPLY), 60_000).catch(async (error) => {
      await shoot(page, "page_without_answer");
      throw new Error(`${error.message}; the page says ${JSON.stringify(await said(page)).slice(0, 700)}; the panel says ${JSON.stringify(await said(panel)).slice(0, 500)}`);
    });
    await waitFor("the page to have the draft", () => holds(page, DRAFT), 30_000);
    times.page = Date.now() - began;
    await waitFor("the page to have the file", () => hasWords(page, FILE), 30_000);
    await shoot(page, "page_taken");
    // The panel holds neither, and says where they went.
    await waitFor("the panel to say it moved", () => hasWords(panel, WENT), 30_000).catch(async (error) => {
      await shoot(panel, "panel_not_moved");
      throw new Error(`${error.message}; the panel says ${JSON.stringify(await said(panel)).slice(0, 700)}`);
    });
    times.panel = Date.now() - began;
    await shoot(panel, "panel_after");
    assert.ok(!(await holds(panel, DRAFT)), "the panel still holds the draft");
    assert.ok(!(await hasWords(panel, FILE)), "the panel still holds the file");
    assert.ok(!(await page.run("location.href")).includes("link="), "the page's address keeps the link name");
    // Show it brings the page forward: another tab goes in front of it first.
    const pageTab = await tabOf(pageUrl);
    const windowId = await sw.run(`chrome.tabs.get(${pageTab}).then((tab) => tab.windowId)`);
    await sw.run(`chrome.tabs.create({ url: "about:blank", windowId: ${windowId}, active: true }).then(() => true)`);
    await waitFor("the page to be behind", async () => !(await activeTabs()).includes(pageTab));
    await press(panel, "Show it");
    await waitFor("the page to be in front", async () => (await activeTabs()).includes(pageTab), 10_000);
    moved = { panel, page };
  });

  await check("a reload of the page is an ordinary page: no link, the app drawn, and the panel as it was", async () => {
    const { panel, page } = moved;
    await page.call("Page.reload");
    await waitFor("the reloaded page's app", async () => page.run("Boolean(document.querySelector('flutter-view, flt-glass-pane'))"), 60_000);
    await appReady(page);
    assert.ok(!(await page.run("location.href")).includes("link="), "the reloaded address holds a link name");
    await waitFor("the page to say something", async () => (await said(page)).length > 0, 30_000);
    // Nothing is handed over again: the panel still says where it went, and holds no draft.
    await sleep(3000);
    assert.ok(await hasWords(panel, WENT), "the panel forgot where the conversation went");
    assert.ok(!(await holds(panel, DRAFT)), "the panel holds the draft again");
    await page.call("Page.close").catch(() => {});
    await panel.call("Page.close").catch(() => {});
  });

  // What is typed between the offer and the page's taking it stays; before the offer it goes with the rest, and after the page took it
  // the draft is empty and the text is a new one. The page is slowed so that stretch is seconds long, and the typing waits for the
  // page's app to be up, which is when it joins the link; a run whose typing fell on either side proves nothing and is made again.
  await check("text typed in the panel while the page loads stays in the panel, and the rest goes", async () => {
    const LATER = "and this later";
    let outcome = "";
    for (let attempt = 1; attempt <= 3; attempt++) {
      const panel = await startConversation();
      const label = await composer(panel);
      const known = new Set((await fullPages()).map((item) => item.id));
      await openInFullPage(panel);
      const target = await waitFor("the full page", async () => (await fullPages()).find((item) => !known.has(item.id)), 30_000);
      const page = await attach(target);
      await page.call("Emulation.setCPUThrottlingRate", { rate: 4 });
      await appReady(page);
      await panel.call("Page.bringToFront");
      await typeInto(panel, label, `${DRAFT} ${LATER}`).catch(() => writeMessage(panel, `${DRAFT} ${LATER}`));
      await page.call("Emulation.setCPUThrottlingRate", { rate: 1 });
      await waitFor("the page to have the draft", () => holds(page, DRAFT), 60_000);
      await waitFor("the panel to say it moved", () => hasWords(panel, WENT), 30_000);
      const kept = await holds(panel, LATER);
      const wentToo = await holds(panel, DRAFT);
      const pageGot = await holds(page, LATER);
      await page.call("Page.close").catch(() => {});
      await panel.call("Page.close").catch(() => {});
      if (kept && !wentToo && !pageGot) {
        console.log(`  typed inside the stretch on attempt ${attempt}`);
        return;
      }
      outcome = `the panel holds the later text: ${kept}, the handed text: ${wentToo}; the page holds the later text: ${pageGot}`;
    }
    assert.fail(`no attempt typed between the offer and the page's taking it (the last: ${outcome})`);
  });

  await check("a page closed before it takes leaves the panel as it was, and says why", async () => {
    const panel = await startConversation();
    const known = new Set((await fullPages()).map((item) => item.id));
    await openInFullPage(panel);
    const target = await waitFor("the full page", async () => (await fullPages()).find((item) => !known.has(item.id)), 30_000);
    await fetch(`http://127.0.0.1:${debug}/json/close/${target.id}`);
    await waitFor("the panel to say nothing moved", async () => hasWords(panel, "so nothing was moved"), 100_000);
    assert.ok(!(await hasWords(panel, WENT)), "the panel says the conversation moved");
    assert.ok(await holds(panel, DRAFT), "the panel lost its draft");
    assert.ok(await hasWords(panel, FILE), "the panel lost its file");
    await shoot(panel, "panel_closed_first");
    await panel.call("Page.close").catch(() => {});
  });
  console.log(`times: the page had the conversation after ${times.page} ms, the panel said it moved after ${times.panel} ms`);
  exitCode = results.some((line) => line.startsWith("FAIL")) ? 1 : 0;
} catch (error) {
  console.log(`ABORTED: ${error.stack ?? error}`);
} finally {
  clearTimeout(watchdog);
  chrome.kill();
  if (registered) {
    try {
      run(["native", "uninstall", ...named, "--profile", profile]);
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
