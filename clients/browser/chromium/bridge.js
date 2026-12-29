// Loaded only in packaged extension UI, not in the standalone PWA.
// Only the trusted extension service worker has access to the pending context.
const BRAND_NAME = "Canoa";
const send = (type, message = {}) => chrome.runtime.sendMessage({ type, ...message }).then((reply) => {
  if (reply?.error) throw Object.assign(new Error(reply.error), Number.isInteger(reply.code) ? { code: reply.code } : {});
  return reply ?? {};
});

const web = (tab) => Number.isSafeInteger(tab.id) && /^https?:\/\//.test(tab.url || "");

// Which session is in which tab, and which tabs it shares with its agent (see tab-bindings.js). The panel calls `call` with a
// name and JSON arguments and gets JSON back; `watch` tells it when any of that has changed.
const TABS = {
  async snapshot() {
    const all = (await chrome.tabs.query({})).filter(web);
    const front = (await chrome.tabs.query({ active: true, lastFocusedWindow: true }))[0];
    const { sessions } = await send("canoa.tabs.list");
    return {
      tabs: all.map((tab) => ({ id: tab.id, title: tab.title ?? "", url: tab.url, active: tab.id === front?.id })),
      active: front?.id ?? null,
      sessions
    };
  },
  attach: (sessionId, tabId) => send("canoa.tabs.attach", { sessionId, tabId }),
  // The session stays as it is and its tab binding goes to the tab in front: nothing is resumed or granted.
  async move(sessionId, tabId) {
    return send("canoa.tabs.move", { sessionId, tabId });
  },
  detach: (sessionId) => send("canoa.tabs.detach", { sessionId }),
  // From the person's click: the browser asks for the site here if it has not been given it, and the worker checks it was.
  async share(sessionId, tabId, peerId) {
    const tab = await chrome.tabs.get(tabId);
    if (!web(tab)) throw new Error("That tab cannot be shared");
    if (!(await chrome.permissions.request({ origins: [`${new URL(tab.url).origin}/*`] }))) throw new Error("Browser host access was refused");
    return send("canoa.tabs.share", { sessionId, tabId, peerId });
  },
  unshare: (sessionId, tabId) => send("canoa.tabs.unshare", { sessionId, tabId })
};

function watch(callback) {
  let timer;
  const soon = () => {
    clearTimeout(timer);
    timer = setTimeout(callback, 100);
  };
  chrome.tabs.onUpdated.addListener((_id, changed) => {
    if (changed.status !== undefined || changed.title !== undefined || changed.url !== undefined) soon();
  });
  chrome.tabs.onRemoved.addListener(soon);
  chrome.tabs.onActivated.addListener(soon);
  chrome.tabs.onCreated.addListener(soon);
  chrome.storage.onChanged.addListener((_changed, area) => {
    if (area === "session") soon();
  });
}

// The Canoa on this computer, by the native messaging host: its state, Start, pairing by PIN, and the control channel. The worker
// answers only this extension's own pages; every reply is JSON text, as the other calls'.
const HOST = {
  status: () => send("canoa.host.status"),
  start: () => send("canoa.host.start"),
  pair: (pin) => send("canoa.host.pair", { pin }),
  unpair: () => send("canoa.host.unpair"),
  control: (method, params) => send("canoa.host.control", { method, params })
};

// What the host says moved (`asks/changed`), over a link the worker holds for as long as the port is open.
const watches = new Map();
let watched = 0;

/** Answers `{id}` once the host took the subscription, or `{error}`; `heard` is given each push, and `null` when the link ended. */
function watchHost(language, heard) {
  return new Promise((resolve, reject) => {
    const port = chrome.runtime.connect({ name: "canoa.host.watch" });
    const id = ++watched;
    let answered = false;
    port.onMessage.addListener((message) => {
      if (message.push !== undefined) return heard(JSON.stringify(message.push));
      answered = true;
      if (message.error) {
        port.disconnect();
        resolve(JSON.stringify({ error: message.error }));
      } else {
        watches.set(id, port);
        resolve(JSON.stringify({ id }));
      }
    });
    port.onDisconnect.addListener(() => {
      watches.delete(id);
      if (answered) heard(null);
      else reject(new Error(`${BRAND_NAME} did not answer`));
    });
    port.postMessage({ language });
  });
}

function unwatchHost(id) {
  watches.get(id)?.disconnect();
  watches.delete(id);
}

// A full page opened by the side panel to take a conversation has the name of the link in its address's fragment. It is taken out
// of the address as this script runs, before the app loads, and is given once: a reload, a bookmark or a copied address never
// carries it.
const LINK_NAME = /^#link=([A-Za-z0-9_-]{22,64})$/;
let linkName = null;
if (new URLSearchParams(window.location?.search ?? "").get("view") === "full") {
  const found = LINK_NAME.exec(window.location.hash);
  if (found) {
    linkName = found[1];
    window.history.replaceState(window.history.state, "", window.location.pathname + window.location.search);
  }
}

// Brings the full page forward, the one the side panel handed a conversation to; false when none is open.
async function showFullPage() {
  const ui = chrome.runtime.getURL("ui/index.html");
  const pages = (await chrome.tabs.query({})).filter((tab) => {
    if (!tab.url?.startsWith(ui)) return false;
    return new URL(tab.url).searchParams.get("view") === "full";
  });
  const page = pages.sort((a, b) => (b.lastAccessed ?? 0) - (a.lastAccessed ?? 0))[0];
  if (!page) return false;
  await chrome.tabs.update(page.id, { active: true });
  if (chrome.windows) await chrome.windows.update(page.windowId, { focused: true });
  return true;
}

window.canoaBridge = Object.freeze({
  page: Object.freeze({
    takeLinkName() {
      const name = linkName;
      linkName = null;
      return name;
    },
    show: showFullPage
  }),
  host: Object.freeze({
    status: async () => JSON.stringify(await HOST.status()),
    start: async () => JSON.stringify(await HOST.start()),
    pair: async (pin) => JSON.stringify(await HOST.pair(pin)),
    unpair: async () => JSON.stringify(await HOST.unpair()),
    watch: watchHost,
    unwatch: unwatchHost,
    // The host's own refusal comes back as its error object, with its code; a failure of the worker's is a rejection.
    control: async (method, params) => {
      try {
        return JSON.stringify(await HOST.control(method, JSON.parse(params)));
      } catch (error) {
        if (!Number.isInteger(error?.code)) throw error;
        return JSON.stringify({ error: { code: error.code, message: error.message } });
      }
    }
  }),
  tabs: Object.freeze({
    call: async (name, args) => {
      if (!Object.hasOwn(TABS, name)) throw new Error("Unknown call");
      return JSON.stringify((await TABS[name](...JSON.parse(args))) ?? {});
    },
    watch
  }),
  async claimPendingContext() {
    try {
      const response = await chrome.runtime.sendMessage({
        type: "canoa.context.claim"
      });
      return response?.context ? JSON.stringify(response.context) : null;
    } catch {
      return null;
    }
  }
});
