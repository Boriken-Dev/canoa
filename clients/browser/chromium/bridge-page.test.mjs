import test from "node:test";
import assert from "node:assert/strict";

const NAME = "Zm9yYV9hX2xpbmtfbmFtZV8xMjM0";
const replaced = [];
const updated = [];
const focused = [];
let tabs = [];
globalThis.window = {
  location: { search: "?view=full&conversation=x", hash: `#link=${NAME}`, pathname: "/ui/index.html" },
  history: { state: { s: 1 }, replaceState: (...args) => replaced.push(args) }
};
globalThis.chrome = {
  runtime: { sendMessage: async () => ({}), getURL: (path) => `chrome-extension://x/${path}` },
  tabs: {
    query: async () => tabs,
    update: async (id, change) => updated.push([id, change]),
    onUpdated: { addListener() {} }, onRemoved: { addListener() {} }, onActivated: { addListener() {} }, onCreated: { addListener() {} }
  },
  windows: { update: async (id, change) => focused.push([id, change]) },
  permissions: { request: async () => true },
  storage: { onChanged: { addListener() {} } }
};
await import("./bridge.js");

test("the link name is taken out of the address as the script runs, and given once", () => {
  assert.deepEqual(replaced, [[{ s: 1 }, "", "/ui/index.html?view=full&conversation=x"]]);
  assert.equal(window.canoaBridge.page.takeLinkName(), NAME);
  assert.equal(window.canoaBridge.page.takeLinkName(), null);
});

test("the bridge's page calls cannot be replaced by a page script", () => {
  assert.throws(() => { "use strict"; window.canoaBridge.page.takeLinkName = () => "x"; }, TypeError);
});

test("the full page the panel handed a conversation to is brought forward, the latest one when there are several", async () => {
  tabs = [
    { id: 1, windowId: 10, url: "chrome-extension://x/ui/index.html?view=panel", lastAccessed: 5 },
    { id: 2, windowId: 11, url: "chrome-extension://x/ui/index.html?view=full", lastAccessed: 3 },
    { id: 3, windowId: 12, url: "chrome-extension://x/ui/index.html?view=full&conversation=a", lastAccessed: 9 },
    { id: 4, windowId: 13, url: "https://example.com/ui/index.html?view=full", lastAccessed: 99 }
  ];
  assert.equal(await window.canoaBridge.page.show(), true);
  assert.deepEqual(updated, [[3, { active: true }]]);
  assert.deepEqual(focused, [[12, { focused: true }]]);
});

test("with no full page open it says so and changes nothing", async () => {
  tabs = [{ id: 1, windowId: 10, url: "chrome-extension://x/ui/index.html?view=panel" }];
  updated.length = 0;
  assert.equal(await window.canoaBridge.page.show(), false);
  assert.equal(updated.length, 0);
});
