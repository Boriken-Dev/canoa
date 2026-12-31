// Pictures of another server in a browser: what `AppPicture` can read, what its `<img>` element shows where it cannot,
// whether that element, and Flutter's own fallback, show in a window `AppWindows` opens, and what the server got: a fetch
// hung up on, a made GIF, no referrer. The page is `app/` (build it first) opened with `?picture`; a second local server
// sends the pictures, some with leave to read them, and keeps what it was asked.
//
//   cd app && flutter build web --release --no-web-resources-cdn
//   CANEY_BROWSER=path/to/chrome CANEY_PAGE=app/build/web node picture.mjs
//
// `CANEY_DRIVER=bidi` drives Firefox over WebDriver BiDi (`bidi.mjs`). What a place shows is the colour of a screenshot
// at its middle; the clicks are the browser's own pointer input.
//
// What was measured: `MEASURED_PICTURES.md`.
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";
import zlib from "node:zlib";

const { CANEY_BROWSER: browser, CANEY_PAGE: pageDir, CANEY_DRIVER: driver = "cdp" } = process.env;
const { launch } = await import(driver === "bidi" ? "./bidi.mjs" : "./cdp.mjs");
if (!browser || !pageDir) throw new Error("set CANEY_BROWSER and CANEY_PAGE");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm", ".otf": "font/otf", ".ttf": "font/ttf", ".png": "image/png", ".css": "text/css" };

// A PNG of one colour.
function png(width, height, rgb) {
  const row = Buffer.concat([Buffer.from([0]), Buffer.alloc(width * 3, Buffer.from(rgb))]);
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const out = Buffer.alloc(body.length + 8);
    out.writeUInt32BE(data.length, 0);
    body.copy(out, 4);
    out.writeUInt32BE(zlib.crc32(body), body.length + 4);
    return out;
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(width, 0);
  head.writeUInt32BE(height, 4);
  head.set([8, 2, 0, 0, 0], 8);
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", head), chunk("IDAT", zlib.deflateSync(Buffer.concat(Array(height).fill(row)))), chunk("IEND", Buffer.alloc(0))]);
}
const COLOUR = [220, 0, 200];
const picture = png(320, 160, COLOUR);
const huge = png(9000, 4, COLOUR);
// A 1x1 GIF whose 400x400 frame, one a browser can decode, comes after more blocks than a header is walked for.
const u16 = (value) => [value & 0xff, value >> 8];
// LZW of [pixels] zeros that never outgrows its 3 bits: a clear code before each two.
function zeros(pixels) {
  const bytes = [];
  let held = 0;
  let bits = 0;
  const put = (code) => {
    held |= code << bits;
    for (bits += 3; bits >= 8; bits -= 8, held >>= 8) bytes.push(held & 0xff);
  };
  for (let at = 0; at < pixels; at += 2) [4, 0, 0].forEach(put);
  put(5);
  if (bits) bytes.push(held);
  const blocks = [];
  for (let at = 0; at < bytes.length; at += 255) blocks.push(Math.min(255, bytes.length - at), ...bytes.slice(at, at + 255));
  return [...blocks, 0];
}
const hiding = Buffer.from([
  ...Buffer.from("GIF89a"), ...u16(1), ...u16(1), 0x80, 0, 0, ...COLOUR, 0, 0, 0,
  ...Array(70000).fill([0x21, 0xfe, 0]).flat(),
  0x2c, 0, 0, 0, 0, ...u16(400), ...u16(400), 0, 2, ...zeros(400 * 400), 0x3b,
]);

// What the other server got, and when a request it never finished was hung up on.
const seen = [];
const hungUp = {};

const server = http.createServer((request, response) => {
  const name = decodeURIComponent(new URL(request.url, "http://x").pathname).replace(/^\/+/, "") || "index.html";
  if (name === "favicon.ico") return void response.writeHead(204).end();
  const file = path.join(path.resolve(pageDir), name);
  const body = file.startsWith(path.resolve(pageDir)) && existsSync(file) ? readFileSync(file) : null;
  if (!body) return void response.writeHead(404).end();
  response.writeHead(200, { "content-type": TYPES[path.extname(name)] ?? "application/octet-stream", "cache-control": "no-store" });
  response.end(body);
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

const other = http.createServer((request, response) => {
  const url = new URL(request.url, "http://x");
  const name = url.pathname;
  seen.push({ name, search: url.search, referer: request.headers.referer ?? null });
  const headers = { "content-type": "image/png", "cache-control": "no-store" };
  if (["/leave.png", "/slow.png", "/timed.png", "/hiding.gif"].includes(name)) headers["access-control-allow-origin"] = "*";
  if (name === "/slow.png" || name === "/timed.png") {
    // A byte now and then, of far more than will ever come.
    response.writeHead(200, { ...headers, "content-length": "100000" });
    const trickle = setInterval(() => response.write(Buffer.from([0])), 200);
    response.on("close", () => {
      clearInterval(trickle);
      hungUp[name] = Date.now();
    });
    return;
  }
  if (name === "/hiding.gif") headers["content-type"] = "image/gif";
  response.writeHead(200, headers);
  response.end(name === "/huge.png" ? huge : name === "/hiding.gif" ? hiding : picture);
});
await new Promise((resolve) => other.listen(0, "127.0.0.1", resolve));
const otherOrigin = `http://127.0.0.1:${other.address().port}`;

const work = mkdtempSync(path.join(tmpdir(), "caney-picture-"));
let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  process.exit(1);
}, 240_000);

const outcomes = [];
async function check(name, run) {
  try {
    await run();
    outcomes.push(true);
    console.log(`ok   ${name}`);
  } catch (error) {
    outcomes.push(false);
    console.log(`FAIL ${name}: ${error.message}`);
  }
}
function expect(condition, detail) {
  if (!condition) throw new Error(detail);
}
async function waitFor(what, test, ms = 15_000) {
  const until = Date.now() + ms;
  for (;;) {
    const last = await test();
    if (last) return last;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(100);
  }
}

try {
  chrome = await launch({ path: browser, profile: path.join(work, "profile") });
  const opener = await chrome.newPage();
  await opener.front();
  await opener.navigate(`${origin}/index.html?picture&theirs&other=${encodeURIComponent(otherOrigin)}`);
  await waitFor("the page", () => opener.run("typeof window.probePicture === 'object' && Boolean(document.querySelector('flutter-view'))").catch(() => false), 60_000);
  const agent = await opener.run("navigator.userAgent");
  console.log(`browser: ${(agent.match(/Edg\/[\d.]+/) ?? agent.match(/Firefox\/[\d.]+/) ?? agent.match(/Chrome\/[\d.]+/))?.[0] ?? agent}, driver ${driver}\n`);

  const state = async () => JSON.parse(await opener.run("probePicture.state()"));
  // The colour a screenshot of [page] has at the middle of the place named [name].
  async function shown(page, name) {
    const place = (await state()).places[name];
    expect(place, `no place ${name}`);
    await page.front();
    const shot = (await page.screenshot()).toString("base64");
    return opener.run(`(async () => {
      const bytes = Uint8Array.from(atob('${shot}'), (c) => c.charCodeAt(0));
      const bitmap = await createImageBitmap(new Blob([bytes], { type: 'image/png' }));
      const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
      const g = canvas.getContext('2d');
      g.drawImage(bitmap, 0, 0);
      return [...g.getImageData(${Math.round(place.x + place.w / 2)}, ${Math.round(place.y + place.h / 2)}, 1, 1).data].slice(0, 3);
    })()`);
  }
  const theColour = (pixel) => pixel.every((value, i) => Math.abs(value - COLOUR[i]) < 24);
  async function shows(page, name) {
    let last;
    await waitFor(`${name} to show`, async () => theColour((last = await shown(page, name)))).catch((error) => {
      throw new Error(`${error.message}; its middle is ${JSON.stringify(last)}`);
    });
  }
  const images = (page) => page.run("JSON.stringify([...document.querySelectorAll('img')].map((i) => ({ src: i.src.slice(i.src.lastIndexOf('/')), natural: i.naturalWidth, width: Math.round(i.getBoundingClientRect().width) })))");
  async function taps(page, name) {
    const place = (await state()).places[name];
    const [x, y] = [place.x + place.w / 2, place.y + place.h / 2];
    await page.front();
    await sleep(150);
    await page.pointer("move", x, y);
    await page.pointer("down", x, y);
    await page.pointer("up", x, y);
    await waitFor(`a tap on ${name}`, async () => (await state()).taps[name] === 1, 3000);
  }

  async function looksAt(page, where) {
    await check(`${where}: a picture the server lets be read is drawn by the engine`, () => shows(page, `${where} readable`));
    await check(`${where}: one it does not let be read fails, and says so`, async () => {
      await waitFor("the failure", async () => (await state()).failures[`${where} blocked`] === "PictureFailure(loadFailed, CORS)").catch(async (error) => {
        throw new Error(`${error.message}: ${JSON.stringify((await state()).failures)}`);
      });
    });
    await check(`${where}: with the element fallback it is shown`, () => shows(page, `${where} element`));
    await check(`${where}: a tap on the element reaches Flutter`, () => taps(page, `${where} element`));
    await check(`${where}: the element's picture over the limits is refused`, async () => {
      await waitFor("the refusal", async () => (await state()).failures[`${where} huge`] === "PictureFailure(tooLarge, 9000x4)").catch(async (error) => {
        throw new Error(`${error.message}: ${JSON.stringify((await state()).failures)}`);
      });
    });
    await check(`${where}: Flutter's own fallback shows it`, () => shows(page, `${where} flutter`));
    console.log(`     img elements in the ${where}: ${await images(page)}`);
  }

  await looksAt(opener, "page");

  const before = (await chrome.listPages()).map((each) => each.id);
  const answer = await opener.run("probePicture.open()", { gesture: true });
  expect(answer === "window", `open answered ${answer}`);
  const id = await waitFor("the window", async () => (await chrome.listPages()).map((each) => each.id).find((each) => !before.includes(each)));
  const window = await chrome.attach(id);
  await sleep(1500);
  await looksAt(window, "window");

  await opener.run("probePicture.close()");
  await check("the page still shows its element after the window closed", async () => {
    await sleep(500);
    await shows(opener, "page element");
  });

  const got = (name) => seen.some((request) => request.name === name);
  const failureOf = async (place) => (await state()).failures[place];
  await check("a fetch is hung up on as its picture goes away", async () => {
    await opener.front();
    await opener.run("probePicture.add('slow')");
    await waitFor("the request", () => got("/slow.png"));
    await sleep(1500);
    expect(!hungUp["/slow.png"], "hung up while the picture was there");
    await opener.run("probePicture.remove()");
    await waitFor("the hang-up", () => hungUp["/slow.png"], 5000);
  });
  await check("a fetch past its time is hung up on, and fails", async () => {
    await opener.run("probePicture.add('timed')");
    await waitFor("the request", () => got("/timed.png"));
    await waitFor("the failure", async () => (await failureOf("page timed")) === "PictureFailure(loadFailed)", 10_000);
    await waitFor("the hang-up", () => hungUp["/timed.png"], 5000);
    await opener.run("probePicture.remove()");
  });
  await check("a GIF that hides its size is refused unread", async () => {
    await opener.run("probePicture.add('gif')");
    let last;
    await waitFor("the failure", async () => (last = await failureOf("page gif"))).catch(() => {});
    expect(last === "PictureFailure(unreadable)", `it ended as ${last}`);
    await opener.run("probePicture.remove()");
  });
  await check("no request for a picture of AppPicture says the page's address", async () => {
    const ours = seen.filter((request) => request.search !== "?flutter");
    expect(ours.some((request) => request.search === "?element"), "none for the element");
    const told = ours.filter((request) => request.referer !== null);
    expect(told.length === 0, `${told.length} of ${ours.length} did: ${JSON.stringify(told.slice(0, 3))}`);
  });

  const passed = outcomes.filter(Boolean).length;
  console.log(`\n${passed} of ${outcomes.length} passed`);
  exitCode = passed === outcomes.length ? 0 : 1;
} catch (error) {
  console.log(`FAILED: ${error.message}`);
} finally {
  clearTimeout(watchdog);
  await chrome?.kill().catch(() => {});
  server.closeAllConnections?.();
  server.close();
  other.closeAllConnections?.();
  other.close();
  try {
    rmSync(work, { recursive: true, force: true });
  } catch {
    // A browser that is still going holds its profile; the folder is the system's temporary one.
  }
  process.exit(exitCode);
}
