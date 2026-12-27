// Whose tab is whose, what ends an agent's work, and what one is told, over a stand-in browser. The page's side is e2e/drive.mjs.
import test from "node:test";
import assert from "node:assert/strict";
import { createTabs, Ended } from "./cdp-tabs.js";
import { createDrive } from "./drive.js";
import { createCdpDriver } from "./drive-cdp.js";
import { createScriptDriver } from "./drive-script.js";
import { debugCommand, debugDetach, yieldTo } from "./devtools.js";
import { createFullControl } from "./full-control.js";
import { handleMcpRequest } from "./mcp.js";

const HERE = `sha256:${"1".repeat(64)}`;
const THERE = `sha256:${"2".repeat(64)}`;
const SITE = "https://site.example/";
const tick = (ms = 5) => new Promise((resolve) => setTimeout(resolve, ms));

const event = () => {
  const listeners = new Set();
  return { addListener: (listener) => listeners.add(listener), tell: (...args) => { for (const listener of listeners) listener(...args); } };
};

/** Tabs and windows as chrome gives them, the first tab the person's and in front. */
function standIn() {
  const tabs = new Map([[1, { id: 1, windowId: 1, url: "https://mail.example/", title: "Mail", active: true }]]);
  let next = 2;
  const events = { onRemoved: event(), onActivated: event(), onCreatedNavigationTarget: event() };
  const activate = (id) => {
    for (const tab of tabs.values()) if (tab.windowId === tabs.get(id).windowId) tab.active = tab.id === id;
    events.onActivated.tell({ tabId: id, windowId: tabs.get(id).windowId });
  };
  const api = {
    tabs: {
      onRemoved: events.onRemoved, onActivated: events.onActivated,
      get: async (id) => { if (!tabs.has(id)) throw new Error("no tab"); return { ...tabs.get(id) }; },
      query: async ({ active } = {}) => [...tabs.values()].filter((tab) => active === undefined || tab.active === active).map((tab) => ({ ...tab })),
      create: async ({ url, active, windowId }) => {
        const id = next++;
        tabs.set(id, { id, windowId, url, title: "", active: false });
        if (active) activate(id);
        return { ...tabs.get(id) };
      },
      update: async (id, { url, active }) => {
        if (url !== undefined) tabs.get(id).url = url === `${SITE}nothing` ? tabs.get(id).url : url;
        if (active) activate(id);
        return { ...tabs.get(id) };
      },
      remove: async (id) => { tabs.delete(id); events.onRemoved.tell(id); },
    },
    windows: {
      onRemoved: event(), getLastFocused: async () => ({ id: 1 }), update: async () => {},
      get: async (id) => ({ id, tabs: [...tabs.values()].filter((tab) => tab.windowId === id) }), remove: async () => {},
    },
    webNavigation: { onCreatedNavigationTarget: events.onCreatedNavigationTarget },
  };
  return { api, held: tabs, events, activate };
}

function setUp({ keep, on = [HERE] } = {}) {
  const browser = standIn();
  const held = new Map();
  const driven = [];
  const lines = [];
  const marks = [];
  let drive;
  const control = createFullControl({ load: async () => Object.fromEntries(on.map((peer) => [peer, { since: 1 }])), save: async () => {}, onOff: (peers) => drive.end(peers) });
  const driver = {
    attach: async (tabId) => {
      if (!held.has(tabId)) held.set(tabId, { tabId, dialog: null, happened: [], usedAt: 0 });
      return held.get(tabId);
    },
    detach: async (tabId, why) => { driven.push(["detach", tabId, why]); held.delete(tabId); },
    held: (tabId) => held.get(tabId),
    all: () => [...held.values()],
    settle: async () => {},
    navigate: async (tab, { url }) => { browser.held.get(tab.tabId).url = url; return "Went there."; },
    snapshot: async () => "the tree",
    click: async (tab) => { driven.push(["click", tab.tabId]); return "Clicked."; },
    evaluate: async (tab, { expression }) => {
      if (expression === "hang") await new Promise(() => {});
      driven.push(["begin", expression]);
      await tick();
      driven.push(["end", expression]);
      return expression;
    },
  };
  drive = createDrive({
    browser: browser.api, control, driver, debuggerBuild: true, keep, callMs: 400,
    log: { add: async (line) => { lines.push(line); } },
    mark: async (tabId, { label }) => { marks.push([tabId, label]); }, unmark: async (tabId) => { marks.push([tabId, null]); },
  });
  const call = async (name, args = {}, { who = "ana", machine = HERE, local = true } = {}) => {
    const { isError, content } = await drive.call({ principal: who, machine, label: who, local, name, args });
    return isError ? `ERROR ${content[0].text}` : content[0].text;
  };
  return { browser, control, drive, driver, driven, call, lines, marks, held };
}

test("only a machine the person turned on may do anything, and it is asked at every call", async () => {
  const { call, control, driven } = setUp();
  assert.match(await call("browser_navigate", { url: SITE }, { machine: THERE }), /ERROR The person stopped/);
  assert.match(await call("browser_navigate", { url: SITE }, { machine: null }), /ERROR/);
  assert.match(await call("browser_navigate", { url: SITE }), /Went there/);
  await control.set(HERE, false);
  assert.match(await call("browser_click", { ref: "e1" }), /ERROR The person stopped/);
  assert.ok(!driven.some(([what]) => what === "click"));
});

test("a tab of its own opens behind the one in front, and another's is refused by name", async () => {
  const { call, browser, marks } = setUp();
  await call("browser_navigate", { url: SITE });
  assert.equal(browser.held.get(1).active, true);
  assert.equal(browser.held.get(1).url, "https://mail.example/");
  assert.deepEqual(marks[0], [2, "ana"]);
  await call("browser_navigate", { url: `${SITE}bea` }, { who: "bea" });
  assert.equal(browser.held.size, 3);
  assert.match(await call("browser_click", { tabId: 2, ref: "e1" }, { who: "bea" }), /ERROR Tab 2 is ana's/);
  assert.match(await call("browser_close_tab", { tabId: 2 }, { who: "bea" }), /ERROR Tab 2 is ana's/);
  assert.match(await call("browser_close_window", { windowId: 1 }, { who: "bea" }), /ERROR Tab 2 is ana's/);
  const list = await call("browser_list_tabs");
  assert.match(list, /^1 \[window 1, the person's, in front\]/m);
  assert.match(list, /^2 \[window 1, yours, in use\]/m);
  assert.match(list, /^3 \[window 1, bea's\]/m);
});

test("no agent acts on a page of the browser or of an extension, however the tab got there", async () => {
  const { call, browser, driven } = setUp();
  assert.match(await call("browser_navigate", { url: "chrome-extension://abc/permissions.html" }), /ERROR No agent can go there/);
  assert.match(await call("browser_new_tab", { url: "edge://settings" }), /ERROR No agent can go there/);
  assert.equal(browser.held.size, 1, "and no tab is opened for it");
  browser.held.set(9, { id: 9, windowId: 1, url: "chrome-extension://abc/permissions.html", title: "Canoa", active: false });
  assert.match(await call("browser_click", { tabId: 9, ref: "e1" }), /ERROR Tab 9 is on one of the browser's own pages/);
  await call("browser_navigate", { url: SITE });
  browser.held.get(2).pendingUrl = "chrome-extension://abc/permissions.html";
  assert.match(await call("browser_click", { ref: "e1" }), /ERROR/);
  assert.match(await call("browser_navigate", { url: "file:///C:/notes.txt" }, { who: "far", local: false }), /ERROR No agent can go there/);
  assert.ok(!driven.some(([what]) => what === "click"));
});

test("a new-tab page goes straight to the address, never by an empty page, which would be this extension's own", async () => {
  const { call, browser } = setUp();
  const asked = [];
  const { update } = browser.api.tabs;
  browser.api.tabs.update = (id, change) => { if (change.url !== undefined) asked.push(change.url); return update(id, change); };
  const newTab = (id) => browser.held.set(id, { id, windowId: 1, url: "chrome://newtab/", title: "New Tab", active: false });
  newTab(8);
  assert.match(await call("browser_navigate", { url: SITE, tabId: 8 }), /^Went there\./);
  assert.deepEqual(asked, [SITE]);
  newTab(9);
  assert.match(await call("browser_navigate", { url: `${SITE}nothing`, tabId: 9 }), /ERROR .*gave no page/);
  assert.match(await call("browser_evaluate", { expression: "1", tabId: 9 }), /ERROR Tab 9 is on one of the browser's own pages/);
  assert.match(await call("browser_navigate", { url: "about:blank", tabId: 9 }), /ERROR .*browser_new_tab/);
  assert.deepEqual(asked, [SITE, `${SITE}nothing`]);
});

test("a new tab whose first page never came is on no page, and can still be taken to one", async () => {
  const { call, browser } = setUp();
  const { update } = browser.api.tabs;
  // As a browser leaves it: no address, the one that gave no page still pending, and nothing loading.
  const none = { id: 8, windowId: 1, url: "", pendingUrl: `${SITE}nothing`, status: "complete", title: "", active: false };
  browser.held.set(8, { ...none, pendingUrl: "chrome://newtab/", status: "loading" });
  browser.api.tabs.update = async (id, change) => (change.url === none.pendingUrl ? browser.held.set(id, none).get(id) : update(id, change));
  assert.match(await call("browser_navigate", { url: none.pendingUrl, tabId: 8 }), /ERROR .*gave no page/);
  assert.match(await call("browser_navigate", { url: "about:blank", tabId: 8 }), /ERROR .*browser_new_tab/);
  assert.match(await call("browser_navigate", { url: SITE, tabId: 8 }), /^Went there\./);
});

test("two calls on one tab run after each other", async () => {
  const { call, driven } = setUp();
  await call("browser_navigate", { url: SITE });
  await Promise.all([call("browser_evaluate", { expression: "a" }), call("browser_evaluate", { expression: "b" })]);
  assert.deepEqual(driven.map(([what, name]) => what + name), ["begina", "enda", "beginb", "endb"]);
});

test("the stop ends what runs, keeps what waits from beginning, and gives the tabs back open", async () => {
  const { call, control, driven, browser, drive } = setUp();
  await call("browser_navigate", { url: SITE });
  const running = call("browser_evaluate", { expression: "hang" });
  const waiting = call("browser_click", { ref: "e1" });
  await tick();
  await control.stop();
  assert.match(await running, /ERROR The person stopped/);
  assert.match(await waiting, /ERROR The person stopped/);
  await tick();
  assert.ok(!driven.some(([what]) => what === "click"));
  assert.ok(driven.some(([what, tabId]) => what === "detach" && tabId === 2));
  assert.ok(browser.held.has(2));
  assert.equal(drive.drivenTabs().size, 0);
});

test("the stop reaches a call whose tab is still being taken, and one whose tab is still being opened", async () => {
  const { call, control, driver, driven, drive, browser } = setUp();
  await call("browser_navigate", { url: SITE });
  let taken;
  const { attach } = driver;
  driver.attach = (tabId) => new Promise((resolve) => { taken = () => resolve(attach(tabId)); });
  const taking = call("browser_click", { ref: "e1" });
  await tick();
  await control.stop();
  taken();
  assert.match(await taking, /ERROR The person stopped/);
  await tick();
  assert.ok(!driven.some(([what]) => what === "click"), "nothing is done to the page");
  assert.equal(driven.at(-1)[0], "detach");
  driver.attach = attach;

  await control.set(HERE, true);
  const { create } = browser.api.tabs;
  let opened;
  browser.api.tabs.create = (options) => new Promise((resolve) => { opened = () => resolve(create(options)); });
  const opening = call("browser_new_tab");
  await tick();
  const open = browser.held.size;
  await control.stop();
  opened();
  assert.match(await opening, /ERROR The person stopped/);
  await tick();
  assert.equal(browser.held.size, open, "the empty tab is not left behind");
  assert.equal(drive.drivenTabs().size, 0);
});

test("without a debugger, a form being filled stops at the field it is at", async () => {
  const filled = [];
  let go;
  const driver = createScriptDriver({ tabs: {}, scripting: { executeScript: async ({ files, args }) => {
    if (files !== undefined) return [];
    filled.push(args[0].selector);
    await new Promise((resolve) => { go = resolve; });
    return [{ result: { name: "it" } }];
  } } });
  const tab = await driver.attach(5);
  const filling = driver.fillForm(tab, { fields: [{ selector: "#a", value: "1" }, { selector: "#b", value: "2" }] });
  filling.catch(() => {});
  await tick();
  await driver.detach(5, "stopped");
  go();
  await tick();
  go();
  await assert.rejects(filling, /stopped/);
  assert.deepEqual(filled, ["#a"]);
});

test("a call that never ends is given up, and the tab goes on", async () => {
  const { call } = setUp();
  await call("browser_navigate", { url: SITE });
  assert.match(await call("browser_evaluate", { expression: "hang" }), /ERROR That took more than/);
});

test("a page that shows a dialog says so instead of hanging", async () => {
  const { call, held } = setUp();
  await call("browser_navigate", { url: SITE });
  held.get(2).dialog = { type: "confirm", message: "Remove it?" };
  assert.match(await call("browser_click", { ref: "e1" }), /ERROR The page shows a dialog, confirm: "Remove it\?".*browser_dialog/s);
});

test("a program that goes gives its tabs back; one that was there before a new worker has them again", async () => {
  let stored;
  const keep = { load: async () => stored, save: async (held) => { stored = structuredClone(held); } };
  const first = setUp({ keep });
  await first.call("browser_navigate", { url: SITE });
  const second = setUp({ keep });
  second.browser.held.set(2, { id: 2, windowId: 1, url: SITE, title: "Site", active: false });
  assert.match(await second.call("browser_click", { ref: "e1" }), /Clicked/);
  await second.drive.forget("ana");
  assert.equal(second.drive.drivenTabs().size, 0);
  assert.match(await second.call("browser_click", { tabId: 2, ref: "e1" }, { who: "bea" }), /Clicked/);
  assert.deepEqual(second.marks.at(-1), [2, "bea"]);
});

test("a tab the page opens is its program's, stays behind the person's, and is told of", async () => {
  const { call, browser, held } = setUp();
  await call("browser_navigate", { url: SITE });
  browser.held.set(7, { id: 7, windowId: 1, url: SITE, title: "", active: false });
  browser.activate(7);
  browser.events.onCreatedNavigationTarget.tell({ sourceTabId: 2, tabId: 7, url: `${SITE}opened` });
  await tick();
  assert.equal(browser.held.get(1).active, true, "the person's tab is in front again");
  assert.match(held.get(2).happened.join(), /opened tab 7/);
  assert.match(await call("browser_click", { tabId: 7, ref: "e1" }, { who: "bea" }), /ERROR Tab 7 is ana's/);
  // One the person opens from their own page is nobody's.
  browser.held.set(8, { id: 8, windowId: 1, url: SITE, title: "", active: false });
  browser.events.onCreatedNavigationTarget.tell({ sourceTabId: 1, tabId: 8, url: SITE });
  assert.match(await call("browser_list_tabs"), /^8 \[window 1, the person's\]/m);
});

test("the log has the tool, the tab and the site, and no address, text or argument", async () => {
  const { call, lines } = setUp();
  await call("browser_navigate", { url: `${SITE}private?q=secret` });
  await call("browser_evaluate", { expression: "secret" });
  assert.deepEqual(lines.map(({ tool, tabId, site, ok }) => [tool, tabId, site, ok]), [["browser_navigate", 2, "https://site.example", true], ["browser_evaluate", 2, "https://site.example", true]]);
  assert.doesNotMatch(JSON.stringify(lines), /secret|private/);
});

test("over MCP, a machine that drives has these tools alone, and one that does not is told whose choice it is", async () => {
  const common = { peerId: "p", trustedPeers: new Set(["p"]), grants: [], dispatch: async () => ({}) };
  const rpc = (method, params = {}) => ({ jsonrpc: "2.0", id: 1, method, params });
  const asked = [];
  const drive = { tools: [{ name: "browser_snapshot" }], instructions: "Work in tabs of your own.", call: async (name, args) => { asked.push([name, args]); return { isError: false, content: [{ type: "text", text: "x" }, { type: "image", data: "AA==", mimeType: "image/png" }] }; } };
  assert.equal((await handleMcpRequest({ ...common, drive, request: rpc("initialize", { protocolVersion: "2025-11-25" }) })).result.instructions, drive.instructions);
  assert.deepEqual((await handleMcpRequest({ ...common, drive, request: rpc("tools/list") })).result.tools, drive.tools);
  const answer = await handleMcpRequest({ ...common, drive, request: rpc("tools/call", { name: "browser_snapshot", arguments: { tabId: 3 } }) });
  assert.equal(answer.result.content[1].type, "image");
  assert.deepEqual(asked, [["browser_snapshot", { tabId: 3 }]]);
  const refused = await handleMcpRequest({ ...common, request: rpc("tools/call", { name: "browser_evaluate", arguments: {} }) });
  assert.equal(refused.result.isError, true);
  assert.match(refused.result.content[0].text, /Only they can turn it on/);
});

/** chrome.debugger, answering what a page at `url` would. */
function debuggerApi({ url = SITE, answers = {} } = {}) {
  const sent = [];
  const api = {
    sent, onEvent: event(), onDetach: event(), attach: async () => {}, detach: async ({ tabId }) => { sent.push(["detach", tabId]); }, getTargets: async () => [],
    sendCommand: async (target, method, params) => {
      sent.push([method, params]);
      if (method === "Page.getFrameTree") return { frameTree: { frame: { id: "TOP", url } } };
      return answers[method]?.(params) ?? {};
    },
  };
  return api;
}
const allowed = (url) => !url.startsWith("chrome-extension:");

test("a tab that reaches a page no agent may act on is let go with no command in between", async () => {
  const api = debuggerApi();
  const forbidden = [];
  const tabs = createTabs({ api, allowed, onForbidden: (tabId) => forbidden.push(tabId) });
  const tab = await tabs.attach(5);
  api.sent.length = 0;
  api.onEvent.tell({ tabId: 5 }, "Page.frameNavigated", { frame: { id: "TOP", url: "chrome-extension://abc/permissions.html" } });
  assert.deepEqual(api.sent, [["detach", 5]]);
  assert.deepEqual(forbidden, [5]);
  await assert.rejects(tabs.send(tab, "Runtime.evaluate"), Ended);
  const there = createTabs({ api: debuggerApi({ url: "chrome-extension://abc/permissions.html" }), allowed });
  await assert.rejects(there.attach(6), /own pages/);
});

test("an empty page of the extension's own origin is let go as its pages are", async () => {
  const api = debuggerApi();
  const tabs = createTabs({ api, allowed });
  await tabs.attach(5);
  const made = (origin) => api.onEvent.tell({ tabId: 5 }, "Runtime.executionContextCreated", { context: { id: 1, uniqueId: "1.1", origin, auxData: { isDefault: true, frameId: "TOP" } } });
  made("https://site.example");
  made("://");
  assert.equal(tabs.has(5), true);
  api.sent.length = 0;
  made("chrome-extension://abc");
  assert.deepEqual(api.sent, [["detach", 5]]);
  assert.equal(tabs.has(5), false);
});

test("a tab given back while it is still being taken is let go", async () => {
  let answer;
  const api = debuggerApi({ answers: { "Page.enable": () => new Promise((resolve) => { answer = resolve; }) } });
  const tabs = createTabs({ api, allowed });
  const taking = tabs.attach(5);
  taking.catch(() => {});
  await tick();
  await tabs.detach(5, "stopped");
  answer({});
  await assert.rejects(taking, /stopped/);
  await tick();
  assert.equal(tabs.has(5), false);
  assert.deepEqual(api.sent.at(-1), ["detach", 5]);
});

test("a command a dialog interrupts ends at once, and a dialog nobody answers is answered", async () => {
  const api = debuggerApi({ answers: { "Runtime.evaluate": () => new Promise(() => {}) } });
  const tabs = createTabs({ api, allowed, dialogMs: 20 });
  const tab = await tabs.attach(5);
  const running = tabs.send(tab, "Runtime.evaluate");
  api.onEvent.tell({ tabId: 5 }, "Page.javascriptDialogOpening", { type: "confirm", message: "Sure?" });
  await assert.rejects(running, /shows a dialog/);
  await tick(50);
  assert.deepEqual(api.sent.find(([method]) => method === "Page.handleJavaScriptDialog"), ["Page.handleJavaScriptDialog", { accept: false }]);
});

test("the browser's own Cancel is told apart from a tab that closed", async () => {
  const api = debuggerApi();
  const ended = [];
  const tabs = createTabs({ api, allowed, onEnded: (_, reason) => ended.push(reason) });
  await tabs.attach(5);
  api.onDetach.tell({ tabId: 5 }, "canceled_by_user");
  assert.deepEqual(ended, ["canceled_by_user"]);
  assert.equal(tabs.has(5), false);
});

test("a command the browser refuses says why in words", async () => {
  const api = debuggerApi({ answers: { "DOM.focus": () => { throw new Error('{"code":-32000,"message":"Element is not focusable"}'); } } });
  const tabs = createTabs({ api, allowed });
  await assert.rejects(tabs.send(await tabs.attach(5), "DOM.focus"), { message: "Element is not focusable" });
});

test("a request whose page or frame went is no longer waited for, and the new page's is", async () => {
  const api = debuggerApi();
  const tabs = createTabs({ api, allowed });
  const tab = await tabs.attach(5);
  const tell = (method, params) => api.onEvent.tell({ tabId: 5 }, method, params);
  const ask = (requestId, frameId, loaderId) => tell("Network.requestWillBeSent", { requestId, frameId, loaderId, type: "Fetch", request: { method: "GET", url: `${SITE}${requestId}` } });
  ask("a", "TOP", "one");
  ask("b", "CHILD", "child-one");
  ask("c", "GONE", "gone");
  tell("Page.frameNavigated", { frame: { id: "CHILD", parentId: "TOP", loaderId: "child-two", url: SITE } });
  tell("Page.frameDetached", { frameId: "GONE", reason: "remove" });
  assert.equal(tab.loading.size, 1);
  // The new page's own first request comes before the browser says the page changed.
  ask("d", "TOP", "two");
  tell("Page.frameNavigated", { frame: { id: "TOP", loaderId: "two", url: SITE } });
  assert.equal(tab.loading.size, 1);
  tell("Network.loadingFinished", { requestId: "d" });
  assert.equal(tab.loading.size, 0);
});

test("no command of the debugger reaches the computer's files for an agent on another, a drag of them included", async () => {
  const sent = [];
  const driver = createCdpDriver({ tabs: { send: async (_, method) => { sent.push(method); return {}; } }, allowed });
  const ask = (method, params, local = false) => driver.devtools({}, { method, params }, { local });
  const drag = (files) => ({ type: "drop", x: 1, y: 1, data: { items: [], dragOperationsMask: 1, ...(files === undefined ? {} : { files }) } });
  await assert.rejects(ask("DOM.setFileInputFiles", { files: ["/home/ana/a.txt"] }), /can reach its files/);
  await assert.rejects(ask("Input.dispatchDragEvent", drag(["/home/ana/a.txt"])), /can reach its files/);
  assert.deepEqual(sent, []);
  await ask("Input.dispatchDragEvent", drag());
  await ask("Input.dispatchDragEvent", drag([]));
  await ask("Input.dispatchDragEvent", drag(["/home/ana/a.txt"]), true);
  assert.equal(sent.length, 3);
});

test("while nothing is asked of a tab, the person's own click on a file field opens the browser's question", async () => {
  const api = debuggerApi();
  const tabs = createTabs({ api, allowed, drawMs: 40 });
  const tab = await tabs.attach(5);
  api.onEvent.tell({ tabId: 5 }, "Target.attachedToTarget", { sessionId: "FAR", targetInfo: { type: "iframe", targetId: "F" } });
  await tick();
  const held = () => api.sent.filter(([method]) => method === "Page.setInterceptFileChooserDialog").map(([, { enabled }]) => enabled);
  assert.deepEqual(held(), [true, true]);
  await tick(100);
  assert.deepEqual(held(), [true, true, false, false]);
  await tabs.attach(5);
  await tabs.send(tab, "Runtime.evaluate");
  assert.deepEqual(held(), [true, true, false, false, true, true]);
  assert.equal(api.sent.at(-1)[0], "Runtime.evaluate", "it is the agent's again before what the agent does");
  await tabs.detach(5);
});

test("what else has the debugger on a tab gives it up before an agent's is attached", async () => {
  const api = debuggerApi();
  const order = [];
  const { attach } = api;
  api.attach = async (target) => { order.push("attached"); return attach?.(target); };
  const tabs = createTabs({ api, allowed, before: async (tabId) => { order.push(`given up ${tabId}`); assert.equal(tabs.has(tabId), true); } });
  await tabs.attach(5);
  assert.deepEqual(order, ["given up 5", "attached"]);
});

test("a session's grant to debug one tab waits for the agent that drives it, and neither detaches the other", async () => {
  const calls = [];
  const api = { onDetach: event(), onEvent: event(), attach: async () => { calls.push("attach"); }, detach: async () => { calls.push("detach"); }, sendCommand: async () => ({}) };
  let driven = false;
  yieldTo((tabId) => tabId === 7 && driven);
  await debugCommand({ tabId: 7, method: "Log.enable" }, api);
  await debugDetach({ tabId: 7 }, api);
  driven = true;
  await assert.rejects(debugCommand({ tabId: 7, method: "Log.enable" }, api), /agent is driving this tab/);
  await debugDetach({ tabId: 7 }, api);
  assert.deepEqual(calls, ["attach", "detach"]);
  yieldTo(() => false);
});
