// The shell's frame in a browser: a panel goes out to a window of its own (a pop-up that is another view of the running app) from the
// click on its header's button with what was typed in it, takes typing there, and comes back with that too, once by the window's own button and once by the window being
// closed. With semantics on, as a screen reader has it, the keyboard's focus in the rail is the page's focus. The page is `app/` (build
// it first) opened with `?shell`.
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node shell_frame.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`) instead of Chrome or Edge over the DevTools protocol (`cdp.mjs`).
// Clicks are the browser's own pointer input and the typing is the browser's own text input; closing the window is the driver's.
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";

const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_DRIVER: driver = "cdp" } = process.env;
const { launch } = await import(driver === "bidi" ? "./bidi.mjs" : "./cdp.mjs");
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };
const server = http.createServer((request, response) => {
  const name = decodeURIComponent(new URL(request.url, "http://x").pathname).replace(/^\/+/, "") || "index.html";
  const file = path.join(path.resolve(pageDir), name);
  const body = file.startsWith(path.resolve(pageDir)) && existsSync(file) ? readFileSync(file) : null;
  if (!body) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, { "content-type": TYPES[path.extname(name)] ?? "application/octet-stream", "cache-control": "no-store" });
  response.end(body);
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

const work = mkdtempSync(path.join(tmpdir(), "caney-shell-frame-"));
let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  process.exit(1);
}, 300_000);

const outcomes = [];
async function check(name, run) {
  try {
    await run();
    outcomes.push({ name, status: "pass" });
    console.log(`ok   ${name}`);
  } catch (error) {
    outcomes.push({ name, status: "fail" });
    console.log(`FAIL ${name}: ${error.message}`);
  }
}
function expect(condition, detail) {
  if (!condition) throw new Error(detail);
}
async function waitFor(what, test, ms = 15_000) {
  const until = Date.now() + ms;
  for (;;) {
    const value = await test();
    if (value) return value;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(100);
  }
}

try {
  chrome = await launch({ path: browser, profile: path.join(work, "profile") });
  const opener = await chrome.newPage();
  await opener.front();
  await opener.navigate(`${origin}/index.html?shell`);
  await waitFor("the page", () => opener.run("typeof window.probeShell === 'function' && Boolean(document.querySelector('flutter-view'))").catch(() => false), 60_000).catch((error) => {
    throw new Error(`${error.message}; the page's console: ${opener.logs.slice(-8).join(" // ")}`);
  });
  await sleep(1500);
  const agent = await opener.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}\n`);

  const state = async () => JSON.parse(await opener.run("window.probeShell()"));
  const mainView = String(await opener.run("window.caneyMainView"));
  const centre = (rect) => [rect.x + rect.w / 2, rect.y + rect.h / 2];
  // [closes]: the click closes the page it is in, so the driver's answer to the pointer's release may never come.
  async function clickAt(page, rect, { closes = false } = {}) {
    await page.front();
    await sleep(150);
    const [x, y] = centre(rect);
    await page.pointer("move", x, y);
    await page.pointer("down", x, y);
    try {
      await page.pointer("up", x, y);
    } catch (error) {
      if (!closes) throw error;
    }
  }
  const button = async (tooltip, view) => (await state()).buttons.find((each) => each.tooltip === tooltip && String(each.view) === view && each.rect);
  const otherViews = async () => Object.keys((await state()).fields).filter((view) => view !== mainView);
  const pageIds = async () => (await chrome.listPages()).map((each) => each.id);
  const newPages = async (known) => (await chrome.listPages()).filter((each) => !known.includes(each.id));
  const { words } = await state();
  // Whether [text] is the [typed] words, each once. In which order is the page's own: it has no font, so a click in the field cannot
  // tell one letter from another and the caret goes to the start.
  const holds = (text, typed) => text?.length === typed.join("").length && typed.every((word) => text.includes(word));

  // Sends the panel out by its menu in the page; returns the window's page and its view.
  async function sendOut() {
    const menu = await waitFor("the panel's menu", () => button(words.menu, mainView));
    await clickAt(opener, menu.rect);
    await waitFor("the menu to open", () => button(words.out, mainView));
    await sleep(400); // it grows as it opens
    const out = await button(words.out, mainView);
    const before = await pageIds();
    await clickAt(opener, out.rect);
    const id = await waitFor("the window", async () => (await newPages(before))[0]?.id);
    const page = await chrome.attach(id);
    const view = await waitFor("the panel's field in the window", async () => {
      const now = await state();
      const found = Object.entries(now.fields).find(([view, field]) => view !== mainView && field.rect);
      return found?.[0];
    });
    return { id, page, view };
  }

  await check("the frame draws the panel beside the main view, with its field and its menu", async () => {
    const now = await state();
    expect(now.placement === "side", `placement ${now.placement}`);
    expect(now.fields[mainView]?.rect, `no field in the page's view: ${JSON.stringify(now.fields)}`);
    expect(await button(words.menu, mainView), "no menu on the panel");
  });

  await check("typing in the panel's field beside the main view", async () => {
    await clickAt(opener, (await state()).fields[mainView].rect);
    await waitFor("the field's focus", async () => (await state()).fields[mainView]?.focus);
    await opener.insertText("kept,");
    await waitFor("the text", async () => (await state()).fields[mainView]?.text === "kept,");
  });

  let out;
  await check("an entry of the panel's menu sends it out to a window, for the click: the window draws it, the page gives its room back", async () => {
    out = await sendOut();
    const now = await state();
    expect(now.placement === "window", `placement ${now.placement}`);
    expect(now.pinned === "window", `pinned ${now.pinned}`);
    expect(!now.fields[mainView], "the panel is still in the page");
    expect(now.fields[out.view].text === "kept,", `the window's field holds ${JSON.stringify(now.fields[out.view].text)}`);
  });

  await check("typing in the panel's field in the window", async () => {
    const field = (await state()).fields[out.view];
    await clickAt(out.page, field.rect);
    await waitFor("the field's focus", async () => (await state()).fields[out.view]?.focus);
    await out.page.insertText("out,");
    await waitFor("the text", async () => holds((await state()).fields[out.view]?.text, ["kept,", "out,"]));
  });

  await check("the window's own button brings the panel back as it was, and the window closes", async () => {
    const back = await waitFor("the window's button", () => button(words.back, out.view));
    await clickAt(out.page, back.rect, { closes: true });
    await waitFor("the window to close", async () => !(await pageIds()).includes(out.id));
    const now = await waitFor("the panel in the page", async () => {
      const s = await state();
      return s.fields[mainView]?.rect ? s : null;
    });
    expect(now.placement === "side", `placement ${now.placement}`);
    expect(now.pinned === null, `pinned ${now.pinned}`);
    expect((await otherViews()).length === 0, "a field is left in another view");
    expect(holds(now.fields[mainView].text, ["kept,", "out,"]), `the field holds ${JSON.stringify(now.fields[mainView].text)}`);
  });

  await check("typing in the panel's field back in the page", async () => {
    const field = (await state()).fields[mainView];
    await clickAt(opener, field.rect);
    await waitFor("the field's focus", async () => (await state()).fields[mainView]?.focus);
    await opener.insertText("back");
    await waitFor("the text", async () => holds((await state()).fields[mainView]?.text, ["kept,", "out,", "back"]));
  });

  await check("a window closed by the person brings the panel back too", async () => {
    const again = await sendOut();
    expect((await state()).placement === "window", "not out");
    await chrome.closePage(again.id);
    const now = await waitFor("the panel in the page", async () => {
      const s = await state();
      return s.fields[mainView]?.rect && s.placement === "side" ? s : null;
    });
    expect(now.pinned === null, `pinned ${now.pinned}`);
    expect(now.open === true, "the panel closed");
    expect(holds(now.fields[mainView].text, ["kept,", "out,", "back"]), `the field holds ${JSON.stringify(now.fields[mainView].text)}`);
  });

  await check("with a screen reader's semantics on, Tab and the arrow keys move the page's focus to each rail entry", async () => {
    await opener.navigate(`${origin}/index.html?shell`);
    await waitFor("the page again", () => opener.run("typeof window.probeShell === 'function' && Boolean(document.querySelector('flt-semantics-placeholder'))").catch(() => false), 60_000);
    await sleep(1000);
    await opener.front();
    // A click on the engine's placeholder is how a screen reader turns semantics on in a browser.
    await opener.run("document.querySelector('flt-semantics-placeholder').click()");
    await waitFor("the semantics tree", () => opener.run("document.querySelectorAll('flt-semantics').length > 3"));
    // The element that has the page's focus, as a screen reader reads it.
    const focused = () => opener.run(`(() => {
      const element = document.activeElement;
      return { tag: element?.tagName.toLowerCase() ?? null, role: element?.getAttribute('role') ?? null, label: (element?.getAttribute('aria-label') || element?.textContent || '').trim() };
    })()`);
    const isEntry = async (label) => {
      const now = await focused();
      return now.tag === "flt-semantics" && now.role === "button" && now.label === label ? now : null;
    };
    await opener.press("Tab");
    await waitFor("the selected entry, Home, to have the page's focus", () => isEntry("Home"), 5_000).catch(async (error) => {
      throw new Error(`${error.message}: ${JSON.stringify(await focused())}`);
    });
    await opener.press("ArrowDown");
    await waitFor("the next entry, Runs, to have the page's focus", () => isEntry("Runs"), 5_000).catch(async (error) => {
      throw new Error(`${error.message}: ${JSON.stringify(await focused())}`);
    });
    await opener.press("ArrowUp");
    await waitFor("Home to have the page's focus again", () => isEntry("Home"), 5_000).catch(async (error) => {
      throw new Error(`${error.message}: ${JSON.stringify(await focused())}`);
    });
  });

  await check("a dialog has its title as its name, and the title is a text in it", async () => {
    const add = await button("Add", mainView);
    await clickAt(opener, add.rect);
    const said = await waitFor("the dialog", () => opener.run(`(() => {
      const dialog = document.querySelector('[role=dialog]');
      return dialog && dialog.textContent.includes('Where it is sent') ? { text: dialog.textContent, html: dialog.outerHTML.replace(/ style="[^"]*"/g, '') } : null;
    })()`), 10_000);
    const named = await opener.countNamed("dialog", "Add a notifier");
    expect(named === 1, `${named} dialogs have the title as their name: ${said.html}`);
    expect(said.text.includes("Add a notifier"), `the title is no text: ${said.html}`);
    await opener.press("Escape");
    await waitFor("the dialog gone", () => opener.run("!document.querySelector('[role=dialog]')"), 10_000);
  });

  const count = (status) => outcomes.filter((each) => each.status === status).length;
  console.log(`\n${count("pass")} passed, ${count("fail")} failed`);
  exitCode = count("fail") === 0 ? 0 : 1;
} catch (error) {
  console.log(`FAILED: ${error.stack ?? error}`);
} finally {
  clearTimeout(watchdog);
  await chrome?.kill();
  server.close();
  await sleep(500);
  try {
    rmSync(work, { recursive: true, force: true });
  } catch {
    // The browser may still hold its profile; the folder is in the temporary directory.
  }
  console.log(exitCode === 0 ? "DONE" : "FAILED");
  process.exit(exitCode);
}
