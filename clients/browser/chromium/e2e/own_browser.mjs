// A headless, muted browser on a profile of the run's own, with an unpacked extension loaded, for the end-to-end runs: nothing of the
// person's browser is read or written, nothing shows, and the browser and its folder are gone at the end.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

import { findCanoaWorker, Session } from "./cdp.mjs";

export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const TRY_MS = 5_000;

export async function waitFor(what, test, ms = 15_000) {
  const until = Date.now() + ms;
  for (;;) {
    // A target that ended while it was asked never answers.
    const value = await Promise.race([test().catch(() => undefined), sleep(TRY_MS)]);
    if (value) return value;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(50);
  }
}

const FOLDER = "canoa-drive-";
/** The file that says a folder is a run's of these; nothing without it is ever deleted. */
const MARK = "made-by-canoa-e2e";
const OLD_MS = 5 * 60_000;

/** A folder of the run's own, which `ownBrowser(...).end()` deletes. What an earlier run could not delete goes now. */
export function workFolder() {
  for (const name of readdirSync(tmpdir()).filter((name) => name.startsWith(FOLDER))) {
    try {
      const folder = path.join(tmpdir(), name);
      if (existsSync(path.join(folder, MARK)) && Date.now() - Number(readFileSync(path.join(folder, MARK), "utf8")) > OLD_MS) rmSync(folder, { recursive: true });
    } catch {
      // Still in use.
    }
  }
  const work = mkdtempSync(path.join(tmpdir(), FOLDER));
  writeFileSync(path.join(work, MARK), String(Date.now()));
  return work;
}

/**
 * The processes whose command line names the run's own folder, which no other's does: the browser, which may have started itself again,
 * and a host the run had started.
 */
function mine(work) {
  const name = path.basename(work);
  try {
    const found = process.platform === "win32"
      ? execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command",
        `Get-CimInstance Win32_Process -Filter "CommandLine LIKE '%${name}%'" | Where-Object Name -NotLike 'powershell*' | ForEach-Object ProcessId`,
      ], { encoding: "utf8", windowsHide: true, timeout: 20_000 })
      : execFileSync("pgrep", ["-f", name], { encoding: "utf8" });
    return found.split(/\s+/).filter(Boolean).map(Number);
  } catch {
    // None: pgrep says so by its status.
    return [];
  }
}

function kill(id) {
  try {
    process.kill(id, "SIGKILL");
  } catch {
    // It has gone.
  }
}

/**
 * @param browser   the program
 * @param extension the unpacked extension's folder
 * @param work      a folder from `workFolder()`
 * @param env       what the browser is given on top of this process's environment
 */
export function ownBrowser({ browser, extension, work, env = {} }) {
  const profile = path.join(work, "profile");
  // Chrome takes no --load-extension: it is asked over its debugging pipe, which other Chromium browsers may not have.
  const piped = /chrome(\.exe)?$/i.test(browser);
  const load = piped
    ? ["--remote-debugging-pipe", "--enable-unsafe-extension-debugging"]
    : [`--load-extension=${extension}`, `--disable-extensions-except=${extension}`, "--disable-features=DisableLoadExtensionCommandLineSwitch"];
  const child = spawn(browser, [
    "--headless=new", "--mute-audio", `--user-data-dir=${profile}`, "--remote-debugging-port=0", "--no-first-run", "--no-default-browser-check",
    ...load, "--disable-background-networking", "--disable-component-update", "--disable-sync", "--disable-default-apps",
    // A tab behind another starts at the lowest priority, which a busy computer leaves waiting.
    "--disable-renderer-backgrounding", "--disable-gpu", "--disable-crashpad-for-testing", "--window-size=1200,900", "about:blank",
  ], { stdio: piped ? ["ignore", "ignore", "ignore", "pipe", "pipe"] : "ignore", windowsHide: true, env: { ...process.env, ...env } });
  const port = async () => readFileSync(path.join(profile, "DevToolsActivePort"), "utf8").split("\n")[0];
  const get = async (what, options) => (await fetch(`http://127.0.0.1:${await port()}/json/${what}`, options)).json();

  /** Asks for the extension over the pipe, whose messages end in a zero byte. */
  function loadOverPipe() {
    return new Promise((resolve, reject) => {
      let heard = "";
      child.stdio[4].on("data", (chunk) => {
        heard += chunk;
        const whole = heard.split("\0");
        heard = whole.pop();
        const answer = whole.map((text) => JSON.parse(text)).find((message) => message.id === 1);
        if (answer?.error) reject(new Error(answer.error.message));
        else if (answer) resolve();
      });
      for (const end of [child.stdio[3], child.stdio[4]]) end.on("error", () => {});
      child.stdio[3].write(`${JSON.stringify({ id: 1, method: "Extensions.loadUnpacked", params: { path: extension } })}\0`);
    });
  }

  /** Developer mode, as the person turns it on: without it Chrome turns an unpacked extension off when that loads itself again. */
  async function developerMode() {
    const target = await get(`new?${encodeURIComponent("chrome://extensions")}`, { method: "PUT" });
    const page = new Session(target.webSocketDebuggerUrl);
    await waitFor("the extensions page", () => page.run("typeof chrome.developerPrivate === 'object'"));
    await page.run("chrome.developerPrivate.updateProfileConfiguration({ inDeveloperMode: true })");
    assert.equal((await page.run("chrome.developerPrivate.getProfileConfiguration()")).inDeveloperMode, true);
    await fetch(`http://127.0.0.1:${await port()}/json/close/${target.id}`);
  }

  return {
    async ready() {
      await waitFor("the browser", port, 30_000);
      if (!piped) return;
      await developerMode();
      await loadOverPipe();
    },
    targets: () => get("list"),
    /** The extension's worker, once `test` (an expression run in it) holds. */
    async worker(test = "true", ms = 40_000) {
      return waitFor("the extension", async () => {
        const session = new Session((await findCanoaWorker(await get("list"))).webSocketDebuggerUrl);
        await session.call("Runtime.enable");
        return (await session.run(test)) ? session : undefined;
      }, ms);
    },
    /** A new tab at `url`. */
    async open(url) {
      return new Session((await get(`new?${encodeURIComponent(url)}`, { method: "PUT" })).webSocketDebuggerUrl);
    },
    async close(target) {
      await fetch(`http://127.0.0.1:${await port()}/json/close/${target.id}`);
    },
    /**
     * Closes the browser, ends whatever process of it is left, and deletes the folder. A busy system may hold the files of an ended
     * process for minutes: the folder is then left to the next run.
     */
    async end() {
      try {
        const session = new Session((await get("version")).webSocketDebuggerUrl);
        await Promise.race([session.call("Browser.close"), sleep(1_000)]);
      } catch {
        // It never came up, or has gone.
      }
      for (let left = 5; left > 0; left -= 1) {
        const ids = mine(work);
        if (ids.length === 0) break;
        ids.forEach(kill);
      }
      for (let left = 50; ; left -= 1) {
        try {
          rmSync(work, { recursive: true, force: true });
          return;
        } catch {
          if (left === 0) {
            // The mark is among what may have gone already.
            writeFileSync(path.join(work, MARK), String(Date.now()));
            console.log(`     ${work} is still held by the system; the next run deletes it`);
            return;
          }
          await sleep(100);
        }
      }
    },
  };
}
