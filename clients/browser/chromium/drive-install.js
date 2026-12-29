// Agents that drive this browser, on Chrome's APIs: where the person's choice is stored, the toolbar button that stops them, and what the
// extension's own page asks. The rules are in full-control.js and drive.js.
import { NAME } from "./brand.js";
import { mayBeAt } from "./addresses.js";
import { createTabs } from "./cdp-tabs.js";
import { debugDetach, yieldTo } from "./devtools.js";
import { createDrive } from "./drive.js";
import { createCdpDriver } from "./drive-cdp.js";
import { createDriveLog } from "./drive-log.js";
import { createScriptDriver } from "./drive-script.js";
import { DRIVE_INSTRUCTIONS } from "./drive-tools.js";
import { fromPermissionsPage } from "./acp-standing.js";
import { createFullControl } from "./full-control.js";
import { markActing, unmarkActing } from "./tab-marks.js";

const CONTROL = "canoa_full_control";
const KEPT = "canoa_drive_programs";
const MENU = "canoa-stop-agents";
/** How long after an agent's last step the toolbar button still stops it, wherever the person is. */
const ACTIVE_MS = 60_000;
const REST_MS = 60_000;
const TYPES = new Set(["canoa.drive.get", "canoa.drive.set", "canoa.drive.stop", "canoa.drive.log", "canoa.drive.clear"]);

/**
 * @param machines () => the machines this browser is paired with: [{ peer, name, here }]
 * @param onChanged () => told when a machine's agents have other tools than before
 */
export function installDrive({ machines, onChanged }) {
  const debuggerBuild = chrome.runtime.getManifest().permissions.includes("debugger");
  let drive;

  const control = createFullControl({
    load: async () => (await chrome.storage.local.get(CONTROL))[CONTROL],
    save: (held) => chrome.storage.local.set({ [CONTROL]: held }),
    onOff: (peers) => {
      drive.end(peers);
      onChanged();
      toolbar();
    },
  });

  let cdp;
  let driver;
  if (debuggerBuild) {
    cdp = createTabs({
      api: chrome.debugger,
      allowed: (url) => mayBeAt(url),
      before: (tabId) => debugDetach({ tabId }).catch(() => {}),
      // "Cancel" on the browser's own bar about debugging is the person saying no to all of it.
      onEnded: (_, reason) => {
        if (reason === "canceled_by_user") stop();
      },
    });
    yieldTo(cdp.has);
    cdp.sweep().catch(() => {});
    driver = {
      ...createCdpDriver({
        tabs: cdp,
        allowed: mayBeAt,
        files: () => chrome.extension.isAllowedFileSchemeAccess(),
        apple: /mac/i.test(navigator.userAgentData?.platform ?? ""),
      }),
      attach: cdp.attach, detach: cdp.detach, held: cdp.get, all: cdp.all,
    };
  } else {
    driver = createScriptDriver({ tabs: chrome.tabs, scripting: chrome.scripting });
  }

  const log = createDriveLog({ storage: chrome.storage.local });
  drive = createDrive({
    browser: { tabs: chrome.tabs, windows: chrome.windows, webNavigation: chrome.webNavigation },
    control,
    driver,
    debuggerBuild,
    log,
    mark: async (tabId, { principal, label }) => {
      await chrome.action.setBadgeText({ tabId, text: "■" });
      await markActing({ tabId, peer: principal, label, driven: true });
    },
    unmark: async (tabId) => {
      await chrome.action.setBadgeText({ tabId, text: "" });
      await unmarkActing(tabId);
    },
    onChange: () => toolbar(),
    keep: {
      load: async () => (await chrome.storage.session.get(KEPT))[KEPT],
      save: (held) => chrome.storage.session.set({ [KEPT]: held }),
    },
  });

  // The button is the stop while an agent works, and while the tab in front is an agent's; otherwise it opens the panel.
  let front;
  // Not known yet: a worker that ended while an agent worked left the button as the stop.
  let stops;
  let again;
  function toolbar() {
    const { running, lastCall } = drive.activity();
    const left = running > 0 ? ACTIVE_MS : lastCall + ACTIVE_MS - Date.now();
    const active = Object.keys(control.machines()).length > 0 && left > 0;
    clearTimeout(again);
    if (active) again = setTimeout(toolbar, left + 100);
    const now = active || (front !== undefined && drive.drives(front));
    if (now === stops) return;
    stops = now;
    chrome.sidePanel.setPanelBehavior({ openPanelOnActionClick: !stops }).catch(() => {});
    chrome.action.setBadgeBackgroundColor({ color: "#b3261e" }).catch(() => {});
    chrome.action.setBadgeText({ text: stops ? "■" : "" }).catch(() => {});
    chrome.action.setTitle({ title: stops ? "Stop agents in this browser" : NAME }).catch(() => {});
  }
  const lookInFront = async () => {
    const [tab] = await chrome.tabs.query({ active: true, lastFocusedWindow: true });
    front = tab?.id;
    toolbar();
  };
  chrome.tabs.onActivated.addListener(() => lookInFront().catch(() => {}));
  chrome.windows.onFocusChanged.addListener(() => lookInFront().catch(() => {}));
  lookInFront().catch(() => {});

  function stop() {
    return control.stop();
  }

  chrome.action.onClicked.addListener((tab) => {
    // Not waited for anything first: the panel opens only within the click.
    if (stops) stop();
    else chrome.sidePanel.open({ windowId: tab.windowId }).catch(() => {});
  });
  chrome.runtime.onInstalled.addListener(() => {
    chrome.contextMenus.create({ id: MENU, title: "Stop agents in this browser", contexts: ["action"] });
  });
  chrome.contextMenus.onClicked.addListener((info) => {
    if (info.menuItemId === MENU) stop();
  });
  setInterval(() => drive.rest(), REST_MS);

  async function view() {
    await control.ready;
    const on = control.machines();
    return {
      debuggerBuild,
      files: !debuggerBuild || (await chrome.extension.isAllowedFileSchemeAccess()),
      machines: (await machines()).map((machine) => ({ ...machine, on: on[machine.peer] !== undefined, since: on[machine.peer]?.since ?? null })),
      tabs: drive.drivenTabs().size,
    };
  }

  async function answer(message, sender) {
    if (message.type === "canoa.drive.log") return { entries: await log.read() };
    if (message.type === "canoa.drive.clear") {
      await log.clear();
      return { entries: [] };
    }
    if (message.type === "canoa.drive.stop") {
      await stop();
      return view();
    }
    if (message.type === "canoa.drive.set") {
      // No agent can act on this page at all. Should one ever be on it, what it clicks is not the person's choice.
      if (cdp?.has(sender.tab?.id)) throw new Error("An agent has this page, so nothing can be turned on from it");
      if (message.on === true && !(await machines()).some(({ peer }) => peer === message.peer)) throw new Error("That machine is not paired with this browser");
      await control.set(message.peer, message.on === true);
      onChanged();
    }
    return view();
  }

  chrome.runtime.onMessage.addListener((message, sender, reply) => {
    if (!TYPES.has(message?.type) || !fromPermissionsPage(sender, chrome.runtime)) return false;
    answer(message, sender).then(reply, (error) => reply({ error: String(error?.message ?? error) }));
    return true;
  });

  return {
    /** What a program on this machine is given in place of the tools for one tab, or undefined while the person has not said so. */
    async toolsFor({ principal, machine, label, where, local }) {
      await control.ready;
      if (!control.allows(machine)) return undefined;
      return {
        tools: drive.tools,
        instructions: DRIVE_INSTRUCTIONS,
        call: (name, args) => drive.call({ principal, machine, label, where, local, name, args }),
      };
    },
    /** A program is gone. */
    forget: (principal) => drive.forget(principal),
    /** A machine is no longer paired with this browser. */
    unpaired: (peer) => control.set(peer, false).catch(() => {}),
    drivenTabs: () => drive.drivenTabs(),
    busy: () => {
      const { running, lastCall } = drive.activity();
      return running > 0 || Date.now() - lastCall < ACTIVE_MS;
    },
  };
}
