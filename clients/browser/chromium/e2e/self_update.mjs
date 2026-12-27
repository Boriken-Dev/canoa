// The unpacked extension in a folder of its own, updated there by the install command while a real browser runs it: the browser goes on
// with the old build while a page of the extension is open or a copy is under way, loads the new one by itself, and keeps its id, its
// key, its choices and the agents turned on. No host.
//
//   CANOA_E2E_BROWSER=path/to/edge CANOA_E2E_PYTHON=python3 node e2e/self_update.mjs
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, copyFileSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { lastCall } from "./cdp.mjs";
import { ownBrowser, waitFor, workFolder } from "./own_browser.mjs";

const extension = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const tool = path.resolve(extension, "..", "..", "..", "app", "tool");
const browser = process.env.CANOA_E2E_BROWSER;
if (!browser) throw new Error("set CANOA_E2E_BROWSER");
const python = process.env.CANOA_E2E_PYTHON ?? "python3";

const work = workFolder();
const source = path.join(work, "build");
const installed = path.join(work, "installed");
cpSync(extension, source, { recursive: true, filter: (from) => !/(node_modules|[/\\]e2e|[/\\]ui|\.test\.mjs)/.test(path.relative(extension, from) || "x") });
const manifest = JSON.parse(readFileSync(path.join(source, "manifest.debug.json"), "utf8"));
delete manifest.side_panel;
const background = readFileSync(path.join(source, "background.js"), "utf8");

/** A build that says which it is, as another version of the code would differ. */
function build(version) {
  writeFileSync(path.join(source, "manifest.json"), JSON.stringify({ ...manifest, version }));
  writeFileSync(path.join(source, "background.js"), `${background}\nglobalThis.canoaVersion = "${version}";\n`);
  run("-c", "import sys, pathlib; sys.path.insert(0, sys.argv[1]); import install_extension; install_extension.stamp(pathlib.Path(sys.argv[2]))", tool, source);
}
function run(...args) {
  const done = spawnSync(python, args, { encoding: "utf8", windowsHide: true, timeout: 30_000 });
  assert.equal(done.status, 0, done.stderr);
  return done.stdout;
}
const install = () => run(path.join(tool, "install_extension.py"), "--from", source, "--to", installed);

build("1.0.1");
assert.match(install(), /Load unpacked/);
const own = ownBrowser({ browser, extension: installed, work });
const watchdog = setTimeout(async () => {
  console.error(`gave up; last: ${lastCall()}`);
  await own.end();
  process.exit(1);
}, 120_000);
let failed = false;
try {
  await own.ready();
  let worker = await own.worker("globalThis.canoaVersion === '1.0.1'");
  const id = await worker.run("chrome.runtime.id");
  // What the person has: a choice, a machine whose agents drive the browser, and a key.
  await worker.run(`chrome.storage.local.set({ canoa_mine: "kept", canoa_full_control: { "sha256:${"a".repeat(64)}": { since: 1 } } })`);
  const page = await own.open(`chrome-extension://${id}/permissions.html`);
  const update = () => page.run(`chrome.runtime.sendMessage({ type: "canoa.update.get" })`);
  await waitFor("the page", async () => (await update()).state === false);
  assert.equal(await page.run("document.querySelector('#update').hidden"), true);
  // The welcome page the first load opened is a page of the extension too.
  const pages = async () => (await own.targets()).filter((target) => target.type === "page" && target.url.startsWith(`chrome-extension://${id}/`));

  build("1.0.2");
  assert.match(install(), /within a minute/);
  assert.equal((await update()).state, true);
  await worker.run(`chrome.alarms.onAlarm.dispatch({ name: "canoa-self-update" })`);
  await new Promise((resolve) => setTimeout(resolve, 1_000));
  assert.equal(await worker.run("globalThis.canoaVersion"), "1.0.1", "a page is open, so it waits");
  console.log("ok   an open page holds the update");

  // A copy that has written the stamp and not every file.
  const whole = path.join(installed, "keys.js");
  writeFileSync(whole, "half");
  for (const target of await pages()) await own.close(target);
  await waitFor("the pages to close", async () => (await pages()).length === 0);
  worker = await own.worker("true");
  await worker.run(`chrome.alarms.onAlarm.dispatch({ name: "canoa-self-update" })`);
  await new Promise((resolve) => setTimeout(resolve, 1_000));
  assert.equal(await worker.run("globalThis.canoaVersion"), "1.0.1", "a copy under way is not loaded");
  console.log("ok   a copy under way is not loaded");

  copyFileSync(path.join(source, "keys.js"), whole);
  const began = Date.now();
  // Nothing is asked of it from here: its own alarm finds the build.
  worker = await own.worker("globalThis.canoaVersion === '1.0.2'", 80_000);
  console.log(`ok   the new build is loaded by itself (${Date.now() - began} ms)`);
  assert.equal(await worker.run("chrome.runtime.id"), id);
  assert.equal(await worker.run("chrome.runtime.getManifest().version"), "1.0.2");
  const kept = await worker.run("chrome.storage.local.get(['canoa_mine', 'canoa_full_control'])");
  assert.equal(kept.canoa_mine, "kept");
  assert.equal(Object.keys(kept.canoa_full_control).length, 1);
  assert.equal(await worker.run("chrome.runtime.getManifest().permissions.includes('debugger')"), true);
  console.log("ok   its id, storage and permissions are what they were");
} catch (error) {
  failed = true;
  console.error(String(error.stack ?? error));
} finally {
  clearTimeout(watchdog);
  await own.end();
}
process.exit(failed ? 1 : 0);
