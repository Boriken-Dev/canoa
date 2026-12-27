// What drives the browser and touches none of it: the descriptions, keys, the tree's text, addresses, the person's choice and the log.
import test from "node:test";
import assert from "node:assert/strict";
import { addressOf, isNewTabPage, mayBeAt, siteOf } from "./addresses.js";
import { bounded, holding, linesOf, write } from "./ax-tree.js";
import { createDriveLog } from "./drive-log.js";
import { checkArguments, DRIVE_TOOLS, driveTools } from "./drive-tools.js";
import { createFullControl } from "./full-control.js";
import { keyEvents, parseKeys } from "./keys.js";
import { providerName } from "./browser-name.js";

const ONE = `sha256:${"1".repeat(64)}`;
const TWO = `sha256:${"2".repeat(64)}`;

test("a call is held to its tool's schema, and the refusal says what is wrong", () => {
  const wrong = (name, args) => checkArguments(DRIVE_TOOLS, name, args);
  assert.equal(wrong("browser_click", { ref: "e1", count: 2, modifiers: ["Shift"] }), null);
  assert.equal(wrong("browser_list_tabs", {}), null);
  assert.match(wrong("browser_click", { ref: "e1", count: 4 }), /count is at most 3/);
  assert.match(wrong("browser_click", { reference: "e1" }), /reference is not something/);
  assert.match(wrong("browser_click", { constructor: "e1" }), /constructor is not something/);
  assert.match(wrong("browser_navigate", {}), /url is missing/);
  assert.match(wrong("browser_navigate", { url: 5 }), /url is to be a string/);
  assert.match(wrong("browser_history", { go: "away" }), /go is one of back/);
  assert.match(wrong("browser_activate_tab", { tabId: 1.5 }), /tabId is to be an integer/);
  assert.match(wrong("browser_fill_form", { fields: [] }), /fields is empty/);
  assert.match(wrong("browser_fill_form", { fields: [{ ref: "e1" }] }), /fields\[0\]\.value is missing/);
  assert.match(wrong("browser_fill_form", { fields: [{ ref: "e1", value: 7 }] }), /value has the wrong type/);
  assert.match(wrong("browser_click", []), /object/);
  assert.match(wrong("no_such", {}), /no such tool/);
});

test("every tool is described, and the build without a debugger offers only what it can do", () => {
  for (const { name, description, inputSchema } of DRIVE_TOOLS) {
    assert.match(name, /^browser_[a-z_]+$/);
    assert.ok(description.length > 10, name);
    for (const required of inputSchema.required ?? []) assert.ok(inputSchema.properties[required], `${name}.${required}`);
  }
  assert.equal(new Set(DRIVE_TOOLS.map(({ name }) => name)).size, DRIVE_TOOLS.length);
  const plain = driveTools(false).map(({ name }) => name);
  assert.ok(plain.includes("browser_snapshot"));
  for (const name of ["browser_upload", "browser_dialog", "browser_devtools", "browser_screenshot"]) assert.ok(!plain.includes(name), name);
});

test("a chord holds its modifiers around the key, and writes nothing", () => {
  const [chord] = parseKeys("ctrl+shift+k");
  const events = keyEvents(chord);
  assert.deepEqual(events.map(({ type, key, modifiers }) => [type, key, modifiers]), [
    ["rawKeyDown", "Control", 2], ["rawKeyDown", "Shift", 10], ["rawKeyDown", "K", 10], ["keyUp", "K", 10], ["keyUp", "Shift", 2], ["keyUp", "Control", 0],
  ]);
  assert.ok(events.every(({ text }) => text === undefined));
  const [typed] = keyEvents(parseKeys("a")[0]);
  assert.deepEqual([typed.type, typed.text, typed.code], ["keyDown", "a", "KeyA"]);
  assert.equal(parseKeys("Control+a Delete").length, 2);
  assert.equal(parseKeys("Control++")[0].key.key, "+");
  assert.deepEqual(keyEvents(parseKeys("Meta+a")[0], true)[1].commands, ["selectAll"]);
  assert.throws(() => parseKeys("Hyper+a"), /no modifier/);
  assert.throws(() => parseKeys("constructor"), /no key/);
  assert.throws(() => parseKeys("  "), /Name a key/);
});

const node = (nodeId, role, name, extra = {}) => ({ nodeId, role: { value: role }, name: { value: name }, backendDOMNodeId: Number(nodeId) * 10, childIds: [], ...extra });

test("the tree names what can be acted on, and folds words into what has no name of its own", () => {
  const nodes = [
    node("1", "RootWebArea", "Shop", { childIds: ["2", "3", "5", "7"] }),
    node("2", "heading", "Orders", { properties: [{ name: "level", value: { value: 1 } }] }),
    node("3", "button", "Save\n it", { childIds: ["4"], properties: [{ name: "disabled", value: { value: true } }] }),
    node("4", "StaticText", "Save it"),
    node("5", "generic", "", { childIds: ["6"] }),
    node("6", "StaticText", "A box"),
    node("7", "Iframe", "Pay"),
  ];
  const lines = linesOf(nodes, { refOf: (id) => `e${id}`, clickable: new Set([50]), framed: (id) => (id === 70 ? [{ depth: 0, text: "- text: in it", acted: false }] : undefined) });
  assert.equal(write(lines), [
    '- heading "Orders" [level=1]', '- button "Save it" [ref=e30] [disabled]', "- generic [ref=e50] [clickable]: A box", '- iframe "Pay" [ref=e70]', "  - text: in it",
  ].join("\n"));
  assert.equal(write(holding(lines, "in IT")), '- iframe "Pay" [ref=e70]\n  - text: in it');
});

test("a text that is cut says so, and goes on where it stopped", () => {
  const text = Array.from({ length: 100 }, (_, index) => `line ${index}`).join("\n");
  const first = bounded(text, { max: 200 });
  const offset = Number(/Go on with offset (\d+)/.exec(first)[1]);
  assert.match(first, /cut: \d+ of \d+ characters are not shown/);
  assert.ok(text.startsWith(first.split("\n… cut")[0]));
  assert.ok(bounded(text, { max: 100_000, offset }).endsWith(text.slice(offset)));
  assert.equal(bounded("short"), "short");
});

test("an agent may be at any site, and at no page of the browser or an extension", () => {
  for (const url of ["https://bank.example/", "http://localhost:3000/", "about:blank", "about:srcdoc", "data:text/html,x", "blob:https://site.example/1", "chrome-error://chromewebdata/", ""]) assert.equal(mayBeAt(url), true, url);
  for (const url of [
    "chrome://settings", "edge://settings", "chrome-extension://abc/permissions.html", "extension://abc/permissions.html", "devtools://devtools/x", "view-source:chrome-extension://abc/permissions.html",
    "javascript:alert(1)", "filesystem:https://site.example/x", "about:settings", "blob:chrome-extension://abc/1", "not an address", "CHROME-EXTENSION://abc/permissions.html", "mailto:ana@example.com",
  ]) assert.equal(mayBeAt(url), false, url);
  assert.equal(mayBeAt("file:///C:/notes.txt", { local: true }), true);
  assert.equal(mayBeAt("file:///C:/notes.txt", { local: false }), false);
  assert.equal(addressOf("example.com/a"), "https://example.com/a");
  assert.equal(addressOf("localhost:8080"), "http://localhost:8080/");
  assert.equal(addressOf(" https://example.com "), "https://example.com/");
  assert.throws(() => addressOf("http://"), /no address/);
  assert.equal(isNewTabPage("edge://newtab/"), true);
  assert.equal(isNewTabPage("https://newtab/"), false);
  assert.equal(siteOf("https://site.example/private?q=secret"), "https://site.example");
});

test("the person's choice: per machine, kept, and off before the stop returns", async () => {
  let stored;
  const ended = [];
  const make = () => createFullControl({ load: async () => stored, save: async (held) => { stored = structuredClone(held); }, onOff: (peers) => ended.push(...peers), now: () => 5 });
  const control = make();
  await control.ready;
  assert.equal(control.allows(ONE), false);
  assert.equal(control.allows(undefined), false);
  assert.equal(control.allows("constructor"), false);
  await control.set(ONE, true);
  assert.equal(control.allows(ONE), true);
  assert.equal(control.allows(TWO), false);
  await assert.rejects(control.set("local:s1", true), /no paired machine/);

  const later = make();
  await later.ready;
  assert.equal(later.allows(ONE), true, "a restart of the browser keeps it");
  const stopping = later.stop();
  assert.equal(later.allows(ONE), false);
  assert.deepEqual(ended, [ONE]);
  await stopping;
  assert.deepEqual(stored, {});
});

test("a stop pressed before the choice was read from disk still ends it", async () => {
  let give;
  let stored = { [ONE]: { since: 1 } };
  const control = createFullControl({ load: () => new Promise((resolve) => { give = resolve; }), save: async (held) => { stored = { ...held }; } });
  const stopping = control.stop();
  give(stored);
  await stopping;
  assert.equal(control.allows(ONE), false);
  assert.deepEqual(stored, {});
});

test("what is stored and is no machine's key gives nothing", async () => {
  const control = createFullControl({ load: async () => ({ "*": { since: 1 }, [ONE.toUpperCase()]: { since: 1 }, local: {} }), save: async () => {} });
  await control.ready;
  assert.deepEqual(control.machines(), {});
});

function memory() {
  const held = new Map();
  return {
    held,
    get: async (key) => (held.has(key) ? { [key]: structuredClone(held.get(key)) } : {}),
    set: async (values) => { for (const [key, value] of Object.entries(values)) held.set(key, structuredClone(value)); },
    remove: async (key) => { held.delete(key); },
  };
}

test("the log keeps the newest and stays bounded", async () => {
  const storage = memory();
  let at = 0;
  const log = createDriveLog({ storage, now: () => (at += 1) });
  for (let index = 0; index < 5_300; index += 1) await log.add({ who: "ana", tool: "browser_click", tabId: index, site: "https://site.example", ok: true });
  const entries = await log.read(10_000);
  assert.equal(entries[0].tabId, 5_299);
  assert.ok(entries.length <= 5_000 && entries.length > 4_500, String(entries.length));
  assert.ok(storage.held.size <= 26, String(storage.held.size));
  assert.deepEqual(Object.keys(entries[0]).sort(), ["at", "ok", "site", "tabId", "tool", "who"]);
  await log.clear();
  assert.deepEqual(await log.read(), []);
  assert.equal(storage.held.size, 1);
});

test("a browser is called what a person calls it", () => {
  const brands = (...names) => ({ brands: names.map((brand) => ({ brand, version: "1" })) });
  assert.equal(providerName(brands("Microsoft Edge", "Chromium")), "edge");
  assert.equal(providerName(brands("Chromium", "Google Chrome")), "chrome");
  assert.equal(providerName(undefined), "browser");
  assert.match(providerName(brands("Ünïcode ★ Browser")), /^[a-z][a-z0-9-]{0,31}$/);
});
