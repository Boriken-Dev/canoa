// What the browser's media session is given by `NowPlaying`, in a real browser: the words, the pictures and a handler for each
// key, and that the session goes with a `<video>` that moves to a pop-up of the app (Firefox) and stays with one that does not
// (Chrome, Edge). The page is `app/` (build it first) opened with `?playback`.
//
//   cd app && flutter build web --release --no-web-resources-cdn
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node now_playing.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi. A script cannot read a handler back from a media session, so every
// window's `setActionHandler` and `setPositionState` are noted on their way to the browser, which still refuses what it refuses. A
// key is "pressed" by calling the handler the browser was given. What is not tried here: a media key on a keyboard or a headset,
// and what the system shows (a headless browser has neither); the video has no film, as which document it is in is all that
// decides where the session is.
//
// Measured on Windows 11 (Arm64), headless, all 7 cases passing: Chrome 159, Edge 159 and Firefox 162.0.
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
  // The page has no icon, and the picture at an address is none: a 404 would be a console error of the test's own.
  if (name === "favicon.ico" || name === "art.png") {
    response.writeHead(204).end();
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

const work = mkdtempSync(path.join(tmpdir(), "caney-now-playing-"));
let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  process.exit(1);
}, 300_000);

const outcomes = [];
let recover = async () => {};
async function check(name, run) {
  try {
    await run();
    outcomes.push({ name, status: "pass" });
    console.log(`ok   ${name}`);
  } catch (error) {
    outcomes.push({ name, status: "fail" });
    console.log(`FAIL ${name}: ${error.message}`);
    await recover().catch((again) => console.log(`     could not start the next case afresh: ${again.message}`));
  }
}
function expect(condition, detail) {
  if (!condition) throw new Error(detail);
}
// Equal, whatever the order of an object's keys.
const ordered = (value) => (value && typeof value === "object" && !Array.isArray(value) ? Object.fromEntries(Object.entries(value).sort()) : value);
const same = (a, b) => JSON.stringify(ordered(a)) === JSON.stringify(ordered(b));
async function waitFor(what, test, ms = 15_000) {
  const until = Date.now() + ms;
  let last;
  for (;;) {
    last = await test();
    if (last) return last;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(100);
  }
}

const ACTIONS = ["play", "pause", "stop", "previoustrack", "nexttrack", "seekbackward", "seekforward", "seekto"];

// Runs before the page's own scripts: notes what each window's media session is given, a pop-up's as it is opened.
const NOTE = `
  const note = (w) => {
    if (!w.MediaSession || w.ms) return;
    const ms = w.ms = { handlers: {}, positions: [] };
    const session = w.MediaSession.prototype;
    const handle = session.setActionHandler, place = session.setPositionState;
    session.setActionHandler = function (action, handler) { handle.call(this, action, handler); ms.handlers[action] = handler; };
    session.setPositionState = function (state) { place.call(this, state ?? undefined); ms.positions.push(state ? { ...state } : null); };
  };
  note(window);
  const open = window.open;
  window.open = function (...args) { const opened = open.apply(this, args); if (opened) note(opened); return opened; };
`;

// What one window's session says, run in that window.
const READ = `(() => {
  const data = navigator.mediaSession.metadata;
  return {
    title: data?.title ?? null, artist: data?.artist ?? null, album: data?.album ?? null,
    artwork: data ? data.artwork.map((each) => ({ src: each.src, type: each.type })) : [],
    state: navigator.mediaSession.playbackState,
    offered: ${JSON.stringify(ACTIONS)}.filter((action) => window.ms?.handlers[action]),
    position: window.ms?.positions.at(-1) ?? null,
    positions: window.ms?.positions.length ?? 0,
  };
})()`;

try {
  chrome = await launch({ path: browser, profile: path.join(work, "profile") });
  const opener = await chrome.newPage();
  await opener.front();
  await opener.before(NOTE);
  await opener.navigate(`${origin}/index.html?playback`);
  await waitFor("the page", () => opener.run("typeof window.probeNowPlaying === 'object' && Boolean(document.querySelector('flutter-view'))").catch(() => false), 60_000).catch((error) => {
    throw new Error(`${error.message}; the page's console: ${opener.logs.slice(-8).join(" // ")}`);
  });
  await sleep(1000);
  const agent = await opener.run("navigator.userAgent");
  const chromium = chrome.name === "chromium";
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}\n`);

  const read = (page = opener) => page.run(READ);
  const pressed = async () => JSON.parse(await opener.run("probeNowPlaying.pressed()"));
  const show = (title, keys, picture = "#3366cc") => opener.run(`probeNowPlaying.show(${JSON.stringify(title)}, ${JSON.stringify(keys)}, ${JSON.stringify(picture)})`);
  const position = (at, length, rate, playing) => opener.run(`probeNowPlaying.position(${at}, ${length}, ${rate}, ${playing})`);
  const press = (page, action, details = {}) => page.run(`window.ms.handlers[${JSON.stringify(action)}](${JSON.stringify({ action, ...details })})`);
  const reads = (address) => opener.run(`fetch(${JSON.stringify(address)}).then(() => true, () => false)`);
  const pageIds = async () => (await chrome.listPages()).map((each) => each.id);
  recover = async () => {
    for (const each of await chrome.listPages()) if (each.id !== opener.id) await chrome.closePage(each.id);
    await sleep(500);
  };

  await check("what plays and its keys are on the page's session, and a key pressed reaches the app", async () => {
    expect(await opener.run("probeNowPlaying.available()"), "not available");
    await show("A title", "all");
    const now = await read();
    expect(same([now.title, now.artist, now.album], ["A title", "An artist", "A collection"]), JSON.stringify(now));
    expect(now.artwork.length === 1 && now.artwork[0].src.startsWith("blob:") && now.artwork[0].type === "image/svg+xml", JSON.stringify(now.artwork));
    expect(same(now.offered, ACTIONS), `offered ${now.offered}`);
    for (const action of ACTIONS) await press(opener, action, action === "seekto" ? { seekTime: 12.5 } : {});
    const got = await pressed();
    expect(same(got, ["play", "pause", "stop", "previous", "next", "skip -7", "skip 30", "seek 12500"]), JSON.stringify(got));
  });

  await check("a key the app does not give has no handler, and one that goes is taken off", async () => {
    await show("A title", "all");
    await show("A title", "play");
    const now = await read();
    expect(same(now.offered, ["play"]), `offered ${now.offered}`);
  });

  await check("positions a browser refuses throw nothing, and it is given what it takes", async () => {
    await position(1.5, 60, 1.5, true);
    let now = await read();
    expect(same(now.position, { duration: 60, position: 1.5, playbackRate: 1.5 }) && now.state === "playing", JSON.stringify(now));
    for (const [at, length, rate, wanted] of [
      [5, -1, 1, null],
      [5, 0, 1, null],
      [61, 60, 1, { duration: 60, position: 60, playbackRate: 1 }],
      [-1, 60, 1, { duration: 60, position: 0, playbackRate: 1 }],
      [1, 60, "NaN", { duration: 60, position: 1, playbackRate: 1 }],
      [1, 60, "Infinity", { duration: 60, position: 1, playbackRate: 1 }],
    ]) {
      await position(at, length, rate, true);
      now = await read();
      expect(same(now.position, wanted), `at ${at} of ${length} at rate ${rate}: ${JSON.stringify(now.position)}`);
    }
    await position(1, 60, 0, true);
    now = await read();
    expect(now.position.playbackRate === 1 && now.state === "paused", `rate 0: ${JSON.stringify(now)}`);
    await position(2, 60, 1, false);
    expect((await read()).state === "paused", "not paused");
  });

  await check("a picture of bytes has an address of caney's, kept while it is shown and freed after", async () => {
    await show("One", "play", "#112233");
    const first = (await read()).artwork[0].src;
    expect(await reads(first), "the first cannot be read");
    await show("One again", "all", "#112233");
    expect((await read()).artwork[0].src === first, "the same bytes got another address");
    await show("Two", "play", "#445566");
    const second = (await read()).artwork[0].src;
    expect(second !== first && (await reads(second)), "the second cannot be read");
    expect(!(await reads(first)), "the replaced address still reads");
    await show("Three", "play", `${origin}/art.png?ticket=s3cret`);
    expect((await read()).artwork[0].src === `${origin}/art.png?ticket=s3cret`, "the address is not as given");
    expect(!(await reads(second)), "the replaced address still reads");
  });

  await check(chromium ? "the element stays in the page while a window shows it, and the session with it" : "the element moves to the window, and the session with it, there and back", async () => {
    await show("Moving", "all");
    await position(1, 60, 1, true);
    const before = await pageIds();
    expect((await opener.run("probePlayback.open()", { gesture: true })) === "window", "no window");
    const id = await waitFor("the window", async () => (await pageIds()).find((each) => !before.includes(each)));
    const window = await chrome.attach(id);
    await waitFor("the window's video", () => window.run("Boolean(document.querySelector('video'))").catch(() => false));
    await sleep(500);
    const holds = chromium ? opener : window;
    const other = chromium ? window : opener;
    const there = await waitFor("the session", async () => {
      const now = await read(holds);
      return now.title === "Moving" ? now : null;
    });
    expect(same(there.offered, ACTIONS) && there.state === "playing", JSON.stringify(there));
    expect(there.position.duration === 60 && there.position.position >= 1 && there.position.position < 20, `position ${JSON.stringify(there.position)}`);
    const none = await read(other);
    expect(none.title === null && none.offered.length === 0, `the other window's session: ${JSON.stringify(none)}`);
    const count = (await pressed()).length;
    await press(holds, "pause");
    expect((await pressed()).length === count + 1, "the key did not reach the app");
    // Said while the window has it: it is the window's session that is told.
    await show("In the window", "play");
    expect((await read(holds)).title === "In the window", "the window's session was not told");
    await opener.run("probePlayback.close()");
    await waitFor("the window to close", async () => !(await pageIds()).includes(id));
    const back = await waitFor("the session back in the page", async () => {
      const now = await read();
      return now.title === "In the window" ? now : null;
    });
    expect(same(back.offered, ["play"]), `offered ${back.offered}`);
  });

  await check("clear takes off the words, the keys, the state and the position", async () => {
    await show("Over", "all");
    await position(1, 60, 1, true);
    const src = (await read()).artwork[0].src;
    await opener.run("probeNowPlaying.clear()");
    const now = await read();
    expect(now.title === null && now.offered.length === 0 && now.state === "none" && now.position === null, JSON.stringify(now));
    expect(!(await reads(src)), "the picture's address still reads");
  });

  await check("no console error in the page or its windows, and no ticket in the console", async () => {
    const lines = [];
    for (const page of chrome.pages.values()) lines.push(...page.logs, ...page.entries);
    // The refused fetch of a freed address is what the cases above ask for.
    const errors = lines.filter((line) => /^(error|exception)|\/error:/i.test(line) && !line.includes("blob:"));
    expect(errors.length === 0, errors.slice(0, 20).join("\n"));
    expect(!lines.some((line) => line.includes("s3cret")), "the ticket is in the console");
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
