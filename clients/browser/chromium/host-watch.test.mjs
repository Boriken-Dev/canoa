// What the panel needs to show the asks and keep them up to date: the control methods it lists and answers through, and the link
// the worker holds for what the host says moved.
import test from "node:test";
import assert from "node:assert/strict";
import { asksOffLine, serveWatch, WATCH_PORT } from "./host-watch.js";

const listeners = () => {
  const held = [];
  return { addListener: (each) => held.push(each), emit: (...args) => held.map((each) => each(...args)) };
};

/** A runtime port as the worker sees it: what was posted to the panel, and whether the worker ended it. */
function port() {
  const made = { posted: [], disconnected: false, onMessage: listeners(), onDisconnect: listeners() };
  made.postMessage = (message) => made.posted.push(message);
  made.disconnect = () => { made.disconnected = true; };
  return made;
}

/** A link to `@control` whose host answers `notify/subscribe` with `answer`. */
function host(answer = { result: {} }) {
  const link = { sent: [], closed: false };
  let message = () => {};
  let close = () => {};
  link.onMessage = (heard) => { message = heard; };
  link.onClose = (heard) => { close = heard; };
  link.close = () => { link.closed = true; };
  link.send = async (text) => {
    const request = JSON.parse(text);
    link.sent.push(request);
    queueMicrotask(() => message(JSON.stringify({ jsonrpc: "2.0", id: request.id, ...answer })));
  };
  link.push = (method, params) => message(JSON.stringify({ jsonrpc: "2.0", method, params }));
  link.end = () => close();
  return link;
}

const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

test("the panel subscribes to asks/watch and is told what moved among the asks, and no notice", async () => {
  const panel = port();
  const link = host();
  serveWatch(panel, { dial: async () => link });
  panel.onMessage.emit({ language: "es" });
  await settled();
  assert.deepEqual(link.sent.map((each) => [each.method, each.params]), [["asks/watch", {}]]);
  assert.deepEqual(panel.posted, [{ subscribed: true }]);

  link.push("asks/changed", { id: "a1", revision: 2, state: "answered", by: "person" });
  link.push("notify/notice", { title: "Fix the build", body: "Claude finished its turn" });
  link.push("terminal/output", { data: "secret" });
  assert.deepEqual(panel.posted.slice(1), [
    { push: { jsonrpc: "2.0", method: "asks/changed", params: { id: "a1", revision: 2, state: "answered", by: "person" } } }
  ]);

  // The panel closing its port closes the link; nothing is told after.
  panel.onDisconnect.emit();
  assert.equal(link.closed, true);
  link.push("asks/changed", { id: "a1", revision: 3 });
  assert.equal(panel.posted.length, 2);
});

test("a key that may not subscribe is told so with the host's code, and no link is kept", async () => {
  const panel = port();
  const link = host({ error: { code: -32001, message: "this key has no asks grant" } });
  serveWatch(panel, { dial: async () => link });
  panel.onMessage.emit({});
  await settled();
  assert.deepEqual(link.sent[0].params, {});
  assert.deepEqual(panel.posted, [{ error: { code: -32001, message: "this key has no asks grant" } }]);
  assert.equal(link.closed, true);
});

test("a host that cannot be reached is an error, and a link that ends ends the port", async () => {
  const unreachable = port();
  serveWatch(unreachable, { dial: async () => { throw new Error("Canoa on this computer is not paired with this browser"); } });
  unreachable.onMessage.emit({ language: "en" });
  await settled();
  assert.deepEqual(unreachable.posted, [{ error: { code: -32000, message: "Canoa on this computer is not paired with this browser" } }]);

  const panel = port();
  const link = host();
  serveWatch(panel, { dial: async () => link });
  panel.onMessage.emit({ language: "en" });
  await settled();
  link.end();
  assert.equal(panel.disconnected, true);
});

test("the extension's page says the list is off only for a key without asks or services.setup, and points to Canoa's switch", () => {
  const line = asksOffLine(["ledger.read", "config.read"]);
  assert.match(line, /is off for this browser/);
  assert.match(line, /Show what agents left for you in the browser extension/);
  assert.equal(line.split("\n").length, 1);
  assert.equal(asksOffLine(["ledger.read", "asks"]), "");
  assert.equal(asksOffLine(["ledger.read", "services.setup"]), "");
  assert.equal(asksOffLine(undefined), "");
});

// The page's side: the calls the app makes of `window.canoaBridge.host`.
const sent = [];
let replies = {};
let opened;
globalThis.window = { location: { search: "?view=panel&mode=chat", hash: "" } };
globalThis.chrome = {
  runtime: {
    sendMessage: async (message) => {
      sent.push(message);
      return replies[message.params?.id ?? message.method] ?? replies[message.method];
    },
    connect: ({ name }) => {
      opened = { name, posted: [], disconnected: false, onMessage: listeners(), onDisconnect: listeners() };
      opened.postMessage = (message) => opened.posted.push(message);
      opened.disconnect = () => { opened.disconnected = true; };
      return opened;
    }
  }
};
await import("./bridge.js");

test("the panel lists the asks and answers one through the host's control methods", async () => {
  const ask = { id: "a1", revision: 1, title: "Which database?", state: "open" };
  replies = {
    "asks/list": { result: { asks: [ask], total: 1 } },
    "asks/answer": { result: { ask: { ...ask, revision: 2, state: "answered" } } }
  };
  const listed = JSON.parse(await window.canoaBridge.host.control("asks/list", "{}"));
  assert.equal(listed.result.asks[0].title, "Which database?");
  const answered = JSON.parse(await window.canoaBridge.host.control("asks/answer", JSON.stringify({ id: "a1", revision: 1, choices: ["2"] })));
  assert.equal(answered.result.ask.state, "answered");
  assert.deepEqual(sent.map((each) => [each.type, each.method, each.params]), [
    ["canoa.host.control", "asks/list", {}],
    ["canoa.host.control", "asks/answer", { id: "a1", revision: 1, choices: ["2"] }]
  ]);
});

test("the panel watches over a port of its own, hears what moved and hears when the link ended", async () => {
  const heard = [];
  const watching = window.canoaBridge.host.watch("en", (line) => heard.push(line));
  assert.equal(opened.name, WATCH_PORT);
  assert.deepEqual(opened.posted, [{ language: "en" }]);
  opened.onMessage.emit({ subscribed: true });
  const { id } = JSON.parse(await watching);
  opened.onMessage.emit({ push: { method: "asks/changed", params: { id: "a1", revision: 2 } } });
  opened.onDisconnect.emit();
  assert.deepEqual(heard, [JSON.stringify({ method: "asks/changed", params: { id: "a1", revision: 2 } }), null]);
  assert.ok(Number.isInteger(id));

  const again = window.canoaBridge.host.watch("en", () => {});
  opened.onMessage.emit({ error: { code: -32001, message: "no notify grant" } });
  assert.deepEqual(JSON.parse(await again), { error: { code: -32001, message: "no notify grant" } });
  assert.equal(opened.disconnected, true);

  const third = window.canoaBridge.host.watch("en", () => {});
  opened.onMessage.emit({ subscribed: true });
  window.canoaBridge.host.unwatch(JSON.parse(await third).id);
  assert.equal(opened.disconnected, true);
});
