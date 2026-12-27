// Who may turn agents on, and the toolbar button that stops them, with chrome's APIs stood in for.
import test from "node:test";
import assert from "node:assert/strict";
import { installDrive } from "./drive-install.js";

const HERE = `sha256:${"1".repeat(64)}`;
const OTHER = `sha256:${"2".repeat(64)}`;
const ID = "canoaextension";
const PAGE = `chrome-extension://${ID}/permissions.html`;
const tick = (ms = 5) => new Promise((resolve) => setTimeout(resolve, ms));

const event = () => {
  const listeners = [];
  return { listeners, addListener: (listener) => listeners.push(listener), tell: (...args) => listeners.map((listener) => listener(...args)) };
};
const area = (held = {}) => ({
  held,
  get: async (key) => (key in held ? { [key]: structuredClone(held[key]) } : {}),
  set: async (values) => { Object.assign(held, structuredClone(values)); },
  remove: async (key) => { delete held[key]; },
});

function browser({ stored = {} } = {}) {
  const said = { title: "Canoa", panel: true, opened: 0, attached: new Set() };
  const tabs = new Map([[1, { id: 1, windowId: 1, url: "https://mail.example/", title: "Mail", active: true, groupId: -1 }]]);
  const get = async (id) => { if (!tabs.has(id)) throw new Error("no tab"); return { ...tabs.get(id) }; };
  globalThis.chrome = {
    runtime: { id: ID, getURL: (path) => `chrome-extension://${ID}/${path}`, getManifest: () => ({ permissions: ["debugger"] }), onMessage: event(), onInstalled: event() },
    storage: { local: area(stored), session: area() },
    debugger: {
      onEvent: event(), onDetach: event(), getTargets: async () => [], attach: async ({ tabId }) => { said.attached.add(tabId); }, detach: async ({ tabId }) => { said.attached.delete(tabId); },
      sendCommand: async (_, method) => (method === "Page.getFrameTree" ? { frameTree: { frame: { id: "TOP", url: "https://site.example/" } } } : {}),
    },
    tabs: {
      onActivated: event(), onRemoved: event(), get, query: async () => [...tabs.values()].map((tab) => ({ ...tab })), group: async () => 5, ungroup: async () => {},
      create: async ({ url }) => { const id = tabs.size + 1; tabs.set(id, { id, windowId: 1, url, title: "", active: false, groupId: -1 }); return get(id); },
      update: async (id, change) => { Object.assign(tabs.get(id), change); return get(id); },
    },
    tabGroups: { TAB_GROUP_ID_NONE: -1, update: async () => {}, get: async () => ({}) },
    windows: { onRemoved: event(), onFocusChanged: event(), getLastFocused: async () => ({ id: 1 }), update: async () => {} },
    webNavigation: { onCreatedNavigationTarget: event() },
    extension: { isAllowedFileSchemeAccess: async () => true },
    contextMenus: { create: () => {}, onClicked: event() },
    sidePanel: { setPanelBehavior: async ({ openPanelOnActionClick }) => { said.panel = openPanelOnActionClick; }, open: async () => { said.opened += 1; } },
    action: { onClicked: event(), setTitle: async ({ title }) => { said.title = title; }, setBadgeText: async () => {}, setBadgeBackgroundColor: async () => {} },
    alarms: { create: async () => {} },
  };
  return { said, tabs, chrome: globalThis.chrome };
}

function setUp(options) {
  const held = browser(options);
  let changed = 0;
  const drive = installDrive({ machines: async () => [{ peer: HERE, name: "ana's laptop", here: true }], onChanged: () => { changed += 1; } });
  const send = (message, sender = { id: ID, url: PAGE, tab: { id: 99 } }) => new Promise((resolve) => {
    const [kept] = held.chrome.runtime.onMessage.tell(message, sender, resolve);
    if (!kept) resolve("not heard");
  });
  const call = async (name, args = {}) => {
    const given = await drive.toolsFor({ principal: "ana", machine: HERE, label: "ana", local: true });
    return given === undefined ? "not given" : (await given.call(name, args)).content[0].text;
  };
  return { ...held, drive, send, call, changes: () => changed };
}

test("only the extension's own page turns a machine on, and only a paired one", async () => {
  const { send, drive } = setUp();
  const on = { type: "canoa.drive.set", peer: HERE, on: true };
  for (const sender of [
    { id: ID, url: "https://site.example/", tab: { id: 1 } }, { id: "another", url: PAGE }, { id: ID, url: `chrome-extension://${ID}/ui/index.html` },
    { id: ID, url: `${PAGE}?x`, tab: { id: 1 } }, { id: ID },
  ]) assert.equal(await send(on, sender), "not heard");
  assert.equal(await drive.toolsFor({ machine: HERE }), undefined);
  assert.match((await send({ ...on, peer: OTHER })).error, /not paired/);
  for (const value of ["yes", 1, undefined]) assert.equal((await send({ ...on, on: value })).machines[0].on, false);
  assert.equal((await send(on)).machines[0].on, true);
  assert.ok((await drive.toolsFor({ principal: "ana", machine: HERE, label: "ana", local: true })).tools.length > 30);
  assert.equal(await drive.toolsFor({ machine: OTHER }), undefined);
  assert.equal(await drive.toolsFor({ machine: undefined }), undefined);
});

test("it is still on for the next worker, and off once the machine is unpaired", async () => {
  const stored = {};
  const first = setUp({ stored });
  await first.send({ type: "canoa.drive.set", peer: HERE, on: true });
  const second = setUp({ stored });
  assert.notEqual(await second.drive.toolsFor({ machine: HERE }), undefined);
  await second.drive.unpaired(HERE);
  assert.equal(await second.drive.toolsFor({ machine: HERE }), undefined);
  assert.equal(await setUp({ stored }).drive.toolsFor({ machine: HERE }), undefined);
});

test("the toolbar button opens the panel, and stops every agent while one works", async () => {
  const { send, call, said, chrome, changes } = setUp();
  chrome.action.onClicked.tell({ windowId: 1 });
  assert.equal(said.opened, 1);
  await send({ type: "canoa.drive.set", peer: HERE, on: true });
  assert.equal(said.panel, true, "turned on, and nobody works yet");
  assert.match(await call("browser_new_tab"), /Opened tab 2/);
  await tick();
  assert.deepEqual([said.panel, said.title], [false, "Stop agents in this browser"]);
  const before = changes();
  chrome.action.onClicked.tell({ windowId: 1 });
  assert.equal(await call("browser_list_tabs"), "not given");
  assert.ok(changes() > before, "and the machine's agents are told their tools changed");
  assert.equal(said.opened, 1);
  await tick();
  assert.deepEqual([said.panel, said.title], [true, "Canoa"]);
  assert.equal((await send({ type: "canoa.drive.get" })).machines[0].on, false);
});

test("a new worker puts right a button the last one left as the stop", async () => {
  const stored = {};
  const held = browser({ stored });
  Object.assign(held.said, { title: "Stop agents in this browser", panel: false });
  installDrive({ machines: async () => [], onChanged: () => {} });
  await tick();
  assert.deepEqual([held.said.panel, held.said.title], [true, "Canoa"]);
});

test("Cancel on the browser's bar about debugging is the person's stop", async () => {
  const { send, call, chrome, said } = setUp();
  await send({ type: "canoa.drive.set", peer: HERE, on: true });
  await call("browser_navigate", { url: "https://site.example/" });
  assert.ok(said.attached.has(2));
  chrome.debugger.onDetach.tell({ tabId: 2 }, "canceled_by_user");
  assert.equal(await call("browser_list_tabs"), "not given");
});
