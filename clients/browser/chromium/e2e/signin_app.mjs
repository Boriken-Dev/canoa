// Driving the app's own sign-in screen (caney's `SignInScreen`) in a real browser, for the portal's end-to-end runs.
//
// The page is a Flutter web app: it draws to a canvas, so a form is not in the DOM to query. Two things in the DOM are used:
//
// - Flutter's accessibility tree (`flt-semantics` nodes, switched on by clicking `flt-semantics-placeholder`). It gives each control's
//   label and position, so a run finds "Password" or "Sign in" by the words a person reads, and reads notices from the live region.
//   Text goes in through the semantic `<input>` of a field, which takes `Input.insertText`, and a control is pressed with real
//   pointer events at the middle of its box, because Flutter reads pointer events and not a DOM `click`.
// - The editing element the engine makes when a field is focused with no accessibility tree: a `<form>` of `<input>` elements
//   carrying the `autocomplete` words a password manager reads. With the tree on, the engine edits through the semantic input,
//   which has no such words, so `autofillInputs` runs on a page with the tree off, at the positions the tree gave a twin page.
//
// The words of the screen are the app's English ones (`app/lib/l10n/base_text.dart`, `portal_signin.*`): the browsers here run in en-US.
import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

import { Session } from "./cdp.mjs";

export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** Polls `test` until it returns something truthy, or throws after `ms`. */
export async function waitFor(what, test, ms = 30_000) {
  const until = Date.now() + ms;
  for (;;) {
    let value;
    try {
      value = await test();
    } catch {
      value = null;
    }
    if (value) return value;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(150);
  }
}

/**
 * Starts `browser` headless on a throwaway profile. `open(url)` makes a tab and returns its session, with the page's console and
 * exceptions in `logs` and the Content-Security-Policy violations in `window.__refused`; `close()` ends the browser and removes the
 * profile.
 */
export async function startBrowser(executable, { width = 1280, height = 800 } = {}) {
  const profile = mkdtempSync(path.join(tmpdir(), "canoa-signin-e2e-"));
  const child = spawn(
    executable,
    ["--headless=new", "--mute-audio", `--user-data-dir=${profile}`, "--remote-debugging-port=0", "--no-first-run", "--no-default-browser-check", `--window-size=${width},${height}`, "about:blank"],
    { stdio: "ignore" },
  );
  const debug = await waitFor("the browser", () => readFileSync(path.join(profile, "DevToolsActivePort"), "utf8").split("\n")[0], 30_000);
  const sessions = [];
  const record = `window.__refused = [];
    document.addEventListener("securitypolicyviolation", (event) => window.__refused.push(event.violatedDirective + " " + event.blockedURI));`;
  return {
    async open(url, { viewport = { width, height, mobile: false } } = {}) {
      const made = await (await fetch(`http://127.0.0.1:${debug}/json/new?about:blank`, { method: "PUT" })).json();
      const page = new Session(made.webSocketDebuggerUrl);
      sessions.push(page);
      // Closing the session leaves the tab open, and a tab holds the portal's connections until it goes: the browser then stops loading new ones.
      const closeSocket = page.close.bind(page);
      page.close = () => {
        closeSocket();
        fetch(`http://127.0.0.1:${debug}/json/close/${made.id}`).catch(() => {});
      };
      page.requests = [];
      page.statuses = [];
      page.socket.addEventListener("message", (event) => {
        const message = JSON.parse(event.data);
        if (message.method === "Network.requestWillBeSent") page.requests.push(`${message.params.request.method} ${new URL(message.params.request.url).pathname}`);
        if (message.method === "Network.responseReceived") page.statuses.push(`${new URL(message.params.response.url).pathname} ${message.params.response.status}`);
      });
      await page.call("Page.enable");
      await page.call("Network.enable");
      await page.call("Runtime.enable");
      await page.call("Emulation.setDeviceMetricsOverride", { width: viewport.width, height: viewport.height, deviceScaleFactor: 1, mobile: viewport.mobile });
      await page.call("Page.addScriptToEvaluateOnNewDocument", { source: record });
      if (url) await page.call("Page.navigate", { url });
      return page;
    },
    async close() {
      for (const page of sessions) {
        try {
          page.close();
        } catch {
          // Already closed.
        }
      }
      child.kill();
      await sleep(1000);
      try {
        rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
      } catch {
        // The browser may still hold a file; the system cleans the temp folder.
      }
    },
  };
}

const flutterView = "Boolean(document.querySelector('flutter-view, flt-glass-pane'))";

/** Waits for the app's first frame on `page`, and switches its accessibility tree on unless `semantics` is false. */
export async function appReady(page, { semantics = true } = {}) {
  await waitFor("Flutter's view", () => page.run(flutterView), 60_000);
  if (!semantics) return;
  await waitFor("the accessibility switch", () => page.run("Boolean(document.querySelector('flt-semantics-placeholder'))"), 30_000);
  await page.run("document.querySelector('flt-semantics-placeholder').click()", { gesture: true });
  await waitFor("the accessibility tree", () => page.run("document.querySelectorAll('flt-semantics').length > 1"), 15_000);
}

// A node says its words in an aria-label, or as text of its own or in a span it holds (not its other children's). The expression returns the middle of the
// smallest node that says them, or null.
const find = (label, { field = false } = {}) => `(() => {
  const area = (node) => { const rect = node.getBoundingClientRect(); return rect.width * rect.height; };
  const words = (node) => (node.getAttribute('aria-label') || [...node.childNodes].filter((child) => child.nodeType === 3 || child.tagName === 'SPAN').map((child) => child.textContent).join('')).trim();
  const nodes = ${field}
    ? [...document.querySelectorAll('input[data-semantics-role=text-field], textarea[data-semantics-role=text-field]')].filter((node) => node.getAttribute('aria-label') === ${JSON.stringify(label)})
    : [...document.querySelectorAll('flt-semantics')].filter((node) => words(node) === ${JSON.stringify(label)} || words(node).split('\\n').includes(${JSON.stringify(label)})).sort((a, b) => area(a) - area(b));
  const node = nodes[0];
  if (!node) return null;
  const rect = node.getBoundingClientRect();
  return { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2, width: rect.width, height: rect.height, disabled: node.getAttribute('aria-disabled') === 'true' };
})()`;

/** What the screen says now: the words of each node of the accessibility tree that has some of its own. */
export async function said(page) {
  return page.run(`[...document.querySelectorAll('flt-semantics')].map((node) => (node.getAttribute('aria-label') || [...node.childNodes].filter((child) => child.nodeType === 3 || child.tagName === 'SPAN').map((child) => child.textContent).join('')).trim()).filter(Boolean)`);
}

export const sayingText = async (page) => (await said(page)).join("\n");

/** The labels of the screen's text fields, in the order drawn. */
export const fields = (page) => page.run(`[...document.querySelectorAll('input[data-semantics-role=text-field], textarea[data-semantics-role=text-field]')].map((node) => node.getAttribute('aria-label'))`);

/** Waits until the screen says `text` (a substring of one entry, or of all of them together). */
export async function seeing(page, text, ms = 20_000) {
  try {
    return await waitFor(`the screen to say ${JSON.stringify(text)}`, async () => ((await sayingText(page)).includes(text) ? true : null), ms);
  } catch (error) {
    throw new Error(`${error.message}; it says ${JSON.stringify(await sayingText(page).catch(() => "?")).slice(0, 500)}`);
  }
}

/** Waits until the screen has a text field named `label`. */
export const seeingField = (page, label, ms = 20_000) => waitFor(`the field ${JSON.stringify(label)}`, async () => ((await fields(page)).includes(label) ? true : null), ms);

export async function notSeeing(page, text) {
  if ((await sayingText(page)).includes(text)) throw new Error(`the screen says ${JSON.stringify(text)}`);
}

const pointer = async (page, x, y) => {
  for (const type of ["mouseMoved", "mousePressed", "mouseReleased"]) {
    await page.call("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: type === "mousePressed" ? 1 : 0, clickCount: 1 });
  }
};

/** Presses the control whose words are `label`, with real pointer events at its middle. A control that stays disabled is an error. */
export async function press(page, label) {
  await waitFor(`${JSON.stringify(label)} on the screen`, () => page.run(find(label)), 15_000);
  // A button wakes a frame after the field that enables it takes its text.
  const box = await waitFor(`${JSON.stringify(label)} enabled`, async () => {
    const found = await page.run(find(label));
    return found && !found.disabled ? found : null;
  }, 5_000);
  await pointer(page, box.x, box.y);
}

/** Whether the control whose words are `label` is on the screen, and whether it can be pressed. */
export const control = (page, label) => page.run(find(label));

/**
 * Focuses the field named `label`, replaces what it holds with `text`, and checks the field took it: the first focus of a freshly
 * drawn page can swallow the text, so it is typed again until the field holds it.
 */
export async function typeInto(page, label, text) {
  for (let attempt = 0; attempt < 4; attempt++) {
    const box = await waitFor(`the field ${JSON.stringify(label)}`, () => page.run(find(label, { field: true })), 15_000);
    await pointer(page, box.x, box.y);
    await waitFor("the field to hold the focus", () => page.run(`document.activeElement?.getAttribute('aria-label') === ${JSON.stringify(label)}`), 5_000);
    await page.run("document.activeElement.select()");
    await page.call("Input.insertText", { text });
    await sleep(200);
    if ((await page.run("document.activeElement.value")) === text) return;
  }
  throw new Error(`the field ${JSON.stringify(label)} did not take its text`);
}

/** Signs in with the first step's two fields; the button must have woken up for the fields to have been taken. */
export async function signInByPassword(page, account, password) {
  await typeInto(page, "Account", account);
  await typeInto(page, "Password", password);
  await press(page, "Sign in");
}

/** Types `code` into the field named `label` of a second step and presses the screen's button. */
export async function submitCode(page, label, code, button = "Sign in") {
  await typeInto(page, label, code);
  await press(page, button);
}

/**
 * The editing elements the engine makes once each of `labels` is focused, by the screen's own focus: a page with the accessibility tree
 * off, at the positions a twin page with it on gave. `twin` and `plain` are pages at the same address and viewport (and the same
 * cookies, so the same step), the second not yet ready. For each label: `words`, each element's `autocomplete:type`, and `atCentre`,
 * whether one of them with such words is laid out (it has a size, is not hidden) and has its middle inside the field the person
 * sees, which is where a password manager looks for it.
 */
export async function autofillInputs(twin, plain, labels) {
  const boxes = {};
  for (const label of labels) boxes[label] = await waitFor(`the field ${JSON.stringify(label)}`, () => twin.run(find(label, { field: true })), 15_000);
  await appReady(plain, { semantics: false });
  // The first frame is drawn before the engine takes pointer events.
  await sleep(1500);
  const found = {};
  for (const label of labels) {
    await pointer(plain, boxes[label].x, boxes[label].y);
    await sleep(600);
    const box = boxes[label];
    const inputs = await plain.run(`[...document.querySelectorAll('input.flt-text-editing, form input')].filter((node) => node.getAttribute('autocomplete')).map((node) => {
      const rect = node.getBoundingClientRect();
      const style = getComputedStyle(node);
      const x = rect.x + rect.width / 2, y = rect.y + rect.height / 2;
      return { words: node.getAttribute('autocomplete') + ':' + (node.getAttribute('type') || 'text'), x, y, width: rect.width, height: rect.height,
        shown: style.display !== 'none' && style.visibility !== 'hidden' };
    })`);
    found[label] = {
      words: inputs.map((input) => input.words),
      inputs,
      atCentre: (autocomplete) => inputs.some((input) => input.words.startsWith(autocomplete) && input.shown && input.width > 0 && input.height > 0
        && Math.abs(input.x - box.x) <= box.width / 2 && Math.abs(input.y - box.y) <= box.height / 2),
    };
  }
  return found;
}
