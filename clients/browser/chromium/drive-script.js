// The tools on a tab for an extension that has no debugger: scripts put in the page do what they can. What a page sees is not real input
// (`isTrusted` is false), a dialog it opens is the person's to answer, and a site's own rules can refuse `browser_evaluate`. The methods are
// those of drive-cdp.js that can be done so.
import { bounded, holding, write } from "./ax-tree.js";
import { addressOf } from "./addresses.js";
import { callWebMcp, discoverMcp, listWebMcp } from "./browser-tools.js";
import { Ended } from "./cdp-tabs.js";

const FILES = ["page-functions.js", "page-tree.js"];
const LOAD_MS = 30_000;
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const seconds = (args) => (args.timeout_seconds === undefined ? LOAD_MS : args.timeout_seconds * 1000);
const say = (text) => ({ text });

/** Runs in the page: one step on one element, by the functions the files before it defined. */
async function step(target, action, args) {
  const { canoaPage: page, canoaTree: tree } = globalThis;
  let element = null;
  try {
    element = target === null ? document.activeElement : tree.find(target);
  } catch {
    return { why: "that is no CSS selector" };
  }
  if (element === null) return { why: "it is not on the page: take a new browser_snapshot" };
  element = page.standsFor.call(element);
  const name = page.nameOf.call(element);
  element.scrollIntoView({ block: "nearest", inline: "nearest", behavior: "instant" });
  const write = (text) => (text === "" ? document.execCommand("delete") : document.execCommand("insertText", false, text));
  const enter = () => {
    const event = (type) => new KeyboardEvent(type, { key: "Enter", code: "Enter", keyCode: 13, which: 13, bubbles: true, cancelable: true, composed: true });
    // A page that does not stop the key gets what the browser does with it.
    if (element.dispatchEvent(event("keydown")) && element.localName !== "textarea") element.form?.requestSubmit();
    element.dispatchEvent(event("keyup"));
  };
  if (action === "click") {
    const point = page.clickPoint.call(element, args.force === true);
    if (point.why !== undefined) return point;
    const held = Object.fromEntries((args.modifiers ?? []).map((key) => [{ Alt: "altKey", Control: "ctrlKey", Meta: "metaKey", Shift: "shiftKey" }[key], true]));
    const button = { left: 0, middle: 1, right: 2 }[args.button ?? "left"];
    const at = { bubbles: true, cancelable: true, composed: true, view: window, clientX: point.x, clientY: point.y, button, ...held };
    element.dispatchEvent(new PointerEvent("pointerdown", { ...at, pointerType: "mouse", isPrimary: true }));
    element.dispatchEvent(new MouseEvent("mousedown", at));
    element.focus?.();
    element.dispatchEvent(new PointerEvent("pointerup", { ...at, pointerType: "mouse", isPrimary: true }));
    element.dispatchEvent(new MouseEvent("mouseup", at));
    for (let count = 1; count <= (args.count ?? 1); count += 1) element.dispatchEvent(new MouseEvent(button === 2 ? "contextmenu" : button === 1 ? "auxclick" : "click", { ...at, detail: count }));
    if ((args.count ?? 1) > 1 && button === 0) element.dispatchEvent(new MouseEvent("dblclick", { ...at, detail: 2 }));
    return { name };
  }
  if (action === "type") {
    if (target !== null && !page.focusEnd.call(element)) return { why: "it takes no focus" };
    if (args.text !== "") write(args.text);
    if (args.submit) enter();
    return { name };
  }
  if (action === "fill") {
    const ready = page.readyToFill.call(element, args.text);
    if (ready.why !== undefined) return ready;
    if (ready.how === "typed" && !(ready.empty && args.text === "")) write(args.text);
    if (args.submit) enter();
    return { name };
  }
  if (action === "select") return { name, ...page.chooseOptions.call(element, args.options) };
  if (action === "check") {
    const before = page.tickedNow.call(element);
    if (before === null) return { why: "it is no box to tick" };
    if (before.disabled) return { why: "it is disabled" };
    if (before.ticked !== args.checked) element.click();
    await new Promise((resolve) => setTimeout(resolve, 30));
    return page.tickedNow.call(element)?.ticked === args.checked ? { name } : { why: `it stayed ${args.checked ? "not ticked" : "ticked"}` };
  }
  if (action === "scroll") {
    let scrolled = element;
    while (scrolled !== null && scrolled.scrollHeight <= scrolled.clientHeight && scrolled.scrollWidth <= scrolled.clientWidth) scrolled = scrolled.parentElement;
    (scrolled ?? document.scrollingElement).scrollBy({ left: args.dx ?? 0, top: args.dy ?? 0, behavior: "instant" });
    return { name };
  }
  return { why: "it cannot be done" };
}

/** @param chrome { tabs, scripting } */
export function createScriptDriver({ tabs, scripting }) {
  const held = new Map();

  async function run(tab, func, args = [], { frameIds, allFrames, world = "ISOLATED" } = {}) {
    if (tab.ended !== null) throw new Ended(tab.ended);
    const target = { tabId: tab.tabId, ...(frameIds === undefined ? { allFrames: allFrames === true } : { frameIds }) };
    if (world === "ISOLATED") await scripting.executeScript({ target, files: FILES });
    return (await scripting.executeScript({ target, func, args, world })).filter(({ result }) => result !== null && result !== undefined);
  }

  const frameOf = (ref) => Number(/^f(\d+)e\d+$/.exec(ref ?? "")?.[1] ?? 0);

  async function act(tab, action, args, target = args.ref !== undefined ? { ref: args.ref } : args.selector !== undefined ? { selector: args.selector } : null) {
    const [answer] = await run(tab, step, [target, action, args], { frameIds: [frameOf(args.ref)] });
    const result = answer?.result ?? { why: "the page did not answer" };
    if (result.why !== undefined) throw new Error(`${args.ref ?? args.selector ?? "What has the focus"} cannot be acted on: ${result.why}`);
    return result;
  }

  async function loaded(tab, ms) {
    const until = Date.now() + ms;
    for (;;) {
      const { status } = await tabs.get(tab.tabId);
      if (status !== "loading") return;
      if (Date.now() > until) {
        tab.happened.push(`The page is still loading after ${Math.round(ms / 1000)} seconds.`);
        return;
      }
      await sleep(80);
    }
  }

  async function snapshot(tab, args = {}) {
    const named = args.ref === undefined ? { allFrames: true } : { frameIds: [frameOf(args.ref)] };
    // Each frame's number, which only the browser knows, goes in its references: a first look says which frames there are.
    const frames = await run(tab, () => location.href, [], named);
    let lines = [];
    for (const { frameId, result: url } of frames) {
      const [found] = await run(tab, (frame, ref) => {
        const from = ref === null ? undefined : globalThis.canoaTree.find({ ref });
        return from === null ? null : globalThis.canoaTree.lines(frame, from);
      }, [frameId, args.ref ?? null], { frameIds: [frameId] });
      if (found === undefined) continue;
      if (frameId !== 0 && args.ref === undefined && found.result.length > 0) lines.push({ depth: 0, text: `- a frame, ${url}:`, acted: false });
      lines.push(...found.result.map((line) => ({ ...line, depth: line.depth + (frameId === 0 || args.ref !== undefined ? 0 : 1) })));
    }
    if (args.interactive_only) lines = lines.filter(({ acted }) => acted).map((line) => ({ ...line, depth: 0 }));
    if (args.find !== undefined) {
      lines = holding(lines, args.find);
      if (lines.length === 0) return `Nothing on the page holds "${args.find}".`;
    }
    return lines.length === 0 ? "The page is empty." : bounded(write(lines), { max: args.max_chars, offset: args.offset }, ", or ask for less with ref, find or interactive_only");
  }

  async function web(tab, func, args) {
    const { url } = await tabs.get(tab.tabId);
    const [answer] = await run(tab, func, [new URL(url).origin, ...args], { world: "MAIN" });
    return say(bounded(JSON.stringify(answer?.result ?? null)));
  }

  return {
    async attach(tabId) {
      if (!held.has(tabId)) held.set(tabId, { tabId, dialog: null, happened: [], usedAt: Date.now(), ended: null });
      return held.get(tabId);
    },
    async detach(tabId, why = "The tab was given back.") {
      // What takes several steps takes no other.
      if (held.has(tabId)) held.get(tabId).ended = why;
      held.delete(tabId);
    },
    held: (tabId) => held.get(tabId),
    all: () => [],
    snapshot,
    async settle(tab) {
      await sleep(120);
      await loaded(tab, 10_000);
    },
    async navigate(tab, args) {
      const url = addressOf(args.url);
      // An empty page has the origin of who asked for it, which must not be this extension.
      if (url.startsWith("about:")) await run(tab, (to) => location.assign(to), [url]);
      else await tabs.update(tab.tabId, { url });
      await sleep(120);
      await loaded(tab, seconds(args));
      return say("Went there.");
    },
    async history(tab, args) {
      if (args.go === "back" || args.go === "forward") {
        try {
          await (args.go === "back" ? tabs.goBack(tab.tabId) : tabs.goForward(tab.tabId));
        } catch (error) {
          // The browser passes over a page its own script left, which is how every page is left here; the page's history does not.
          const { url } = await tabs.get(tab.tabId);
          await run(tab, (steps) => history.go(steps), [args.go === "back" ? -1 : 1]);
          await sleep(300);
          if ((await tabs.get(tab.tabId)).url === url) throw error;
        }
      } else await tabs.reload(tab.tabId, { bypassCache: args.go === "reload_without_cache" });
      await sleep(120);
      await loaded(tab, seconds(args));
      return say(args.go.startsWith("reload") ? "Loaded the page again." : `Went ${args.go}.`);
    },
    async read(tab, args) {
      const frames = await run(tab, () => globalThis.canoaPage.textAndAddress(), [], { allFrames: true });
      const text = frames.filter(({ frameId, result }) => frameId === 0 || result.text.trim() !== "")
        .map(({ frameId, result }) => (frameId === 0 ? result.text : `--- a frame, ${result.url} ---\n${result.text}`)).join("\n\n");
      return say(text.trim() === "" ? "The page has no text." : bounded(text, { max: args.max_chars, offset: args.offset }));
    },
    async click(tab, args) {
      if (args.ref === undefined && args.selector === undefined) throw new Error("Name what to click: ref or selector (a point needs the build with the debugger)");
      return say(`Clicked ${(await act(tab, "click", args)).name}.`);
    },
    async scroll(tab, args) {
      return say(`Scrolled ${(await act(tab, "scroll", args)).name}.`);
    },
    async type(tab, args) {
      await act(tab, "type", args);
      return say(`Typed ${args.text.length} characters.`);
    },
    async fill(tab, args) {
      if (args.ref === undefined && args.selector === undefined) throw new Error("Name the field: ref or selector");
      return say(`Filled ${(await act(tab, "fill", args)).name}.`);
    },
    async fillForm(tab, args) {
      const done = [];
      for (const field of args.fields) {
        const target = { ref: field.ref, selector: field.selector };
        if (typeof field.value === "boolean") done.push(`Set ${(await act(tab, "check", { ...target, checked: field.value })).name}`);
        else if (Array.isArray(field.value)) done.push(`Chose ${(await act(tab, "select", { ...target, options: field.value })).chosen.join(", ")}`);
        else {
          const filled = await act(tab, "fill", { ...target, text: field.value }).catch(async (error) => {
            if (!/list of options/.test(error.message)) throw error;
            return act(tab, "select", { ...target, options: [field.value] });
          });
          done.push(`Filled ${filled.name}`);
        }
      }
      return say(`${done.join(".\n")}.`);
    },
    select: async (tab, args) => say(`Chose ${(await act(tab, "select", args)).chosen.join(", ")}.`),
    async check(tab, args) {
      const checked = args.checked ?? true;
      return say(`${checked ? "Ticked" : "Unticked"} ${(await act(tab, "check", { ...args, checked })).name}.`);
    },
    async wait(tab, args) {
      const began = Date.now();
      if (args.network_idle) throw new Error("Waiting for the network needs the build with the debugger");
      if (args.seconds !== undefined) await sleep(args.seconds * 1000);
      const until = Date.now() + seconds(args);
      const wanted = { text: args.text, textGone: args.text_gone, selector: args.selector, selectorGone: args.selector_gone };
      for (;;) {
        const frames = await run(tab, (looked) => globalThis.canoaPage.present(looked), [wanted], { allFrames: true });
        const some = (name) => frames.some(({ result }) => result[name]);
        const { url } = await tabs.get(tab.tabId);
        const missing = [
          args.text !== undefined && !some("text") && `the text "${args.text}"`, some("textGone") && `the text "${args.text_gone}" to go`,
          args.selector !== undefined && !some("selector") && `"${args.selector}"`, some("selectorGone") && `"${args.selector_gone}" to go`,
          args.url !== undefined && !url.includes(args.url) && `an address with "${args.url}"`,
        ].filter((one) => one !== false);
        if (missing.length === 0) return say(`Waited ${((Date.now() - began) / 1000).toFixed(1)} seconds.`);
        if (Date.now() > until) throw new Error(`Still waiting for ${missing.join(" and ")} after ${((Date.now() - began) / 1000).toFixed(0)} seconds`);
        await sleep(250);
      }
    },
    async evaluate(tab, args) {
      if (args.ref !== undefined || args.frame !== undefined) throw new Error("ref and frame need the build with the debugger");
      const [answer] = await run(tab, async (code) => {
        try {
          let value = await (0, eval)(code);
          if (typeof value === "function") value = await value();
          return { value: value === undefined ? "undefined" : typeof value === "string" ? value : JSON.stringify(value) ?? String(value) };
        } catch (error) {
          return { threw: String(error) };
        }
      }, [args.expression], { world: "MAIN" });
      if (answer?.result.threw !== undefined) throw new Error(`The page threw: ${answer.result.threw}`);
      return say(bounded(answer?.result.value ?? "undefined", { max: args.max_chars, offset: args.offset }));
    },
    listWebMcp: (tab) => web(tab, listWebMcp, []),
    callWebMcp: (tab, args) => web(tab, callWebMcp, [args.name, args.arguments ?? {}]),
    discoverMcp: (tab) => web(tab, discoverMcp, []),
  };
}
