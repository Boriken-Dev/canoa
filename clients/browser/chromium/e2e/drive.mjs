// The tools of a machine that drives the browser, each one in a real browser against a site of this run's own: real input, the
// accessibility tree, frames of another site, dialogs, files and pictures. No host: the worker's own handler is called.
//
//   CANOA_E2E_BROWSER=path/to/edge node e2e/drive.mjs [name ...]
//
// CANOA_E2E_BUILD=plain runs the build without the debugger, whose tools ask the page's own scripts, and leaves out what it does not do.
// CANOA_E2E_TRACE=300 prints every debugger command that took longer than that many milliseconds.
//
// The browser is headless and muted, on a profile of the run's own that is deleted at its end.
import assert from "node:assert/strict";
import { cpSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { lastCall } from "./cdp.mjs";
import { ownBrowser, sleep, waitFor, workFolder } from "./own_browser.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const extension = path.resolve(here, "..");
const browser = process.env.CANOA_E2E_BROWSER;
if (!browser) throw new Error("set CANOA_E2E_BROWSER");
const only = process.argv.slice(2);
const plain = process.env.CANOA_E2E_BUILD === "plain";
const MACHINE = `sha256:${"a".repeat(64)}`;

const TYPES = { ".html": "text/html", ".js": "text/javascript" };
const site = createServer((request, response) => {
  const { pathname } = new URL(request.url, "http://site");
  if (pathname === "/data.json") {
    response.writeHead(200, { "content-type": "application/json" });
    response.end('{"rows":3}');
    return;
  }
  // An answer that leaves the tab where it was.
  if (pathname === "/nothing") {
    response.writeHead(204);
    response.end();
    return;
  }
  try {
    const file = path.join(here, "drive_site", path.basename(pathname === "/" ? "index.html" : pathname));
    const body = readFileSync(file);
    response.writeHead(200, { "content-type": TYPES[path.extname(file)] });
    response.end(body);
  } catch {
    response.writeHead(404);
    response.end();
  }
});
await new Promise((resolve) => site.listen(0, "127.0.0.1", resolve));
const home = `http://127.0.0.1:${site.address().port}/`;

const work = workFolder();
const unpacked = path.join(work, "extension");
cpSync(extension, unpacked, { recursive: true, filter: (from) => !/(node_modules|[/\\]e2e|[/\\]ui|\.test\.mjs)/.test(path.relative(extension, from) || "x") });
const manifest = JSON.parse(readFileSync(path.join(extension, plain ? "manifest.json" : "manifest.debug.json"), "utf8"));
delete manifest.side_panel;
// The browser's own question about sites is the person's to answer.
if (plain) manifest.host_permissions = ["<all_urls>"];
writeFileSync(path.join(unpacked, "manifest.json"), JSON.stringify(manifest));
// A machine that is paired, with no host to pair with, and a way to its handler.
const provider = path.join(unpacked, "acp-provider.js");
const code = readFileSync(provider, "utf8");
const wired = code.replace("installDrive({ machines: pairedMachines,", `globalThis.canoaDrive = installDrive({ machines: async () => [{ peer: "${MACHINE}", name: "ana's laptop", here: true }],`);
assert.notEqual(wired, code);
writeFileSync(provider, wired);

const own = ownBrowser({ browser, extension: unpacked, work });
/** Ends the browser and the site, and deletes the run's folder. */
async function end() {
  site.closeAllConnections();
  site.close();
  return own.end();
}
const watchdog = setTimeout(async () => {
  console.error(`gave up; last: ${lastCall()}`);
  await end();
  process.exit(1);
}, 60_000);

let failed = 0;
try {
  await own.ready();
  const worker = await own.worker("typeof globalThis.canoaDrive === 'object'");
  const id = await worker.run("chrome.runtime.id");
  const options = await own.open(`chrome-extension://${id}/permissions.html`);
  const ask = (message) => options.run(`chrome.runtime.sendMessage(${JSON.stringify(message)})`);
  await waitFor("the page", async () => (await ask({ type: "canoa.drive.get" }))?.machines?.length === 1);

  if (process.env.CANOA_E2E_TRACE) {
    await worker.run(`globalThis.trace = []; {
      const real = chrome.debugger.sendCommand.bind(chrome.debugger);
      chrome.debugger.sendCommand = (target, method, params) => {
        const began = Date.now();
        const done = () => { if (Date.now() - began > ${Number(process.env.CANOA_E2E_TRACE)}) trace.push(method + " " + (Date.now() - began)); };
        const answer = real(target, method, params);
        answer.then(done, done);
        return answer;
      };
    } 0`);
  }
  const traced = async () => {
    if (process.env.CANOA_E2E_TRACE) console.log(`     ${await worker.run("trace.splice(0).join(', ')")}`);
  };

  /** One tool call of a program: its text, or a throw with it. */
  const call = async (name, args = {}, { who = "ana", image = false } = {}) => {
    const began = Date.now();
    const answer = await worker.run(`canoaDrive.toolsFor({ principal: ${JSON.stringify(who)}, machine: "${MACHINE}", label: ${JSON.stringify(who)}, where: "a phone", local: true })
      .then((given) => given === undefined ? { isError: true, content: [{ text: "not allowed" }] } : given.call(${JSON.stringify(name)}, ${JSON.stringify(args)}))`);
    if (Date.now() - began > 1_500) {
      console.log(`     ${name} took ${Date.now() - began} ms: ${JSON.stringify(args).slice(0, 120)}`);
      await traced();
    }
    if (answer.isError) throw new Error(answer.content[0].text);
    return image ? answer.content[1] : answer.content[0].text;
  };
  const value = (expression, { tabId, ...options } = {}) => call("browser_evaluate", { expression, ...(tabId === undefined ? {} : { tabId }) }, options);
  const said = () => value("document.querySelector('#said').textContent");
  const refIn = (snapshot, line) => {
    const found = snapshot.split("\n").find((text) => text.includes("[ref=") && (line instanceof RegExp ? line.test(text) : text.includes(line)));
    const ref = /\b(e\d+)\b/.exec(found ?? "")?.[1] ?? /\[ref=(\w+)\]/.exec(found ?? "")?.[1];
    if (ref === undefined) throw new Error(`no reference for ${line} in\n${snapshot.slice(0, 900)}`);
    return ref;
  };
  const ref = async (line, args = {}) => refIn(await call("browser_snapshot", args), line);
  const refused = async (run, pattern) => {
    const error = await run().then(() => null, (thrown) => thrown);
    assert.ok(error !== null, "it was not refused");
    assert.match(error.message, pattern);
  };

  /** What the build without the debugger does as the other one does. */
  const BOTH = ["on", "origin", "snapshot", "plain", "log", "page", "stop", "unpair"];
  const check = async (name, run) => {
    if (plain ? !BOTH.includes(name.split(":")[0]) : name.startsWith("plain:")) return;
    if (only.length > 0 && !["on", ...only].includes(name.split(":")[0])) return;
    const began = Date.now();
    try {
      await run();
      console.log(`ok   ${name} (${Date.now() - began} ms)`);
    } catch (error) {
      failed += 1;
      console.log(`FAIL ${name}: ${String(error.stack ?? error).slice(0, 1200)}`);
    }
  };
  const fresh = (query = "") => call("browser_navigate", { url: home + query });

  await check("on: nothing before the person says so, the tools after", async () => {
    await refused(() => call("browser_list_tabs"), /not allowed/);
    const view = await ask({ type: "canoa.drive.set", peer: MACHINE, on: true });
    assert.equal(view.machines[0].on, true, JSON.stringify(view));
    assert.match(await call("browser_list_tabs"), /the person's/);
    assert.match(await fresh(), /Orders/);
  });
  await check("snapshot: roles, names, values and frames of both kinds", async () => {
    await fresh("?frames");
    const tree = await call("browser_snapshot");
    for (const part of ["Orders", "Name", "old name", "Send the order", "In the shadow", "Near frame", "Far frame", "Pay", "A plain box"]) assert.ok(tree.includes(part), `${part} is not in\n${tree}`);
    assert.equal(tree.split("Pay").length - 1, 2, tree);
    assert.match(await call("browser_snapshot", { find: "Send the order" }), /Send the order/);
    assert.match(await call("browser_snapshot", { max_chars: 200 }), /cut|more/i);
    const text = await call("browser_read_page");
    assert.match(text, /nothing yet/);
    assert.equal(text.split("unpaid").length - 1, 2, text);
  });
  await check("click: by reference, selector and point, twice, with the right button, in the shadow", async () => {
    await fresh();
    await call("browser_click", { ref: await ref("A plain box") });
    assert.equal(await said(), "plain box");
    await call("browser_click", { selector: "#twice", count: 2 });
    assert.equal(await said(), "twice trusted true");
    await call("browser_click", { selector: "#twice", button: "right" });
    assert.equal(await said(), "right");
    await call("browser_click", { ref: await ref("In the shadow") });
    assert.equal(await said(), "shadow");
    await call("browser_click", { selector: "#bottom" });
    assert.equal(await said(), "bottom");
    const [x, y] = JSON.parse(await value("scrollTo(0, 0); const r = document.querySelector('#pointed').getBoundingClientRect(); JSON.stringify([r.x + 5, r.y + 5])"));
    await call("browser_click", { x, y });
    assert.equal(await said(), "plain box");
    await refused(() => call("browser_click", { selector: "#covered" }), /cover|front/i);
    await refused(() => call("browser_click", { selector: "#late" }), /disabled/);
    await call("browser_hover", { selector: "#menu" });
    await call("browser_click", { selector: "#item" });
    assert.equal(await said(), "menu item");
  });
  await check("form: filled at once, sent, and what came of it", async () => {
    await fresh();
    await call("browser_fill_form", { fields: [
      { selector: "#name", value: "Ana Pérez" }, { ref: await ref(/Mail/), value: "ana@example.com" }, { selector: "#day", value: "2027-01-05" },
      { selector: "#notes", value: "two\nlines" }, { selector: "#size", value: "Large" }, { selector: "#extras", value: ["Bag", "Ribbon"] },
      { selector: "#terms", value: true }, { selector: "#drawn", value: true }, { selector: "[value=fast]", value: true },
    ] });
    assert.deepEqual(JSON.parse(await value(`JSON.stringify([name, mail, day, notes, size].map((e) => e.value).concat([...extras.selectedOptions].map((o) => o.value), terms.checked, drawn.checked, document.querySelector("[value=fast]").checked))`.replace("[name,", "[document.querySelector('#name'),"))),
      ["Ana Pérez", "ana@example.com", "2027-01-05", "two\nlines", "l", "Bag", "Ribbon", true, true, true]);
    await call("browser_check", { selector: "#terms", checked: false });
    assert.equal(await value("terms.checked"), "false");
    await call("browser_type", { selector: "#rich", text: " Ana" });
    assert.equal(await value("rich.textContent"), "Dear Ana");
    await call("browser_type", { selector: "#mail", text: "x", slowly: true });
    await call("browser_fill", { selector: "#mail", text: "" });
    assert.equal(await value("mail.value"), "");
    await call("browser_press", { selector: "#name", keys: "Control+k" });
    assert.equal(await said(), "chord");
    await call("browser_press", { selector: "#name", keys: "Control+a Delete" });
    assert.equal(await value("document.querySelector('#name').value"), "");
    assert.match(await call("browser_click", { ref: await ref("Send the order") }), /Second/);
    assert.match(await call("browser_history", { go: "back" }), /Orders/);
    assert.match(await call("browser_history", { go: "forward" }), /Second/);
    assert.match(await call("browser_history", { go: "reload" }), /Second/);
  });
  await check("upload: to a field, and to the question a button asks", async () => {
    const files = ["one.txt", "two.txt"].map((name) => path.join(work, name));
    for (const file of files) writeFileSync(file, "12345");
    await fresh();
    await call("browser_upload", { selector: "#papers", paths: files });
    assert.equal(await said(), "one.txt:5,two.txt:5");
    assert.match(await call("browser_click", { selector: "#ask-file" }), /file/i);
    await call("browser_upload", { paths: [files[0]] });
    assert.equal(await said(), "asked one.txt");
  });
  await check("dialog: alert, confirm and prompt never hang the tab", async () => {
    await fresh();
    assert.match(await call("browser_click", { selector: "#alert" }), /alert: "Saved"/);
    await refused(() => call("browser_snapshot"), /browser_dialog/);
    await call("browser_dialog", { accept: true });
    assert.equal(await said(), "alert closed");
    await call("browser_click", { selector: "#confirm" });
    await call("browser_dialog", { accept: false });
    assert.equal(await said(), "confirm false");
    await call("browser_click", { selector: "#prompt" });
    await call("browser_dialog", { accept: true, text: "ana" });
    assert.equal(await said(), "prompt ana");
    assert.match(await call("browser_evaluate", { expression: "alert('from code'); 5" }).catch((error) => error.message), /from code/);
    await call("browser_dialog", { accept: true });
  });
  await check("frames: typing and clicking in one of another site", async () => {
    await fresh("?frames");
    const tree = await call("browser_snapshot");
    const far = tree.slice(tree.indexOf("Far frame"));
    await call("browser_fill", { ref: refIn(far, /Code/), text: "77" });
    await call("browser_click", { ref: refIn(far, /Pay/) });
    assert.match(await call("browser_read_page"), /paid 77 true/);
    assert.equal(await call("browser_evaluate", { expression: "document.querySelector('#out').textContent", frame: "?far" }), "paid 77 true");
    const near = tree.slice(tree.indexOf("Near frame"), tree.indexOf("Far frame"));
    await call("browser_fill", { ref: refIn(near, /Code/), text: "88" });
    await call("browser_click", { ref: refIn(near, /Pay/) });
    assert.match(await call("browser_read_page"), /paid 88 true/);
  });
  await check("drag: what the page drags, and what a pointer moves", async () => {
    await fresh();
    await call("browser_drag", { from_selector: "#drag", to_selector: "#drop" });
    assert.equal(await said(), "dropped parcel");
    const [x, y] = JSON.parse(await value("const r = document.querySelector('#knob').getBoundingClientRect(); JSON.stringify([r.x + 10, r.y + 10])"));
    await call("browser_drag", { from_selector: "#knob", to_x: x + 100, to_y: y });
    assert.equal(await value("document.querySelector('#knob').style.left"), "100px");
    await call("browser_scroll", { dy: 600 });
    await waitFor("the scroll", async () => Number(await value("scrollY")) > 300, 3_000);
  });
  await check("picture: of the view, an element and the whole page", async () => {
    await fresh();
    const sizeOf = (png) => [Buffer.from(png.data, "base64").readUInt32BE(16), Buffer.from(png.data, "base64").readUInt32BE(20)];
    const view = await call("browser_screenshot", { format: "png" }, { image: true });
    assert.equal(view.mimeType, "image/png");
    const ratio = Number(await value("devicePixelRatio"));
    assert.equal(ratio, 1);
    assert.deepEqual(sizeOf(view), JSON.parse(await value("JSON.stringify([document.documentElement.clientWidth, document.documentElement.clientHeight])")));
    assert.ok(sizeOf(await call("browser_screenshot", { format: "png", full_page: true }, { image: true }))[1] > 2400);
    const [width] = sizeOf(await call("browser_screenshot", { format: "png", selector: "#drop" }, { image: true }));
    assert.ok(width >= 160 && width <= 164, String(width));
    assert.equal((await call("browser_screenshot", {}, { image: true })).mimeType, "image/jpeg");
    await call("browser_resize", { width: 400, height: 700, mobile: true });
    assert.equal(await value("innerWidth <= 1000 && screen.width"), "400");
    await call("browser_resize", {});
  });
  await check("console: and the network", async () => {
    await fresh();
    await call("browser_wait", { network_idle: true });
    const lines = await call("browser_console");
    assert.match(lines, /orders ready/);
    assert.match(lines, /a bad row/);
    assert.doesNotMatch(await call("browser_console", { errors_only: true }), /orders ready/);
    const requests = await call("browser_network");
    assert.match(requests, /missing\.json/);
    assert.doesNotMatch(await call("browser_network", { failed_only: true }), /data\.json/);
    const entry = (await call("browser_network", { contains: "data.json" })).split("\n").findLast((line) => line.includes("data.json"));
    const request = /^\W*([\w.-]+)/.exec(entry)[1];
    assert.match(await call("browser_network", { request_id: request }), /"rows":3/);
  });
  await check("wait: for text, for an element, and not for ever", async () => {
    await fresh();
    await value("setTimeout(() => { document.querySelector('#said').textContent = 'the late text'; document.querySelector('#late').disabled = false; }, 400)");
    await call("browser_wait", { text: "the late text", timeout_seconds: 5 });
    await call("browser_click", { selector: "#late" });
    await refused(() => call("browser_wait", { text: "never there", timeout_seconds: 0.5 }), /never there|did not/);
    assert.match(await value("({ a: [1, 2], b: document.body })"), /"a"|a:/);
    assert.equal(await value("await new Promise((done) => setTimeout(() => done(6), 50))"), "6");
    await refused(() => value("throw new Error('broken')"), /broken/);
  });
  await check("tabs: each program has its own, and a page's new tab is its opener's", async () => {
    await fresh();
    const mine = /^(\d+) \[[^\]]*yours, in use/m.exec(await call("browser_list_tabs"))[1];
    await refused(() => call("browser_snapshot", { tabId: Number(mine) }, { who: "bea" }), /ana's/);
    await Promise.all([call("browser_navigate", { url: `${home}second.html?bea` }, { who: "bea" }), fresh()]);
    assert.match(await value("location.search", { who: "bea" }), /bea/);
    assert.match(await call("browser_click", { selector: "a[target]" }), /opened tab/i);
    // The new tab has its title once it has loaded.
    await waitFor("the new tab", async () => /yours\][^\n]*Second/.test(await call("browser_list_tabs")));
    const listed = await call("browser_list_tabs");
    const before = /^(\d+) \[[^\]]*in front/m.exec(listed);
    assert.ok(before, listed);
    assert.doesNotMatch(listed, /yours[^\]]*in front/);
    await refused(() => call("browser_navigate", { url: `chrome-extension://${id}/permissions.html` }), /own pages/);
    await refused(() => call("browser_navigate", { url: "edge://settings" }), /own pages/);
    await refused(() => call("browser_devtools", { method: "Page.navigate", params: { url: `chrome-extension://${id}/permissions.html` } }), /./);
    assert.match(await call("browser_devtools", { method: "Page.getLayoutMetrics" }), /cssLayoutViewport/);
    assert.equal(await worker.run("chrome.tabs.query({}).then((tabs) => tabs.filter((tab) => tab.groupId !== -1).length > 1)"), true);
  });
  await check("origin: no page an agent can bring a tab to is the extension's own", async () => {
    const person = () => worker.run("chrome.tabs.create({ active: false }).then((tab) => tab.id)");
    // Before the new-tab page has come, and once it has.
    const early = await person();
    await refused(() => call("browser_navigate", { url: `${home}nothing`, tabId: early }), /gave no page/);
    await refused(() => call("browser_navigate", { url: "about:blank", tabId: early }), /browser_new_tab/);
    assert.match(await call("browser_navigate", { url: home, tabId: early }), /^Went there\.[^]*Orders/);
    await worker.run(`chrome.tabs.remove(${early})`);
    const newTab = await person();
    const at = () => worker.run(`chrome.tabs.get(${newTab}).then((tab) => tab.url)`);
    await waitFor("the new-tab page", async () => /^\w+:\/\/\S*new-?tab/.test(await at()));
    await refused(() => call("browser_navigate", { url: `${home}nothing`, tabId: newTab }), /gave no page/);
    assert.match(await at(), /new-?tab/);
    await refused(() => call("browser_navigate", { url: "about:blank", tabId: newTab }), /browser_new_tab/);
    assert.match(await call("browser_navigate", { url: home, tabId: newTab }), /^Went there\.[^]*Orders/);
    // Where an empty page's code cannot be asked for its origin, the browser names it in the refusal.
    const origin = (tabId) => value("self.origin", { tabId }).catch((error) => error.message);
    const empty = Number(/tab (\d+)/i.exec(await call("browser_new_tab"))[1]);
    assert.doesNotMatch(await origin(empty), /chrome-extension/);
    for (const url of ["about:blank", "about:blank#x", "data:text/html,here"]) {
      await fresh();
      await call("browser_navigate", { url });
      assert.doesNotMatch(await origin(), /chrome-extension/, url);
    }
    if (!plain) {
      await fresh();
      await refused(() => call("browser_devtools", { method: "Page.navigate", params: { url: " About:blank" } }), /browser_navigate/);
      // Should one come about all the same, it is let go as the extension's pages are.
      const [, tab] = /^Tab (\d+):/m.exec(await fresh());
      await worker.run(`chrome.debugger.sendCommand({ tabId: ${tab} }, "Page.navigate", { url: "about:blank" })`);
      await waitFor("the tab let go", () => worker.run(`chrome.debugger.getTargets().then((all) => all.some((target) => target.tabId === ${tab} && !target.attached))`), 5_000);
    }
    await worker.run(`chrome.tabs.remove(${newTab})`);
  });
  /** A tab on the site that has the extension's own page one step back, as a person leaves it. */
  const fromOurPage = async () => {
    const tabId = await worker.run("chrome.tabs.create({ url: chrome.runtime.getURL('permissions.html'), active: false }).then((tab) => tab.id)");
    const at = () => worker.run(`chrome.tabs.get(${tabId}).then((tab) => tab.url + " " + tab.status)`);
    await waitFor("the page", async () => /permissions.* complete/.test(await at()));
    await worker.run(`chrome.tabs.update(${tabId}, { url: ${JSON.stringify(home)} })`);
    await waitFor("the site", async () => (await at()) === `${home} complete`);
    return tabId;
  };
  await check("planted: nothing left in a tab runs in the extension's page it goes back to", async () => {
    const planted = "location.protocol === 'chrome-extension:' && chrome.storage.local.set({ planted: location.href })";
    const at = { urlRegex: "^chrome-extension:.*js$", condition: planted };
    const tries = [
      ["Page.addScriptToEvaluateOnNewDocument", { source: planted }], ["Page.addScriptToEvaluateOnLoad", { scriptSource: planted }],
      ["Page.reload", { scriptToEvaluateOnLoad: planted }], ["Debugger.setBreakpointByUrl", { ...at, lineNumber: 0 }], ["Debugger.setBreakpointByUrl", { ...at, lineNumber: 6 }],
    ];
    const tabId = await fromOurPage();
    await call("browser_devtools", { method: "Debugger.enable", tabId });
    const answers = [];
    for (const [method, params] of tries) answers.push(await call("browser_devtools", { method, params, tabId }).catch((error) => error.message));
    await call("browser_evaluate", { expression: "setTimeout(() => history.back(), 50)", tabId });
    await waitFor("the page before", async () => /permissions/.test(await worker.run(`chrome.tabs.get(${tabId}).then((tab) => tab.url)`)));
    await sleep(500);
    assert.deepEqual(await worker.run("chrome.storage.local.get('planted')"), {});
    for (const answer of answers) assert.match(answer, /every page the tab goes to/);
    await worker.run(`chrome.tabs.remove(${tabId})`);
  });
  await check("plain: a page read, filled, clicked and waited for by its own scripts", async () => {
    await fresh("?frames");
    const tree = await call("browser_snapshot");
    assert.match(tree, /combobox "Size" \[ref=\w+\]: Small/);
    await call("browser_click", { ref: refIn(tree, "A plain box") });
    assert.equal(await said(), "plain box");
    await call("browser_click", { ref: refIn(tree, "In the shadow") });
    assert.equal(await said(), "shadow");
    await refused(() => call("browser_click", { selector: "#late" }), /disabled/);
    await call("browser_fill_form", { fields: [
      { ref: refIn(tree, /"Name"/), value: "Ana" }, { selector: "#size", value: "Large" }, { selector: "#terms", value: true }, { selector: "[value=fast]", value: true },
    ] });
    assert.equal(await value("[document.querySelector('#name').value, size.value, terms.checked].join()"), "Ana,l,true");
    await call("browser_fill", { ref: refIn(tree.slice(tree.indexOf("?far")), /Code/), text: "77" });
    await call("browser_click", { ref: refIn(tree.slice(tree.indexOf("?far")), /Pay/) });
    assert.match(await call("browser_read_page"), /paid 77 false/);
    await refused(() => call("browser_wait", { text: "never there", timeout_seconds: 0.5 }), /waiting for the text "never there"/);
    await refused(() => call("browser_press", { keys: "Enter" }), /no such tool/);
    assert.match(await call("browser_click", { selector: "a[target]" }), /opened tab/i);
    assert.match(await call("browser_click", { ref: refIn(tree, "Send the order") }), /Second/);
    assert.match(await call("browser_history", { go: "back" }), /Orders/);
  });
  await check("log: what was done, and nothing of what was typed or shown", async () => {
    await fresh();
    await call("browser_fill", { selector: "#name", text: "a private word" });
    const { entries } = await ask({ type: "canoa.drive.log" });
    const text = JSON.stringify(entries);
    assert.match(text, /browser_fill/);
    assert.equal(entries[0].where, "a phone");
    assert.doesNotMatch(text, /private word|old name|second\.html/);
    assert.ok(entries[0].at >= entries.at(-1).at);
  });
  await check("page: the switch, its sentence, the log and the toolbar button", async () => {
    await call("browser_list_tabs");
    const page = await waitFor("the page", () => options.run(`(() => {
      const box = document.querySelector("#machines input");
      return box?.checked && { words: document.querySelector("#machines label").textContent, warn: document.querySelector("#machines").previousElementSibling.textContent, stop: document.querySelector("#drive-stop").hidden };
    })()`));
    assert.equal(page.words, "Let agents on ana's laptop drive this browser (this computer)");
    assert.match(page.warn, /every site you are signed in to[^]*such as a phone/);
    assert.equal(page.stop, false);
    await options.run("document.querySelector('#drive-log').open = true");
    await waitFor("the log", () => options.run("[...document.querySelectorAll('#log tbody tr')].some((row) => /a phonelist tabs/.test(row.textContent))"));
    assert.equal(await worker.run("chrome.action.getTitle({})"), "Stop agents in this browser");
    assert.equal(await worker.run("chrome.action.getBadgeText({})"), "■");
    assert.equal(await worker.run("chrome.sidePanel.getPanelBehavior().then((held) => held.openPanelOnActionClick)"), false);
    // Off by the box, as a person does it.
    await options.run("document.querySelector('#machines input').click()", { gesture: true });
    await waitFor("off", async () => (await ask({ type: "canoa.drive.get" })).machines[0].on === false);
    await refused(() => call("browser_list_tabs"), /not allowed/);
    await waitFor("the button to open the panel again", async () => (await worker.run("chrome.action.getTitle({})")) === "Canoa");
    if (!plain) await options.run("document.querySelector('#machines input').click()", { gesture: true });
    else await ask({ type: "canoa.drive.set", peer: MACHINE, on: true });
    await waitFor("on", async () => (await ask({ type: "canoa.drive.get" })).machines[0].on === true);
  });
  await check("stop: ends what runs and turns it off, until the person says so again", async () => {
    await fresh();
    const waiting = call("browser_wait", { text: "never", timeout_seconds: 60 }).then(() => null, (error) => error);
    await sleep(300);
    const view = await ask({ type: "canoa.drive.stop" });
    assert.equal(view.machines[0].on, false);
    assert.match((await waiting).message, /person stopped/);
    await refused(() => call("browser_list_tabs"), /not allowed/);
    if (!plain) assert.equal(await worker.run("chrome.debugger.getTargets().then((all) => all.filter((target) => target.attached && target.type === 'page' && target.url.startsWith('http')).length)"), 0);
    await ask({ type: "canoa.drive.set", peer: MACHINE, on: true });
    assert.match(await fresh(), /Orders/);
  });
  await check("unpair: ends the agents at once, whatever the host does", async () => {
    // A host that is there and never answers.
    await worker.run(`(() => {
      const none = { addListener() {} };
      chrome.runtime.connectNative = () => ({ postMessage() {}, disconnect() {}, onMessage: none, onDisconnect: none });
      return chrome.storage.local.set({ canoa_local_host: { peer: "${MACHINE}", method: "noise" } });
    })()`);
    await fresh();
    const began = Date.now();
    const waiting = call("browser_wait", { text: "never", timeout_seconds: 60 }).then(() => null, (error) => error);
    await sleep(300);
    await options.run('void chrome.runtime.sendMessage({ type: "canoa.host.unpair" })');
    assert.match((await waiting).message, /person stopped/);
    assert.ok(Date.now() - began < 3_000, `${Date.now() - began} ms`);
    await refused(() => call("browser_list_tabs"), /not allowed/);
  });
  await traced();
  if (failed > 0) console.log(worker.logs.slice(-20).join("\n"));
} catch (error) {
  failed += 1;
  console.error(error);
} finally {
  clearTimeout(watchdog);
  await end();
}
process.exit(failed === 0 ? 0 : 1);
