// An agent outside any session drives a real browser: the entry `canoa mcp-config --browser` prints, started as an MCP client starts it,
// through the host's door, the native messaging host and the extension, to a page of the run's own. No host runs at first: a call starts
// the one `native install` recorded. Two clients at once have tabs of their own, and the person's stop ends both.
// The run's home records `webcrypto`, so the extension pairs a home whose own key it cannot pair with: the door's is Noise.
// Its canoa.cfg has no entry either, as a new person's: the host that Start runs serves the browser all the same.
//
//   CANOA_E2E_BROWSER=path/to/edge CANOA_E2E_HOST=path/to/canoa [CANOA_E2E_NATIVE_BROWSER=edge|chrome|chromium] node e2e/browser_mcp.mjs
//
// The native host is registered under a name of the run's own (registration.mjs), which the copy of the extension that is loaded looks
// for, and removed at the end, or by the next run when this one is killed; the host's home, its canoa.cfg and the browser's profile are the run's own.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { cpSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath } from "node:url";

import { lastCall } from "./cdp.mjs";
import { ownBrowser, waitFor, workFolder } from "./own_browser.mjs";
import { isRun, leftBehind, nameOf, registeredNames } from "./registration.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const extension = path.resolve(here, "..");
const browser = process.env.CANOA_E2E_BROWSER;
const canoa = process.env.CANOA_E2E_HOST;
if (!browser || !canoa) throw new Error("set CANOA_E2E_BROWSER and CANOA_E2E_HOST");
const nativeBrowser = process.env.CANOA_E2E_NATIVE_BROWSER ?? "edge";
const NAME = nameOf(process.pid);

const work = workFolder();
const home = path.join(work, "home");
const config = path.join(work, "canoa.cfg");
mkdirSync(home);
writeFileSync(config, "");
const env = { AGENTIC_PEER_HOME: home, CANOA_CONFIG: config };
const environment = { ...process.env, ...env };
for (const name of ["CLAUDE_CONFIG_DIR", "CODEX_HOME", "SSH_CONNECTION"]) delete environment[name];
const run = (args) => execFileSync(canoa, args, { encoding: "utf8", env: environment, windowsHide: true });

const unpacked = path.join(work, "extension");
cpSync(extension, unpacked, { recursive: true, filter: (from) => !/(node_modules|[/\\]e2e|[/\\]ui|\.test\.mjs)/.test(path.relative(extension, from) || "x") });
const manifest = JSON.parse(readFileSync(path.join(unpacked, "manifest.debug.json"), "utf8"));
delete manifest.side_panel;
writeFileSync(path.join(unpacked, "manifest.json"), JSON.stringify(manifest));
const dial = path.join(unpacked, "acp-dial.js");
const code = readFileSync(dial, "utf8");
assert.ok(code.includes('NATIVE_HOST = "dev.boriken.canoa";'));
writeFileSync(dial, code.replace('NATIVE_HOST = "dev.boriken.canoa";', `NATIVE_HOST = "${NAME}";`));

const site = createServer((request, response) => {
  if (new URL(request.url, "http://site").pathname !== "/") return response.writeHead(404).end();
  response.writeHead(200, { "content-type": "text/html" });
  return response.end(`<!doctype html><title>Orders</title><form onsubmit="event.preventDefault(); said.textContent = 'Sent ' + who.value">
    <label>Name <input id="who"></label><button>Send</button></form><p id="said"></p>`);
});
await new Promise((resolve) => site.listen(0, "127.0.0.1", resolve));
const page = `http://127.0.0.1:${site.address().port}/`;

/** An MCP client on the entry `mcp-config` printed. */
function client(entry, name) {
  const child = spawn(entry.command, entry.args, { env: { ...environment, ...entry.env }, stdio: ["pipe", "pipe", "inherit"], windowsHide: true });
  const waiting = new Map();
  const notes = [];
  readline.createInterface({ input: child.stdout }).on("line", (line) => {
    const message = JSON.parse(line);
    if (message.id === undefined) notes.push(message.method);
    else waiting.get(message.id)?.(message);
  });
  let last = 0;
  const ask = (method, params = {}) => new Promise((resolve, reject) => {
    const id = last += 1;
    waiting.set(id, (message) => (message.error ? reject(new Error(message.error.message)) : resolve(message.result)));
    child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", id, method, params })}\n`);
  });
  return {
    notes,
    start: () => ask("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name, version: "1" } }),
    tools: async () => (await ask("tools/list")).tools.map((tool) => tool.name),
    async call(tool, args = {}) {
      const { content, isError } = await ask("tools/call", { name: tool, arguments: args });
      if (isError) throw new Error(content[0].text);
      return content[0].text;
    },
    leave: () => new Promise((resolve) => {
      child.once("exit", resolve);
      child.stdin.end();
    }),
    kill: () => child.kill(),
  };
}

let registered = false;
const clients = [];
const own = ownBrowser({ browser, extension: unpacked, work, env: environment });
async function end() {
  for (const one of clients) one.kill();
  site.closeAllConnections();
  site.close();
  if (registered) {
    registered = false;
    run(["native", "uninstall", "--name", NAME, "--profile", path.join(work, "profile")]);
  }
  await own.end();
}
const watchdog = setTimeout(async () => {
  console.error(`gave up; last: ${lastCall()}`);
  await end();
  process.exit(1);
}, 150_000);

let began = Date.now();
const done = (what) => {
  console.log(`ok   ${what} (${Date.now() - began} ms)`);
  began = Date.now();
};
let failed = false;
try {
  for (const name of leftBehind(registeredNames(), isRun)) {
    run(["native", "uninstall", "--name", name]);
    console.log(`     removed ${name}, which a run that was killed left`);
  }
  run(["id", "--method", "webcrypto"]);
  registered = true;
  run(["native", "install", "--name", NAME, "--browser", nativeBrowser, "--profile", path.join(work, "profile"),
    "--launch", canoa, "--", "serve", "--config", config]);
  await own.ready();
  const worker = await own.worker("typeof chrome.debugger === 'object'");
  const id = await worker.run("chrome.runtime.id");
  const options = await own.open(`chrome-extension://${id}/permissions.html`);
  const say = (message) => options.run(`chrome.runtime.sendMessage(${JSON.stringify(message)})`);
  await waitFor("the page", () => options.run("typeof chrome?.runtime?.sendMessage === 'function'"));

  // The person's part: the PIN that `pair --native` shows, typed once in the extension. No host runs yet.
  const pairing = spawn(canoa, ["pair", "--native"], { env: environment, stdio: ["pipe", "pipe", "ignore"], windowsHide: true });
  let shown = "";
  pairing.stdout.on("data", (chunk) => { shown += chunk; });
  const { pin } = JSON.parse(await waitFor("the PIN", async () => (shown.includes("\n") ? shown.split("\n")[0] : null)));
  const view = await say({ type: "canoa.host.pair", pin });
  assert.equal(view.state, "stopped", JSON.stringify(view));
  await waitFor("the command to say who paired", async () => /"paired":\s*"sha256:/.test(shown));
  done("paired by the PIN of the command line, with no host running");

  const name = await worker.run(`navigator.userAgentData.brands.some(({ brand }) => brand.includes("Edge")) ? "edge" : "chrome"`);
  const { mcpServers } = JSON.parse(run(["mcp-config", "--browser", name]));
  const entry = mcpServers[`canoa-${name}`];
  const ana = client(entry, "ana-agent");
  const bea = client(entry, "bea-agent");
  clients.push(ana, bea);
  assert.equal((await ana.start()).serverInfo.name, `canoa-${name}`);
  await bea.start();
  assert.deepEqual(await ana.tools(), ["browser_connect"]);
  assert.match(await ana.call("browser_connect"), /is connected/);
  done("a call starts the recorded host, and the extension connects to it");

  assert.ok(!(await ana.tools()).includes("browser_navigate"), "nothing before the person says so");
  await assert.rejects(ana.call("browser_navigate", { url: page }), /turn|allow|person/i);
  assert.equal((await say({ type: "canoa.drive.get" })).machines.length, 1);
  ana.notes.length = 0;
  await options.run("document.querySelector('#machines input').click()", { gesture: true });
  await waitFor("the client to hear of the tools", async () => ana.notes.includes("notifications/tools/list_changed"));
  assert.ok((await ana.tools()).includes("browser_navigate"));
  done("the person's switch gives the tools, and the client is told");

  await Promise.all([[ana, "Ana"], [bea, "Bea"]].map(async ([who, text]) => {
    await who.call("browser_navigate", { url: page });
    await who.call("browser_fill_form", { fields: [{ selector: "#who", value: text }] });
    await who.call("browser_click", { selector: "button" });
    assert.match(await who.call("browser_snapshot"), new RegExp(`Sent ${text}`));
  }));
  done("two clients at once, each in a tab of its own");

  const { entries } = await say({ type: "canoa.drive.log" });
  assert.ok(entries.some(({ who }) => /ana-agent/.test(who)) && entries.some(({ who }) => /bea-agent/.test(who)), JSON.stringify(entries.slice(0, 2)));
  assert.ok(!JSON.stringify(entries).includes("Bea\""), "nothing that was typed");
  await bea.leave();
  await waitFor("the tab to be given back", async () => (await say({ type: "canoa.drive.get" })).tabs === 1);
  done("the log names each client, and one that leaves gives its tab back");

  await say({ type: "canoa.drive.stop" });
  await assert.rejects(ana.call("browser_snapshot"), /turn|person/i);
  assert.ok(!(await ana.tools()).includes("browser_navigate"));
  done("the stop ends it");

  assert.equal(readFileSync(path.join(home, "method"), "utf8").trim(), "webcrypto");
  done("the home's own method is left as it was");
} catch (error) {
  failed = true;
  console.error(String(error.stack ?? error));
} finally {
  clearTimeout(watchdog);
  await end();
}
process.exit(failed ? 1 : 0);
