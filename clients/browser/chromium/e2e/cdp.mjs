// A target of a browser over its DevTools protocol, for the real-browser runs.
let last = "";

/** What a run was doing when it stopped, for a watchdog's report. */
export const lastCall = () => last;

export class Session {
  constructor(url) {
    this.socket = new WebSocket(url);
    this.pending = new Map();
    this.contexts = [];
    this.logs = [];
    this.watchers = [];
    this.next = 1;
    this.opened = new Promise((resolve, reject) => {
      this.socket.onopen = resolve;
      this.socket.onerror = reject;
    });
    // A click can close the window it was in, and then no answer comes.
    this.socket.onclose = () => {
      for (const waiting of this.pending.values()) waiting.reject(new Error("the target closed"));
      this.pending.clear();
    };
    this.socket.onmessage = (event) => {
      const message = JSON.parse(event.data);
      if (message.method === "Runtime.executionContextCreated") this.contexts.push(message.params.context);
      if (message.method === "Runtime.consoleAPICalled") this.logs.push(`${message.params.type}: ${message.params.args.map((arg) => arg.value ?? arg.description ?? "").join(" ")}`);
      if (message.method === "Runtime.exceptionThrown") this.logs.push(`exception: ${message.params.exceptionDetails.exception?.description ?? message.params.exceptionDetails.text}`);
      for (const watcher of this.watchers) watcher(message);
      const waiting = this.pending.get(message.id);
      if (!waiting) return;
      this.pending.delete(message.id);
      if (message.error) waiting.reject(new Error(message.error.message));
      else waiting.resolve(message.result);
    };
  }
  async call(method, params = {}) {
    last = `${method} ${String(params.expression ?? "").slice(0, 120)}`;
    await this.opened;
    const id = this.next++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.socket.send(JSON.stringify({ id, method, params }));
    });
  }
  /** The next event named [method], or a rejection after [ms]; ask before the action that causes it, and await after. */
  expect(method, ms = 10_000) {
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error(`no ${method} in ${ms} ms`)), ms);
      const watcher = (message) => {
        if (message.method !== method) return;
        clearTimeout(timer);
        this.watchers.splice(this.watchers.indexOf(watcher), 1);
        resolve(message.params);
      };
      this.watchers.push(watcher);
    });
  }
  async run(expression, { gesture = false, context } = {}) {
    const reply = await this.call("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true, userGesture: gesture, contextId: context });
    if (reply.exceptionDetails) throw new Error(reply.exceptionDetails.exception?.description ?? reply.exceptionDetails.text);
    return reply.result.value;
  }
  close() {
    this.socket.close();
  }
}

/** Edge starts extensions of its own beside the unpacked one, some with a background.js too: ours is the worker whose manifest is named Canoa. */
export async function findCanoaWorker(targets) {
  for (const target of targets.filter((item) => item.type === "service_worker" && item.url.startsWith("chrome-extension://") && item.url.endsWith("/background.js"))) {
    const probe = new Session(target.webSocketDebuggerUrl);
    try {
      if ((await probe.run("typeof chrome === 'object' && chrome.runtime?.getManifest?.().name")) === "Canoa") return target;
    } catch {
      // Not ready yet, or not ours.
    } finally {
      probe.socket.close();
    }
  }
  return undefined;
}
