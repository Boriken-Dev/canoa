// The name an end-to-end run registers its native host under for this user, which names the run's process: a run that was killed leaves
// its entry behind, and the next one knows it by that name and removes it. No entry without such a name is ever touched.
import { execFileSync } from "node:child_process";
import { readdirSync } from "node:fs";
import { homedir } from "node:os";
import path from "node:path";

const PREFIX = "dev.boriken.canoa.e2e.p";

/** The name for the run whose process is `pid`. */
export const nameOf = (pid) => `${PREFIX}${pid}`;

/** The names in `names` that are a run's whose process has ended; `runs(pid)` says whether it still goes on. */
export function leftBehind(names, runs) {
  return names.filter((name) => {
    const pid = name.startsWith(PREFIX) ? name.slice(PREFIX.length) : "";
    return /^[1-9][0-9]{0,9}$/.test(pid) && !runs(Number(pid));
  });
}

/** Whether the process `pid` is there and is a Node, as every run is: another program may have been given the number since. */
export function isRun(pid) {
  if (process.platform === "win32") {
    return execFileSync("tasklist.exe", ["/FI", `PID eq ${pid}`, "/FO", "CSV", "/NH"], { encoding: "utf8", windowsHide: true })
      .toLowerCase().includes(`"${path.basename(process.execPath).toLowerCase()}"`);
  }
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return error.code === "EPERM";
  }
}

const KEYS = ["Software\\Microsoft\\Edge", "Software\\Google\\Chrome", "Software\\Chromium"];
const FOLDERS = process.platform === "darwin"
  ? ["Microsoft Edge", "Google/Chrome", "Chromium"].map((name) => path.join(homedir(), "Library/Application Support", name))
  : ["microsoft-edge", "google-chrome", "chromium"].map((name) => path.join(homedir(), ".config", name));

/** The names of the native hosts registered for this user in Edge, Chrome and Chromium. */
export function registeredNames() {
  const found = process.platform === "win32"
    ? KEYS.flatMap((key) => {
      try {
        return execFileSync("reg.exe", ["query", `HKCU\\${key}\\NativeMessagingHosts`], { encoding: "utf8", windowsHide: true, stdio: ["ignore", "pipe", "ignore"] })
          .split(/\r?\n/).filter((line) => line.startsWith("HKEY_")).map((line) => line.slice(line.lastIndexOf("\\") + 1).trim());
      } catch {
        // The browser has none.
        return [];
      }
    })
    : FOLDERS.flatMap((folder) => {
      try {
        return readdirSync(path.join(folder, "NativeMessagingHosts")).filter((name) => name.endsWith(".json")).map((name) => name.slice(0, -5));
      } catch {
        return [];
      }
    });
  return [...new Set(found)];
}
