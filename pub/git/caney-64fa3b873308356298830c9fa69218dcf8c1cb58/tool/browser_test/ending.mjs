// Ends a browser with the run that started it, however the run ends (`process.exit`, an error nobody caught, Ctrl+C): on
// Windows ending a browser's main process can leave its other processes running.
// `ending_check.mjs` checks it.
import { spawnSync } from "node:child_process";
import { rmdirSync, rmSync } from "node:fs";
import path from "node:path";

/** Ends [child] and every process under it, at once. */
export function endTree(child) {
  if (child.exitCode !== null || child.signalCode !== null) return;
  if (process.platform === "win32") {
    spawnSync("taskkill", ["/T", "/F", "/PID", String(child.pid)], { stdio: "ignore", windowsHide: true });
  } else {
    child.kill("SIGKILL");
  }
}

/**
 * Ends the processes of the browser [program] whose profile is [folder] and whose first process has gone: on Windows a Chromium
 * browser now and then leaves some, and one that was just starting shows a moment later. Only processes of that program that name
 * this very folder are ended.
 */
function endLeft(program, folder) {
  if (process.platform !== "win32") return;
  spawnSync("powershell.exe", ["-NoProfile", "-Command",
    "for ($i = 0; $i -lt 5; $i++) { "
    + "$left = @(Get-CimInstance Win32_Process | Where-Object { $_.Name -eq $env:CANEY_PROGRAM -and $_.CommandLine -and $_.CommandLine.Contains($env:CANEY_PROFILE) }); "
    + "if (-not $left.Count -and $i) { break }; "
    + "$left | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }; Start-Sleep -Milliseconds 300 }"],
  { stdio: "ignore", windowsHide: true, env: { ...process.env, CANEY_PROGRAM: path.win32.basename(program), CANEY_PROFILE: folder } });
}

let signals = false;

/** Ends [child] when this process ends, and then deletes [folder], and the run's own folder around it when nothing else is in it. */
export function endWithRun(child, folder) {
  process.once("exit", () => {
    endTree(child);
    if (!folder) return;
    endLeft(child.spawnfile, folder);
    try {
      rmSync(folder, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
      const around = path.dirname(folder);
      if (path.basename(around).startsWith("caney-")) rmdirSync(around);
    } catch {
      // Something still holds a file of it, or the run has deleted its folder, or keeps more in it.
    }
  });
  if (signals) return;
  signals = true;
  for (const [signal, code] of [["SIGINT", 130], ["SIGTERM", 143]]) process.once(signal, () => process.exit(code));
}
