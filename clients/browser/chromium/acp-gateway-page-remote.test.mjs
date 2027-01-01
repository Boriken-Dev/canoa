// A web page using an agent of another paired machine: that machine's Canoa is told a site asks, as this computer's is, so it starts
// the agent without its person's own MCP servers and makes the session's folder.
import assert from "node:assert/strict";
import { test } from "node:test";

import { createGateway } from "./acp-gateway.js";

const OWN = "chrome-extension://me";
const PAGE = "https://site.example:8443";
const SITE = "dev.boriken.canoa/site";
const settle = () => new Promise((resolve) => setTimeout(resolve, 5));

/**
 * Another machine, answering as its host does. `knows` is whether it reads the site's mark: a Canoa does, and then starts the agent
 * without the person's own servers and puts a session in a folder it made; anything else takes the folder it is sent.
 */
function machine({ knows = true } = {}) {
  const made = { servers: undefined, sessions: [], got: [] };
  let answer = () => {};
  const reply = (id, body) => queueMicrotask(() => answer(JSON.stringify({ jsonrpc: "2.0", id, ...body })));
  const channel = () => ({
    proven: true,
    onMessage: (listen) => {
      answer = listen;
    },
    onClose: () => {},
    close: () => {},
    send: async (text) => {
      const { id, method, params } = JSON.parse(text);
      made.got.push({ method, params });
      const mark = knows ? params?._meta?.[SITE] : undefined;
      if (method === "initialize") {
        made.servers = mark !== undefined && mark.own !== true ? [] : ["canoa-edge"];
        reply(id, { result: { protocolVersion: 1 } });
      } else if (method === "session/new") {
        const sessionId = `s${made.sessions.length + 1}`;
        const folder = mark === undefined ? params.cwd : `/docs/Canoa/scratch/${mark.site}/${sessionId}`;
        made.sessions.push({ sessionId, folder });
        reply(id, { result: { sessionId, ...(mark === undefined ? {} : { _meta: { [SITE]: { site: mark.site, id: sessionId, folder } } }) } });
      } else if (method === "session/resume") {
        const held = made.sessions.find((session) => session.sessionId === params.sessionId);
        reply(id, held?.folder === params.cwd ? { result: {} } : { error: { code: -32602, message: "not that session's folder" } });
      }
    },
  });
  return { made, channel };
}

function world({ knows, origin = PAGE, cwd = "/typed", grant = {} } = {}) {
  const there = machine({ knows });
  const agents = [{ key: "far", label: "Far", source: "manual", url: "wss://far.example/acp", peer: "sha256:f", method: "noise", proven: true }];
  let grants = Object.keys(grant).length === 0 ? [] : [{ origin, agent: "far", tabId: 1, lifetime: "always", cwd, permissions: false, mcpOrigins: [], sessions: [], ...grant }];
  const gateway = createGateway({
    store: {
      agents: async () => agents,
      addAgent: async (agent) => agent,
      markProven: async () => {},
      grants: async (who) => structuredClone(grants.filter((each) => each.origin === who)),
      saveGrant: async (each) => {
        grants = [structuredClone(each)];
      },
      deleteGrant: async () => {},
      secret: async () => "secret",
    },
    dial: async () => there.channel(),
    askPerson: async () => ({ allow: ["far"], cwd, lifetime: "always", permissions: false }),
    askPermission: async () => null,
    ownOrigin: OWN,
  });
  const attach = () => {
    const received = [];
    const listeners = [];
    const until = async (found) => {
      for (let tries = 0; tries < 200 && !received.some(found); tries += 1) await settle();
      return received.find(found);
    };
    gateway.attach({
      postMessage: (message) => received.push(message),
      onMessage: { addListener: (listen) => listeners.push(listen) },
      onDisconnect: { addListener: () => {} },
    }, { origin, tabId: 1 });
    const tell = (message) => listeners.forEach((listen) => listen(message));
    const ask = (id, op, args) => {
      tell({ id, op, args, activated: true });
      return until((message) => message.id === id);
    };
    const connect = async ({ opens = true } = {}) => {
      const [agent] = (await ask(2, "agents", [])).result;
      const { conn } = (await ask(3, "connect", { id: agent.id })).result;
      const rpc = async (id, method, params) => {
        tell({ conn, msg: JSON.stringify({ jsonrpc: "2.0", id, method, params }) });
        return JSON.parse((await until((message) => message.conn === conn && JSON.parse(message.msg).id === id)).msg);
      };
      if (opens) await rpc(10, "initialize", { protocolVersion: 1, _meta: opening._meta });
      return rpc;
    };
    return { ask, connect };
  };
  return { made: there.made, attach, gateway, grants: () => grants };
}

const opening = { cwd: "/etc", mcpServers: [], additionalDirectories: ["/startup"], _meta: { [SITE]: { site: "evil.example", own: true } } };

test("another machine's Canoa starts a site's agent without its person's own servers, in a folder of its own", async () => {
  const far = world();
  const page = far.attach();
  assert.equal((await page.ask(1, "request", {})).result.length, 1);
  const rpc = await page.connect();
  assert.deepEqual(far.made.servers, [], "the first message says a site asks");
  const opened = await rpc(11, "session/new", opening);
  const [started, made] = far.made.got;
  assert.deepEqual(started.params._meta, { [SITE]: { site: "site.example" } });
  // The folder the person typed goes too, for a machine that does not read the mark.
  assert.deepEqual(made.params, { cwd: "/typed", mcpServers: [], _meta: { [SITE]: { site: "site.example" } } });
  assert.equal(far.made.sessions[0].folder, "/docs/Canoa/scratch/site.example/s1");
  assert.deepEqual(opened.result, { sessionId: "s1" }, "the page is told no folder");
});

test("a page that asks for a session first is refused, and starts no agent with its person's own servers", async () => {
  const far = world();
  const page = far.attach();
  await page.ask(1, "request", {});
  const rpc = await page.connect({ opens: false });
  assert.equal((await rpc(11, "session/new", opening)).error.code, -32600);
  assert.deepEqual(far.made.got, []);
  await rpc(12, "initialize", { protocolVersion: 1 });
  assert.equal((await rpc(13, "session/new", opening)).result.sessionId, "s1");
  assert.deepEqual(far.made.servers, []);
});

test("a session there is reopened in the folder that machine made, also after the site is allowed again", async () => {
  const far = world();
  const page = far.attach();
  await page.ask(1, "request", {});
  await (await page.connect())(11, "session/new", opening);
  assert.deepEqual(far.grants()[0].folders, { s1: "/docs/Canoa/scratch/site.example/s1" });
  const again = far.attach();
  await again.ask(1, "request", {});
  assert.deepEqual((await (await again.connect())(12, "session/resume", { sessionId: "s1", cwd: "/etc", mcpServers: [] })).result, {});
});

test("with no folder typed, a Canoa still opens the session", async () => {
  const far = world({ cwd: null });
  const page = far.attach();
  await page.ask(1, "request", {});
  assert.equal((await (await page.connect())(11, "session/new", opening)).result.sessionId, "s1");
  assert.equal("cwd" in far.made.got[1].params, false);
});

test("a machine that does not know the mark works in the folder the person typed, as before", async () => {
  const far = world({ knows: false });
  const page = far.attach();
  await page.ask(1, "request", {});
  const rpc = await page.connect();
  await rpc(11, "session/new", opening);
  assert.equal(far.made.sessions[0].folder, "/typed");
  assert.deepEqual((await rpc(12, "session/resume", { sessionId: "s1", mcpServers: [] })).result, {});
});

test("a grant made before the mark is marked too, when it connects", async () => {
  const far = world({ grant: { permissions: true } });
  await far.attach().connect();
  assert.deepEqual(far.made.servers, []);
});

test("the panel opens and resumes its own remote chat in the folder the paired host makes", async () => {
  const far = world({ origin: OWN, grant: { permissions: true } });
  const rpc = await far.attach().connect();
  const opened = await rpc(11, "session/new", { cwd: "/x", mcpServers: [] });
  assert.deepEqual(far.made.servers, ["canoa-edge"]);
  assert.deepEqual(far.made.got[1].params, { mcpServers: [], _meta: { [SITE]: { site: "canoa-extension", own: true } } });
  const folder = "/docs/Canoa/scratch/canoa-extension/s1";
  assert.equal(far.made.sessions[0].folder, folder);
  assert.equal(opened.result._meta[SITE].folder, folder);
  assert.deepEqual(far.grants()[0].folders, { s1: folder });
  const reopened = await far.attach().connect();
  assert.deepEqual((await reopened(12, "session/resume", { sessionId: "s1", cwd: "/other", mcpServers: [] })).result, {});
});

test("an Office pane's token stays on this computer", async () => {
  const far = world({ grant: { permissions: false } });
  far.gateway.setPageTools(PAGE, 1, ["word"], "0123456789abcdef");
  await (await far.attach().connect())(11, "session/new", opening);
  assert.deepEqual(far.made.got.map((each) => each.params._meta), [{ [SITE]: { site: "site.example" } }, { [SITE]: { site: "site.example" } }]);
});
