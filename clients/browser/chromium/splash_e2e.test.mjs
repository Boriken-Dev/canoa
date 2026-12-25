// Verifies e2e/splash.mjs runs end-to-end without CANOA_E2E_SHOTS (where it previously crashed in path.join) and writes
// screenshots when CANOA_E2E_SHOTS is given.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const splashScript = path.join(here, "e2e", "splash.mjs");

// Minimal --import hook that replaces child_process.spawn with an in-process stand-in host and CDP browser.
const hookSource = `
import { registerHooks } from "node:module";
import { PassThrough } from "node:stream";
import { EventEmitter } from "node:events";
import { createHash } from "node:crypto";
import { createServer } from "node:http";
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";

function sendWs(socket, text) {
  const payload = Buffer.from(text, "utf8");
  const header = payload.length < 126
    ? Buffer.from([0x81, payload.length])
    : Buffer.from([0x81, 126, payload.length >> 8, payload.length & 0xff]);
  socket.write(Buffer.concat([header, payload]));
}

function readWs(socket, onMessage) {
  let buf = Buffer.alloc(0);
  socket.on("data", (chunk) => {
    buf = Buffer.concat([buf, chunk]);
    while (buf.length >= 2) {
      const opcode = buf[0] & 0x0f;
      const masked = (buf[1] & 0x80) !== 0;
      let len = buf[1] & 0x7f;
      let offset = 2;
      if (len === 126) {
        if (buf.length < 4) return;
        len = buf.readUInt16BE(2);
        offset = 4;
      } else if (len === 127) {
        return;
      }
      const need = offset + (masked ? 4 : 0) + len;
      if (buf.length < need) return;
      let data = buf.subarray(need - len, need);
      if (masked) {
        const mask = buf.subarray(offset, offset + 4);
        data = Buffer.from(data);
        for (let i = 0; i < data.length; i++) data[i] ^= mask[i % 4];
      }
      buf = buf.subarray(need);
      if (opcode === 8) {
        socket.end();
        return;
      }
      if (opcode === 1) onMessage(data.toString("utf8"));
    }
  });
}

function fakeSpawn(cmd, args) {
  const proc = new EventEmitter();
  proc.stdin = new PassThrough();
  proc.stdout = new PassThrough();
  proc.stderr = new PassThrough();
  if (args[0] === "serve") {
    const web = createServer((_req, res) => { res.writeHead(200); res.end("ok"); });
    web.listen(0, "127.0.0.1", () => {
      const port = web.address().port;
      proc.stdout.write(JSON.stringify({ web: "http://127.0.0.1:" + port }) + "\\n");
    });
    proc.kill = () => web.close();
    return proc;
  }
  const profileArg = args.find((a) => a.startsWith("--user-data-dir="));
  const profile = profileArg.slice("--user-data-dir=".length);
  mkdirSync(profile, { recursive: true });
  let evalCount = 0;
  let cdpPort = 0;
  const server = createServer((req, res) => {
    if (req.url.startsWith("/json/new")) {
      evalCount = 0;
      res.writeHead(200, { "content-type": "application/json" });
      res.end(JSON.stringify({ webSocketDebuggerUrl: "ws://127.0.0.1:" + cdpPort + "/page" }));
      return;
    }
    res.writeHead(404);
    res.end();
  });
  server.on("upgrade", (req, socket) => {
    const key = req.headers["sec-websocket-key"];
    const accept = createHash("sha1").update(key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest("base64");
    socket.write(
      "HTTP/1.1 101 Switching Protocols\\r\\n" +
      "Upgrade: websocket\\r\\n" +
      "Connection: Upgrade\\r\\n" +
      "Sec-WebSocket-Accept: " + accept + "\\r\\n\\r\\n"
    );
    readWs(socket, (raw) => {
      const msg = JSON.parse(raw);
      let result = {};
      if (msg.method === "Page.captureScreenshot") {
        result = { data: "iVBORw0KGgo=" };
      } else if (msg.method === "Runtime.evaluate") {
        const expr = msg.params.expression;
        if (expr.includes("caney-splash") && expr.includes("innerText")) {
          evalCount++;
          result = { result: { value: evalCount === 1 ? { shown: true, text: "Loading Canoa…", app: false } : { shown: false, text: "", app: true } } };
        } else if (expr.startsWith("!document.getElementById")) {
          result = { result: { value: true } };
        } else if (expr === "window.__refused") {
          result = { result: { value: [] } };
        }
      }
      sendWs(socket, JSON.stringify({ id: msg.id, result }));
    });
  });
  server.listen(0, "127.0.0.1", () => {
    cdpPort = server.address().port;
    writeFileSync(path.join(profile, "DevToolsActivePort"), cdpPort + "\\n/devtools/browser\\n");
  });
  proc.kill = () => server.close();
  return proc;
}

globalThis.__fakeSpawn = fakeSpawn;
registerHooks({
  resolve(specifier, context, nextResolve) {
    if (specifier === "node:child_process") {
      return { shortCircuit: true, url: "fake:child_process" };
    }
    return nextResolve(specifier, context);
  },
  load(url, context, nextLoad) {
    if (url === "fake:child_process") {
      return { shortCircuit: true, format: "module", source: "export const spawn = globalThis.__fakeSpawn;" };
    }
    return nextLoad(url, context);
  },
});
`;

async function runSplash(extraEnv) {
  const work = mkdtempSync(path.join(tmpdir(), "canoa-splash-test-"));
  const web = path.join(work, "web");
  mkdirSync(web, { recursive: true });
  writeFileSync(path.join(web, "index.html"), "<!doctype html>");
  const hookUrl = `data:text/javascript;base64,${Buffer.from(hookSource, "utf8").toString("base64")}`;
  const env = { ...process.env, CANOA_E2E_BROWSER: "fake-browser", CANOA_E2E_HOST: "fake-host", CANOA_E2E_WEB: web, ...extraEnv };
  if (!("CANOA_E2E_SHOTS" in extraEnv)) delete env.CANOA_E2E_SHOTS;
  try {
    return await new Promise((resolve) => {
      const child = spawn(process.execPath, ["--import", hookUrl, splashScript], { env, stdio: ["ignore", "pipe", "pipe"] });
      let out = "";
      child.stdout.on("data", (d) => { out += d; });
      child.stderr.on("data", (d) => { out += d; });
      child.on("close", (code) => resolve({ code, out }));
    });
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

test("splash.mjs succeeds when CANOA_E2E_SHOTS is unset", async () => {
  const { code, out } = await runSplash({});
  assert.equal(code, 0, out);
  assert.match(out, /PASSED/);
});

test("splash.mjs writes screenshots when CANOA_E2E_SHOTS is set", async () => {
  const shots = mkdtempSync(path.join(tmpdir(), "canoa-splash-shots-"));
  try {
    const { code, out } = await runSplash({ CANOA_E2E_SHOTS: shots });
    assert.equal(code, 0, out);
    assert.match(out, /PASSED/);
    for (const file of ["splash_dark.png", "splash_dark_app.png", "splash_light.png", "splash_light_app.png"]) {
      assert.equal(existsSync(path.join(shots, file)), true, `missing ${file}`);
    }
  } finally {
    rmSync(shots, { recursive: true, force: true });
  }
});
