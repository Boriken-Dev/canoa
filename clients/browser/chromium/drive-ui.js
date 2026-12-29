// The part of the permissions page about agents that drive the whole browser: the Canoa on this computer, the machines, the stop, the log.
import { NAME, PROGRAM } from "./brand.js";
import { asksOffLine } from "./host-watch.js";

const at = (id) => document.getElementById(id);

async function ask(message) {
  const reply = await chrome.runtime.sendMessage(message);
  if (reply?.error) throw new Error(reply.error);
  return reply;
}

const failed = (where) => (error) => { at(where).textContent = String(error?.message ?? error); };
// Why the last press of Start came to nothing: the status asked for later need not say it again.
let startFailed;

function showHere({ state, paired, changed, why, forbidden, host, canPin, notice }) {
  const running = state === "running";
  if (running) startFailed = undefined;
  const reason = why ?? startFailed;
  at("here").textContent = running
    ? paired ? `${host.name} runs here, and this browser is paired with it.`
      : changed ? `Another ${NAME} than the one this browser was paired with runs here. Pair again to use it.`
        : canPin ? `${NAME} runs here. Pair this browser with it to let its agents reach you.`
          : `${NAME} runs here, with a key this browser cannot pair with by a PIN.`
    : state === "stopped" ? `${NAME} is not running.${reason ? ` ${reason}` : ""}`
      : state === "not-installed" ? (forbidden ? `${NAME} is installed here for another extension: run ${PROGRAM} native install again.` : `${NAME} is not installed for this browser: run ${PROGRAM} native install.`)
        : `${NAME} cannot be reached${why ? `: ${why}` : "."}`;
  if (notice) at("here").textContent += ` ${notice}`;
  at("here-start").hidden = state !== "stopped";
  at("here-pair").hidden = !running || paired || !canPin;
  at("here-unpair").hidden = !paired;
  showAsks(running && paired).catch(() => { at("here-asks").hidden = true; });
}

// Whether the side panel may show what agents left, by what the host grants this browser's key.
async function showAsks(here) {
  const line = here ? asksOffLine((await ask({ type: "canoa.host.control", method: "host/grants", params: {} })).result?.grants) : "";
  at("here-asks").textContent = line;
  at("here-asks").hidden = line === "";
}

function showMachines({ machines, debuggerBuild, files, tabs }) {
  const on = machines.some((machine) => machine.on);
  at("no-machines").hidden = machines.length > 0;
  at("drive-build").hidden = debuggerBuild;
  at("drive-files").hidden = files;
  at("drive-stop").hidden = !on;
  at("machines").replaceChildren(...machines.map((machine) => {
    const row = document.createElement("li");
    const label = document.createElement("label");
    const box = document.createElement("input");
    box.type = "checkbox";
    box.checked = machine.on;
    box.addEventListener("change", () => turn(machine, box.checked, debuggerBuild));
    const words = document.createElement("span");
    words.textContent = `Let agents on ${machine.name} drive this browser`;
    if (machine.here && machine.name !== "this computer") words.textContent += " (this computer)";
    label.title = machine.peer;
    label.append(box, words);
    row.append(label);
    return row;
  }));
  at("drive-status").textContent = tabs > 0 ? `Agents have ${tabs} ${tabs === 1 ? "tab" : "tabs"} now.` : "";
}

async function turn({ peer }, on, debuggerBuild) {
  try {
    // Without the debugger the page's scripts do it, which the browser asks about itself, within this click.
    if (on && !debuggerBuild && !(await chrome.permissions.request({ origins: ["https://*/*", "http://*/*"] }))) throw new Error("The browser was not allowed to reach the sites");
    showMachines(await ask({ type: "canoa.drive.set", peer, on }));
  } catch (error) {
    await refresh();
    failed("drive-status")(error);
  }
}

const time = new Intl.DateTimeFormat(undefined, { dateStyle: "short", timeStyle: "medium" });

function showLog({ entries }) {
  at("log").tBodies[0].replaceChildren(...entries.map(({ at: when, who, where, tool, tabId, site, ok }) => {
    const row = document.createElement("tr");
    for (const text of [time.format(when), who, where ?? "", tool.replace(/^browser_/, "").replaceAll("_", " "), tabId ?? "", site, ok ? "" : "did not work"]) {
      const cell = document.createElement("td");
      cell.textContent = String(text);
      row.append(cell);
    }
    return row;
  }));
}

async function refresh() {
  await Promise.all([
    // A checkout never updates itself, and has nobody to answer this.
    chrome.runtime.sendMessage({ type: "canoa.update.get" }).then((reply) => { at("update").hidden = reply?.state !== true; }, () => {}),
    ask({ type: "canoa.host.status" }).then(showHere).catch(failed("here")),
    ask({ type: "canoa.drive.get" }).then(showMachines).catch(failed("drive-status")),
    at("drive-log").open ? ask({ type: "canoa.drive.log" }).then(showLog).catch(failed("drive-status")) : undefined,
  ]);
}

at("here-start").addEventListener("click", async () => {
  at("here").textContent = `Starting ${NAME}…`;
  try {
    const view = await ask({ type: "canoa.host.start" });
    startFailed = view.state === "running" ? undefined : view.why;
    await refresh();
  } catch (error) {
    failed("here")(error);
  }
});
at("here-pair").addEventListener("submit", async (event) => {
  event.preventDefault();
  try {
    // The answer says it is paired; asking again takes as long as the host takes to answer.
    showHere(await ask({ type: "canoa.host.pair", pin: at("pin").value.trim() }));
    at("pin").value = "";
    await refresh();
  } catch (error) {
    failed("here")(error);
  }
});
at("here-unpair").addEventListener("click", () => ask({ type: "canoa.host.unpair" }).then(showHere).catch(failed("here")));
at("update-now").addEventListener("click", () => ask({ type: "canoa.update.now" }).catch(failed("drive-status")));
at("drive-stop").addEventListener("click", () => ask({ type: "canoa.drive.stop" }).then(showMachines).catch(failed("drive-status")));
at("drive-log").addEventListener("toggle", () => refresh());
at("log-clear").addEventListener("click", () => ask({ type: "canoa.drive.clear" }).then(showLog).catch(failed("drive-status")));
// The toolbar button, a pairing or a call changes this behind the page.
let soon;
chrome.storage.onChanged.addListener(() => {
  clearTimeout(soon);
  soon = setTimeout(refresh, 200);
});
await refresh();
