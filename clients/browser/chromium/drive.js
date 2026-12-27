// Agents of a machine the person gave the browser to (full-control.js), driving it: which tab is whose, one thing at a time on each, what
// is said after an action, and the stop. What a tool does to a page is the driver's: drive-cdp.js, or drive-script.js without a debugger.
import { addressOf, isNewTabPage, mayBeAt, siteOf } from "./addresses.js";
import { DialogOpened, Ended } from "./cdp-tabs.js";
import { checkArguments, driveTools } from "./drive-tools.js";

/** A tab nothing was asked of for this long is let go by the debugger, and taken again at the next call. It stays the program's. */
const IDLE_MS = 10 * 60_000;
/** The most any call takes, under what the host waits for an answer. */
const CALL_MS = 170_000;
/** How long the address that takes the place of a new-tab page has, when the call does not say. */
const LEAVE_MS = 30_000;
const STOPPED = "The person stopped agents in this browser. Do not go on; only they can turn it on again, on the extension's page.";

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** Each tool that acts on a tab: the driver's method, whether it acts on the page, and whether it goes past what is running there. */
const ON_A_TAB = {
  browser_navigate: ["navigate", { acts: true, goes: true }],
  browser_history: ["history", { acts: true, goes: true }],
  browser_snapshot: ["snapshot", {}],
  browser_read_page: ["read", {}],
  browser_screenshot: ["screenshot", {}],
  browser_click: ["click", { acts: true }],
  browser_hover: ["hover", { acts: true }],
  browser_drag: ["drag", { acts: true }],
  browser_scroll: ["scroll", { acts: true }],
  browser_type: ["type", { acts: true }],
  browser_fill: ["fill", { acts: true }],
  browser_fill_form: ["fillForm", { acts: true }],
  browser_select: ["select", { acts: true }],
  browser_check: ["check", { acts: true }],
  browser_press: ["press", { acts: true }],
  browser_upload: ["upload", { acts: true }],
  browser_dialog: ["dialog", { acts: true, beside: true }],
  browser_wait: ["wait", { acts: true }],
  browser_evaluate: ["evaluate", {}],
  browser_console: ["console", { beside: true }],
  browser_network: ["network", { beside: true }],
  browser_resize: ["resize", {}],
  browser_devtools: ["devtools", {}],
  browser_list_webmcp: ["listWebMcp", {}],
  browser_call_webmcp: ["callWebMcp", {}],
  browser_discover_mcp: ["discoverMcp", {}],
};

/**
 * @param browser { tabs, windows, webNavigation } of chrome
 * @param control what `createFullControl` gives
 * @param driver the tools on a tab; `attach(tabId)` gives what they take, `detach(tabId, why)` lets it go, `held(tabId)` looks without taking
 * @param debuggerBuild whether the driver has the debugger
 * @param log what `createDriveLog` gives
 * @param mark (tabId, { principal, label }) => shows the person whose tab it is; `unmark(tabId)` ends that
 * @param onChange () => told when what is driven changed, or a tool ran
 * @param keep { load, save } for what a new worker is to know of the last one's tabs
 */
export function createDrive({ browser, control, driver, debuggerBuild, log, mark = async () => {}, unmark = async () => {}, onChange = () => {}, keep, now = Date.now, callMs = CALL_MS }) {
  const tools = driveTools(debuggerBuild);
  const programs = new Map();
  const owners = new Map();
  const queues = new Map();
  let lastCall = 0;
  let running = 0;

  // The tabs a program had when the last worker ended: its own again when it comes back, and anyone's until then.
  const earlier = Promise.resolve(keep?.load()).then((stored) => new Map(Array.isArray(stored) ? stored : []), () => new Map());
  const remember = () => {
    const held = [...programs].map(([principal, program]) => [principal, { current: program.current, tabs: [...owners].filter(([, owner]) => owner === principal).map(([tabId]) => tabId) }]);
    Promise.resolve(keep?.save(held)).catch(() => {});
  };

  async function programOf({ principal, machine, label, local }) {
    let program = programs.get(principal);
    if (program === undefined) {
      program = { principal, machine, label, local, current: undefined, stops: new Set() };
      programs.set(principal, program);
      const before = (await earlier).get(principal);
      for (const tabId of before?.tabs ?? []) if (!owners.has(tabId)) owners.set(tabId, principal);
      if (before !== undefined && owners.get(before.current) === principal) program.current ??= before.current;
    }
    return program;
  }

  /** Whether the person stopped this program, or it went, since it was asked to do something. */
  const gone = (program) => programs.get(program.principal) !== program || !control.allows(program.machine);

  const labelOf = (principal) => programs.get(principal)?.label ?? "another program";

  function own(program, tabId) {
    const isNew = owners.get(tabId) !== program.principal;
    owners.set(tabId, program.principal);
    program.current = tabId;
    if (isNew) {
      remember();
      onChange();
    }
    return mark(tabId, { principal: program.principal, label: program.label }).catch(() => {});
  }

  async function letGo(tabId, why) {
    owners.delete(tabId);
    for (const program of programs.values()) if (program.current === tabId) program.current = undefined;
    remember();
    await driver.detach(tabId, why);
    await unmark(tabId).catch(() => {});
    onChange();
  }

  function notAnothers(program, tabId) {
    const owner = owners.get(tabId);
    if (owner !== undefined && owner !== program.principal) throw new Error(`Tab ${tabId} is ${labelOf(owner)}'s, which is using it now. Work in one of your own: browser_new_tab`);
  }

  async function tabOf(program, tabId) {
    if (tabId === undefined) throw new Error("You have no tab yet: open one with browser_navigate or browser_new_tab, or name one of browser_list_tabs");
    const tab = await browser.tabs.get(tabId).catch(() => null);
    if (tab === null) {
      if (program.current === tabId) program.current = undefined;
      throw new Error(`There is no tab ${tabId}`);
    }
    notAnothers(program, tabId);
    return tab;
  }

  const forbidden = (program, tab) => [tab.url ?? "", tab.pendingUrl ?? ""].find((url) => url !== "" && !mayBeAt(url, program));

  /** Whether the first page of a tab has not come: an empty one of this handler's own has, or is about to. */
  const onNoPage = (tab) => tab.url === "" && Boolean(tab.pendingUrl) && !tab.pendingUrl.startsWith("about:");

  async function openTab(program, { window = false, front = false }) {
    let tab;
    // Behind the tab in front, in the window the person used last; one of its own when no window is open.
    const last = window ? null : await browser.windows.getLastFocused({ windowTypes: ["normal"] }).catch(() => null);
    if (last === null || last === undefined) tab = (await browser.windows.create({ url: "about:blank", focused: front, type: "normal" })).tabs[0];
    else tab = await browser.tabs.create({ url: "about:blank", active: front, windowId: last.id });
    if (gone(program)) {
      // Nobody's, and nothing is in it.
      browser.tabs.remove(tab.id).catch(() => {});
      throw new Ended(STOPPED);
    }
    await own(program, tab.id);
    return tab;
  }

  /**
   * Takes a tab from the new-tab page, or from none when its first one never came, straight to an address: no debugger may be attached
   * to either. Never to an empty page: one this extension asks for has the extension's own origin.
   */
  async function leaveNewTab(tabId, url, run, ms = LEAVE_MS) {
    if (url.startsWith("about:")) throw new Error("The new-tab page is as empty as this one gets: open an empty page with browser_new_tab");
    await browser.tabs.update(tabId, { url });
    const until = now() + ms;
    for (;;) {
      if (run.over) throw new Ended(STOPPED);
      const tab = await browser.tabs.get(tabId);
      const left = Boolean(tab.url) && !isNewTabPage(tab.url);
      if (left && tab.status !== "loading") return "Went there.";
      // With no page at all, the address that gave none stays the pending one.
      if (!left && (!tab.url || !tab.pendingUrl) && tab.status !== "loading") throw new Error(`${url} gave no page: a download, or an answer with nothing in it. The tab is where it was.`);
      if (now() > until) {
        if (left) return `Went there. The page is still loading after ${Math.round(ms / 1000)} seconds.`;
        throw new Error(`${url} did not open in ${Math.round(ms / 1000)} seconds`);
      }
      await sleep(50);
    }
  }

  /** One thing at a time on a tab: two calls at once would each act on a page the other is changing. */
  function inTurn(tabId, work) {
    const before = queues.get(tabId) ?? Promise.resolve();
    const done = before.then(work, work);
    const settled = done.then(() => {}, () => {});
    queues.set(tabId, settled);
    settled.then(() => {
      if (queues.get(tabId) === settled) queues.delete(tabId);
    });
    return done;
  }

  const describe = (dialog) => `The page shows a dialog, ${dialog.type}: "${dialog.message}"${dialog.type === "prompt" ? ` (it suggests "${dialog.defaultPrompt}")` : ""}. The page waits: answer with browser_dialog.`;

  /** What an action left behind, for the agent to know without looking again. */
  async function after(program, tabId, held, { snapshot }) {
    const said = [...(held?.happened?.splice(0) ?? [])];
    if (held?.dialog) said.push(describe(held.dialog));
    const tab = await browser.tabs.get(tabId).catch(() => null);
    if (tab === null) return [...said, "The tab closed."];
    said.push(`Tab ${tabId}: ${tab.title || "(no title)"} — ${tab.pendingUrl || tab.url}`);
    if (snapshot && !held?.dialog) said.push(forbidden(program, tab) === undefined ? await driver.snapshot(held) : "It is a page no agent can act on.");
    return said;
  }

  async function onTab(program, name, args, run) {
    const [method, { acts = false, goes = false, beside = false }] = ON_A_TAB[name];
    let { tabId = program.current } = args;
    if (name === "browser_navigate") {
      if (!mayBeAt(addressOf(args.url), program)) throw new Error("No agent can go there: it is one of the browser's own pages, or a file of the computer it runs on");
      if (tabId === undefined || (args.tabId === undefined && (await browser.tabs.get(tabId).catch(() => null)) === null)) tabId = (await openTab(program, {})).id;
    }
    const tab = await tabOf(program, tabId);
    const bad = forbidden(program, tab);
    if (bad !== undefined && (name !== "browser_navigate" || !isNewTabPage(bad))) throw new Error(`Tab ${tabId} is on one of the browser's own pages, or a file, where no agent can act: open another with browser_new_tab`);
    await own(program, tabId);
    const work = async () => {
      // Its turn may come after the person stopped it, or after its program was told it took too long.
      if (run.over || gone(program)) throw new Ended(STOPPED);
      const went = bad === undefined && !(name === "browser_navigate" && onNoPage(tab)) ? undefined : await leaveNewTab(tabId, addressOf(args.url), run, args.timeout_seconds === undefined ? undefined : args.timeout_seconds * 1000);
      const held = await driver.attach(tabId);
      if (run.over || gone(program)) {
        if (!owners.has(tabId)) await driver.detach(tabId, STOPPED);
        throw new Ended(STOPPED);
      }
      if (held.dialog && !beside) return { text: describe(held.dialog), isError: true, tabId };
      // The tab may have gone elsewhere while this waited for its turn.
      const there = await browser.tabs.get(tabId).catch(() => null);
      if (there !== null && forbidden(program, there) !== undefined) throw new Error("The tab went to a page no agent can act on");
      let result;
      try {
        result = went ?? (await driver[method](held, args, { local: program.local }));
        if (typeof result === "string") result = { text: result };
        if (acts && !goes) await driver.settle(held);
      } catch (error) {
        if (!(error instanceof DialogOpened)) throw error;
        // The page did what was asked and now asks something itself.
        result = { text: "" };
      }
      const said = acts || held.dialog || held.happened?.length > 0 ? await after(program, tabId, held, args) : [];
      return { ...result, text: [result.text, ...said].filter((part) => part !== "").join("\n"), tabId };
    };
    return beside ? work() : inTurn(tabId, work);
  }

  async function listTabs(program) {
    const lines = (await browser.tabs.query({})).map((tab) => {
      const owner = owners.get(tab.id);
      const whose = owner === undefined ? "the person's" : owner === program.principal ? (tab.id === program.current ? "yours, in use" : "yours") : `${labelOf(owner)}'s`;
      const closed = forbidden(program, tab) === undefined ? "" : " (no agent can act here)";
      return `${tab.id} [window ${tab.windowId}, ${whose}${tab.active ? ", in front" : ""}] ${tab.title || "(no title)"} — ${tab.pendingUrl || tab.url || ""}${closed}`;
    });
    return { text: lines.length === 0 ? "No tab is open." : lines.join("\n") };
  }

  const others = {
    browser_list_tabs: listTabs,
    async browser_new_tab(program, args, run) {
      const url = args.url === undefined ? undefined : addressOf(args.url);
      if (url !== undefined && !mayBeAt(url, program)) throw new Error("No agent can go there: it is one of the browser's own pages, or a file of the computer it runs on");
      const tab = await openTab(program, args);
      if (args.front) await browser.windows.update(tab.windowId, { focused: true });
      if (url === undefined) return { text: `Opened tab ${tab.id}.`, tabId: tab.id };
      return onTab(program, "browser_navigate", { url, tabId: tab.id, timeout_seconds: args.timeout_seconds, snapshot: args.snapshot }, run);
    },
    async browser_activate_tab(program, args) {
      const tab = await tabOf(program, args.tabId);
      await browser.tabs.update(tab.id, { active: true });
      await browser.windows.update(tab.windowId, { focused: true });
      return { text: `Tab ${tab.id} is in front.`, tabId: tab.id };
    },
    async browser_close_tab(program, args) {
      const tab = await tabOf(program, args.tabId ?? program.current);
      await driver.detach(tab.id, "The tab was closed.");
      await browser.tabs.remove(tab.id);
      return { text: `Closed tab ${tab.id}.`, tabId: tab.id };
    },
    async browser_close_window(program, args) {
      const window = await browser.windows.get(args.windowId, { populate: true }).catch(() => null);
      if (window === null) throw new Error(`There is no window ${args.windowId}`);
      for (const tab of window.tabs ?? []) notAnothers(program, tab.id);
      await browser.windows.remove(window.id);
      return { text: `Closed window ${window.id} and its ${window.tabs?.length ?? 0} tabs.` };
    },
    async browser_release_tab(program, args) {
      const tab = await tabOf(program, args.tabId ?? program.current);
      if (owners.get(tab.id) !== program.principal) throw new Error(`Tab ${tab.id} is not yours`);
      await letGo(tab.id, "The tab was given back.");
      return { text: `Tab ${tab.id} is the person's again.`, tabId: tab.id };
    },
  };

  /** Runs `work` until it ends, the person stops it, the program goes, or it has taken too long. */
  function unlessStopped(program, work) {
    return new Promise((resolve, reject) => {
      const stop = (why) => settle(reject, new Ended(why));
      const timer = setTimeout(() => stop(`That took more than ${Math.round(callMs / 1000)} seconds, and was given up`), callMs);
      const run = { over: false };
      const settle = (how, value) => {
        run.over = true;
        clearTimeout(timer);
        program.stops.delete(stop);
        how(value);
      };
      program.stops.add(stop);
      work(run).then((value) => settle(resolve, value), (error) => settle(reject, error));
    });
  }

  /** The program is gone: its tabs stay open and are the person's. */
  async function forget(principal, why = "The program that used it is gone.") {
    const program = programs.get(principal);
    if (program === undefined) return;
    for (const stop of [...program.stops]) stop(why);
    programs.delete(principal);
    await Promise.all([...owners].filter(([, owner]) => owner === principal).map(([tabId]) => letGo(tabId, why)));
    remember();
    onChange();
  }

  // The tab in front of each window, and the one that was before it.
  const fronts = new Map();
  const behind = new Map();
  const toFront = (tabId) => browser.tabs.update(tabId, { active: true }).catch(() => {});
  browser.tabs.query({ active: true }).then((tabs) => {
    for (const tab of tabs) if (!fronts.has(tab.windowId)) fronts.set(tab.windowId, [tab.id]);
  }, () => {});
  browser.tabs.onActivated.addListener(({ tabId, windowId }) => {
    fronts.set(windowId, [tabId, fronts.get(windowId)?.[0]]);
    const before = behind.get(tabId);
    behind.delete(tabId);
    if (before !== undefined) toFront(before);
  });
  browser.windows.onRemoved.addListener((windowId) => fronts.delete(windowId));

  /** A tab the page of an agent opened stays behind what the person looks at, unless they look at that page. */
  async function keepBehind(tabId, sourceTabId) {
    const tab = await browser.tabs.get(tabId);
    const [front, last] = fronts.get(tab.windowId) ?? [];
    const before = front === tabId ? last : front;
    if (before === undefined || before === sourceTabId) return;
    if (tab.active) await toFront(before);
    else {
      behind.set(tabId, before);
      setTimeout(() => behind.delete(tabId), 1_000);
    }
  }

  // Said by what the browser knows of the navigation: a new tab's `openerTabId` is the tab in front, whichever page opened it.
  browser.webNavigation.onCreatedNavigationTarget.addListener(({ sourceTabId, tabId, url }) => {
    const owner = owners.get(sourceTabId);
    if (owner === undefined || !programs.has(owner) || owners.has(tabId) || !mayBeAt(url)) return;
    owners.set(tabId, owner);
    remember();
    driver.held(sourceTabId)?.happened?.push(`The page opened tab ${tabId}: ${url || "about:blank"}`);
    mark(tabId, { principal: owner, label: programs.get(owner).label }).catch(() => {});
    keepBehind(tabId, sourceTabId).catch(() => {});
    onChange();
  });
  browser.tabs.onRemoved.addListener((tabId) => {
    if (owners.has(tabId)) letGo(tabId, "The tab closed.").catch(() => {});
  });

  return {
    tools,
    /**
     * Runs one tool for a program. `principal` is the one the browser knows it by, `machine` the key it is on, `where` what its
     * host says of who started it, and `local` whether the machine is this computer. The answer is what MCP gives an agent.
     */
    async call({ principal, machine, label, where, local, name, args = {} }) {
      await control.ready;
      if (!control.allows(machine)) return { isError: true, content: [{ type: "text", text: STOPPED }] };
      const wrong = checkArguments(tools, name, args);
      if (wrong !== null) return { isError: true, content: [{ type: "text", text: wrong }] };
      const program = await programOf({ principal, machine, label, local });
      if (gone(program)) return { isError: true, content: [{ type: "text", text: STOPPED }] };
      running += 1;
      lastCall = now();
      onChange();
      let result;
      try {
        result = await unlessStopped(program, (run) => (others[name] === undefined ? onTab(program, name, args, run) : others[name](program, args, run)));
      } catch (error) {
        result = { isError: true, text: String(error?.message ?? error).slice(0, 4000), tabId: args.tabId ?? program.current };
      } finally {
        running -= 1;
        lastCall = now();
        onChange();
      }
      const tab = result.tabId === undefined ? null : await browser.tabs.get(result.tabId).catch(() => null);
      log.add({ who: label, where, tool: name, tabId: result.tabId, site: siteOf(tab?.url), ok: result.isError !== true }).catch(() => {});
      return {
        isError: result.isError === true,
        content: [{ type: "text", text: result.text }, ...(result.image === undefined ? [] : [{ type: "image", ...result.image }])],
      };
    },
    forget,
    /** What the machines' agents do ends now. */
    end(machines) {
      const ended = [...programs.values()].filter(({ machine }) => machines.includes(machine));
      for (const { principal } of ended) forget(principal, STOPPED).catch(() => {});
      return ended.length;
    },
    /** Whether an agent has this tab. */
    drives: (tabId) => owners.has(tabId) && programs.has(owners.get(tabId)),
    drivenTabs: () => new Set([...owners].filter(([, owner]) => programs.has(owner)).map(([tabId]) => tabId)),
    /** When a tool last ran, and whether one runs now. */
    activity: () => ({ running, lastCall }),
    /** Lets the debugger go of tabs nothing was asked of for a while. */
    rest() {
      for (const held of driver.all()) if (held.dialog === null && now() - held.usedAt > IDLE_MS && !queues.has(held.tabId)) driver.detach(held.tabId, "The tab was idle.");
    },
  };
}
