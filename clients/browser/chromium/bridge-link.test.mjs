import test from "node:test";
import assert from "node:assert/strict";

// Addresses that are no hand-over's: the panel's own page, a name that is too short, a name with other characters, and a
// fragment that carries more. Each is left alone, and none gives a name.
const cases = [
  ["?view=panel", "#link=Zm9yYV9hX2xpbmtfbmFtZV8xMjM0"],
  ["?view=full", "#link=short"],
  ["?view=full", "#link=Zm9yYV9hX2xpbmtfbmFtZV8xMjM0&more=1"],
  ["?view=full", "#other=Zm9yYV9hX2xpbmtfbmFtZV8xMjM0"],
  ["", "#link=Zm9yYV9hX2xpbmtfbmFtZV8xMjM0"]
];
const replaced = [];
globalThis.chrome = {
  runtime: { sendMessage: async () => ({}), getURL: (path) => `chrome-extension://x/${path}` },
  tabs: { onUpdated: { addListener() {} }, onRemoved: { addListener() {} }, onActivated: { addListener() {} }, onCreated: { addListener() {} } },
  storage: { onChanged: { addListener() {} } }
};

for (const [search, hash] of cases) {
  test(`${search || "no view"} with ${hash} gives no name and leaves the address`, async () => {
    replaced.length = 0;
    globalThis.window = { location: { search, hash, pathname: "/ui/index.html" }, history: { state: null, replaceState: (...args) => replaced.push(args) } };
    await import(`./bridge.js?case=${encodeURIComponent(search + hash)}`);
    assert.equal(window.canoaBridge.page.takeLinkName(), null);
    assert.equal(replaced.length, 0);
  });
}
