// A player's picture in a browser: one `<video>` the page made, one `PictureHost` of it, and `PictureSurface`s in the page, in a window
// `AppWindows` opens, and in a shell panel that goes out to a window of its own. The page is `app/` (build it first) opened with
// `?playback`; the film is made in the page (a canvas and a tone recorded by `MediaRecorder`), so no media file is in the repository.
//
//   cd app && flutter build web --release --no-web-resources-cdn
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node playback.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`) instead of Chrome or Edge over the DevTools protocol (`cdp.mjs`).
// Each case reads the element's own clock and `paused` before and after. What is the browser's own: clicks (its pointer input), the
// window closed by the person (the driver closes it), the film's decoding and the captured stream. What the test makes: the film, its
// source (Media Source in `sequence` mode, a file, a file from a second local server without CORS, which Chromium cannot capture),
// the calls that open and close windows from the page's code (`run` with a user gesture), and the pixels read back by drawing a
// window's own `<video>` on a canvas of that window.
//
// Measured on Windows 11 (Arm64), headless, twice each with all 15 cases passing: Chrome 159, Edge 159 and Firefox 162.0. Safari is not
// driven here: it has no `captureStream`, so its element would move as Firefox's does, and that is not measured.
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
  // The page has no icon; a 404 would be a console error of the test's own.
  if (name === "favicon.ico") {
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

// Another origin, which sends the film with no CORS header: an element can play it, and Chromium cannot capture it.
let film = null;
const other = http.createServer((request, response) => {
  if (!film || !request.url.startsWith("/film.webm")) {
    response.writeHead(404).end();
    return;
  }
  const range = /bytes=(\d+)-(\d*)/.exec(request.headers.range ?? "");
  if (range) {
    const start = Number(range[1]);
    const end = range[2] ? Math.min(Number(range[2]), film.length - 1) : film.length - 1;
    response.writeHead(206, { "content-type": "video/webm", "accept-ranges": "bytes", "content-range": `bytes ${start}-${end}/${film.length}`, "content-length": end - start + 1 });
    response.end(film.subarray(start, end + 1));
    return;
  }
  response.writeHead(200, { "content-type": "video/webm", "accept-ranges": "bytes", "content-length": film.length });
  response.end(film);
});
await new Promise((resolve) => other.listen(0, "127.0.0.1", resolve));
const otherOrigin = `http://127.0.0.1:${other.address().port}`;

const work = mkdtempSync(path.join(tmpdir(), "caney-playback-"));
let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  process.exit(1);
}, 420_000);

const outcomes = [];
// After a failure: what the next case starts from (the windows closed, the page's surface alone).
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

// The page's half of the test: the film, its sources, and what is read of the element.
const HELPER = `(() => {
  const v = window.playbackVideo;
  const pb = window.pb = { downs: 0, total: 0, last: 0, next: 0 };
  v.addEventListener('pointerdown', () => { pb.downs++; });
  // The streams captured from the element from now on, and how many of them still have a live track.
  const capture = HTMLMediaElement.prototype.captureStream; pb.streams = [];
  if (capture) HTMLMediaElement.prototype.captureStream = function () { const s = capture.call(this); if (this === v) pb.streams.push(s); return s; };
  pb.live = () => pb.streams.filter((s) => s.getTracks().some((t) => t.readyState === 'live')).length;
  pb.record = async (seconds, fps) => {
    const canvas = document.createElement('canvas'); canvas.width = 320; canvas.height = 180;
    const g = canvas.getContext('2d');
    const audio = new AudioContext(); await audio.resume();
    const tone = audio.createOscillator(), gain = audio.createGain(), sink = audio.createMediaStreamDestination();
    gain.gain.value = 0.05; tone.connect(gain).connect(sink); tone.start();
    const stream = new MediaStream([...canvas.captureStream(fps).getTracks(), ...sink.stream.getTracks()]);
    const type = 'video/webm;codecs=vp8,opus';
    const recorder = new MediaRecorder(stream, { mimeType: type }); const parts = [];
    recorder.ondataavailable = (e) => parts.push(e.data);
    // The pieces Media Source is fed with: a recording of their own each, of about a second, as an HLS server cuts them. Firefox 162
    // buffers only the first second or two of one long recording appended whole.
    const piece = async () => { const r = new MediaRecorder(stream, { mimeType: type }); const got = []; r.ondataavailable = (e) => got.push(e.data); r.start(); await new Promise((f) => setTimeout(f, 1000)); await new Promise((f) => { r.onstop = f; r.stop(); }); return new Blob(got, { type }).arrayBuffer(); };
    let frame = 0;
    // Every frame is one saturated colour that turns with the film's time: nothing else is drawn like it.
    const draw = () => { g.fillStyle = 'hsl(' + ((frame++ * 6) % 360) + ',100%,50%)'; g.fillRect(0, 0, 320, 180); };
    draw(); recorder.start();
    const timer = setInterval(draw, 1000 / fps);
    pb.pieces = [];
    for (let i = 0; i < seconds; i++) pb.pieces.push(await piece());
    clearInterval(timer);
    await new Promise((f) => { recorder.onstop = f; recorder.stop(); });
    tone.stop(); audio.close();
    pb.clip = await new Blob(parts, { type }).arrayBuffer();
    return pb.clip.byteLength;
  };
  pb.base64 = () => { const bytes = new Uint8Array(pb.clip); let s = ''; for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000)); return btoa(s); };
  pb.stopFeeding = () => { clearInterval(pb.feeder); pb.feeder = null; };
  // Media Source fed with the film again and again, as an HLS player feeds its pieces: \`sequence\` mode joins them end to end.
  pb.mse = async () => {
    pb.stopFeeding(); v.loop = false;
    const source = new MediaSource(); v.src = URL.createObjectURL(source);
    await new Promise((f) => source.addEventListener('sourceopen', f, { once: true }));
    const buffer = source.addSourceBuffer('video/webm;codecs=vp8,opus'); buffer.mode = 'sequence';
    const idle = () => buffer.updating ? new Promise((f) => buffer.addEventListener('updateend', f, { once: true })) : null;
    const end = () => buffer.buffered.length ? buffer.buffered.end(buffer.buffered.length - 1) : 0;
    const feed = async () => {
      if (source.readyState !== 'open') return;
      while (end() < v.currentTime + 20) { await idle(); buffer.appendBuffer(pb.pieces[pb.next++ % pb.pieces.length]); await idle(); }
      if (v.currentTime > 40 && buffer.buffered.start(0) < v.currentTime - 30) { await idle(); buffer.remove(0, v.currentTime - 30); await idle(); }
    };
    await feed(); pb.feeder = setInterval(() => feed().catch(() => {}), 1000);
    pb.last = v.currentTime;
  };
  pb.file = (url) => { pb.stopFeeding(); v.loop = true; v.src = url ?? URL.createObjectURL(new Blob([pb.clip], { type: 'video/webm' })); pb.last = 0; };
  pb.play = () => v.play().then(() => 'playing', (e) => String(e));
  // The time played, across the loop of a file.
  setInterval(() => { const t = v.currentTime; if (t >= pb.last) pb.total += t - pb.last; else if (v.loop && pb.last - t > 1 && Number.isFinite(v.duration)) pb.total += Math.max(0, v.duration - pb.last) + t; pb.last = t; }, 50);
  pb.read = () => ({ t: v.currentTime, total: pb.total, paused: v.paused, readyState: v.readyState, inPage: v.ownerDocument === document,
    inHolder: Boolean(v.closest('[data-caney=picture-holder]')), inHome: v.parentNode?.id === 'playback-home', style: v.getAttribute('style'), downs: pb.downs });
  pb.pixel = () => { const k = document.createElement('canvas'); k.width = k.height = 8; const g = k.getContext('2d'); g.drawImage(v, v.videoWidth / 2 - 4, v.videoHeight / 2 - 4, 8, 8, 0, 0, 8, 8); return [...g.getImageData(4, 4, 1, 1).data]; };
  pb.rate = (video, ms) => new Promise((f) => { let n = 0; const step = () => { n++; video.requestVideoFrameCallback(step); }; video.requestVideoFrameCallback(step); setTimeout(() => f(n * 1000 / ms), ms); });
  return true;
})()`;

// What a window's own document shows: its <video>, whether it is the page's element or a muted copy, and two pixels 400 ms apart.
const WINDOW_READ = `(async () => {
  const videos = [...document.querySelectorAll('video')];
  const video = videos[0];
  if (!video) return { videos: 0 };
  const pixel = () => { if (!video.videoWidth) return null; const k = document.createElement('canvas'); k.width = k.height = 8; const g = k.getContext('2d'); g.drawImage(video, video.videoWidth / 2 - 4, video.videoHeight / 2 - 4, 8, 8, 0, 0, 8, 8); return [...g.getImageData(4, 4, 1, 1).data]; };
  const first = pixel(); await new Promise((f) => setTimeout(f, 400)); const second = pixel();
  return { videos: videos.length, element: video === window.opener?.playbackVideo, copy: video.getAttribute('data-caney') === 'picture-copy', muted: video.muted, paused: video.paused, width: video.videoWidth, first, second };
})()`;

// A colour of the film: saturated, opaque, nothing like black, white or grey.
const filmColour = (pixel) => Array.isArray(pixel) && pixel[3] === 255 && Math.max(...pixel.slice(0, 3)) - Math.min(...pixel.slice(0, 3)) > 100;
const changed = (a, b) => Array.isArray(a) && Array.isArray(b) && a.slice(0, 3).some((value, i) => Math.abs(value - b[i]) > 20);

try {
  chrome = await launch({ path: browser, profile: path.join(work, "profile") });
  const opener = await chrome.newPage();
  await opener.front();
  await opener.navigate(`${origin}/index.html?playback`);
  await waitFor("the page", () => opener.run("typeof window.probePlayback === 'object' && Boolean(document.querySelector('flutter-view'))").catch(() => false), 60_000).catch((error) => {
    throw new Error(`${error.message}; the page's console: ${opener.logs.slice(-8).join(" // ")}`);
  });
  await sleep(1000);
  const agent = await opener.run("navigator.userAgent");
  const chromium = chrome.name === "chromium";
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent} (${chrome.name}), driver ${driver}\n`);
  await opener.run(HELPER);
  const bytes = await opener.run("pb.record(6, 60)", { gesture: true });
  film = Buffer.from(await opener.run("pb.base64()"), "base64");
  console.log(`the film: 6 s at 60 frames a second, ${bytes} bytes\n`);

  const state = async () => JSON.parse(await opener.run("probePlayback.state()"));
  const read = () => opener.run("pb.read()");
  const set = (name, value) => opener.run(`probePlayback.set(${JSON.stringify(name)}, ${value})`);
  const mainView = Number(await opener.run("window.caneyMainView"));
  const pageIds = async () => (await chrome.listPages()).map((each) => each.id);
  const centre = (rect) => [rect.x + rect.w / 2, rect.y + rect.h / 2];
  async function clickAt(page, [x, y], { closes = false } = {}) {
    await page.front();
    await sleep(150);
    await page.pointer("move", x, y);
    await page.pointer("down", x, y);
    try {
      await page.pointer("up", x, y);
    } catch (error) {
      if (!closes) throw error;
    }
    await sleep(200);
  }
  // The clock goes on (by at least [least] seconds over [ms]) and the element plays.
  async function playsOn(ms = 1200, least = 0.5) {
    const before = await read();
    await sleep(ms);
    const after = await read();
    expect(!before.paused && !after.paused, `paused before ${before.paused}, after ${after.paused}`);
    expect(after.total - before.total >= least, `the clock went from ${before.total.toFixed(2)} to ${after.total.toFixed(2)}`);
    return after;
  }
  async function stays(ms = 1000) {
    const before = await read();
    await sleep(ms);
    const after = await read();
    expect(before.paused && after.paused, `paused before ${before.paused}, after ${after.paused}`);
    expect(Math.abs(after.t - before.t) < 0.05, `the clock went from ${before.t.toFixed(2)} to ${after.t.toFixed(2)}`);
    return after;
  }
  async function newWindow(open) {
    const before = await pageIds();
    await open();
    const id = await waitFor("the window", async () => (await pageIds()).find((each) => !before.includes(each)));
    const page = await chrome.attach(id);
    return { id, page };
  }
  const openWindow = () => newWindow(async () => {
    const answer = await opener.run("probePlayback.open()", { gesture: true });
    expect(answer === "window", `open answered ${answer}`);
  });
  // The window's own video shows the film, moving.
  async function windowShows(window, { paused = false } = {}) {
    const seen = await waitFor("the window's video to show the film", async () => {
      const now = await window.page.run(WINDOW_READ).catch(() => null);
      return now && filmColour(now.second) && (paused || changed(now.first, now.second)) ? now : null;
    }).catch(async (error) => {
      throw new Error(`${error.message}: ${JSON.stringify(await window.page.run(WINDOW_READ).catch((e) => String(e)))}`);
    });
    if (chromium) expect(seen.copy && seen.muted && !seen.element, `Chromium: not a muted copy: ${JSON.stringify(seen)}`);
    else expect(seen.element, `the element did not move to the window: ${JSON.stringify(seen)}`);
    return seen;
  }
  async function inPageSurface() {
    return waitFor("the element in the page's surface", async () => {
      const now = await read();
      return now.inPage && !now.inHolder && !now.inHome ? now : null;
    });
  }
  recover = async () => {
    for (const each of await chrome.listPages()) if (each.id !== opener.id) await chrome.closePage(each.id);
    for (const [name, value] of [["second", false], ["panel", false], ["takesPointer", false], ["page", true]]) await set(name, value);
    await sleep(1000);
  };
  const placeholders = async (name) => (await state()).placeholders[name] ?? 0;
  async function closedByApp() {
    await opener.run("probePlayback.close()");
  }

  await check("plays in the page: the page's surface shows the element, and the clock goes on", async () => {
    await opener.run("pb.mse()");
    expect((await opener.run("pb.play()", { gesture: true })) === "playing", "play() refused");
    await inPageSurface();
    // `play()` is answered before the first frame, which a busy machine shows late.
    await waitFor("the clock to start", async () => (await read()).total > 0);
    await playsOn();
    const first = await opener.run("pb.pixel()");
    await sleep(400);
    const second = await opener.run("pb.pixel()");
    expect(filmColour(second) && changed(first, second), `the page's element shows ${JSON.stringify([first, second])}`);
    expect((await state()).move === "continuous", "move is not continuous");
  });

  await check("goes on with no surface: the element waits in the page's holder and plays on", async () => {
    await set("page", false);
    await waitFor("the holder", async () => (await read()).inHolder);
    const now = await playsOn();
    expect(now.inPage, "not in the page");
    await set("page", true);
    await inPageSurface();
  });

  let window;
  await check("shown in a pop-up while it plays on: the window's own video shows the film, the page's surface its placeholder", async () => {
    window = await openWindow();
    const seen = await windowShows(window);
    expect(await placeholders("page") === 1, "the page's surface shows no placeholder");
    const now = await playsOn();
    if (chromium) expect(now.inPage && now.inHolder, "Chromium: the element left the page");
    else expect(!now.inPage, "the element is still in the page");
    if (chromium) {
      const rates = await window.page.run("(async () => { const v = document.querySelector('video'); let n = 0; const step = () => { n++; v.requestVideoFrameCallback(step); }; v.requestVideoFrameCallback(step); await new Promise((f) => setTimeout(f, 2000)); return n / 2; })()");
      const own = await opener.run("pb.rate(playbackVideo, 2000)");
      console.log(`     the captured stream: ${rates} frames a second in the window, the element ${own} (a film of 60), ${seen.width} wide`);
    }
  });

  await check("closed by the app: the picture is back in the page's surface, the clock went on, not paused", async () => {
    await closedByApp();
    await waitFor("the window to close", async () => !(await pageIds()).includes(window.id));
    await inPageSurface();
    await playsOn();
    expect(await placeholders("page") === 0, "the page's surface still shows its placeholder");
  });

  await check("closed by the browser: the picture is back in the page's surface, the clock went on, not paused", async () => {
    window = await openWindow();
    await windowShows(window);
    await chrome.closePage(window.id);
    await waitFor("the window to close", async () => !(await pageIds()).includes(window.id));
    await inPageSurface();
    await playsOn();
  });

  await check("a paused film stays paused: in the page, in the window, closed by the app and by the browser", async () => {
    await opener.run("playbackVideo.pause()");
    await stays();
    window = await openWindow();
    await windowShows(window, { paused: true });
    await stays();
    await closedByApp();
    await waitFor("the window to close", async () => !(await pageIds()).includes(window.id));
    await inPageSurface();
    await stays();
    window = await openWindow();
    await windowShows(window, { paused: true });
    await chrome.closePage(window.id);
    await waitFor("the window to close", async () => !(await pageIds()).includes(window.id));
    await inPageSurface();
    await stays();
    expect((await opener.run("pb.play()", { gesture: true })) === "playing", "play() refused");
    await playsOn();
  });

  await check("two surfaces in one page: the newer shows it, the older its placeholder, and has it again when the newer goes", async () => {
    await set("second", true);
    await waitFor("the first surface's placeholder", async () => (await placeholders("page")) === 1);
    expect(await placeholders("second") === 0, "the second surface shows its placeholder");
    await inPageSurface();
    await playsOn();
    await set("second", false);
    await waitFor("the first surface to show it again", async () => (await placeholders("page")) === 0);
    await inPageSurface();
    await playsOn();
  });

  await check("the shell's panel out to a window and back with the picture in it", async () => {
    await set("panel", true);
    await waitFor("the page's surface to give way to the panel's", async () => (await placeholders("page")) === 1);
    await inPageSurface();
    const words = (await state()).words;
    const buttonOf = async (said) => (await state()).buttons.find((each) => each.tooltip === said && each.view === mainView);
    const menu = await waitFor("the panel's menu", () => buttonOf(words.menu));
    await clickAt(opener, centre(menu.rect));
    await waitFor("the menu to open", () => buttonOf(words.out));
    await sleep(400); // it grows as it opens
    const button = await buttonOf(words.out);
    const out = await newWindow(() => clickAt(opener, centre(button.rect)));
    await windowShows(out);
    await playsOn();
    const back = await waitFor("the window's button", async () => (await state()).buttons.find((each) => each.tooltip === words.back && each.view !== mainView));
    await clickAt(out.page, centre(back.rect), { closes: true });
    await waitFor("the window to close", async () => !(await pageIds()).includes(out.id));
    await inPageSurface();
    await playsOn();
    expect(await placeholders("page") === 1, "the panel's surface lost the picture");
    await set("panel", false);
    await waitFor("the page's surface to have it again", async () => (await placeholders("page")) === 0);
    await inPageSurface();
    await playsOn();
  });

  await check("a source changed while the pop-up shows it (Media Source to a file): the window goes on showing the film", async () => {
    window = await openWindow();
    await windowShows(window);
    await opener.run("pb.file()");
    // Firefox plays an element moved to the window only from a click in that window, as a person would give it.
    const from = chromium ? opener : window.page;
    expect((await from.run(chromium ? "pb.play()" : "window.opener.pb.play()", { gesture: true })) === "playing", "play() refused");
    await sleep(500);
    await windowShows(window);
    await playsOn();
    expect((await state()).move === "continuous", "move is not continuous for a file of the page's own");
    await closedByApp();
    await waitFor("the window to close", async () => !(await pageIds()).includes(window.id));
    await inPageSurface();
    await playsOn();
  });

  await check("sources changed again and again: no captured stream but the one shown keeps a live track", async () => {
    for (let i = 0; i < 4; i++) {
      await opener.run("pb.file()");
      expect((await opener.run("pb.play()", { gesture: true })) === "playing", "play() refused");
      await sleep(300);
    }
    const made = await opener.run("pb.streams.length");
    if (chromium) expect(made >= 4, `only ${made} streams were captured: nothing to tell`);
    const live = await opener.run("pb.live()");
    expect(live <= 1, `${live} of ${made} streams have a live track`);
    await playsOn();
  });

  await check(chromium ? "a source Chromium cannot capture (another origin, no CORS) restarts: resume once a move, with the place and playing" : "a source of another origin without CORS moves on with no restart", async () => {
    await opener.run(`pb.file(${JSON.stringify(`${otherOrigin}/film.webm`)})`);
    expect((await opener.run("pb.play()", { gesture: true })) === "playing", "play() refused");
    await sleep(2500);
    const expected = chromium ? "restarts" : "continuous";
    await waitFor(`move ${expected}`, async () => (await state()).move === expected);
    const resumesBefore = (await state()).resumes.length;
    const before = await read();
    window = await openWindow();
    if (chromium) {
      const resumes = await waitFor("resume", async () => {
        const now = (await state()).resumes;
        return now.length > resumesBefore ? now : null;
      });
      await sleep(1000);
      const after = (await state()).resumes;
      expect(after.length === resumesBefore + 1, `resume was called ${after.length - resumesBefore} times`);
      const restart = resumes.at(-1);
      expect(restart.playing === true, `playing ${restart.playing}`);
      expect(restart.at >= before.t && restart.at < before.t + 1.5, `resumed at ${restart.at}, the element was at ${before.t}`);
      expect(restart.currentTime < 0.5, `the element was at ${restart.currentTime} when resume was called, not at the start`);
      const there = await window.page.run("({ element: document.querySelector('video') === window.opener.playbackVideo })");
      expect(there.element, "the element did not move to the window");
      const now = await read();
      expect(!now.paused && now.t >= restart.at - 0.2, `after resume: ${JSON.stringify(now)}`);
      await closedByApp();
      await waitFor("the window to close", async () => !(await pageIds()).includes(window.id));
      await waitFor("a second resume", async () => (await state()).resumes.length === resumesBefore + 2);
      await inPageSurface();
      await sleep(500);
      expect(!(await read()).paused, "paused after coming back");
      // The app gives another film while the browser loads the moved element again: the old film's place is not the new one's. (The new
      // one can be captured, so the element goes back to the page, and that move loads the new film again from its own place.)
      await waitFor("the film to be past 2 s", async () => { const { t } = await read(); return t > 2 && t < 4; });
      await opener.run("playbackVideo.addEventListener('emptied', () => pb.file(), { once: true })");
      window = await openWindow();
      await waitFor("the other film", () => opener.run("playbackVideo.currentSrc.startsWith('blob:') && playbackVideo.readyState > 1"));
      await sleep(1000);
      const later = (await state()).resumes.slice(resumesBefore + 2);
      expect(later.every((each) => each.at < 1), `resume was given the replaced film's place: ${JSON.stringify(later)}`);
      await closedByApp();
      await waitFor("the window to close", async () => !(await pageIds()).includes(window.id));
      await inPageSurface();
    } else {
      await waitFor("the element in the window", () => window.page.run("document.querySelector('video') === window.opener.playbackVideo"));
      await playsOn();
      await closedByApp();
      await waitFor("the window to close", async () => !(await pageIds()).includes(window.id));
      await inPageSurface();
      await playsOn();
      expect((await state()).resumes.length === resumesBefore, "resume was called");
    }
    await opener.run("pb.mse()");
    expect((await opener.run("pb.play()", { gesture: true })) === "playing", "play() refused");
    await waitFor("move continuous", async () => (await state()).move === "continuous");
  });

  await check("a tap on a Flutter button over the picture arrives, in the page and in the pop-up; the element gets no pointer", async () => {
    const taps = async () => (await state()).taps;
    const block = async (name) => (await state()).blocks[name];
    const before = await taps();
    const downs = (await read()).downs;
    await clickAt(opener, centre((await block("page")).over));
    await waitFor("the tap in the page", async () => ((await taps())["page.over"] ?? 0) === (before["page.over"] ?? 0) + 1);
    const area = (await block("page")).area;
    await clickAt(opener, [area.x + area.w * 0.75, area.y + area.h * 0.75]);
    await waitFor("the tap around the page's surface", async () => ((await taps())["page.around"] ?? 0) === (before["page.around"] ?? 0) + 1);
    expect((await read()).downs === downs, "the element got the pointer");
    window = await openWindow();
    await windowShows(window);
    const over = await waitFor("the window's button", async () => (await block("window"))?.over);
    await clickAt(window.page, centre(over));
    await waitFor("the tap in the window", async () => ((await taps())["window.over"] ?? 0) === (before["window.over"] ?? 0) + 1);
    const windowArea = (await block("window")).area;
    await clickAt(window.page, [windowArea.x + windowArea.w * 0.75, windowArea.y + windowArea.h * 0.75]);
    await waitFor("the tap around the window's surface", async () => ((await taps())["window.around"] ?? 0) === (before["window.around"] ?? 0) + 1);
    await closedByApp();
    await waitFor("the window to close", async () => !(await pageIds()).includes(window.id));
    await inPageSurface();
  });

  await check("takesPointer: true gives the pointer to the element", async () => {
    await set("takesPointer", true);
    await sleep(500);
    await inPageSurface();
    const downs = (await read()).downs;
    const area = (await state()).blocks.page.area;
    await clickAt(opener, [area.x + area.w * 0.75, area.y + area.h * 0.75]);
    await waitFor("the element's pointerdown", async () => (await read()).downs === downs + 1);
    await set("takesPointer", false);
    await sleep(500);
    await clickAt(opener, [area.x + area.w * 0.75, area.y + area.h * 0.75]);
    await sleep(300);
    expect((await read()).downs === downs + 1, "the element got the pointer again with takesPointer false");
    await playsOn();
  });

  await check("dispose gives the element back its styles and its place", async () => {
    await opener.run("probePlayback.disposeHost()");
    await sleep(300);
    const now = await read();
    expect(now.style === "outline: 3px solid rgb(1, 2, 3); opacity: 0.99;", `style ${JSON.stringify(now.style)}`);
    expect(now.inHome, "not back in its place");
    expect(await opener.run("document.querySelectorAll('[data-caney=picture-holder] video').length") === 0, "a video is left in the holder");
    expect(await placeholders("page") === 1, "the page's surface does not show its placeholder");
    await opener.run("pb.file()");
    expect((await opener.run("pb.play()", { gesture: true })) === "playing", "play() refused");
    await sleep(500);
    const live = await opener.run("pb.live()");
    expect(live === 0, `${live} captured streams have a live track after dispose`);
  });

  await check("no console error in the page or its windows", async () => {
    const lines = [];
    for (const page of chrome.pages.values()) lines.push(...page.logs, ...page.entries);
    const errors = lines.filter((line) => /^(error|exception)|\/error:/i.test(line));
    expect(errors.length === 0, errors.slice(0, 60).join("\n"));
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
  other.close();
  await sleep(500);
  try {
    rmSync(work, { recursive: true, force: true });
  } catch {
    // The browser may still hold its profile; the folder is in the temporary directory.
  }
  console.log(exitCode === 0 ? "DONE" : "FAILED");
  process.exit(exitCode);
}
