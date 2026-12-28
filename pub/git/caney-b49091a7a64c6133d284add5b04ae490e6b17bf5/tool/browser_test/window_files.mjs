// What files and links do from the page and from a window of its own (a pop-up that is another view of the running app): drop,
// paste, pick, open a link, open a link whose address comes later, and save. The page is `app/` (build it first) opened with `?files`.
//
//   cd app && flutter build web --release
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node window_files.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`) instead of Chrome or Edge over the DevTools protocol (`cdp.mjs`).
//
// What is real and what is made by the test, as the output says again at the end:
//   - Drag: over the DevTools protocol the browser's own drag input (`Input.dispatchDragEvent`) delivers the drop. WebDriver BiDi has no
//     drag input: the test makes `dragenter`, `dragover` and `drop` events with a `DataTransfer` that holds the files, on the element
//     under the point. That is weaker: a browser opens nothing for such events, so "the file does not open" is read from the events'
//     `defaultPrevented` there, as well as from the page staying where it is.
//   - Paste: events made by the test in both (`ClipboardEvent` with a `DataTransfer`), because a real paste needs the system clipboard.
//   - File chooser: the browser opens it and the driver answers it (a chosen file is set on the input as the person would); a cancel is
//     the input's `cancel` event, made by the test over the DevTools protocol and the browser's own over BiDi.
//   - Clicks are the browser's own pointer input, so the person's click is real; a download is read from the folder the browser saved to.
//   - clipboardFiles: what the page reads is written to the browser's own clipboard by the page (`navigator.clipboard.write`, run as a
//     click's own); a headless browser keeps a clipboard of its own, so the person's is not touched. Chrome and Edge are given the
//     clipboard's permissions through the protocol; Firefox has no such permission and asks nothing for content its own origin wrote.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";

const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_DRIVER: driver = "cdp" } = process.env;
const { launch, NotMeasurable } = await import(driver === "bidi" ? "./bidi.mjs" : "./cdp.mjs");
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };
const server = http.createServer((request, response) => {
  const name = decodeURIComponent(new URL(request.url, "http://x").pathname).replace(/^\/+/, "") || "index.html";
  if (name === "landing.html") {
    // The title says whether the page a link opened can reach the page that opened it.
    response.writeHead(200, { "content-type": "text/html" }).end('<!doctype html><title>pending</title><p>landed<script src="landing.js"></script>');
    return;
  }
  if (name === "landing.js") {
    response.writeHead(200, { "content-type": "text/javascript" }).end("document.title = 'opener:' + (window.opener === null);");
    return;
  }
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

const work = mkdtempSync(path.join(tmpdir(), "caney-window-files-"));
const inputs = path.join(work, "inputs");
const downloads = path.join(work, "downloads");
mkdirSync(inputs, { recursive: true });
mkdirSync(downloads, { recursive: true });
let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  process.exit(1);
}, 900_000);

const outcomes = [];
const only = process.env.CANEY_ONLY;
async function check(name, run) {
  if (only && !name.includes(only)) return;
  try {
    await run();
    outcomes.push({ name, status: "pass" });
    console.log(`ok   ${name}`);
  } catch (error) {
    if (error instanceof NotMeasurable) {
      outcomes.push({ name, status: "not measurable" });
      console.log(`n/m  ${name}: ${error.message}`);
    } else {
      outcomes.push({ name, status: "fail" });
      console.log(`FAIL ${name}: ${error.message}`);
    }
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

function specFile(name, text, type) {
  const file = path.join(inputs, name);
  writeFileSync(file, text);
  return { name, text, type, path: file };
}
const NOTE = specFile("note.txt", "a note", "text/plain");
const OTHER = specFile("other.txt", "another note, longer", "text/plain");
const PICTURE = specFile("picture.png", "not really a picture", "image/png");

try {
  const profile = path.join(work, "profile");
  chrome = await launch({
    path: browser,
    profile,
    prefs: { "browser.download.folderList": 2, "browser.download.dir": downloads, "browser.download.useDownloadDir": true, "browser.download.always_ask_before_handling_new_types": false },
  });
  await chrome.watchDownloads(downloads);
  await chrome.allowClipboard(origin);

  const opener = await chrome.newPage();
  await opener.front();
  await opener.navigate(`${origin}/index.html?files`);
  await waitFor("the page", () => opener.run("typeof window.probeState === 'function' && Boolean(window.caneyApp) && Boolean(document.querySelector('flutter-view'))").catch(() => false), 60_000).catch((error) => {
    throw new Error(`${error.message}; the page's console: ${opener.logs.slice(-8).join(" // ")}`);
  });
  await sleep(1500);
  const agent = await opener.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}`);
  console.log(`drag: ${opener.realDrag ? "the browser's own drag input" : "events made by the test (weaker: a browser opens nothing for them)"}; paste: events made by the test\n`);

  const state = async () => JSON.parse(await opener.run("window.probeState()"));
  const files = async () => (await state()).files;
  const reset = () => opener.run("window.probeFilesReset()");
  const heard = async () => (await files()).heard;
  const heardText = async () => JSON.stringify(await heard());
  const rectOf = async (view, name) => {
    const rect = (await files()).views[view]?.rects[name];
    expect(rect, `no ${name} in view ${view}`);
    return rect;
  };
  const centre = (rect) => [rect.x + rect.w / 2, rect.y + rect.h / 2];
  async function click(page, view, name) {
    await page.front();
    await sleep(150);
    const [x, y] = centre(await rectOf(view, name));
    await page.pointer("move", x, y);
    await page.pointer("down", x, y);
    await page.pointer("up", x, y);
  }
  const pageIds = async () => (await chrome.listPages()).map((each) => each.id);
  const newPages = async (known) => (await chrome.listPages()).filter((each) => !known.includes(each.id));
  const clickAndWait = async (w, button, name, ms) => {
    const before = (await files()).calls.filter((call) => call.name === name).length;
    await click(w.page, w.view, button);
    return waitCall(name, before + 1, ms);
  };
  const waitCall = (name, count, ms = 15_000) => waitFor(`the answer of ${name}`, async () => {
    const found = (await files()).calls.filter((call) => call.name === name);
    return found.length >= count ? found.at(-1) : null;
  }, ms);

  // The window: opened by the page's own button, which is a click.
  const first = await state();
  const openerView = Object.keys(first.files.views)[0];
  const beforePopup = await pageIds();
  await click(opener, openerView, "open");
  const popupId = await waitFor("the window", async () => (await newPages(beforePopup))[0]?.id);
  const popup = await chrome.attach(popupId);
  const popupView = await waitFor("the window's view", async () => {
    const now = await state();
    const id = now.popupViews.at(-1);
    return id !== undefined && now.files.views[id]?.rects.drop ? String(id) : null;
  });
  let chooserNote = null;
  try {
    await opener.watchFileChoosers();
    await popup.watchFileChoosers();
  } catch (error) {
    if (!(error instanceof NotMeasurable)) throw error;
    chooserNote = error.message;
  }
  const observe = `(() => { window.__inputs = []; new MutationObserver((records) => { for (const record of records) for (const node of record.addedNodes) if (node.tagName === 'INPUT') window.__inputs.push({ type: node.type, accept: node.accept, multiple: node.multiple }); }).observe(document.body, { childList: true }); })()`;
  await opener.run(observe);
  await popup.run(observe);
  const setLate = (ms) => opener.run(`window.probeSet(JSON.stringify({ lateMs: ${ms} }))`);
  await setLate(2000);

  const wheres = [
    { name: "page", page: opener, view: openerView },
    { name: "window", page: popup, view: popupView },
  ];
  const eventsOf = async (w, type) => (await files()).events.filter((event) => event.view === Number(w.view) && event.type === type);

  // One drag of [specs] to [point] of the window [w]: the pointer enters, moves over and lets go (or the drag is cancelled).
  // Returns what the areas showed while it was over.
  async function dragTo(w, point, specs, { drop = true } = {}) {
    await w.page.front();
    await sleep(150);
    const [x, y] = point;
    await w.page.drag("enter", x, y, specs);
    await w.page.drag("over", x, y, specs);
    await sleep(200);
    const over = (await files()).views[w.view].over;
    await w.page.drag(drop ? "drop" : "cancel", x, y, specs);
    await sleep(300);
    return over;
  }
  const gotOne = (what) => waitFor(what, async () => ((await heard()).length > 0 ? heard() : null));

  for (const w of wheres) {
    const label = (text) => `${w.name}: ${text}`;

    await check(label("a file dropped on an area is given to it with its name, size and bytes, and the area shows the drag over it"), async () => {
      await reset();
      const over = await dragTo(w, centre(await rectOf(w.view, "drop")), [NOTE]);
      const got = await gotOne("the drop");
      expect(got.length === 1, `${got.length} drops`);
      expect(got[0].area === "drop" && got[0].view === Number(w.view), JSON.stringify(got[0]));
      const file = got[0].files[0];
      expect(got[0].files.length === 1 && file.name === "note.txt" && file.size === 6 && file.text === "a note", JSON.stringify(got[0].files));
      expect(over.drop === true, "the area did not show the drag over it");
      expect((await files()).views[w.view].over.drop === false, "the area still shows a drag after the drop");
      const last = (await eventsOf(w, "dragover")).at(-1);
      expect(last?.effect === "copy" && last.cancelled, JSON.stringify(last));
    });

    await check(label("a file dropped on nothing is not given, not opened (cancelled, effect none) and the page stays"), async () => {
      await reset();
      const url = await w.page.run("location.href");
      const known = await pageIds();
      await dragTo(w, [3, 3], [NOTE]);
      await sleep(500);
      const overs = await eventsOf(w, "dragover");
      expect(overs.length > 0, "no dragover reached the page (the drag did not arrive)");
      expect(overs.every((event) => event.effect === "none" && event.cancelled), JSON.stringify(overs.at(-1)));
      const drops = await eventsOf(w, "drop");
      expect(drops.every((event) => event.cancelled), `a drop was not cancelled: ${JSON.stringify(drops)}`);
      expect((await heard()).length === 0, "an area was given the file");
      expect((await w.page.run("location.href")) === url, "the page navigated");
      expect((await newPages(known)).length === 0, "a window opened for the file");
    });

    await check(label("a drop on a tab kept under Offstage goes to the tab shown, and to the hidden one never"), async () => {
      await reset();
      await dragTo(w, centre(await rectOf(w.view, "tabA")), [NOTE]);
      const got = await gotOne("the drop");
      expect(got.length === 1 && got[0].area === "tabA", JSON.stringify(got.map((each) => each.area)));
    });

    await check(label("a drop on an area under a dialog is given to no one, and to it again once the dialog is gone"), async () => {
      await reset();
      await click(w.page, w.view, "dialog");
      await sleep(600);
      await dragTo(w, centre(await rectOf(w.view, "drop")), [NOTE]);
      await sleep(300);
      expect((await heard()).length === 0, `the area under the dialog was given ${await heardText()}`);
      const overs = await eventsOf(w, "dragover");
      expect(overs.at(-1)?.effect === "none", `the effect over the dialog was ${overs.at(-1)?.effect}`);
      await w.page.pointer("move", 400, 400);
      await w.page.pointer("down", 400, 400);
      await w.page.pointer("up", 400, 400);
      await sleep(600);
      await dragTo(w, centre(await rectOf(w.view, "drop")), [NOTE]);
      const got = await gotOne("the drop after the dialog");
      expect(got.length === 1 && got[0].area === "drop", JSON.stringify(got));
    });

    await check(label("a drop where an area scrolled out of sight would be is given to it never"), async () => {
      await reset();
      const far = await rectOf(w.view, "far");
      const scroller = await rectOf(w.view, "scroller");
      expect(far.y >= scroller.y + scroller.h, `the area is in sight: ${JSON.stringify([far, scroller])}`);
      await dragTo(w, centre(far), [NOTE]);
      await sleep(300);
      expect((await heard()).length === 0, await heardText());
    });

    await check(label("two drops in a row are each given once"), async () => {
      await reset();
      const at = centre(await rectOf(w.view, "drop"));
      await dragTo(w, at, [NOTE]);
      await dragTo(w, at, [OTHER]);
      await waitFor("two drops", async () => (await heard()).length >= 2);
      await sleep(300);
      const got = await heard();
      expect(got.length === 2, `${got.length} drops`);
      expect(got[0].files[0].name === "note.txt" && got[1].files[0].name === "other.txt", await heardText());
    });

    await check(label("two files in one drop are given together"), async () => {
      await reset();
      await dragTo(w, centre(await rectOf(w.view, "drop")), [NOTE, OTHER]);
      const got = await gotOne("the drop");
      expect(got.length === 1 && got[0].files.map((file) => file.name).join() === "note.txt,other.txt", JSON.stringify(got));
      expect(got[0].files[1].size === 20 && got[0].files[1].text === "another note, longer", JSON.stringify(got[0].files[1]));
    });
  }

  // A widget that is drawn in the page, then in the window, and back.
  await check("a widget moved between the page and the window hears drops where it is, once, and never where it was", async () => {
    await reset();
    const [page, window] = wheres;
    await click(page.page, page.view, "move");
    await waitFor("the area in the page", async () => (await files()).views[page.view].rects.mover);
    const inPage = centre(await rectOf(page.view, "mover"));
    await dragTo(page, inPage, [NOTE]);
    let got = await gotOne("the drop in the page");
    expect(got.length === 1 && got[0].area === "mover" && got[0].view === Number(page.view), JSON.stringify(got));
    await click(window.page, window.view, "move");
    await waitFor("the area in the window", async () => (await files()).views[window.view].rects.mover);
    await sleep(300);
    expect(!(await files()).views[page.view].rects.mover, "the area is still in the page");
    await reset();
    await dragTo(page, inPage, [NOTE]);
    await sleep(300);
    expect((await heard()).length === 0, `heard in the page after it moved: ${await heardText()}`);
    await dragTo(window, centre(await rectOf(window.view, "mover")), [OTHER]);
    await gotOne("the drop in the window");
    await sleep(300);
    got = await heard();
    expect(got.length === 1 && got[0].area === "mover" && got[0].view === Number(window.view), JSON.stringify(got));
    await click(page.page, page.view, "move");
    await waitFor("the area back in the page", async () => (await files()).views[page.view].rects.mover);
    await sleep(300);
    await reset();
    await dragTo(window, inPage, [NOTE]);
    await dragTo(page, centre(await rectOf(page.view, "mover")), [NOTE]);
    await sleep(300);
    got = await heard();
    expect(got.length === 1 && got[0].area === "mover" && got[0].view === Number(page.view), JSON.stringify(got));
  });

  await check("a widget moved to the window while a drag is over it does not go on showing the drag", async () => {
    const [page, window] = wheres;
    const at = centre(await rectOf(page.view, "mover"));
    await page.page.front();
    await page.page.drag("enter", at[0], at[1], [NOTE]);
    await page.page.drag("over", at[0], at[1], [NOTE]);
    await waitFor("the area to show the drag", async () => (await files()).views[page.view].over.mover === true);
    await opener.run(`window.probeSet(${JSON.stringify(JSON.stringify({ mover: Number(window.view) }))})`);
    await waitFor("the area in the window", async () => (await files()).views[window.view].rects.mover);
    await sleep(300);
    expect((await files()).views[window.view].over.mover === false, "the area still shows a drag in the window");
    await page.page.drag("cancel", at[0], at[1], [NOTE]);
    await opener.run(`window.probeSet(${JSON.stringify(JSON.stringify({ mover: Number(page.view) }))})`);
    await waitFor("the area back in the page", async () => (await files()).views[page.view].rects.mover);
    await reset();
  });

  async function clipboard(w, { files: list = [], text = null } = {}) {
    const given = list.map(({ name, text: body, type }) => ({ name, text: body, type }));
    return JSON.parse(await w.page.run(`JSON.stringify(((files, text) => {
      const transfer = new DataTransfer();
      for (const file of files) transfer.items.add(new File([file.text], file.name, { type: file.type }));
      if (text !== null) transfer.setData('text/plain', text);
      const target = document.body;
      const event = new ClipboardEvent('paste', { clipboardData: transfer, bubbles: true, cancelable: true });
      // Firefox makes its own, empty, clipboardData for the event: the test's is put on the event instead.
      if (event.clipboardData?.files.length !== transfer.files.length) Object.defineProperty(event, 'clipboardData', { value: transfer });
      return { cancelled: !target.dispatchEvent(event), carried: transfer.files.length };
    })(${JSON.stringify(given)}, ${JSON.stringify(text)}))`));
  }
  async function focusField(w, name, flag) {
    await click(w.page, w.view, name);
    await waitFor(`${name} to have the focus`, async () => (await files()).views[w.view][flag]);
  }
  const setAlso = (value) => opener.run(`window.probeSet(JSON.stringify({ alsoWithText: ${value} }))`);

  for (const w of wheres) {
    const label = (text) => `${w.name}: ${text}`;
    await check(label("a picture pasted alone is given and kept from the field"), async () => {
      await reset();
      await setAlso(false);
      await focusField(w, "pasteField", "pasteFocus");
      const sent = await clipboard(w, { files: [PICTURE] });
      const got = await gotOne("the paste");
      expect(got.length === 1 && got[0].area === "paste" && got[0].view === Number(w.view) && got[0].files[0].name === "picture.png" && got[0].files[0].text === PICTURE.text, JSON.stringify(got));
      expect(sent.cancelled, "the paste was not kept from the field");
    });
    await check(label("text pasted alone is the field's: nothing is given and the paste is not cancelled"), async () => {
      await reset();
      await setAlso(true);
      await focusField(w, "pasteField", "pasteFocus");
      const sent = await clipboard(w, { text: "just words" });
      await sleep(300);
      expect((await heard()).length === 0 && !sent.cancelled, `${await heardText()} ${JSON.stringify(sent)}`);
    });
    await check(label("text and a picture pasted together put the text in and give the picture to no one"), async () => {
      await reset();
      await setAlso(false);
      await focusField(w, "pasteField", "pasteFocus");
      const sent = await clipboard(w, { files: [PICTURE], text: "cells" });
      await sleep(300);
      expect((await heard()).length === 0 && !sent.cancelled, `${await heardText()} ${JSON.stringify(sent)}`);
    });
    await check(label("with alsoWithText the picture is given as well and the text still goes in"), async () => {
      await reset();
      await setAlso(true);
      await focusField(w, "pasteField", "pasteFocus");
      const sent = await clipboard(w, { files: [PICTURE], text: "cells" });
      const got = await gotOne("the paste");
      expect(got.length === 1 && got[0].files[0].name === "picture.png" && !sent.cancelled, `${JSON.stringify(got)} ${JSON.stringify(sent)}`);
      await setAlso(false);
    });
    await check(label("a picture pasted with the focus in no area is given to none"), async () => {
      await reset();
      await focusField(w, "plainField", "plainFocus");
      const sent = await clipboard(w, { files: [PICTURE] });
      await sleep(300);
      expect((await heard()).length === 0 && !sent.cancelled, `${await heardText()} ${JSON.stringify(sent)}`);
    });
  }

  await check("with an area in the page and one in the window, a paste goes to the window it is made in, and only if its area has the focus", async () => {
    await reset();
    const [page, window] = wheres;
    await focusField(window, "pasteField", "pasteFocus");
    await clipboard(page, { files: [PICTURE] });
    await sleep(300);
    expect((await heard()).length === 0, `the page's area heard a paste while the focus was in the window: ${await heardText()}; views ${openerView} ${popupView}; logs ${opener.logs.slice(-8).join(" // ")} || ${popup.logs.slice(-8).join(" // ")}`);
    await clipboard(window, { files: [PICTURE] });
    let got = await gotOne("the paste in the window");
    expect(got.length === 1 && got[0].view === Number(window.view), JSON.stringify(got));
    await reset();
    await focusField(page, "pasteField", "pasteFocus");
    await clipboard(window, { files: [PICTURE] });
    await sleep(300);
    expect((await heard()).length === 0, `the window's area heard a paste while the focus was in the page: ${await heardText()}`);
    await clipboard(page, { files: [PICTURE] });
    got = await gotOne("the paste in the page");
    expect(got.length === 1 && got[0].view === Number(page.view), JSON.stringify(got));
  });

  await check("a widget moved to the window hears pastes there once, and not in the page", async () => {
    await reset();
    const [page, window] = wheres;
    await click(window.page, window.view, "move");
    await waitFor("the widget in the window", async () => (await files()).views[window.view].rects.moverField);
    await click(window.page, window.view, "moverField");
    await sleep(400);
    await clipboard(window, { files: [PICTURE] });
    await sleep(300);
    await clipboard(page, { files: [PICTURE] });
    await sleep(300);
    const got = (await heard()).filter((each) => each.area === "mover_paste");
    expect(got.length === 1 && got[0].view === Number(window.view), await heardText());
  });

  // pickFiles
  const inputsSeen = (w) => w.page.run("window.__inputs");
  const chooserSupport = () => {
    if (chooserNote) throw new NotMeasurable(chooserNote);
  };
  // Firefox fires `cancel` on the input as soon as WebDriver takes its dialog, and the files the driver sets come after it, so a chosen
  // file and a cancel cannot be told apart there: the answer the page gets is the cancel.
  const chosenSupport = () => {
    chooserSupport();
    if (chrome.cancelsFirst) throw new NotMeasurable("Firefox cancels the input as WebDriver takes its dialog, before the driver sets the files");
  };
  for (const w of wheres) {
    const label = (text) => `${w.name}: ${text}`;
    await check(label("pickFiles: one file is chosen"), async () => {
      chosenSupport();
      chrome.chooserAnswer = { files: [NOTE.path] };
      const call = await clickAndWait(w, "pick_one", "pick_one");
      expect(call.result === "picked note.txt:6:text/plain", JSON.stringify(call));
      const seen = (await inputsSeen(w)).at(-1);
      expect(seen.type === "file" && seen.multiple === false, JSON.stringify(seen));
    });
    await check(label("pickFiles: several files are chosen"), async () => {
      chosenSupport();
      chrome.chooserAnswer = { files: [NOTE.path, OTHER.path] };
      const call = await clickAndWait(w, "pick_many", "pick_many");
      expect(call.result === "picked note.txt:6:text/plain,other.txt:20:text/plain", JSON.stringify(call));
      expect((await inputsSeen(w)).at(-1).multiple === true, "the chooser was not for several files");
    });
    await check(label("pickFiles: accept reaches the chooser"), async () => {
      chooserSupport();
      chrome.chooserAnswer = { files: [PICTURE.path] };
      await clickAndWait(w, "pick_image", "pick_image");
      expect((await inputsSeen(w)).at(-1).accept === "image/*", JSON.stringify(await inputsSeen(w)));
    });
    await check(label("pickFiles: a chooser closed with no file is cancelled"), async () => {
      chooserSupport();
      chrome.chooserAnswer = "cancel";
      const call = await clickAndWait(w, "pick_one", "pick_one");
      expect(call.result === "cancelled", JSON.stringify(call));
    });
    await check(label("pickFiles: called a little later, while the click counts, it still opens the chooser"), async () => {
      chooserSupport();
      chrome.chooserAnswer = { files: [NOTE.path] };
      const before = chrome.choosers;
      const call = await clickAndWait(w, "pick_late", "pick_late");
      expect(call.ms >= 1900 && chrome.choosers === before + 1, JSON.stringify([call, chrome.choosers - before]));
      if (!chrome.cancelsFirst) expect(call.result === "picked note.txt:6:text/plain", JSON.stringify(call));
    });
    await check(label("pickFiles: called after the click stopped counting is refused with no chooser"), async () => {
      await setLate(7000);
      const before = chrome.choosers;
      const call = await clickAndWait(w, "pick_late", "pick_late", 30_000);
      await setLate(2000);
      expect(call.result === "refused" && call.ms >= 6500, JSON.stringify(call));
      if (!chooserNote) expect(chrome.choosers === before, "a chooser opened");
    });
  }

  // Links: a click opens a tab in the browser; the page it opens says whether it can reach the page that opened it.
  const landings = async (known) => (await newPages(known)).filter((each) => each.url.includes("landing.html"));
  async function titleOf(id) {
    const page = await chrome.attach(id);
    return waitFor("the landing page's title", async () => {
      const title = await page.run("document.title").catch(() => "");
      return title.startsWith("opener:") ? title : null;
    });
  }
  const closeAll = async (known) => {
    for (const each of await newPages(known)) await chrome.closePage(each.id);
    await sleep(300);
  };
  for (const w of wheres) {
    const label = (text) => `${w.name}: ${text}`;
    await check(label("openLink opens the address in a tab that cannot reach the page that opened it"), async () => {
      const known = await pageIds();
      const call = await clickAndWait(w, "link", "link");
      expect(call.result === "true", JSON.stringify(call));
      const opened = await waitFor("the tab", async () => (await landings(known))[0]);
      expect((await titleOf(opened.id)) === "opener:true", "the opened page can reach its opener");
      await closeAll(known);
    });
    await check(label("openLink: an address that is not http, https or mailto is an ArgumentError and opens nothing"), async () => {
      const known = await pageIds();
      const call = await clickAndWait(w, "link_bad", "link_bad");
      expect(call.error === "ArgumentError", JSON.stringify(call));
      await sleep(500);
      expect((await newPages(known)).length === 0, "a tab opened");
    });
    await check(label("openLink: a mailto address is asked for"), async () => {
      // A headless browser too hands a mail address to the mail program of whoever sits there, so the page stops the link and keeps its
      // address. That it does is shown with a link inside the page before the button is pressed.
      const stops = await w.page.run(`(() => {
        window.caneyMail = [];
        window.addEventListener("click", (event) => {
          const href = event.target.closest?.("a")?.href ?? "";
          if (!href.startsWith("mailto:") && !href.endsWith("#caney-stopped")) return;
          event.preventDefault();
          window.caneyMail.push(href);
        }, true);
        const link = document.body.appendChild(document.createElement("a"));
        link.href = location.href.split("#")[0] + "#caney-stopped";
        link.click();
        link.remove();
        return window.caneyMail.splice(0).length === 1 && location.hash !== "#caney-stopped";
      })()`);
      expect(stops === true, "the page does not stop a link: the button is not pressed");
      const known = await pageIds();
      const call = await clickAndWait(w, "link_mail", "link_mail");
      expect(call.result === "true", JSON.stringify(call));
      const asked = await w.page.run("JSON.stringify(window.caneyMail)");
      expect(asked === '["mailto:someone@example.test"]', asked);
      expect((await newPages(known)).length === 0, "a tab opened");
    });
    await check(label("openLink called a little later, while the click counts, opens the tab"), async () => {
      const known = await pageIds();
      const call = await clickAndWait(w, "link_late", "link_late");
      expect(call.result === "true" && call.ms >= 1900, JSON.stringify(call));
      await waitFor("the tab", async () => (await landings(known))[0]);
      await closeAll(known);
    });
    await check(label("openLink called after the click stopped counting is refused and opens nothing"), async () => {
      await setLate(7000);
      const known = await pageIds();
      const call = await clickAndWait(w, "link_late", "link_late", 30_000);
      await setLate(2000);
      expect(call.result === "false", JSON.stringify(call));
      expect((await newPages(known)).length === 0, "a tab opened");
    });
  }

  const blank = (known) => waitFor("the empty tab", async () => (await newPages(known))[0], 8000);
  let whens = 0;
  let whenBad = 0;
  for (const w of wheres) {
    const label = (text) => `${w.name}: ${text}`;
    await check(label("openLinkWhen opens an empty tab in the click and sends it to the address when it comes; the page cannot reach its opener"), async () => {
      const known = await pageIds();
      await click(w.page, w.view, "when");
      const tab = await blank(known);
      expect(!tab.url.includes("landing.html"), `the tab already had ${tab.url}`);
      await sleep(500);
      await opener.run(`window.probeWhen(${JSON.stringify(`${origin}/landing.html?from=when`)})`);
      const call = await waitCall("when", ++whens);
      expect(call.result === "true", JSON.stringify(call));
      const landed = await waitFor("the landing", async () => (await landings(known))[0]);
      expect((await titleOf(landed.id)) === "opener:true", "the opened page can reach its opener");
      await closeAll(known);
    });
    await check(label("openLinkWhen: a future that fails closes the tab and the error reaches the caller"), async () => {
      const known = await pageIds();
      await click(w.page, w.view, "when");
      await blank(known);
      await opener.run("window.probeWhenFail()");
      const call = await waitCall("when", ++whens);
      expect(call.error === "StateError", JSON.stringify(call));
      await waitFor("the tab to close", async () => (await newPages(known)).length === 0);
    });
    await check(label("openLinkWhen: an address that is not allowed closes the tab and is an ArgumentError"), async () => {
      const known = await pageIds();
      await click(w.page, w.view, "when_bad");
      await blank(known);
      await opener.run("window.probeWhen('javascript:alert(1)')");
      const call = await waitCall("when_bad", ++whenBad);
      expect(call.error === "ArgumentError", JSON.stringify(call));
      await waitFor("the tab to close", async () => (await newPages(known)).length === 0);
    });
    await check(label("openLinkWhen: a tab the person closed before the address came is sent nothing"), async () => {
      const known = await pageIds();
      await click(w.page, w.view, "when");
      const tab = await blank(known);
      await chrome.closePage(tab.id);
      await sleep(500);
      await opener.run(`window.probeWhen(${JSON.stringify(`${origin}/landing.html?from=closed`)})`);
      const call = await waitCall("when", ++whens);
      expect(call.result === "false", JSON.stringify(call));
      await sleep(500);
      expect((await landings(known)).length === 0, "the address opened somewhere");
    });
  }

  // The clipboard written by the page itself, as a click's own: a 3 by 3 PNG drawn on a canvas, text, or both in one item.
  const copy = async (w, { png = false, text = false }) => {
    await w.page.front();
    await sleep(150);
    return w.page.run(`(async () => {
    const parts = {};
    if (${png}) {
      const canvas = document.createElement('canvas');
      canvas.width = 3;
      canvas.height = 3;
      const draw = canvas.getContext('2d');
      draw.fillStyle = '#00ff00';
      draw.fillRect(0, 0, 3, 3);
      parts['image/png'] = await new Promise((done) => canvas.toBlob(done, 'image/png'));
    }
    if (${text}) parts['text/plain'] = new Blob(['some words'], { type: 'text/plain' });
    await navigator.clipboard.write([new ClipboardItem(parts)]);
    return true;
  })()`, { gesture: true });
  };
  for (const w of wheres) {
    const label = (text) => `${w.name}: clipboardFiles ${text}`;
    await check(label("from a click gives a picture on the clipboard as image.png"), async () => {
      await copy(w, { png: true });
      const call = await clickAndWait(w, "clip", "clip");
      console.log(`     ${w.name}: a PNG copied: ${call.result ?? call.error}`);
      expect(/^files image\.png:\d+:image\/png$/.test(call.result ?? ""), JSON.stringify(call));
    });
    await check(label("from a click gives nothing for text alone"), async () => {
      await copy(w, { text: true });
      const call = await clickAndWait(w, "clip", "clip");
      expect(call.result === "none", JSON.stringify(call));
    });
    await check(label("of text beside a picture gives nothing, and the picture with alsoWithText"), async () => {
      await copy(w, { png: true, text: true });
      const call = await clickAndWait(w, "clip", "clip");
      expect(call.result === "none", JSON.stringify(call));
      const also = await clickAndWait(w, "clip_text", "clip_text");
      console.log(`     ${w.name}: text and a PNG copied, alsoWithText: ${also.result ?? also.error}`);
      expect(/^files image\.png:\d+:image\/png$/.test(also.result ?? ""), JSON.stringify(also));
    });
    await check(label("refused by the browser's setting gives nothing and throws nothing"), async () => {
      await copy(w, { png: true });
      await chrome.setClipboardRead(origin, "denied");
      try {
        const call = await clickAndWait(w, "clip", "clip");
          expect(call.result === "none", JSON.stringify(call));
      } finally {
        await chrome.allowClipboard(origin);
      }
    });
  }
  for (const w of wheres) {
    const label = (text) => `${w.name}: ${text}`;
    await check(label("copyText puts the text on the clipboard and clipboardText gives it back"), async () => {
      const copied = await clickAndWait(w, "copy", "copy");
      expect(copied.result === "true", JSON.stringify(copied));
      const read = await clickAndWait(w, "text", "text");
      expect(read.result === `text words of ${w.view}`, JSON.stringify(read));
    });
    await check(label("clipboardText that the browser never answers ends, and what comes later is dropped"), async () => {
      await w.page.run(`(() => {
        window.ownRead = navigator.clipboard.readText;
        navigator.clipboard.readText = () => new Promise((done) => { window.lateRead = done; });
        return true;
      })()`);
      try {
        const read = await clickAndWait(w, "text", "text");
        expect(read.result === "unanswered" && read.ms >= 900 && read.ms < 3000, JSON.stringify(read));
        await w.page.run("window.lateRead('late'); true");
        await sleep(300);
        expect((await files()).calls.filter((call) => call.name === "text").at(-1).result === "unanswered", "the late answer was taken");
      } finally {
        await w.page.run("delete navigator.clipboard.readText; true");
      }
    });
    await check(label("copyText where the clipboard is refused to a script goes by the copy command"), async () => {
      await w.page.run("navigator.clipboard.writeText = () => Promise.reject(new DOMException('no', 'NotAllowedError')); document.addEventListener('copy', () => { window.commanded = true; }, { once: true }); true");
      try {
        const copied = await clickAndWait(w, "copy", "copy");
        expect(copied.result === "true", JSON.stringify(copied));
        expect(await w.page.run("window.commanded === true"), "no copy command ran");
      } finally {
        await w.page.run("delete navigator.clipboard.writeText; true");
      }
    });
  }
  await check("clipboardFiles with no click behind it answers without throwing (what it gives is the browser's rule)", async () => {
    await sleep(6000);
    for (const w of wheres) {
      await copy(w, { png: true });
      await sleep(6000);
      const before = (await files()).calls.filter((call) => call.name === "nc_clip").length;
      await opener.run(`window.probeNoClick("clip", ${Number(w.view)})`);
      const answer = await waitCall("nc_clip", before + 1, 10_000);
      console.log(`     ${w.name}: no click: ${answer.result ?? answer.error} in ${answer.ms} ms`);
      expect(answer.result !== undefined, JSON.stringify(answer));
    }
  });

  await check("with no click behind them, pickFiles, openLink and openLinkWhen are refused at once and open nothing", async () => {
    await sleep(6000);
    let round = 0;
    for (const w of wheres) {
      round++;
      const known = await pageIds();
      const before = chrome.choosers;
      for (const [name, call] of [["pick", "nc_pick"], ["link", "nc_link"], ["when", "nc_when"]]) {
        await opener.run(`window.probeNoClick(${JSON.stringify(name)}, ${Number(w.view)})`);
        const answer = await waitCall(call, round, 4000);
        expect((answer.result === "refused" || answer.result === "false") && answer.ms < 500, `${w.name}/${name}: ${JSON.stringify(answer)}`);
      }
      expect(chrome.choosers === before, "a chooser opened");
      await sleep(400);
      expect((await newPages(known)).length === 0, `${w.name}: a tab opened`);
    }
  });

  for (const w of wheres) {
    await check(`${w.name}: saveFile downloads the bytes under the name`, async () => {
      for (const name of readdirSync(downloads)) rmSync(path.join(downloads, name), { force: true });
      const call = await clickAndWait(w, "save", "save");
      expect(call.result === "saved null", JSON.stringify(call));
      const names = await waitFor("the download", async () => {
        const found = readdirSync(downloads).filter((name) => !name.endsWith(".crdownload") && !name.endsWith(".part"));
        return found.length > 0 ? found : null;
      });
      expect(names.length === 1 && names[0] === "caney saved.txt", JSON.stringify(names));
      await sleep(300);
      const text = readFileSync(path.join(downloads, names[0]), "utf8");
      expect(text === `saved from view ${w.view}\nline 2`, JSON.stringify(text));
    });
  }

  await check("window: when the person closes the window, openLinkWhen closes its empty tab and a pickFiles still waiting is cancelled", async () => {
    const window = wheres[1];
    await reset();
    chrome.chooserAnswer = null;
    await click(window.page, window.view, "pick_one");
    await sleep(500);
    const known = await pageIds();
    await click(window.page, window.view, "when");
    const tab = await blank(known);
    await chrome.closePage(popupId);
    await waitFor("the empty tab to close", async () => !(await pageIds()).includes(tab.id));
    const answer = await waitFor("the answer of pickFiles", async () => (await files()).calls.find((each) => each.name === "pick_one"));
    expect(answer.result === "cancelled", JSON.stringify(answer));
  });

  if (chrome.chooserErrors?.length) console.log(`the driver could not answer a chooser: ${chrome.chooserErrors.join(" | ")}`);
  // A page and a window with no area in them (the test app without `?files`): the guard of `WindowsHost` answers every drag of files.
  {
    const bare = await chrome.newPage();
    await bare.front();
    await bare.navigate(`${origin}/index.html`);
    await waitFor("the page with no area", () => bare.run("typeof window.probeState === 'function' && Boolean(window.caneyApp) && Boolean(document.querySelector('flutter-view'))").catch(() => false), 60_000);
    await sleep(1500);
    const bareState = async () => JSON.parse(await bare.run("window.probeState()"));
    const bareView = Object.keys((await bareState()).views)[0];
    const knownBare = await pageIds();
    const openRect = (await bareState()).views[bareView].rects.open;
    await bare.pointer("move", openRect.x + openRect.w / 2, openRect.y + openRect.h / 2);
    await bare.pointer("down", openRect.x + openRect.w / 2, openRect.y + openRect.h / 2);
    await bare.pointer("up", openRect.x + openRect.w / 2, openRect.y + openRect.h / 2);
    const barePopupPage = await waitFor("the window with no area", async () => (await newPages(knownBare))[0]?.id);
    const barePopup = await chrome.attach(barePopupPage);
    await waitFor("its view", async () => (await bareState()).popupViews.length > 0);
    await sleep(1000);
    const record = `(() => { window.__ev = []; for (const type of ['dragenter', 'dragover', 'drop']) window.addEventListener(type, (event) => window.__ev.push({ type, cancelled: event.defaultPrevented, effect: event.dataTransfer?.dropEffect })); })()`;
    await bare.run(record);
    await barePopup.run(record);
    for (const [name, page, point] of [["page", bare, [300, 300]], ["window", barePopup, [200, 200]]]) {
      await check(`${name} with no area: a file dropped anywhere is answered, not opened (cancelled, effect none) and the page stays`, async () => {
        await page.front();
        await sleep(200);
        const url = await page.run("location.href");
        const known = await pageIds();
        await page.run("window.__ev.length = 0");
        await page.drag("enter", point[0], point[1], [NOTE]);
        await page.drag("over", point[0], point[1], [NOTE]);
        await sleep(200);
        await page.drag("drop", point[0], point[1], [NOTE]);
        await sleep(500);
        const events = await page.run("window.__ev");
        const overs = events.filter((event) => event.type === "dragover");
        expect(overs.length > 0, "no dragover reached the page (the drag did not arrive)");
        expect(overs.every((event) => event.cancelled && event.effect === "none"), JSON.stringify(overs.at(-1)));
        expect(events.filter((event) => event.type === "drop").every((event) => event.cancelled), JSON.stringify(events));
        expect((await page.run("location.href")) === url, "the page navigated");
        expect((await newPages(known)).length === 0, "a window opened for the file");
      });
      await check(`${name} with no area: a drag of text is the browser's own and is not answered`, async () => {
        const answered = await page.run(`(() => {
          const transfer = new DataTransfer();
          transfer.setData('text/plain', 'some words');
          const event = new DragEvent('dragover', { bubbles: true, cancelable: true, clientX: ${point[0]}, clientY: ${point[1]}, dataTransfer: transfer });
          return !document.body.dispatchEvent(event);
        })()`);
        expect(answered === false, "a drag of text was cancelled");
      });
    }
  }

  const count = (status) => outcomes.filter((each) => each.status === status).length;
  console.log(`\n${count("pass")} passed, ${count("fail")} failed, ${count("not measurable")} not measurable`);
  console.log(opener.realDrag ? "drops: the browser's own drag input" : "drops: events made by the test (weaker than the browser's own input)");
  console.log(`pastes: events made by the test; chooser cancel: ${opener.realDrag ? "the cancel event made by the test" : "the browser's own"}`);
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
