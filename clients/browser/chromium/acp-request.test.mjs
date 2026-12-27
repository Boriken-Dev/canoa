// The provider's window, run on a document that keeps only what a person reads: what the grant dialog says of each agent.
import assert from "node:assert/strict";
import { test } from "node:test";

class Node {
  constructor(tag) {
    Object.assign(this, { tag, children: [], dataset: {}, disabled: false });
  }
  append(...nodes) {
    this.children.push(...nodes);
  }
  replaceChildren(...nodes) {
    this.children = nodes;
  }
  addEventListener() {}
  all() {
    return this.children.flatMap((child) => (child instanceof Node ? [child, ...child.all()] : []));
  }
  querySelectorAll(selector) {
    const wanted = selector.split(",").map((each) => each.trim().split("[")[0]);
    return this.all().filter((node) => wanted.includes(node.tag) && (!selector.includes(":checked") || node.checked === true));
  }
  get text() {
    return (this.textContent ?? "") + this.children.map((child) => (child instanceof Node ? child.text : child)).join("");
  }
}

let loads = 0;

/** What the grant window shows for `details`, once this computer's Canoa has said it serves `agents`. */
async function shown(details, agents) {
  const main = new Node("main");
  const answers = {
    details: { kind: "grant", origin: "https://site.example", own: false, agents: [], peers: [], mcpOrigins: [], ...details },
    host: { view: { state: "running", paired: true }, agents },
  };
  Object.assign(globalThis, {
    document: { querySelector: () => main, createElement: (tag) => new Node(tag), addEventListener() {}, removeEventListener() {} },
    window: { addEventListener() {} },
    location: { search: "?ask=1" },
    chrome: { runtime: { sendMessage: async ({ acp }) => answers[acp] }, storage: { local: {} } },
  });
  await import(`./acp-request.js?load=${(loads += 1)}`);
  await new Promise((resolve) => setTimeout(resolve, 5));
  const rows = main.all().filter((node) => node.className === "pick" && node.children[0]?.dataset.key).map((node) => node.text);
  return { rows, text: main.text };
}

const agent = (label, more) => ({ key: `local:${label}`, label, source: "local", peer: "sha256:c", proven: true, local: true, ...more });
const KEEPS = /starts with MCP servers you gave it for yourself: it cannot leave them out/;

test("an agent the host says keeps the person's own MCP servers says so where a website is given it", async () => {
  const { rows } = await shown({}, [agent("Keeps", { keepsOwnMcp: true }), agent("Leaves", { keepsOwnMcp: false })]);
  assert.equal(rows.length, 2);
  assert.match(rows[0], KEEPS);
  assert.doesNotMatch(rows[1], KEEPS);
});

test("Canoa's own chat, whose sessions have them all, is told nothing of it", async () => {
  const { rows } = await shown({ own: true }, [agent("Keeps", { keepsOwnMcp: true })]);
  assert.doesNotMatch(rows[0], KEEPS);
});

test("the folder is asked for an agent that is not Canoa's, and a Canoa is said to make its own", async () => {
  const { text } = await shown({}, []);
  assert.match(text, /only for an agent that is not Canoa's: a Canoa, here or on another machine, makes its own for this site/);
});
