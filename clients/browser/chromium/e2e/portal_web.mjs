// The web app against `canoa portal`, in a real browser: signing in on the app's own sign-in screen, the app's code pairing this browser's
// key through /portal/pair after the host turns it away, a session of the scripted agent, a reload that pairs nothing again, and
// signing out from the app. The page's code is app/tool/served_page.dart (a web target), the same one portal.mjs uses.
//
//   python app/tool/build_noise.py; in app/:
//   flutter build web --release --csp --no-web-resources-cdn --output <web>
//   flutter build web --release --csp --no-web-resources-cdn --base-href=/page/ -t tool/served_page.dart --output <page>
//   (the portal's `site` is <web> with <page> copied to <web>/page; its host offers an agent entry `scripted`, and the account's home
//   holds projects/app and a catalog repository)
//   CANOA_E2E_BROWSER=path/to/chrome CANOA_E2E_PORTAL=http://localhost:PORT CANOA_E2E_USER=name CANOA_E2E_PASSWORD=secret \
//   CANOA_E2E_CATALOG=git+file:///path/to/team.git!/catalog.toml?ref=main [CANOA_E2E_SHOT=<file.png>] node e2e/portal_web.mjs
//
// With CANOA_E2E_RESTART=<a command that restarts the portal> the run also restarts it while the browser is signed in; with
// CANOA_E2E_STOP_HOST=<a command that stops the account's host> it also opens the site with the host stopped (start it slowly, so that
// the page "Starting your host" can be seen).
//
// The password is read from the environment and never printed.
import { execSync, spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

import { lastCall, Session } from "./cdp.mjs";
import { appReady, press, sayingText, seeing, seeingField, signInByPassword } from "./signin_app.mjs";

const {
  CANOA_E2E_BROWSER: browser, CANOA_E2E_PORTAL: portal, CANOA_E2E_USER: user, CANOA_E2E_PASSWORD: password,
  CANOA_E2E_CATALOG: catalog, CANOA_E2E_SHOT: shot,
} = process.env;
if (!browser || !portal || !user || !password || !catalog) {
  throw new Error("set CANOA_E2E_BROWSER, CANOA_E2E_PORTAL, CANOA_E2E_USER, CANOA_E2E_PASSWORD and CANOA_E2E_CATALOG");
}
const { CANOA_E2E_RESTART: restart, CANOA_E2E_STOP_HOST: stopHost } = process.env;
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const work = mkdtempSync(path.join(tmpdir(), "canoa-portal-web-e2e-"));

const results = [];
async function check(name, run) {
  try {
    await run();
    results.push(`ok   ${name}`);
  } catch (error) {
    results.push(`FAIL ${name}: ${String(error.message).slice(0, 600)}`);
  }
  console.log(results.at(-1));
}
async function waitFor(what, test, ms = 30_000) {
  const until = Date.now() + ms;
  for (;;) {
    const value = await test();
    if (value) return value;
    if (Date.now() > until) throw new Error(`timed out waiting for ${what}`);
    await sleep(200);
  }
}

const RECORD = `window.__refused = [];
  document.addEventListener("securitypolicyviolation", (event) => window.__refused.push(event.violatedDirective + " " + event.blockedURI));`;

let chrome;
let exitCode = 1;
const watchdog = setTimeout(() => {
  console.log(`FAILED: the run took too long, at: ${lastCall()}`);
  chrome?.kill();
  process.exit(1);
}, 300_000);
try {
  const profile = path.join(work, "profile");
  chrome = spawn(browser, [
    "--headless=new", "--mute-audio", `--user-data-dir=${profile}`, "--remote-debugging-port=0", "--no-first-run", "--no-default-browser-check",
    "--window-size=1280,800", "about:blank",
  ], { stdio: "ignore" });
  const debug = await waitFor("the browser", () => {
    try {
      return readFileSync(path.join(profile, "DevToolsActivePort"), "utf8").split("\n")[0];
    } catch {
      return null;
    }
  });
  // Every request a page makes (the page's own fetches and each WebSocket handshake), as the browser sent it.
  const open = async (url) => {
    const made = await (await fetch(`http://127.0.0.1:${debug}/json/new?about:blank`, { method: "PUT" })).json();
    const page = new Session(made.webSocketDebuggerUrl);
    // A closed page is a closed tab: the browser stops loading a new one while the older tabs hold their connections open.
    const closeSocket = page.close.bind(page);
    page.close = () => {
      closeSocket();
      fetch(`http://127.0.0.1:${debug}/json/close/${made.id}`).catch(() => {});
    };
    page.requests = [];
    page.sockets = [];
    page.statuses = [];
    page.socket.addEventListener("message", (event) => {
      const message = JSON.parse(event.data);
      if (message.method === "Network.requestWillBeSent") page.requests.push(`${message.params.request.method} ${new URL(message.params.request.url).pathname}`);
      if (message.method === "Network.responseReceived") page.statuses.push(`${new URL(message.params.response.url).pathname} ${message.params.response.status}`);
      if (message.method === "Network.webSocketCreated") page.sockets.push(new URL(message.params.url).pathname);
    });
    await page.call("Page.enable");
    await page.call("Network.enable");
    await page.call("Runtime.enable");
    await page.call("Page.addScriptToEvaluateOnNewDocument", { source: RECORD });
    await page.call("Page.navigate", { url });
    return page;
  };
  const ready = (page) => waitFor("the page's code", () => page.run("Boolean(globalThis.canoaReady)").catch(() => false), 60_000).catch(async (error) => {
    throw new Error(`${error.message}; at ${await page.run("location.href").catch(() => "?")}; refused ${await page.run("window.__refused").catch(() => "?")}; log ${page.logs.join(" | ").slice(0, 800)}; requests ${page.requests.join(", ")}`);
  });
  const where = (page) => page.run("location.pathname");
  const loaded = (page, pathname) => waitFor(`${pathname}`, async () => (await where(page).catch(() => "")) === pathname);

  const first = await open(`${portal}/`);
  await check("a browser with no session is shown the app's sign-in screen on the portal's address, and nothing else of the app is served", async () => {
    await appReady(first);
    await seeingField(first, "Account");
    // The sign-in is the whole app of this page: nothing of the host's was asked, and no channel opened.
    if (first.requests.some((each) => each === "POST /portal/pair") || first.sockets.length) throw new Error(`${first.requests.join(", ")} / ${first.sockets.join(", ")}`);
  });
  await check("a wrong password is refused with the portal's words and signs nothing in", async () => {
    await signInByPassword(first, user, "not-the-password");
    await waitFor("the refusal", async () => (await sayingText(first)).includes("The account or password was not accepted."), 20_000);
    const answer = await first.run(`fetch('/portal/session').then((r) => r.status)`);
    if (answer !== 401) throw new Error(`the session answered ${answer}`);
  });
  await check("the right password signs in and lands on the app, whose cookie no script can read", async () => {
    await signInByPassword(first, user, password);
    await waitFor("the app", async () => (await first.run(`fetch('/portal/session').then((r) => r.status)`).catch(() => 0)) === 200, 60_000);
    // The page reloads at the same address as a signed-in app: the sign-in's fields are gone and the app's code is in.
    await waitFor("the app's own screen", async () => {
      try {
        return (await first.run("Boolean(document.querySelector('flutter-view, flt-glass-pane'))")) && !(await first.run("document.querySelector('input[aria-label=Account]')"));
      } catch {
        return false;
      }
    }, 60_000);
    const cookies = await first.run("document.cookie");
    if (cookies.includes("canoa")) throw new Error(`script can read ${cookies}`);
    const stored = await first.call("Network.getCookies", { urls: [portal] });
    const cookie = stored.cookies.find((each) => each.name === "__Host-canoa");
    if (!cookie || !cookie.httpOnly || !cookie.secure) throw new Error(JSON.stringify(stored.cookies.map(({ name, httpOnly, secure }) => ({ name, httpOnly, secure }))));
  });
  await check("the app starts under the portal's policy with nothing refused, and reads the host from the portal", async () => {
    await sleep(4000);
    const refused = await first.run("window.__refused");
    if (refused.length) throw new Error(`refused: ${refused.join("; ")}`);
    if (!first.requests.includes("GET /canoa.cfg")) throw new Error(first.requests.join(", "));
  });
  await check("the app's own start pairs: one refused connect, one POST /portal/pair, then the control channel", async () => {
    await waitFor("the app's pairing and control channels", () => first.requests.includes("POST /portal/pair") && first.sockets.filter((each) => each === "/portal/ws/control").length >= 2, 45_000).catch(() => {});
    const pairs = first.requests.filter((each) => each === "POST /portal/pair").length;
    const controls = first.sockets.filter((each) => each === "/portal/ws/control").length;
    if (pairs !== 1 || controls < 2) throw new Error(`pairs ${pairs}, control channels ${controls}: posts [${first.requests.filter((each) => each.startsWith("POST")).join(", ")}], sockets [${first.sockets.join(", ")}]`);
    const lines = first.logs.filter((line) => line.startsWith("error") || line.startsWith("exception"));
    if (lines.length) throw new Error(lines.join("; ").slice(0, 400));
  });

  // The page's code runs in the same browser, so it carries the same cookie. The key is already paired by the app's start.
  const page = await open(`${portal}/page/index.html`);
  await ready(page);
  const options = JSON.stringify({ entry: "scripted", catalog, overlay: "docs-tools" });
  let report;
  await check("a session of the scripted agent through the portal's relay, with folders, an upload, canoa.cfg and an overlay", async () => {
    report = JSON.parse(await page.run(`canoaFirst(${JSON.stringify(options)})`));
    if (!report.ok || !report.reachable) throw new Error(JSON.stringify({ ...report, catalogs: undefined }).slice(0, 900));
    if (!report.sources.includes("scripted")) throw new Error(`sources ${JSON.stringify(report.sources)}`);
    if (!report.answer) throw new Error("the agent did not answer");
    if (!report.upload.path || report.upload.size !== 19) throw new Error(JSON.stringify(report.upload));
    if (JSON.stringify(report.previewAdded) !== '["overlay.cfg"]') throw new Error(JSON.stringify(report.previewAdded));
  });
  await check("none of it asked the portal to pair again", async () => {
    const pairs = page.requests.filter((each) => each === "POST /portal/pair").length;
    if (pairs !== 0) throw new Error(`pairs ${pairs}`);
  });
  page.close();

  const again = await open(`${portal}/page/index.html`);
  await ready(again);
  await check("after a reload the key is still paired: the host's list and the session reopen with no pairing", async () => {
    const second = JSON.parse(await again.run(`canoaSecond(${JSON.stringify(JSON.stringify({ session: report.session, overlay: "docs-tools" }))})`));
    if (!second.ok || !second.found || second.reopened !== report.session) throw new Error(JSON.stringify(second).slice(0, 600));
    const pairs = again.requests.filter((each) => each === "POST /portal/pair").length;
    if (pairs !== 0) throw new Error(`pairs ${pairs}`);
    if (again.sockets.length === 0) throw new Error("no channel was opened");
  });
  again.close();

  // The portal's own restart, with this browser signed in and its app open: the sessions are in the portal's database, so nobody is
  // signed out, and a page loaded afterwards is the app of the same account with no new pairing (the key is the person's own).
  // CANOA_E2E_RESTART is the command that restarts the portal and returns once it has been asked to.
  if (restart) {
    await check("a restart of the portal signs nobody out: the session stands and a page loaded after it is the app, signed in, with no pairing", async () => {
      const before = await first.run(`fetch('/portal/session').then(async (r) => r.status + ' ' + (await r.text()))`);
      if (!before.startsWith("200 ")) throw new Error(`before: ${before}`);
      execSync(restart, { stdio: "ignore" });
      const after = await waitFor("the portal's answer", async () => {
        const answer = await first.run(`fetch('/portal/session').then(async (r) => r.status + ' ' + (await r.text()))`).catch(() => null);
        return answer;
      }, 30_000);
      if (after !== before) throw new Error(`before ${before}, after ${after}`);
      const later = await open(`${portal}/`);
      await appReady(later);
      await seeing(later, `Signed in as ${user}`, 40_000);
      if (later.requests.includes("POST /portal/pair")) throw new Error("the key was paired again");
      if (await later.run("!!document.querySelector('input[aria-label=Account]')")) throw new Error("the sign-in screen is back");
      const index = await later.run(`fetch('/canoa.cfg').then((r) => r.status)`);
      if (index !== 200) throw new Error(`/canoa.cfg answered ${index}`);
      later.close();
    });
    // The page that was open across the restart: said, not judged (its channel ended with the portal's process).
    console.log(`  the app left open across the restart is at ${await first.run("location.pathname").catch(() => "?")}, sign-in fields: ${await first.run("document.querySelectorAll(\"input[aria-label=Account]\").length").catch(() => "?")}`);
  }

  // A host that is not running: the page a person who opens the site meets is "Starting your host", which gives way to the app in place.
  // CANOA_E2E_STOP_HOST stops this account's host; its start is slowed by the run so that the page can be seen.
  if (stopHost) {
    await check("with the host stopped the app says 'Starting your host' and then shows the app, with no reload", async () => {
      execSync(stopHost, { stdio: "ignore" });
      const stopped = await open(`${portal}/`);
      const seen = new Set(); const began = Date.now(); const timeline = [];
      for (let i = 0; i < 240 && !seen.has(`Signed in as ${user}`); i++) {
        await stopped.run("document.querySelector('flt-semantics-placeholder')?.click()", { gesture: true }).catch(() => {});
        for (const line of await sayingText(stopped).then((t) => t.split("\n")).catch(() => [])) if (!seen.has(line) && timeline.length < 12) { seen.add(line); timeline.push(`${Math.round((Date.now() - began) / 1000)}s ${line.slice(0, 40)}`); } else seen.add(line);
        await sleep(250);
      }
      console.log(`  while the host started the page said (first sight of each line): ${timeline.join(" | ")}; statuses ${stopped.statuses.filter((each) => each.startsWith("/canoa.cfg")).join(", ")}`);
      if (!seen.has("Starting your host")) throw new Error("the page never said it was starting the host");
      if (!seen.has(`Signed in as ${user}`)) throw new Error("the app did not come up in place");
      const loads = stopped.requests.filter((each) => each === "GET /").length;
      if (loads !== 1) throw new Error(`the page was loaded ${loads} times: ${stopped.requests.join(", ")}`);
      if (await stopped.run("!!document.querySelector('input[aria-label=Account]')")) throw new Error("the sign-in screen showed");
      stopped.close();
    });
  }

  // The app again: the signed-in account and Sign out, read from Flutter's accessibility tree.
  const app = await open(`${portal}/`);
  await appReady(app);
  await check("the app shows the signed-in account, whose menu has a Sign out", async () => {
    await seeing(app, `Signed in as ${user}`, 30_000);
    if (app.requests.includes("POST /portal/pair")) throw new Error("a reload paired again");
    await press(app, `Signed in as ${user}`);
    await seeing(app, "Sign out", 10_000);
  });
  if (shot) {
    const { data } = await app.call("Page.captureScreenshot", { format: "png" });
    writeFileSync(shot, Buffer.from(data, "base64"));
  }
  await check("Sign out ends the session: the browser is sent to sign in and the host is no longer reachable", async () => {
    // A real click on the entry of the account menu, as a person makes it: Flutter reads pointer events, not a DOM click.
    await press(app, "Sign out");
    await loaded(app, "/portal/login").catch(async () => {
      throw new Error(`still at ${await where(app)} after the click; requests ${app.requests.slice(-6).join(", ")}`);
    });
    if (!app.requests.includes("POST /portal/logout")) throw new Error(app.requests.join(", "));
    // The sign-in page's own policy allows no fetch, so the index is asked for as a navigation.
    const index = await open(`${portal}/canoa.cfg`);
    await waitFor("the answer", () => index.statuses.some((each) => each.startsWith("/canoa.cfg")));
    if (!index.statuses.includes("/canoa.cfg 401")) throw new Error(`/canoa.cfg answered ${index.statuses.join(", ")}`);
    index.close();
    const cookies = (await app.call("Network.getCookies", { urls: [portal] })).cookies.filter((each) => each.name === "__Host-canoa");
    if (cookies.length) throw new Error("the cookie is still there");
  });
  await check("a page opened after sign-out has no session, and the relay refuses its channel", async () => {
    // The portal serves its static files to anyone: what it holds back is the session and the host's relay.
    const out = await open(`${portal}/page/index.html`);
    await loaded(out, "/page/index.html");
    const session = await out.run(`fetch('/portal/session').then((r) => r.status)`);
    if (session !== 401) throw new Error(`the session answered ${session}`);
    const refused = await out.run(`new Promise((resolve) => { const socket = new WebSocket(location.origin.replace('http', 'ws') + '/portal/ws/control'); socket.onopen = () => resolve('open'); socket.onerror = () => resolve('refused'); })`);
    if (refused !== "refused") throw new Error(`channel ${refused}`);
    out.close();
  });
  app.close();
  first.close();

  exitCode = results.every((line) => line.startsWith("ok")) ? 0 : 1;
} catch (error) {
  console.log(`FAILED: ${error.stack ?? error.message}`);
} finally {
  clearTimeout(watchdog);
  chrome?.kill();
  await sleep(1500);
  rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
}
console.log(exitCode === 0 ? "PASSED" : "FAILED");
process.exit(exitCode);
