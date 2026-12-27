// What each tool does to a tab over the browser's debugger: real input events, the accessibility tree the browser computes, frames of
// other sites, dialogs, files, the console and the network. A method takes the attached tab and the tool's arguments, already held to
// its schema, and answers { text, image? }. No chrome.* here: cdp-tabs.js has the debugger.
import { bounded, holding, linesOf, write } from "./ax-tree.js";
import { callWebMcp, discoverMcp, listWebMcp } from "./browser-tools.js";
import { DialogOpened } from "./cdp-tabs.js";
import { addressOf } from "./addresses.js";
import { keyEvents, keyOf, maskOf, parseKeys } from "./keys.js";
import "./page-functions.js";

const page = globalThis.canoaPage;
const GROUP = "canoa";
/** How long an element may take to become something that can be clicked. */
const READY_MS = 3_000;
/** How long after an action, by the page's own clock, it has to begin to load another. */
const SETTLE_MS = 120;
/** How long a page that was asked for has to begin to load: an address another program takes never does. */
const COMING_MS = 3_000;
const LOAD_MS = 30_000;
/** The most a picture weighs as text, under what one message to a program may. */
const MAX_PICTURE = 2_500_000;
const MAX_PICTURE_SIDE = 16_000;
/** Commands that act outside of the tab they are sent to, or take it somewhere without the check browser_navigate makes. */
const NOT_THROUGH = /^(Target|Browser|Tethering|SystemInfo|Extensions|Storage)\.|^Page\.navigateToHistoryEntry$/;
/**
 * An empty page has the origin of who asked for it. The browser counts what comes over the debugger as asked by this extension, so the
 * page a tab is on has to ask.
 */
const emptyPage = (url) => /^\s*about:/i.test(url);
/** Commands whose code stays behind and runs in the pages a tab goes to next, before anything here hears where that is. */
const PLANTS = /^(Page\.addScriptToEvaluateOn(NewDocument|Load)|Debugger\.setBreakpointByUrl)$/;
/** Commands that reach files of the computer the browser runs on. */
const FILES = new Set(["DOM.setFileInputFiles", "Page.setDownloadBehavior"]);
const reachesFiles = (method, params) => FILES.has(method) || (method === "Input.dispatchDragEvent" && params?.data?.files !== undefined && params.data.files?.length !== 0);

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const seconds = (args) => (args.timeout_seconds === undefined ? LOAD_MS : args.timeout_seconds * 1000);
const say = (text) => ({ text });

/** The requests a page waits for, for the words of a wait that ended. */
function open({ loading }) {
  if (loading.size === 0) return "";
  const urls = [...loading.values()].slice(0, 3).map(({ url }) => String(url).slice(0, 200));
  return ` (${loading.size} ${loading.size === 1 ? "request is" : "requests are"} open: ${urls.join(", ")}${loading.size > 3 ? ", …" : ""})`;
}

/**
 * @param tabs what `createTabs` gives
 * @param allowed (url) => whether a page at this address may be acted on
 * @param files () => whether the browser lets the extension hand files of the computer to a page
 */
export function createCdpDriver({ tabs, allowed, files = async () => true, apple = false }) {
  const send = (tab, method, params, options) => tabs.send(tab, method, params, options);

  /** Runs one of the page's functions on an element and gives its value. */
  async function on(tab, element, fn, args = [], { gesture = true } = {}) {
    const reply = await send(tab, "Runtime.callFunctionOn", {
      objectId: element.objectId, functionDeclaration: String(fn), arguments: args.map((value) => ({ value })),
      returnByValue: true, awaitPromise: true, userGesture: gesture,
    }, { sessionId: element.sessionId });
    if (reply.exceptionDetails !== undefined) throw new Error(reply.exceptionDetails.exception?.description ?? reply.exceptionDetails.text);
    return reply.result.value;
  }

  const called = (args) => args.ref ?? args.selector;
  const names = (args) => args.ref !== undefined || args.selector !== undefined;

  /** The element a call names, as the page has it now. */
  async function find(tab, { ref, selector }) {
    let found;
    if (ref !== undefined) {
      const held = tab.refs.get(ref);
      if (held === undefined) throw new Error(`There is no ${ref} on this page: take a new browser_snapshot`);
      const { object } = await send(tab, "DOM.resolveNode", { backendNodeId: held.backendNodeId, objectGroup: GROUP }, { sessionId: held.sessionId })
        .catch((error) => {
          if (error instanceof DialogOpened) throw error;
          throw new Error(`${ref} is no longer on the page: take a new browser_snapshot`);
        });
      found = { sessionId: held.sessionId, objectId: object.objectId };
    } else {
      const reply = await send(tab, "Runtime.evaluate", { expression: `document.querySelector(${JSON.stringify(selector)})`, objectGroup: GROUP });
      if (reply.exceptionDetails !== undefined) throw new Error(`"${selector}" is no CSS selector`);
      if (reply.result.objectId === undefined) throw new Error(`Nothing on the page matches "${selector}"`);
      found = { sessionId: undefined, objectId: reply.result.objectId };
    }
    const { result } = await send(tab, "Runtime.callFunctionOn", { objectId: found.objectId, functionDeclaration: String(page.standsFor), objectGroup: GROUP }, { sessionId: found.sessionId });
    if (result.objectId === undefined) throw new Error(`${called({ ref, selector })} is no longer on the page: take a new browser_snapshot`);
    return { sessionId: found.sessionId, objectId: result.objectId };
  }

  /** Where a frame of another site begins in the view of the tab. */
  async function originOf(tab, sessionId) {
    let x = 0;
    let y = 0;
    for (let at = sessionId; at !== undefined;) {
      const frame = tab.parents.get(at);
      if (frame === undefined) throw new Error("The frame is gone: take a new browser_snapshot");
      const { backendNodeId } = await send(tab, "DOM.getFrameOwner", { frameId: frame.frameId }, { sessionId: frame.parent });
      const { model } = await send(tab, "DOM.getBoxModel", { backendNodeId }, { sessionId: frame.parent });
      x += model.content[0];
      y += model.content[1];
      at = frame.parent;
    }
    return { x, y };
  }

  /** What to add to a place in the element's own frame to have it in the view of the tab. */
  async function shiftOf(tab, element, origin) {
    const { quads } = await send(tab, "DOM.getContentQuads", { objectId: element.objectId }, { sessionId: element.sessionId }).catch((error) => {
      if (error instanceof DialogOpened) throw error;
      return { quads: [] };
    });
    const outer = await originOf(tab, element.sessionId);
    if (quads.length === 0) return outer;
    const [quad] = quads;
    return { x: outer.x + Math.min(quad[0], quad[2], quad[4], quad[6]) - origin.left, y: outer.y + Math.min(quad[1], quad[3], quad[5], quad[7]) - origin.top };
  }

  const intoView = (tab, element) => send(tab, "DOM.scrollIntoViewIfNeeded", { objectId: element.objectId }, { sessionId: element.sessionId }).catch((error) => {
    // An element with no box says so here, and `clickPoint` says why.
    if (error instanceof DialogOpened) throw error;
  });

  /** The point of the view a call names, waiting a little for the element to be there, still and uncovered. */
  async function pointOf(tab, args, force = false) {
    if (!names(args)) {
      if (args.x === undefined || args.y === undefined) throw new Error("Name what to act on: ref, selector, or x and y");
      return { x: args.x, y: args.y, name: `the point ${args.x}, ${args.y}` };
    }
    const until = Date.now() + READY_MS;
    let before;
    for (;;) {
      const element = await find(tab, args);
      await intoView(tab, element);
      const place = await on(tab, element, page.clickPoint, [force]);
      if (place.why === undefined) {
        if (before !== undefined && Math.abs(before.x - place.x) < 1 && Math.abs(before.y - place.y) < 1) {
          const shift = await shiftOf(tab, element, place.origin);
          return { x: place.x + shift.x, y: place.y + shift.y, name: await on(tab, element, page.nameOf), element };
        }
        before = place;
      }
      if (Date.now() > until) throw new Error(`${called(args)} cannot be acted on: ${place.why ?? "it does not stop moving"}`);
      await sleep(place.why === undefined ? 30 : 150);
    }
  }

  const mouse = (tab, type, { x, y }, extra = {}) => send(tab, "Input.dispatchMouseEvent", { type, x, y, ...extra });
  const BUTTONS = { left: 1, right: 2, middle: 4 };

  async function chord(tab, parsed) {
    for (const event of keyEvents(parsed, apple)) await send(tab, "Input.dispatchKeyEvent", event);
  }
  const press = (tab, keys) => chord(tab, parseKeys(keys)[0]);

  /** What an action does with the page after it: a page it opens has a while to load. */
  async function settle(tab, ms = 10_000) {
    // The page's clock and not this one's: on a busy computer the page is late with everything it does.
    await send(tab, "Runtime.evaluate", { expression: `new Promise((done) => setTimeout(done, ${SETTLE_MS}))`, awaitPromise: true }, { ms: COMING_MS }).catch((error) => {
      if (error instanceof DialogOpened) throw error;
    });
    const begun = Date.now() + COMING_MS;
    while (tab.coming && tab.ended === null && tab.dialog === null && Date.now() < begun) await sleep(20);
    tab.coming = false;
    if (!tab.busy) return;
    const until = Date.now() + ms;
    while (tab.busy && tab.ended === null && tab.dialog === null && Date.now() < until) await sleep(50);
    if (tab.busy && tab.dialog === null) tab.note("The page is still loading.");
  }

  /** Waits until a page that was asked for has loaded; whether it did in time. */
  async function loaded(tab, ms) {
    const until = Date.now() + ms;
    while (tab.busy && tab.ended === null && tab.dialog === null) {
      if (Date.now() > until) {
        tab.note(`The page is still loading after ${Math.round(ms / 1000)} seconds.`);
        return;
      }
      await sleep(50);
    }
  }

  async function fillOne(tab, args, text) {
    const element = await find(tab, args);
    await intoView(tab, element);
    const ready = await on(tab, element, page.readyToFill, [text]);
    if (ready.why !== undefined) throw new Error(`${called(args)} cannot be filled: ${ready.why}`);
    if (ready.how === "typed") {
      if (text !== "") await send(tab, "Input.insertText", { text }, { sessionId: element.sessionId });
      else if (!ready.empty) await press(tab, "Delete");
    }
    return on(tab, element, page.nameOf);
  }

  async function chooseOne(tab, args, wanted) {
    const element = await find(tab, args);
    await intoView(tab, element);
    const done = await on(tab, element, page.chooseOptions, [wanted]);
    if (done.why !== undefined) throw new Error(`${called(args)}: ${done.why}`);
    return done.chosen;
  }

  async function tickOne(tab, args, wanted) {
    const element = await find(tab, args);
    const name = await on(tab, element, page.nameOf);
    const before = await on(tab, element, page.tickedNow);
    if (before === null) throw new Error(`${called(args)} is no box to tick`);
    if (before.disabled) throw new Error(`${called(args)} is disabled`);
    if (before.ticked === wanted) return `${name} was ${wanted ? "ticked" : "not ticked"} already`;
    if (before.radio && !wanted) throw new Error(`${called(args)} is a radio button: tick another one`);
    try {
      const point = await pointOf(tab, args);
      await clickAt(tab, point);
    } catch (error) {
      if (error instanceof DialogOpened) throw error;
      // A box the page hides and draws itself is still a box.
      await on(tab, element, page.plainClick);
    }
    await sleep(30);
    const after = await on(tab, element, page.tickedNow).catch(() => ({ ticked: wanted }));
    if (after?.ticked !== wanted) throw new Error(`${called(args)} stayed ${wanted ? "not ticked" : "ticked"}`);
    return `${wanted ? "Ticked" : "Unticked"} ${name}`;
  }

  async function clickAt(tab, point, { button = "left", count = 1, modifiers = 0 } = {}) {
    await mouse(tab, "mouseMoved", point, { modifiers });
    for (let clickCount = 1; clickCount <= count; clickCount += 1) {
      await mouse(tab, "mousePressed", point, { button, buttons: BUTTONS[button], clickCount, modifiers });
      await mouse(tab, "mouseReleased", point, { button, buttons: 0, clickCount, modifiers });
    }
  }

  /** The value of an expression in every frame of the tab, for what looks at the whole page. A frame that goes meanwhile is left out. */
  async function everywhere(tab, fn, args = []) {
    const expression = `(${fn})(${args.map((value) => JSON.stringify(value)).join(", ")})`;
    const contexts = [...tab.contexts.values()].sort((a, b) => Number(b.frameId === tab.topFrame) - Number(a.frameId === tab.topFrame));
    const answers = await Promise.all(contexts.map(async ({ sessionId, uniqueId }) => {
      const reply = await send(tab, "Runtime.evaluate", { expression, uniqueContextId: uniqueId, returnByValue: true, awaitPromise: true }, { sessionId, ms: 10_000 })
        .catch((error) => {
          if (error instanceof DialogOpened) throw error;
          return undefined;
        });
      return reply?.exceptionDetails === undefined ? reply?.result.value : undefined;
    }));
    return answers.filter((answer) => answer !== undefined);
  }

  /** The nodes in one session that only the pointer's shape says can be clicked. */
  async function pointedAt(tab, sessionId) {
    const found = new Set();
    for (const context of [...tab.contexts.values()].filter((held) => held.sessionId === sessionId).slice(0, 20)) {
      try {
        const { result } = await send(tab, "Runtime.evaluate", { expression: `(${page.pointed})()`, uniqueContextId: context.uniqueId, objectGroup: GROUP }, { sessionId });
        const listed = await send(tab, "Runtime.getProperties", { objectId: result.objectId, ownProperties: true }, { sessionId });
        const elements = listed.result.filter(({ name, value }) => /^\d+$/.test(name) && value?.objectId !== undefined);
        for (const { node } of await Promise.all(elements.map(({ value }) => send(tab, "DOM.describeNode", { objectId: value.objectId }, { sessionId })))) found.add(node.backendNodeId);
      } catch (error) {
        if (error instanceof DialogOpened) throw error;
        // The frame went meanwhile.
      }
    }
    return found;
  }

  /** The lines of one frame's tree, those of the frames in it included. */
  async function treeOf(tab, sessionId, frameId, clickable, from, depth = 0) {
    const { nodes } = await send(tab, "Accessibility.getFullAXTree", frameId === undefined ? {} : { frameId }, { sessionId });
    const inner = new Map();
    if (depth < 5) {
      for (const node of nodes.filter((item) => /^Iframe/.test(item.role?.value ?? "") && item.backendDOMNodeId !== undefined).slice(0, 50)) {
        try {
          const described = await send(tab, "DOM.describeNode", { backendNodeId: node.backendDOMNodeId }, { sessionId });
          const child = described.node.frameId;
          if (child === undefined) continue;
          const own = tab.sessions.get(child);
          inner.set(node.backendDOMNodeId, own === undefined
            ? await treeOf(tab, sessionId, child, clickable, undefined, depth + 1)
            : await treeOf(tab, own, undefined, await pointedAt(tab, own), undefined, depth + 1));
        } catch (error) {
          if (error instanceof DialogOpened) throw error;
          // A frame that is still loading, or went, has no lines.
        }
      }
    }
    return linesOf(nodes, { refOf: (id) => tab.ref(sessionId, id), clickable, framed: (id) => inner.get(id), from });
  }

  async function snapshot(tab, args = {}) {
    let held;
    let frameId;
    if (args.ref !== undefined) {
      held = tab.refs.get(args.ref);
      if (held === undefined) throw new Error(`There is no ${args.ref} on this page: take a new browser_snapshot`);
      // Which frame's tree holds it.
      const { result } = await find(tab, args).then((element) => send(tab, "Runtime.callFunctionOn", {
        objectId: element.objectId, functionDeclaration: "function () { return this.ownerDocument; }", objectGroup: GROUP,
      }, { sessionId: element.sessionId }));
      const { node } = await send(tab, "DOM.describeNode", { objectId: result.objectId }, { sessionId: held.sessionId });
      frameId = node.frameId;
    }
    let lines = await treeOf(tab, held?.sessionId, frameId, await pointedAt(tab, held?.sessionId), held?.backendNodeId);
    if (args.interactive_only) lines = lines.filter(({ acted }) => acted).map((line) => ({ ...line, depth: 0 }));
    if (args.find !== undefined) {
      lines = holding(lines, args.find);
      if (lines.length === 0) return `Nothing on the page holds "${args.find}".`;
    }
    send(tab, "Runtime.releaseObjectGroup", { objectGroup: GROUP }, { through: true }).catch(() => {});
    return lines.length === 0 ? "The page is empty." : bounded(write(lines), { max: args.max_chars, offset: args.offset }, ", or ask for less with ref, find or interactive_only");
  }

  async function asValue(tab, result, sessionId) {
    if (result.type === "undefined") return "undefined";
    if (result.objectId === undefined) return result.unserializableValue ?? (typeof result.value === "string" ? result.value : JSON.stringify(result.value));
    const reply = await send(tab, "Runtime.callFunctionOn", { objectId: result.objectId, functionDeclaration: String(page.asText), returnByValue: true }, { sessionId });
    return reply.result?.value ?? result.description ?? result.type;
  }

  const threw = ({ exceptionDetails }) => {
    if (exceptionDetails !== undefined) throw new Error(`The page threw: ${exceptionDetails.exception?.description ?? exceptionDetails.exception?.value ?? exceptionDetails.text}`);
  };

  const webMcp = async (tab, fn, args) => {
    const reply = await send(tab, "Runtime.evaluate", {
      expression: `(${fn})(location.origin, ${args.map((value) => JSON.stringify(value)).join(", ")})`, returnByValue: true, awaitPromise: true,
    }, { ms: 110_000 });
    threw(reply);
    return say(bounded(JSON.stringify(reply.result.value ?? null)));
  };

  const driver = {
    settle,
    snapshot,

    async navigate(tab, args) {
      const url = addressOf(args.url);
      if (emptyPage(url)) {
        await send(tab, "Runtime.evaluate", { expression: `location.assign(${JSON.stringify(url)})` });
        await settle(tab);
        return say("Went there.");
      }
      const reply = await send(tab, "Page.navigate", { url }, { ms: seconds(args) });
      if (reply.errorText !== undefined && !reply.isDownload && reply.errorText !== "net::ERR_ABORTED") throw new Error(`${url} did not open: ${reply.errorText}`);
      if (reply.loaderId !== undefined && reply.errorText === undefined) await loaded(tab, seconds(args));
      return say(reply.errorText === undefined ? "Went there." : "The address gave no page: a download, or an answer with nothing in it.");
    },

    async history(tab, args) {
      if (args.go.startsWith("reload")) {
        await send(tab, "Page.reload", { ignoreCache: args.go === "reload_without_cache" });
        await sleep(SETTLE_MS);
        await loaded(tab, seconds(args));
        return say("Loaded the page again.");
      }
      const { currentIndex, entries } = await send(tab, "Page.getNavigationHistory");
      const entry = entries[currentIndex + (args.go === "back" ? -1 : 1)];
      if (entry === undefined) throw new Error(`There is no page to go ${args.go} to`);
      if (!allowed(entry.url)) throw new Error("That is one of the browser's own pages, which no agent can act on");
      await send(tab, "Page.navigateToHistoryEntry", { entryId: entry.id });
      await sleep(SETTLE_MS);
      await loaded(tab, seconds(args));
      return say(`Went ${args.go}.`);
    },

    async read(tab, args) {
      const frames = (await everywhere(tab, page.textAndAddress)).filter(({ text }, index) => index === 0 || text.trim() !== "");
      if (frames.length === 0) return say("The page has no text.");
      const text = frames.map(({ url, text: words }, index) => (index === 0 ? words : `--- a frame, ${url} ---\n${words}`)).join("\n\n");
      return say(text.trim() === "" ? "The page has no text." : bounded(text, { max: args.max_chars, offset: args.offset }));
    },

    async click(tab, args) {
      const point = await pointOf(tab, args, args.force);
      await clickAt(tab, point, { button: args.button, count: args.count, modifiers: maskOf(args.modifiers ?? []) });
      return say(`Clicked ${point.name}.`);
    },

    async hover(tab, args) {
      const point = await pointOf(tab, args, true);
      await mouse(tab, "mouseMoved", point);
      return say(`The pointer is over ${point.name}.`);
    },

    async drag(tab, args) {
      const from = await pointOf(tab, { ref: args.from_ref, selector: args.from_selector, x: args.from_x, y: args.from_y });
      let data;
      const listener = (method, params) => {
        if (method === "Input.dragIntercepted") data = params.data;
      };
      tab.listeners.add(listener);
      try {
        await send(tab, "Input.setInterceptDrags", { enabled: true });
        await mouse(tab, "mouseMoved", from);
        await mouse(tab, "mousePressed", from, { button: "left", buttons: 1, clickCount: 1 });
        // A page begins a drag once the pointer has moved a little.
        await mouse(tab, "mouseMoved", { x: from.x + 6, y: from.y + 6 }, { button: "left", buttons: 1 });
        await sleep(60);
        // Its place may have moved with what the drag did to the page, and it need not be what a click there would reach.
        const to = await pointOf(tab, { ref: args.to_ref, selector: args.to_selector, x: args.to_x, y: args.to_y }, true);
        for (let step = 1; step <= 8 && data === undefined; step += 1) {
          await mouse(tab, "mouseMoved", { x: from.x + ((to.x - from.x) * step) / 8, y: from.y + ((to.y - from.y) * step) / 8 }, { button: "left", buttons: 1 });
          await sleep(15);
        }
        if (data !== undefined) {
          for (const type of ["dragEnter", "dragOver", "drop"]) {
            await send(tab, "Input.dispatchDragEvent", { type, x: to.x, y: to.y, data });
            await sleep(15);
          }
        }
        await mouse(tab, "mouseReleased", to, { button: "left", buttons: 0, clickCount: 1 });
        return say(`Dragged ${from.name} to ${to.name}.`);
      } finally {
        tab.listeners.delete(listener);
        await send(tab, "Input.setInterceptDrags", { enabled: false }, { through: true }).catch(() => {});
      }
    },

    async scroll(tab, args) {
      if (args.dx === undefined && args.dy === undefined) {
        if (!names(args)) throw new Error("Say how far with dx or dy, or what to bring into view");
        const element = await find(tab, args);
        await intoView(tab, element);
        return say(`${await on(tab, element, page.nameOf)} is in view.`);
      }
      let point;
      if (names(args) || args.x !== undefined) {
        point = await pointOf(tab, args, true);
      } else {
        const { cssLayoutViewport: view } = await send(tab, "Page.getLayoutMetrics");
        point = { x: view.clientWidth / 2, y: view.clientHeight / 2 };
      }
      await mouse(tab, "mouseWheel", point, { deltaX: args.dx ?? 0, deltaY: args.dy ?? 0 });
      await sleep(150);
      const { cssVisualViewport: view, cssContentSize: size } = await send(tab, "Page.getLayoutMetrics");
      return say(`Turned the wheel. The page shows from ${Math.round(view.pageY)} to ${Math.round(view.pageY + view.clientHeight)} of its ${Math.round(size.height)} pixels.`);
    },

    async type(tab, args) {
      let sessionId;
      if (names(args)) {
        const element = await find(tab, args);
        await intoView(tab, element);
        if (!(await on(tab, element, page.focusEnd))) throw new Error(`${called(args)} takes no focus`);
        sessionId = element.sessionId;
      }
      if (args.slowly) {
        for (const character of args.text) {
          const key = character === "\n" ? keyOf("Enter") : character === "\t" ? keyOf("Tab") : keyOf(character);
          if (key === null) await send(tab, "Input.insertText", { text: character }, { sessionId });
          else await chord(tab, { modifiers: key.shift ? ["Shift"] : [], key });
        }
      } else if (args.text !== "") {
        await send(tab, "Input.insertText", { text: args.text }, { sessionId });
      }
      if (args.submit) await press(tab, "Enter");
      return say(`Typed ${args.text.length} characters${args.submit ? " and pressed Enter" : ""}.`);
    },

    async fill(tab, args) {
      if (!names(args)) throw new Error("Name the field: ref or selector");
      const name = await fillOne(tab, args, args.text);
      if (args.submit) await press(tab, "Enter");
      return say(`Filled ${name}${args.submit ? " and pressed Enter" : ""}.`);
    },

    async fillForm(tab, args) {
      const done = [];
      for (const [index, field] of args.fields.entries()) {
        try {
          if (!names(field)) throw new Error("it names no ref or selector");
          if (typeof field.value === "boolean") {
            done.push(await tickOne(tab, field, field.value));
          } else {
            const element = await find(tab, field);
            const list = await on(tab, element, function () { return this.localName === "select"; });
            if (list || Array.isArray(field.value)) done.push(`Chose ${(await chooseOne(tab, field, [field.value].flat())).join(", ")}`);
            else done.push(`Filled ${await fillOne(tab, field, field.value)}`);
          }
        } catch (error) {
          if (error instanceof DialogOpened) throw error;
          throw new Error(`Field ${index + 1} of ${args.fields.length}: ${error.message}. Before it: ${done.length === 0 ? "nothing" : done.join("; ")}`);
        }
      }
      return say(`${done.join(".\n")}.`);
    },

    async select(tab, args) {
      if (!names(args)) throw new Error("Name the list: ref or selector");
      return say(`Chose ${(await chooseOne(tab, args, args.options)).join(", ") || "nothing"}.`);
    },

    async check(tab, args) {
      if (!names(args)) throw new Error("Name the box: ref or selector");
      return say(`${await tickOne(tab, args, args.checked ?? true)}.`);
    },

    async press(tab, args) {
      const chords = parseKeys(args.keys);
      if (names(args)) {
        const element = await find(tab, args);
        await intoView(tab, element);
        await on(tab, element, function () { this.focus(); });
      }
      for (let time = 0; time < (args.times ?? 1); time += 1) for (const parsed of chords) await chord(tab, parsed);
      return say(`Pressed ${args.keys}${(args.times ?? 1) > 1 ? ` ${args.times} times` : ""}.`);
    },

    async upload(tab, args, { local }) {
      if (!local) throw new Error("Only an agent on the computer this browser runs on can hand over its files");
      if (!(await files())) throw new Error("The browser does not let the extension read files: turn on \"Allow access to file URLs\" in the extension's details, on the browser's extensions page");
      let target;
      if (names(args)) {
        target = await find(tab, args);
        if (!(await on(tab, target, page.isFileField))) throw new Error(`${called(args)} is no file field: click it, and give the files once the page asks`);
      } else if (tab.chooser !== null && tab.chooser.backendNodeId !== undefined) {
        const { sessionId, backendNodeId } = tab.chooser;
        const { object } = await send(tab, "DOM.resolveNode", { backendNodeId, objectGroup: GROUP }, { sessionId });
        target = { sessionId, objectId: object.objectId };
      } else {
        const { result } = await send(tab, "Runtime.evaluate", { expression: "((all) => (all.length === 1 ? all[0] : null))(document.querySelectorAll('input[type=file]'))", objectGroup: GROUP });
        if (result.objectId === undefined) throw new Error("The page asks for no file now: click what asks for one, or name the file field");
        target = { sessionId: undefined, objectId: result.objectId };
      }
      await send(tab, "DOM.setFileInputFiles", { files: args.paths, objectId: target.objectId }, { sessionId: target.sessionId });
      tab.chooser = null;
      const taken = await on(tab, target, page.takenFiles).catch(() => null);
      const bad = taken?.filter(({ readable }) => !readable) ?? [];
      if (bad.length > 0) throw new Error(`Not files this browser can read: ${bad.map(({ name }) => name).join(", ")}`);
      return say(`Gave the page ${taken === null ? `${args.paths.length} files` : taken.map(({ name, size }) => `${name} (${size} bytes)`).join(", ")}.`);
    },

    async dialog(tab, args) {
      const { dialog } = tab;
      if (dialog === null) throw new Error("The page shows no dialog");
      await send(tab, "Page.handleJavaScriptDialog", { accept: args.accept, ...(args.text === undefined ? {} : { promptText: args.text }) }, { sessionId: dialog.sessionId, through: true });
      tab.dialog = null;
      return say(`${args.accept ? "Accepted" : "Dismissed"} the ${dialog.type}.`);
    },

    async screenshot(tab, args) {
      const metrics = await send(tab, "Page.getLayoutMetrics");
      const view = metrics.cssVisualViewport;
      const { result } = await send(tab, "Runtime.evaluate", { expression: "devicePixelRatio", returnByValue: true });
      let clip = { x: view.pageX, y: view.pageY, width: view.clientWidth, height: view.clientHeight };
      let what = "The view";
      if (names(args)) {
        const element = await find(tab, args);
        await intoView(tab, element);
        const box = await on(tab, element, page.boxOf);
        const shift = await shiftOf(tab, element, box.origin);
        const now = (await send(tab, "Page.getLayoutMetrics")).cssVisualViewport;
        clip = { x: box.x + shift.x + now.pageX, y: box.y + shift.y + now.pageY, width: box.width, height: box.height };
        if (clip.width < 1 || clip.height < 1) throw new Error(`${called(args)} is not visible`);
        what = await on(tab, element, page.nameOf);
      } else if (args.full_page) {
        clip = { x: 0, y: 0, width: metrics.cssContentSize.width, height: metrics.cssContentSize.height };
        what = "The whole page";
      }
      const notes = [];
      if (clip.height > MAX_PICTURE_SIDE || clip.width > MAX_PICTURE_SIDE) {
        notes.push(`Only its first ${MAX_PICTURE_SIDE} pixels are shown of ${Math.round(Math.max(clip.height, clip.width))}.`);
        clip.height = Math.min(clip.height, MAX_PICTURE_SIDE);
        clip.width = Math.min(clip.width, MAX_PICTURE_SIDE);
      }
      const format = args.format ?? "jpeg";
      const ratio = Number(result.value) || 1;
      let scale = 1;
      for (const quality of [80, 60, 45, 45, 45, 45, 45, 45]) {
        const { data } = await send(tab, "Page.captureScreenshot", {
          format, ...(format === "jpeg" ? { quality } : {}), captureBeyondViewport: args.full_page === true || names(args), clip: { ...clip, scale: scale / ratio },
        }, { ms: 60_000 });
        if (data.length <= MAX_PICTURE) {
          if (scale < 1) notes.push(`Drawn at ${Math.round(scale * 100)}% to fit: divide its places by ${scale.toFixed(2)} to have page pixels.`);
          return {
            text: `${what}, ${Math.round(clip.width)}×${Math.round(clip.height)} page pixels.${notes.length === 0 ? "" : ` ${notes.join(" ")}`}`,
            image: { data, mimeType: `image/${format}` },
          };
        }
        if (format === "png" || quality === 45) scale *= 0.7;
      }
      throw new Error("The picture is too large to send: ask for an element, or for jpeg");
    },

    async evaluate(tab, args) {
      const ms = seconds(args);
      let reply;
      let sessionId;
      if (args.ref !== undefined) {
        const element = await find(tab, args);
        sessionId = element.sessionId;
        reply = await send(tab, "Runtime.callFunctionOn", {
          objectId: element.objectId, functionDeclaration: `async function () { return await (${args.expression}\n)(this); }`, awaitPromise: true, userGesture: true, objectGroup: GROUP,
        }, { sessionId, ms });
      } else {
        let where = {};
        if (args.frame !== undefined) {
          const frames = await Promise.all([...tab.contexts.values()].map(async (context) => {
            const at = await send(tab, "Runtime.evaluate", { expression: "location.href", uniqueContextId: context.uniqueId, returnByValue: true }, { sessionId: context.sessionId }).catch(() => undefined);
            return { context, url: String(at?.result.value ?? "") };
          }));
          const found = frames.find(({ context, url }) => context.frameId !== tab.topFrame && url.includes(args.frame));
          if (found === undefined) throw new Error(`No frame's address holds "${args.frame}"; the frames are ${frames.filter(({ context }) => context.frameId !== tab.topFrame).map(({ url }) => url).join(", ") || "none"}`);
          sessionId = found.context.sessionId;
          where = { uniqueContextId: found.context.uniqueId };
        }
        reply = await send(tab, "Runtime.evaluate", { expression: args.expression, ...where, awaitPromise: true, replMode: true, userGesture: true, objectGroup: GROUP }, { sessionId, ms });
        threw(reply);
        // A function is meant to be called.
        if (reply.result.type === "function") {
          reply = await send(tab, "Runtime.callFunctionOn", { objectId: reply.result.objectId, functionDeclaration: "async function () { return await this(); }", awaitPromise: true, userGesture: true, objectGroup: GROUP }, { sessionId, ms });
        }
      }
      threw(reply);
      return say(bounded(await asValue(tab, reply.result, sessionId), { max: args.max_chars, offset: args.offset }));
    },

    async console(tab, args) {
      const found = tab.console.filter(({ level, text }) => (!args.errors_only || level === "error" || level === "assert") && (args.contains === undefined || text.includes(args.contains)));
      const shown = found.slice(-(args.limit ?? 50));
      if (args.clear) tab.console.length = 0;
      if (shown.length === 0) return say("The console has nothing of that.");
      return say(bounded(`${shown.length < found.length ? `The newest ${shown.length} of ${found.length}.\n` : ""}${shown.map(({ level, text, where }) => `[${level}] ${text}${where ? ` (${where})` : ""}`).join("\n")}`));
    },

    async network(tab, args) {
      if (args.request_id !== undefined) {
        const entry = tab.requests.findLast(({ id }) => id === args.request_id);
        if (entry === undefined) throw new Error("There is no such request: list them first");
        const options = { sessionId: entry.sessionId, through: true };
        const headers = (all) => Object.entries(all ?? {}).map(([name, value]) => `${name}: ${value}`).join("\n");
        const sent = entry.hasBody ? await send(tab, "Network.getRequestPostData", { requestId: entry.id }, options).then(({ postData }) => postData, () => "(no longer kept)") : "";
        const body = await send(tab, "Network.getResponseBody", { requestId: entry.id }, options)
          .then(({ body: text, base64Encoded }) => (base64Encoded ? `(${Math.round(text.length * 0.75)} bytes that are no text)` : text), () => "(no body: it had none, or the page that asked for it is gone)");
        return say(bounded([
          `${entry.method} ${entry.url}`, headers(entry.requestHeaders), ...(sent === "" ? [] : ["", sent]), "",
          entry.failed === undefined ? `Answer: ${entry.status ?? "none yet"}` : `Failed: ${entry.failed}`, headers(entry.responseHeaders), "", body,
        ].join("\n"), { max: args.max_chars, offset: args.offset }));
      }
      const found = tab.requests.filter(({ url, failed, status }) => (args.contains === undefined || url.includes(args.contains)) && (!args.failed_only || failed !== undefined || status >= 400));
      const shown = found.slice(-(args.limit ?? 50));
      if (args.clear) tab.requests.length = 0;
      if (shown.length === 0) return say("The network has nothing of that.");
      return say(bounded(`${shown.length < found.length ? `The newest ${shown.length} of ${found.length}.\n` : ""}${shown.map((entry) => `[${entry.id}] ${entry.method} ${entry.failed === undefined ? entry.status ?? "…" : `failed (${entry.failed})`} ${entry.type} ${entry.url}${entry.ms === undefined ? "" : ` ${entry.ms} ms`}`).join("\n")}`,
        { max: args.max_chars, offset: args.offset }));
    },

    async wait(tab, args) {
      const began = Date.now();
      if (args.seconds !== undefined) await sleep(args.seconds * 1000);
      const wanted = { text: args.text, textGone: args.text_gone, selector: args.selector, selectorGone: args.selector_gone };
      const looks = Object.values(wanted).some((value) => value !== undefined);
      const until = Date.now() + seconds(args);
      for (;;) {
        const missing = [];
        if (tab.ended !== null) throw new Error(tab.ended);
        if (tab.dialog !== null) throw new DialogOpened(tab.dialog);
        if (looks) {
          const frames = await everywhere(tab, page.present, [wanted]);
          const some = (name) => frames.some((frame) => frame[name]);
          if (args.text !== undefined && !some("text")) missing.push(`the text "${args.text}"`);
          if (args.text_gone !== undefined && some("textGone")) missing.push(`the text "${args.text_gone}" to go`);
          if (args.selector !== undefined && !some("selector")) missing.push(`"${args.selector}"`);
          if (args.selector_gone !== undefined && some("selectorGone")) missing.push(`"${args.selector_gone}" to go`);
        }
        if (args.url !== undefined) {
          const { frameTree } = await send(tab, "Page.getFrameTree");
          if (!`${frameTree.frame.url}${frameTree.frame.urlFragment ?? ""}`.includes(args.url)) missing.push(`an address with "${args.url}"`);
        }
        if (args.network_idle && (tab.loading.size > 0 || tab.busy || Date.now() - tab.quietSince < 500)) missing.push(`the network to rest${open(tab)}`);
        if (missing.length === 0) return say(`Waited ${((Date.now() - began) / 1000).toFixed(1)} seconds.`);
        if (Date.now() > until) throw new Error(`Still waiting for ${missing.join(" and ")} after ${((Date.now() - began) / 1000).toFixed(0)} seconds`);
        await sleep(200);
      }
    },

    async resize(tab, args) {
      if ((args.width === undefined) !== (args.height === undefined)) throw new Error("Give both width and height, or neither");
      if (args.width === undefined) {
        await send(tab, "Emulation.clearDeviceMetricsOverride");
        return say("The page has its own size again.");
      }
      await send(tab, "Emulation.setDeviceMetricsOverride", { width: args.width, height: args.height, deviceScaleFactor: 0, mobile: args.mobile === true });
      return say(`The page's view is ${args.width}×${args.height}.`);
    },

    async devtools(tab, args, { local }) {
      if (NOT_THROUGH.test(args.method)) throw new Error("That command acts outside of the tab: use the tools for tabs and history");
      if (PLANTS.test(args.method) || (args.method === "Page.reload" && args.params?.scriptToEvaluateOnLoad !== undefined)) {
        throw new Error("That would run in every page the tab goes to, the browser's own too: go to the page, then use browser_evaluate");
      }
      if (!local && reachesFiles(args.method, args.params)) throw new Error("Only an agent on the computer this browser runs on can reach its files");
      if (args.method === "Page.navigate" && emptyPage(String(args.params?.url))) throw new Error("browser_navigate goes to an empty page");
      if (args.method === "Page.navigate" && !allowed(String(args.params?.url), { local })) throw new Error("No agent can go there");
      const reply = await send(tab, args.method, args.params ?? {}, { through: args.method === "Page.handleJavaScriptDialog", ms: 110_000 });
      return say(bounded(JSON.stringify(reply), { max: args.max_chars, offset: args.offset }));
    },

    listWebMcp: (tab) => webMcp(tab, listWebMcp, []),
    callWebMcp: (tab, args) => webMcp(tab, callWebMcp, [args.name, args.arguments ?? {}]),
    discoverMcp: (tab) => webMcp(tab, discoverMcp, []),
  };
  return driver;
}
