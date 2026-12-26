// Ends a browser with the run that started it, however the run ends (`process.exit`, an error nobody caught, Ctrl+C): on
// Windows ending a browser's main process can leave its other processes running.
// `ending_check.mjs` checks it.
import { spawnSync } from "node:child_process";
import { rmSync } from "node:fs";

/** Ends [child] and every process under it, at once. */
export function endTree(child) {
  if (child.exitCode !== null || child.signalCode !== null) return;
  if (process.platform === "win32") {
    spawnSync("taskkill", ["/T", "/F", "/PID", String(child.pid)], { stdio: "ignore", windowsHide: true });
  } else {
    child.kill("SIGKILL");
  }
}

let signals = false;

/** Ends [child] when this process ends, and then deletes [folder]. */
export function endWithRun(child, folder) {
  process.once("exit", () => {
    endTree(child);
    if (!folder) return;
    try {
      rmSync(folder, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    } catch {
      // Something still holds a file of it.
    }
  });
  if (signals) return;
  signals = true;
  for (const [signal, code] of [["SIGINT", 130], ["SIGTERM", 143]]) process.once(signal, () => process.exit(code));
}
