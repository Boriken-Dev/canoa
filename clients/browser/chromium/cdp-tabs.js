// The tabs the debugger is attached to for a machine that drives this browser, and what each has been heard to do: its frames of other
// sites (each a session of its own), its dialog, its file question, its console and its network. The tools are in drive-cdp.js.

const PROTOCOL = "1.3";
const MAX_ENTRIES = 500;
const MAX_ENTRY_TEXT = 4000;
/** A dialog nobody answers is dismissed after this long, so that a tab never stays stuck on one. */
export const DIALOG_MS = 120_000;
/** How long after its last command a tab goes on drawing, and its file questions are the agent's. */
const DRAW_MS = 10_000;
/** What a command may take when nothing else says how long. */
const COMMAND_MS = 30_000;

/** Something the person or the page did ends what was running: said to the agent as it is. */
export class Ended extends Error {}

/** A dialog opened while a command ran, which the page answers only once the dialog is. */
export class DialogOpened extends Error {
  constructor(dialog) {
    super(`The page shows a dialog (${dialog.type}): ${dialog.message}`);
    this.dialog = dialog;
  }
}

/** The browser gives a failed command's reason as JSON inside of the message. */
function reasonOf(error) {
  const text = String(error?.message ?? error);
  try {
    return String(JSON.parse(text).message ?? text);
  } catch {
    return text;
  }
}

const cut = (text, max = MAX_ENTRY_TEXT) => (text.length > max ? `${text.slice(0, max)}… (${text.length - max} more characters)` : text);

/** One console argument as text. */
function shown(argument) {
  if (argument.value !== undefined) return typeof argument.value === "string" ? argument.value : JSON.stringify(argument.value);
  if (argument.unserializableValue !== undefined) return argument.unserializableValue;
  const preview = argument.preview;
  if (preview?.properties !== undefined) {
    const inside = preview.properties.map(({ name, value }) => (preview.subtype === "array" ? value : `${name}: ${value}`)).join(", ");
    return preview.subtype === "array" ? `[${inside}]` : `{${inside}}`;
  }
  return argument.description ?? argument.type ?? "";
}

class Tab {
  constructor(tabId) {
    this.tabId = tabId;
    // The tab's own session has no id; each frame of another site has one, by the frame's id.
    this.sessions = new Map();
    this.parents = new Map();
    this.topFrame = undefined;
    this.busy = false;
    // Another page was asked for and has not begun to load.
    this.coming = false;
    this.contexts = new Map();
    this.dialog = null;
    this.chooser = null;
    this.console = [];
    this.requests = [];
    /** The requests that are open: { frameId, loaderId, url } by session and request. */
    this.loading = new Map();
    this.quietSince = Date.now();
    this.happened = [];
    this.waiting = new Set();
    this.listeners = new Set();
    this.refs = new Map();
    this.refOf = new Map();
    this.nextRef = 1;
    this.usedAt = Date.now();
    this.drawing = undefined;
    // Nothing was asked of it for a while.
    this.rested = false;
    this.ended = null;
  }

  /** The reference of a node, the same as long as the node is there. */
  ref(sessionId, backendNodeId) {
    const key = `${sessionId ?? ""}/${backendNodeId}`;
    let ref = this.refOf.get(key);
    if (ref === undefined) {
      ref = `e${this.nextRef++}`;
      this.refOf.set(key, ref);
      this.refs.set(ref, { sessionId, backendNodeId });
    }
    return ref;
  }

  note(text) {
    this.happened.push(text);
    if (this.happened.length > 20) this.happened.shift();
  }

  forgetSession(sessionId) {
    for (const [frameId, held] of this.sessions) if (held === sessionId) this.sessions.delete(frameId);
    this.parents.delete(sessionId);
    for (const [key, context] of this.contexts) if (context.sessionId === sessionId) this.contexts.delete(key);
    this.forgetLoading((_, key) => key.startsWith(`${sessionId}/`));
  }

  /** Requests whose end the browser will not report, because their page or frame went, are not waited for. */
  forgetLoading(gone) {
    if (this.loading.size === 0) return;
    for (const [key, request] of this.loading) if (gone(request, key)) this.loading.delete(key);
    if (this.loading.size === 0) this.quietSince = Date.now();
  }
}

const push = (list, entry) => {
  list.push(entry);
  if (list.length > MAX_ENTRIES) list.splice(0, list.length - MAX_ENTRIES);
};

/**
 * @param api chrome.debugger
 * @param onEnded (tabId, reason) => told when the browser itself ended an attachment: `canceled_by_user` is the person's own no
 * @param onForbidden (tabId) => told when a tab went to a page no agent may act on, once it is detached
 * @param allowed (url) => whether a page at this address may be acted on
 * @param before (tabId) => run before a tab is attached: what else of this extension has the debugger on it gives it up
 */
export function createTabs({ api, allowed, onEnded = () => {}, onForbidden = () => {}, before = async () => {}, dialogMs = DIALOG_MS, drawMs = DRAW_MS }) {
  const tabs = new Map();
  const attaching = new Map();

  function end(tab, why) {
    if (tab.ended !== null) return;
    tab.ended = why;
    if (tabs.get(tab.tabId) === tab) tabs.delete(tab.tabId);
    clearTimeout(tab.dialogTimer);
    clearInterval(tab.drawing);
    for (const waiting of [...tab.waiting]) waiting(new Ended(why));
    tab.waiting.clear();
  }

  function detach(tabId, why = "The tab was given back.") {
    // One that is still being attached is let go by `attach`, whichever step it is at.
    const taken = attaching.get(tabId);
    if (taken !== undefined) end(taken.tab, why);
    const tab = tabs.get(tabId);
    if (tab === undefined) return Promise.resolve();
    const { dialog } = tab;
    end(tab, why);
    const answered = dialog === null ? Promise.resolve() : api.sendCommand({ tabId }, "Page.handleJavaScriptDialog", { accept: false }).catch(() => {});
    return answered.then(() => api.detach({ tabId })).catch(() => {});
  }

  /** At once, with no command in between: nothing an agent asked for may reach that page. */
  function forbid(tab) {
    end(tab, "The tab went to one of the browser's own pages, which no agent can act on.");
    api.detach({ tabId: tab.tabId }).catch(() => {});
    onForbidden(tab.tabId);
  }

  /** Sends one command, and gives up when the tab ends, a dialog opens in between, or the time is over. */
  function send(tab, method, params = {}, { sessionId, ms = COMMAND_MS, through = false } = {}) {
    if (tab.ended !== null) return Promise.reject(new Ended(tab.ended));
    tab.usedAt = Date.now();
    return new Promise((resolve, reject) => {
      let timer;
      const stop = (error) => {
        clearTimeout(timer);
        tab.waiting.delete(interrupted);
        if (error !== undefined) reject(error);
      };
      const interrupted = (error) => {
        // What answers the dialog, and what reads beside it, goes on.
        if (error instanceof DialogOpened && through) return;
        stop(error);
      };
      tab.waiting.add(interrupted);
      timer = setTimeout(() => stop(new Error(`The page did not answer ${method} in ${Math.round(ms / 1000)} seconds`)), ms);
      const target = sessionId === undefined ? { tabId: tab.tabId } : { tabId: tab.tabId, sessionId };
      api.sendCommand(target, method, params).then(
        (result) => {
          stop();
          resolve(result ?? {});
        },
        (error) => stop(new Error(reasonOf(error))),
      );
    });
  }

  /** What every session is asked to report. A frame that goes meanwhile is no failure. */
  async function listen(tab, sessionId) {
    // The first answer of a page waits for its process to start.
    const options = { sessionId, through: true, ms: 60_000 };
    await Promise.all([
      send(tab, "Page.enable", {}, options),
      send(tab, "Runtime.enable", {}, options),
      send(tab, "Log.enable", {}, options),
      send(tab, "Network.enable", { maxTotalBufferSize: 20_000_000, maxResourceBufferSize: 5_000_000 }, options),
      send(tab, "Page.setInterceptFileChooserDialog", { enabled: !tab.rested }, options).catch(() => {}),
      send(tab, "Target.setAutoAttach", {
        autoAttach: true, waitForDebuggerOnStart: false, flatten: true, filter: [{ type: "iframe", exclude: false }, { exclude: true }],
      }, options).catch(() => {}),
    ]);
  }

  /** Whether a file field the page opens is told here, for the agent, or opens the browser's own question, for the person. */
  function takeFileQuestions(tab, enabled) {
    for (const sessionId of [undefined, ...tab.parents.keys()]) {
      api.sendCommand(sessionId === undefined ? { tabId: tab.tabId } : { tabId: tab.tabId, sessionId }, "Page.setInterceptFileChooserDialog", { enabled }).catch(() => {});
    }
  }

  /**
   * A tab behind another draws nothing, and then a picture of it never comes and the pointer waits for a frame. One that is recorded
   * draws: so it is, as small as can be, while it is used.
   */
  function draw(tab) {
    if (tab.drawing !== undefined || tab.ended !== null) return;
    api.sendCommand({ tabId: tab.tabId }, "Page.startScreencast", { format: "jpeg", quality: 1, maxWidth: 16, maxHeight: 16, everyNthFrame: 1 }).catch(() => {});
    if (tab.rested) takeFileQuestions(tab, true);
    tab.rested = false;
    tab.drawing = setInterval(() => {
      if (tab.waiting.size > 0 || Date.now() - tab.usedAt < drawMs) return;
      clearInterval(tab.drawing);
      tab.drawing = undefined;
      api.sendCommand({ tabId: tab.tabId }, "Page.stopScreencast").catch(() => {});
      tab.rested = true;
      takeFileQuestions(tab, false);
    }, drawMs / 2);
    // Only under Node: a test does not wait for it.
    tab.drawing?.unref?.();
  }

  function openDialog(tab, params, sessionId) {
    const dialog = { type: params.type, message: cut(String(params.message ?? "")), defaultPrompt: params.defaultPrompt ?? "", sessionId };
    tab.dialog = dialog;
    clearTimeout(tab.dialogTimer);
    tab.dialogTimer = setTimeout(() => {
      if (tab.dialog !== dialog || tab.ended !== null) return;
      // An alert has one answer, and a page that is left is left as the person would leave it.
      const accept = dialog.type === "alert" || dialog.type === "beforeunload";
      send(tab, "Page.handleJavaScriptDialog", { accept }, { sessionId, through: true }).catch(() => {});
      tab.note(`The dialog (${dialog.type}) had no answer in ${Math.round(dialogMs / 1000)} seconds and was ${accept ? "accepted" : "dismissed"}.`);
    }, dialogMs);
    for (const waiting of [...tab.waiting]) waiting(new DialogOpened(dialog));
  }

  function network(tab, method, params, sessionId) {
    const key = `${sessionId ?? ""}/${params.requestId}`;
    const find = () => tab.requests.findLast((entry) => entry.key === key);
    if (method === "Network.requestWillBeSent") {
      const before = params.redirectResponse === undefined ? undefined : find();
      if (before !== undefined) Object.assign(before, { status: params.redirectResponse.status, done: true });
      push(tab.requests, {
        key, id: params.requestId, sessionId, method: params.request.method, url: cut(params.request.url, 2000), type: params.type ?? "Other",
        at: Date.now(), requestHeaders: params.request.headers, hasBody: params.request.hasPostData === true, done: false,
      });
      // A stream of events never ends, so it says nothing of whether the page is at rest.
      if (!["EventSource", "WebSocket", "Ping"].includes(params.type)) tab.loading.set(key, { frameId: params.frameId, loaderId: params.loaderId, url: params.request.url });
      return;
    }
    const entry = find();
    if (method === "Network.responseReceived") {
      if (entry !== undefined) Object.assign(entry, { status: params.response.status, type: params.type ?? entry.type, mime: params.response.mimeType, responseHeaders: params.response.headers });
      return;
    }
    if (method === "Network.loadingFinished" || method === "Network.loadingFailed") {
      if (entry !== undefined) {
        entry.done = true;
        entry.ms = Date.now() - entry.at;
        if (method === "Network.loadingFailed") entry.failed = params.blockedReason ?? params.errorText ?? "failed";
      }
      if (tab.loading.delete(key) && tab.loading.size === 0) tab.quietSince = Date.now();
    }
  }

  function heard(source, method, params) {
    const tab = tabs.get(source.tabId) ?? attaching.get(source.tabId)?.tab;
    if (tab === undefined || tab.ended !== null) return;
    const { sessionId } = source;
    if (method === "Page.screencastFrame") {
      api.sendCommand({ tabId: tab.tabId }, "Page.screencastFrameAck", { sessionId: params.sessionId }).catch(() => {});
      return;
    }
    if (method === "Target.attachedToTarget") {
      if (params.targetInfo.type !== "iframe") return;
      tab.sessions.set(params.targetInfo.targetId, params.sessionId);
      tab.parents.set(params.sessionId, { frameId: params.targetInfo.targetId, parent: sessionId });
      listen(tab, params.sessionId).catch(() => {});
    } else if (method === "Target.detachedFromTarget") {
      tab.forgetSession(params.sessionId);
    } else if (method === "Runtime.executionContextCreated") {
      const { auxData, uniqueId, id, origin } = params.context;
      // An empty page can have the origin of an extension, whose code may do what only the person may: its address does not say so.
      if (auxData?.isDefault === true && String(origin).startsWith("chrome-extension:")) forbid(tab);
      else if (auxData?.isDefault === true) tab.contexts.set(`${sessionId ?? ""}/${id}`, { sessionId, id, uniqueId, frameId: auxData.frameId });
    } else if (method === "Runtime.executionContextDestroyed") {
      tab.contexts.delete(`${sessionId ?? ""}/${params.executionContextId}`);
    } else if (method === "Runtime.executionContextsCleared") {
      for (const [key, context] of tab.contexts) if (context.sessionId === sessionId) tab.contexts.delete(key);
    } else if (method === "Page.javascriptDialogOpening") {
      openDialog(tab, params, sessionId);
    } else if (method === "Page.javascriptDialogClosed") {
      tab.dialog = null;
      clearTimeout(tab.dialogTimer);
    } else if (method === "Page.fileChooserOpened") {
      tab.chooser = { sessionId, backendNodeId: params.backendNodeId, multiple: params.mode === "selectMultiple" };
      tab.note(`The page asks for ${tab.chooser.multiple ? "files" : "a file"}: give ${tab.chooser.multiple ? "them" : "it"} with browser_upload.`);
    } else if (method === "Page.downloadWillBegin") {
      tab.note(`A download began: ${cut(String(params.suggestedFilename ?? ""), 200)}`);
    } else if (method === "Page.frameNavigated" && sessionId === undefined && params.frame.parentId === undefined) {
      tab.chooser = null;
      tab.topFrame = params.frame.id;
      // Of the page before, its frames too: what the new one asks for carries the new loader.
      tab.forgetLoading(({ loaderId }) => loaderId !== params.frame.loaderId);
      if (!allowed(params.frame.url)) forbid(tab);
    } else if (method === "Page.frameNavigated") {
      tab.forgetLoading(({ frameId, loaderId }) => frameId === params.frame.id && loaderId !== params.frame.loaderId);
    } else if (method === "Page.frameDetached") {
      tab.forgetLoading(({ frameId }) => frameId === params.frameId);
    } else if (method === "Page.frameStartedLoading" || method === "Page.frameStoppedLoading") {
      if (sessionId === undefined && params.frameId === tab.topFrame) {
        tab.busy = method === "Page.frameStartedLoading";
        tab.coming = false;
      }
    } else if (method === "Page.frameRequestedNavigation" || method === "Page.frameScheduledNavigation") {
      if (sessionId === undefined && params.frameId === tab.topFrame && params.disposition !== "newTab" && params.disposition !== "newWindow" && !tab.busy) tab.coming = true;
    } else if (method === "Page.navigatedWithinDocument") {
      if (sessionId === undefined && params.frameId === tab.topFrame) tab.coming = false;
    } else if (method === "Runtime.consoleAPICalled") {
      const frame = params.stackTrace?.callFrames?.[0];
      push(tab.console, {
        level: params.type === "warning" ? "warning" : params.type, at: Date.now(), text: cut(params.args.map(shown).join(" ")),
        where: frame === undefined ? "" : `${cut(frame.url, 300)}:${frame.lineNumber + 1}`,
      });
    } else if (method === "Runtime.exceptionThrown") {
      const details = params.exceptionDetails;
      push(tab.console, {
        level: "error", at: Date.now(), text: cut(`Uncaught ${details.exception?.description ?? details.text}`),
        where: details.url === undefined ? "" : `${cut(details.url, 300)}:${details.lineNumber + 1}`,
      });
    } else if (method === "Log.entryAdded") {
      const { level, text, url } = params.entry;
      push(tab.console, { level, at: Date.now(), text: cut(text), where: url === undefined ? "" : cut(url, 300) });
    } else if (method.startsWith("Network.")) {
      network(tab, method, params, sessionId);
    }
    for (const listener of [...tab.listeners]) listener(method, params, sessionId);
  }

  api.onEvent.addListener(heard);
  api.onDetach.addListener((source, reason) => {
    if (source.sessionId !== undefined) return;
    const tab = tabs.get(source.tabId) ?? attaching.get(source.tabId)?.tab;
    if (tab === undefined) return;
    end(tab, reason === "canceled_by_user" ? "The person stopped this." : "The tab closed, or went where no agent can act.");
    onEnded(source.tabId, reason);
  });

  async function begin(tab) {
    await before(tab.tabId);
    try {
      await api.attach({ tabId: tab.tabId }, PROTOCOL);
    } catch (error) {
      // A worker that ended leaves its attachment behind, and the browser counts it as this extension's own.
      if (!/already attached/i.test(String(error?.message ?? error))) throw new Error(`The browser does not let this tab be acted on: ${error?.message ?? error}`);
    }
    // First of all: a tab behind others also runs at the lowest priority, and on a busy computer would take long to answer anything.
    draw(tab);
    await listen(tab, undefined);
    const { frame } = (await send(tab, "Page.getFrameTree", {}, { through: true })).frameTree;
    tab.topFrame = frame.id;
    if (!allowed(frame.url)) {
      forbid(tab);
      throw new Ended(tab.ended);
    }
    // A tab behind others acts as the one in front, so that what it draws and where its focus is do not depend on what the person does.
    await send(tab, "Emulation.setFocusEmulationEnabled", { enabled: true }, { through: true }).catch(() => {});
    return tab;
  }

  return {
    send,
    detach,
    /** The tab, attached. */
    async attach(tabId) {
      const held = tabs.get(tabId);
      if (held !== undefined) {
        held.usedAt = Date.now();
        draw(held);
        return held;
      }
      let running = attaching.get(tabId);
      if (running === undefined) {
        const tab = new Tab(tabId);
        running = { tab, done: undefined };
        attaching.set(tabId, running);
        running.done = begin(tab).then(
          () => {
            attaching.delete(tabId);
            if (tab.ended !== null) throw new Ended(tab.ended);
            tabs.set(tabId, tab);
            return tab;
          },
          (error) => {
            attaching.delete(tabId);
            end(tab, "not attached");
            api.detach({ tabId }).catch(() => {});
            throw error;
          },
        );
      }
      return running.done;
    },
    get: (tabId) => tabs.get(tabId),
    has: (tabId) => tabs.has(tabId) || attaching.has(tabId),
    all: () => [...tabs.values()],
    detachAll: (why) => Promise.all([...tabs.keys()].map((tabId) => detach(tabId, why))),
    /** Ends what a worker before this one left attached. */
    async sweep() {
      for (const target of await api.getTargets()) {
        if (target.attached && Number.isSafeInteger(target.tabId) && !tabs.has(target.tabId) && !attaching.has(target.tabId)) {
          await api.detach({ tabId: target.tabId }).catch(() => {});
        }
      }
    },
  };
}
