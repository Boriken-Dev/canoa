// "For you" in the extension's side panel with only the `asks` grant, and the `?ask=` link on the host's web page, in a real
// headless browser: a host of the run's own, the real extension with its packaged UI, asks seeded through `canoa asks add`, live
// arrival through `asks/watch`, answering from the side panel, and opening `/?ask=<id>` on the served web app.
//
//   CANOA_E2E_BROWSER=path/to/msedge CANOA_E2E_HOST=path/to/canoa CANOA_E2E_WEB=app/build/web \
//     [CANOA_E2E_NATIVE_BROWSER=edge|chrome|chromium] [CANOA_E2E_NATIVE_NAME=dev.boriken.canoa.e2e] \
//     [CANOA_E2E_SHOT=dir] node e2e/asks_panel.mjs
//
// Build the extension UI (`python app/tool/build.py chromium`) and web app (`python app/tool/build.py pwa`) first. The run
// registers a native messaging host of its own (default `dev.boriken.canoa.e2e`, never the person's `dev.boriken.canoa`), refuses
// to start if that name is already registered, and removes it in `finally`. The browser is headless and muted on a throwaway
// profile.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { findCanoaWorker, lastCall, Session } from "./cdp.mjs";
import { appReady, control as onScreen, press, sayingText, seeing, sleep, waitFor } from "./signin_app.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const extension = path.resolve(here, "..");
const browser = process.env.CANOA_E2E_BROWSER;
const canoa = process.env.CANOA_E2E_HOST;
const webDir = process.env.CANOA_E2E_WEB;
const nativeBrowser = process.env.CANOA_E2E_NATIVE_BROWSER ?? "edge";
const nativeName = process.env.CANOA_E2E_NATIVE_NAME ?? "dev.boriken.canoa.e2e";
if (!browser || !canoa || !webDir) throw new Error("set CANOA_E2E_BROWSER, CANOA_E2E_HOST and CANOA_E2E_WEB");
if (!existsSync(path.join(extension, "ui", "index.html"))) throw new Error("build the extension UI first: python app/tool/build.py chromium");
if (!existsSync(path.join(webDir, "index.html"))) throw new Error("build the web app first: python app/tool/build.py pwa");

const work = mkdtempSync(path.join(tmpdir(), "canoa-e2e-asks-"));
const profile = path.join(work, "profile");
const home = path.join(work, "home");
const site = path.join(work, "site");
const config = path.join(work, "canoa.cfg");
mkdirSync(home);
cpSync(webDir, site, { recursive: true });

// The switch the app writes, beside the default grants: no `services.setup`, no `notify`.
writeFileSync(
  config,
  [
    "[host.control]",
    'listen = "127.0.0.1:0"',
    "",
    "[host.native]",
    "asks = true",
    "",
    "[host.web]",
    'dir = "site"',
    'listen = "127.0.0.1:0"',
    // The web page the run opens on this computer is admitted by itself, as the person's own.
    "office = true",
    "office_local = true",
    "",
    "[host.services.asks]",
    "tick_ms = 50",
    "together_seconds = 0",
    "",
  ].join("\n"),
);

const env = {
  ...process.env,
  AGENTIC_PEER_HOME: home,
  CANOA_CONFIG: config,
  XDG_DOCUMENTS_DIR: path.join(work, "documents"),
};
delete env.CLAUDE_CONFIG_DIR;
delete env.CODEX_HOME;
const run = (args, options = {}) => execFileSync(canoa, args, { encoding: "utf8", env, ...options });

const unpacked = path.join(work, "extension");
cpSync(extension, unpacked, {
  recursive: true,
  filter: (from) => !/(node_modules|[/\\]e2e|\.test\.mjs)/.test(path.relative(extension, from) || "x"),
});
const manifest = JSON.parse(readFileSync(path.join(unpacked, "manifest.json"), "utf8"));
manifest.host_permissions = ["http://127.0.0.1/*"];
delete manifest.side_panel;
writeFileSync(path.join(unpacked, "manifest.json"), JSON.stringify(manifest));

const dialFile = path.join(unpacked, "acp-dial.js");
const dialSource = readFileSync(dialFile, "utf8");
if (!dialSource.includes('NATIVE_HOST = "dev.boriken.canoa";')) {
  throw new Error("acp-dial.js no longer declares NATIVE_HOST where the run looks");
}
writeFileSync(dialFile, dialSource.replace('NATIVE_HOST = "dev.boriken.canoa";', `NATIVE_HOST = ${JSON.stringify(nativeName)};`));

const named = ["--name", nativeName];
if (JSON.parse(run(["native", "status", ...named])).registered.length) {
  throw new Error(`${nativeName} is already registered: remove it first (canoa native uninstall --name ${nativeName})`);
}

const serve = ["serve", "--config", config, "--method", "noise", "--until-stdin-closes"];
const host = spawn(canoa, serve, { env, stdio: ["pipe", "pipe", "pipe"] });
let hostStdout = "";
let hostStderr = "";
host.stdout.on("data", (chunk) => {
  hostStdout += chunk;
});
host.stderr.on("data", (chunk) => {
  hostStderr += chunk;
});

let registered = false;
let chrome;
let exitCode = 1;
const results = [];
async function check(name, body) {
  try {
    await body();
    results.push(`ok   ${name}`);
  } catch (error) {
    results.push(`FAIL ${name}: ${String(error.message).slice(0, 800)}`);
  }
  console.log(results.at(-1));
}

const watchdog = setTimeout(() => {
  console.log(`FAILED: the run took too long, at: ${lastCall()}`);
  chrome?.kill();
  host.kill();
  if (registered) {
    try {
      run(["native", "uninstall", ...named, "--profile", profile]);
    } catch {
      // Best-effort cleanup.
    }
  }
  process.exit(1);
}, 600_000);

try {
  await waitFor("the host to be ready", () => (hostStdout.includes('"ready"') ? true : null), 30_000);
  const webLine = hostStdout
    .split(/\r?\n/)
    .filter(Boolean)
    .map((line) => {
      try {
        return JSON.parse(line);
      } catch {
        return null;
      }
    })
    .find((entry) => entry && typeof entry.web === "string");
  if (!webLine) throw new Error(`host reported no web address: ${hostStdout}\n${hostStderr}`);
  const webUrl = webLine.web.replace(/\/$/, "");
  console.log(`host web at ${webUrl}`);

  run(["native", "install", ...named, "--browser", nativeBrowser, "--profile", profile, "--launch", canoa, "--", ...serve]);
  registered = true;

  chrome = spawn(
    browser,
    [
      "--headless=new",
      "--mute-audio",
      `--user-data-dir=${profile}`,
      "--remote-debugging-port=0",
      "--no-first-run",
      "--no-default-browser-check",
      `--load-extension=${unpacked}`,
      `--disable-extensions-except=${unpacked}`,
      "--disable-features=DisableLoadExtensionCommandLineSwitch",
      "about:blank",
    ],
    { stdio: "ignore", env },
  );

  const debug = await waitFor(
    "the browser",
    () => readFileSync(path.join(profile, "DevToolsActivePort"), "utf8").split("\n")[0],
    30_000,
  );
  const targets = async () => (await fetch(`http://127.0.0.1:${debug}/json/list`)).json();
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
    if (viewport) {
      await session.call("Emulation.setDeviceMetricsOverride", { ...viewport, deviceScaleFactor: 1, mobile: false });
    }
    return session;
  };
  // On a busy machine the app can take longer to draw than one wait for it: load it again.
  const ready = async (page) => {
    for (let tries = 1; ; tries++) {
      try {
        return await appReady(page);
      } catch (error) {
        if (tries === 3) throw error;
        await page.call("Page.reload");
        await sleep(3000);
      }
    }
  };
  const shoot = async (session, name) => {
    if (!process.env.CANOA_E2E_SHOT) return;
    mkdirSync(process.env.CANOA_E2E_SHOT, { recursive: true });
    const { data } = await session.call("Page.captureScreenshot", { format: "png" });
    writeFileSync(path.join(process.env.CANOA_E2E_SHOT, `${name}.png`), Buffer.from(data, "base64"));
  };

  // Pair the extension with the run's own host via PIN.
  const options = await open(`chrome-extension://${id}/permissions.html`);
  await waitFor("the options page", () => options.run("typeof chrome?.runtime?.sendMessage === 'function'"));
  const askWorker = (type, extra = {}) => options.run(`chrome.runtime.sendMessage(${JSON.stringify({ type, ...extra })})`);
  // Each call starts the native host again, which on a busy machine can outlast the worker's wait for it: ask again. A refusal
  // of the host's carries a code and is an answer.
  await waitFor("the host to be running", async () => (await askWorker("canoa.host.status")).state === "running", 60_000);
  const control = (method) =>
    waitFor(
      `${method} to be answered`,
      async () => {
        const reply = await askWorker("canoa.host.control", { method, params: {} });
        return reply.error && !Number.isInteger(reply.code) ? null : reply;
      },
      90_000,
    );

  // A native host that answers too late fails one exchange: a new PIN, and again.
  let paired;
  for (let tries = 1; tries <= 3 && !paired?.paired; tries++) {
    const pairing = spawn(canoa, ["pair", "--native", "--method", "noise"], { env, stdio: ["pipe", "pipe", "ignore"] });
    let pairLine = "";
    pairing.stdout.on("data", (chunk) => {
      pairLine += chunk;
    });
    const shown = JSON.parse(await waitFor("the PIN", () => (pairLine.includes("\n") ? pairLine.split("\n")[0] : null), 15_000));
    paired = await askWorker("canoa.host.pair", { pin: shown.pin });
    if (paired.paired) await waitFor("pairing to end", () => pairing.exitCode !== null, 15_000);
    else pairing.kill();
  }
  assert.equal(paired.paired, true, JSON.stringify(paired));

  await check("the browser key holds asks only (no services.setup, no notify) and other services/notify are refused", async () => {
    const grantsRes = await control("host/grants");
    assert.equal(grantsRes.error, undefined, JSON.stringify(grantsRes));
    const grants = grantsRes.result.grants;
    assert.ok(grants.includes("asks"), `expected asks grant: ${JSON.stringify(grants)}`);
    assert.ok(!grants.includes("services.setup"), `unexpected services.setup: ${JSON.stringify(grants)}`);
    assert.ok(!grants.includes("notify"), `unexpected notify: ${JSON.stringify(grants)}`);

    const mailRes = await control("mail/accounts");
    assert.ok(mailRes.error, `mail/accounts must be refused: ${JSON.stringify(mailRes)}`);
    assert.equal(mailRes.code, -32001, JSON.stringify(mailRes));

    const notifyRes = await control("notify/events");
    assert.ok(notifyRes.error, `notify/events must be refused: ${JSON.stringify(notifyRes)}`);
    assert.equal(notifyRes.code, -32001, JSON.stringify(notifyRes));
  });
  await options.call("Page.close").catch(() => {});

  // Seed ask a1 through `canoa asks add`.
  const added1 = JSON.parse(
    run([
      "asks", "add", "Which database for the portal?",
      "--details", "Pick the primary store for portal accounts.",
      "--choice", "SQLite",
      "--choice", "PostgreSQL",
      "--cwd", work,
      "--session", "ext-e2e-1",
      "--json",
    ]),
  ).ask;
  assert.ok(added1?.id, JSON.stringify(added1));

  // Open the extension side panel and verify a1 appears, a2 arrives live through asks/watch, and a1 can be answered.
  // The panel is opened from a page of the extension's so that whether the worker's standing link for pushes is up can be seen.
  const panel = await open(`chrome-extension://${id}/permissions.html`, { viewport: { width: 900, height: 800 } });
  await panel.call("Page.addScriptToEvaluateOnNewDocument", {
    source: `
      window.__watching = false;
      const connect = chrome.runtime.connect.bind(chrome.runtime);
      chrome.runtime.connect = (info) => {
        const port = connect(info);
        if (info?.name === "canoa.host.watch") {
          port.onMessage.addListener((message) => { if (message.subscribed) window.__watching = true; });
          port.onDisconnect.addListener(() => { window.__watching = false; });
        }
        return port;
      };
    `,
  });
  await panel.call("Page.navigate", { url: `chrome-extension://${id}/ui/index.html?view=panel&mode=chat&relation=${encodeURIComponent("origin:http://example.test")}` });
  await sleep(3000);
  await ready(panel);

  let added2;
  await check("the extension panel lists For you with only the asks grant, receives asks/watch pushes, and answers an ask", async () => {
    // The panel keeps "For you" in the drawer behind its Sessions button. Opening it reads the grants and the list again and
    // subscribes again, so what failed in transport is made good by opening it once more.
    for (let tries = 1; ; tries++) {
      await press(panel, "Sessions");
      try {
        await seeing(panel, "Which database for the portal?", 30_000);
        await waitFor("the panel to be subscribed to the host's pushes", () => panel.run("window.__watching"), 30_000);
        break;
      } catch (error) {
        await shoot(panel, "panel_drawer_without");
        if (tries === 4) throw error;
        // The drawer's barrier, which closes it.
        await press(panel, "Dismiss");
        await sleep(1000);
      }
    }
    // The section's name is a heading of its own, apart from the row under it.
    const headings = await panel.run("[...document.querySelectorAll('h2')].map((node) => node.textContent.trim())");
    assert.ok(headings.includes("For you"), `no "For you" heading of its own: ${JSON.stringify(headings)}`);
    await shoot(panel, "panel_list");

    // Seed ask a2 while the panel is open: must appear live through asks/watch without reloading.
    added2 = JSON.parse(
      run([
        "asks", "add", "Which cache backend?",
        "--details", "Unique deep-link detail marker for edge check.",
        "--choice", "In-memory",
        "--choice", "Redis",
        "--cwd", work,
        "--session", "ext-e2e-2",
        "--json",
      ]),
    ).ask;
    assert.ok(added2?.id, JSON.stringify(added2));
    await seeing(panel, "Which cache backend?", 60_000);

    // Open a1, pick PostgreSQL, and submit Answer.
    await press(panel, "Which database for the portal?");
    await seeing(panel, "Pick the primary store for portal accounts.", 20_000);
    await press(panel, "PostgreSQL");
    await press(panel, "Answer");
    await shoot(panel, "panel_answered");

    await waitFor(
      "canoa asks show to reflect answered",
      async () => {
        const shownAsk = JSON.parse(run(["asks", "show", added1.id, "--json"])).ask;
        if (shownAsk?.state === "answered" && shownAsk?.answer?.choices?.includes("2")) return true;
        // An answer lost in transport leaves the card offering Answer again.
        await sleep(5000);
        const button = await onScreen(panel, "Answer");
        if (button && !button.disabled) await press(panel, "Answer");
        return null;
      },
      120_000,
    );
  });
  await panel.call("Page.close").catch(() => {});

  // Open the host's web page directly at `/?ask=<a2.id>` and verify it opens For you on that exact ask card.
  await check("the ?ask= link on the host's web page opens directly to that ask card", async () => {
    assert.ok(added2?.id, "ask a2 must exist");
    const page = await open(`${webUrl}/?ask=${encodeURIComponent(added2.id)}`, { viewport: { width: 1280, height: 800 } });
    try {
      await ready(page);
      await seeing(page, "Which cache backend?", 45_000);
      await seeing(page, "Unique deep-link detail marker for edge check.", 30_000);
      await shoot(page, "web_ask_deeplink");
    } catch (error) {
      await shoot(page, "web_ask_deeplink_fail").catch(() => {});
      const words = await sayingText(page).catch(() => "?");
      throw new Error(`${error.message}; page says: ${words.slice(0, 600)}`);
    } finally {
      await page.call("Page.close").catch(() => {});
    }
  });

  exitCode = results.every((line) => line.startsWith("ok")) ? 0 : 1;
} catch (error) {
  console.log(`FAILED: ${error.message}`);
} finally {
  clearTimeout(watchdog);
  host.stdin.end();
  chrome?.kill();
  await sleep(1200);
  host.kill();
  if (registered) {
    try {
      run(["native", "uninstall", ...named, "--profile", profile]);
    } catch (error) {
      console.log(`cleanup warning: ${error.message}`);
    }
  }
  rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
}
console.log(exitCode === 0 ? "PASSED" : "FAILED");
process.exit(exitCode);
