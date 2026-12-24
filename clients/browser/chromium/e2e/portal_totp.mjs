// The portal's sign-in in a real browser, on the app's own screen (caney's `SignInScreen`, which the portal serves at /portal/login
// to anyone): the first step's fields and the words a password manager reads from them; a password alone asking for a code, and the
// button that opens the page to set one up; setting a code up on that page and signing in with it; a wrong code, a recovery code
// that works once, and starting over; and the old page's routes, which answer the app.
//
// The portal serves from the lib test `serve_for_a_browser` (Linux: the portal module is Unix-only; the test prints the line this
// reads from CANOA_E2E_SERVING), with the app built into the folder it serves:
//
//   python app/tool/build_noise.py; in app/: flutter build web --release --csp --no-web-resources-cdn --output <site>
//   CANOA_TEST_SITE=<site> CANOA_TEST_SERVE_UNTIL=/tmp/stop cargo test -p canoa-host --features portal --lib serve_for_a_browser -- --ignored --nocapture
//   CANOA_E2E_BROWSER=<msedge or chrome> CANOA_E2E_URL=http://localhost:PORT CANOA_E2E_USER=<account> \
//   CANOA_E2E_PASSWORD=<its password> [CANOA_E2E_SHOTS=<directory>] node e2e/portal_totp.mjs
//
// With CANOA_E2E_RESTART=<a command that restarts the portal> the run also restarts it between the password and the code.
//
// The page's own text is read from Flutter's accessibility tree and typed through its inputs (e2e/signin_app.mjs). The codes are
// computed here from the secret the setup page shows, as an authenticator app does (RFC 6238).
import { execSync } from "node:child_process";
import { createHmac } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";

import {
  appReady, autofillInputs, control, fields, notSeeing, press, seeing, seeingField, signInByPassword, sleep, startBrowser, submitCode, typeInto, waitFor,
} from "./signin_app.mjs";

const need = (name) => {
  const value = process.env[name];
  if (!value) throw new Error(`set ${name}`);
  return value;
};
const executable = need("CANOA_E2E_BROWSER");
const base = need("CANOA_E2E_URL");
const user = need("CANOA_E2E_USER");
const password = need("CANOA_E2E_PASSWORD");
const shots = process.env.CANOA_E2E_SHOTS;
if (shots) mkdirSync(shots, { recursive: true });

const browser = await startBrowser(executable);
const opened = [];
const openTab = browser.open.bind(browser);
browser.open = async (...args) => {
  const tab = await openTab(...args);
  opened.push(tab);
  return tab;
};
const results = [];
async function check(name, run) {
  try {
    // Each check starts with no cookies: a pending sign-in left by the one before would show its second step.
    const clean = await browser.open();
    await clean.call("Network.clearBrowserCookies");
    clean.close();
    await run();
    results.push(`ok   ${name}`);
  } catch (error) {
    results.push(`FAIL ${name}: ${String(error.message).slice(0, 700)}`);
  }
  console.log(results.at(-1));
  // A tab left open holds the portal's connections, and the browser then stops loading the next one: each check ends with its tabs closed.
  for (const each of opened.splice(0)) each.close();
}

const base32 = (text) => {
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
  let bits = 0;
  let value = 0;
  const out = [];
  for (const c of text.replace(/=+$/, "")) {
    value = (value << 5) | alphabet.indexOf(c);
    bits += 5;
    if (bits >= 8) {
      out.push((value >>> (bits - 8)) & 255);
      bits -= 8;
    }
  }
  return Buffer.from(out);
};
// The code for the thirty-second step `ahead` steps from now. A code is accepted once, and only later than the last one used.
let usedStep = -1;
const code = (secret, ahead) => {
  const counter = Buffer.alloc(8);
  const step = Math.floor(Date.now() / 30000) + ahead;
  usedStep = Math.max(usedStep, step);
  counter.writeBigUInt64BE(BigInt(step));
  const digest = createHmac("sha1", base32(secret)).update(counter).digest();
  const offset = digest[19] & 15;
  const number = ((digest[offset] & 127) << 24) | (digest[offset + 1] << 16) | (digest[offset + 2] << 8) | digest[offset + 3];
  return String(number % 1000000).padStart(6, "0");
};

const shot = async (page, name) => {
  if (!shots) return;
  const { data } = await page.call("Page.captureScreenshot", { format: "png" });
  writeFileSync(path.join(shots, `${name}.png`), Buffer.from(data, "base64"));
};
const signedInAs = (page) => page.run(`fetch('/portal/session').then(async (r) => r.status + ' ' + (await r.text()))`);
const signOut = (page) => page.call("Network.clearBrowserCookies");
const where = (page) => page.run("location.pathname");

// The sign-in screen, opened on a new tab and ready.
const screen = async (viewport) => {
  const page = await browser.open(`${base}/portal/login`, { viewport });
  await appReady(page);
  return page;
};
// The password step done on a screen: the pending sign-in's second step shows.
const passwordStep = async (page) => {
  await seeingField(page, "Account");
  await signInByPassword(page, user, password);
  await waitFor("the second step", async () => (await fields(page)).includes("Code") || (await fields(page)).includes("Recovery code"), 20_000);
};

let secret;
let recovery;
const watchdog = setTimeout(() => {
  console.log("FAILED: the run took too long");
  process.exit(1);
}, 280_000);

try {
  await check("the old page's routes answer the app: /portal/login is its shell, the old stylesheet and script are not served", async () => {
    const page = await browser.open(`${base}/portal/pages.css`);
    await sleep(500);
    const shell = await page.run(`fetch('/portal/login').then(async (r) => ({ status: r.status, type: r.headers.get('content-type'), body: await r.text(), policy: r.headers.get('content-security-policy') }))`);
    if (shell.status !== 200 || !shell.type.startsWith("text/html")) throw new Error(`/portal/login: ${shell.status} ${shell.type}`);
    if (!shell.body.includes("flutter_bootstrap.js") || shell.body.includes("<form")) throw new Error("/portal/login is not the app's shell");
    // The app draws with inline styles, so the style source allows them; no script may be inline.
    const scripts = (shell.policy ?? "").split(";").map((part) => part.trim()).find((part) => part.startsWith("script-src")) ?? "";
    if (!scripts || scripts.includes("'unsafe-inline'") || scripts.includes("'unsafe-eval'")) throw new Error(`policy ${shell.policy}`);
    for (const old of ["/portal/login.css", "/portal/login.js"]) {
      const answer = await page.run(`fetch(${JSON.stringify(old)}).then(async (r) => ({ status: r.status, type: r.headers.get('content-type') || '' }))`);
      console.log(`  ${old} answers ${answer.status} ${answer.type}`);
      if (answer.status === 200 && /css|javascript/.test(answer.type)) throw new Error(`${old} is still served: ${answer.type}`);
    }
    // The site's own address is the app too, and with nobody signed in it draws the sign-in in place.
    const root = await page.run(`fetch('/').then(async (r) => ({ status: r.status, type: r.headers.get('content-type'), body: await r.text() }))`);
    if (root.status !== 200 || !root.body.includes("flutter_bootstrap.js")) throw new Error(`/ answers ${root.status} ${root.type}`);
    const home = await browser.open(`${base}/`);
    await appReady(home);
    await seeingField(home, "Account");
    if ((await where(home)) !== "/") throw new Error(`the page moved to ${await where(home)}`);
  });

  await check("a browser with no session sees the app's sign-in on the portal's address, whole and with the page's policy unbroken", async () => {
    const page = await screen();
    await seeing(page, "Sign in");
    const names = await fields(page);
    if (names.join() !== "Account,Password") throw new Error(`fields ${names}`);
    const refused = await page.run("window.__refused");
    if (refused.length) throw new Error(`refused: ${refused.join("; ")}`);
    const broken = page.logs.filter((line) => line.startsWith("error") || line.startsWith("exception"));
    if (broken.length) throw new Error(`the page logged: ${broken.join("; ").slice(0, 400)}`);
    if (await page.run("document.documentElement.scrollWidth > document.documentElement.clientWidth")) throw new Error("scrolls sideways");
    await shot(page, "signin-desktop");
    const phone = await browser.open(`${base}/portal/login`, { viewport: { width: 390, height: 844, mobile: true } });
    await appReady(phone);
    await seeingField(phone, "Account");
    await shot(phone, "signin-phone");
  });

  await check("a password manager's fields are in the page: autocomplete=username and current-password on the first step", async () => {
    const twin = await screen();
    await seeingField(twin, "Account");
    const plain = await browser.open(`${base}/portal/login`);
    const found = await autofillInputs(twin, plain, ["Account", "Password"]);
    for (const label of ["Account", "Password"]) {
      if (!found[label].words.includes("username:text") || !found[label].words.includes("current-password:password")) throw new Error(JSON.stringify(found[label].words));
      if (!found[label].atCentre("username") || !found[label].atCentre("current-password")) throw new Error(`not at the ${label} field: ${JSON.stringify(found[label].inputs)}`);
    }
  });

  await check("a password alone asks for a code, offers to set one up when none is, and does not ask for the password again", async () => {
    const page = await screen();
    await passwordStep(page);
    await seeing(page, "This account needs a code set up before it can sign in.");
    if (!(await control(page, "Set one up"))) throw new Error("no Set one up button");
    const names = await fields(page);
    if (names.includes("Password") || names.includes("Account")) throw new Error(`asks again: ${names}`);
    if (!(await control(page, "Start again"))) throw new Error("no Start again");
    await shot(page, "next-step-no-code");
    await signOut(page);
  });

  await check("a code's field carries autocomplete=one-time-code for a password manager", async () => {
    const first = await screen();
    await passwordStep(first);
    first.close();
    const twin = await screen();
    await waitFor("the code field", async () => (await fields(twin)).includes("Code"), 20_000);
    const plain = await browser.open(`${base}/portal/login`);
    const found = await autofillInputs(twin, plain, ["Code"]);
    if (!found.Code.words.some((word) => word.startsWith("one-time-code"))) throw new Error(JSON.stringify(found.Code.words));
    if (!found.Code.atCentre("one-time-code")) throw new Error(`not at the Code field: ${JSON.stringify(found.Code.inputs)}`);
    await signOut(twin);
  });

  await check("Set one up opens the setup page, which shows the link, a QR code and recovery codes, and the first code signs in", async () => {
    const page = await screen();
    await passwordStep(page);
    await press(page, "Set one up");
    await waitFor("the factor page", async () => (await where(page)) === "/portal/factor", 20_000);
    await waitFor("the page's button", () => page.run("!!document.querySelector('form:has([value=begin]) button')"), 15_000);
    await page.run("document.querySelector('form:has([value=begin]) button').click()", { gesture: true });
    await waitFor("the QR code", () => page.run("!!document.querySelector('svg.qr')"), 15_000);
    const body = await page.run("document.body.innerText");
    const link = body.match(/otpauth:\/\/totp\/[^\s]+/)?.[0];
    if (!link) throw new Error(body);
    secret = new URL(link).searchParams.get("secret");
    recovery = await page.run("[...document.querySelectorAll('.codes li')].map((e) => e.innerText)");
    if (recovery.length !== 10) throw new Error(`${recovery.length} recovery codes`);
    if (await page.run("!!document.querySelector('script')")) throw new Error("a script on the setup page");
    await page.run(`(() => { const e = document.querySelector('#code'); e.focus(); e.value = ${JSON.stringify(code(secret, 0))}; })()`);
    await page.run("document.querySelector('form:has([value=confirm]) button').click()", { gesture: true });
    await waitFor("the site", async () => (await where(page)) === "/", 20_000);
    const answer = await signedInAs(page);
    if (!answer.startsWith("200") || !answer.includes(user)) throw new Error(answer);
    await signOut(page);
  });

  await check("a wrong code is refused with the screen still asking, and the right one signs in", async () => {
    const page = await screen();
    await passwordStep(page);
    await notSeeing(page, "needs a code set up");
    await shot(page, "next-step");
    await submitCode(page, "Code", "000000");
    await seeing(page, "That code was not accepted.");
    if (!(await fields(page)).includes("Code")) throw new Error("the code field went");
    await shot(page, "code-refused");
    await submitCode(page, "Code", code(secret, 1));
    await waitFor("the site", async () => (await where(page)) === "/", 20_000);
    const answer = await signedInAs(page);
    if (!answer.startsWith("200") || !answer.includes(user)) throw new Error(answer);
    await signOut(page);
  });

  await check("a recovery code signs in once", async () => {
    for (const [round, expected] of [[0, "site"], [1, "refused"]]) {
      const page = await screen();
      await passwordStep(page);
      await press(page, "Recovery code");
      await waitFor("the recovery field", async () => (await fields(page)).includes("Recovery code"), 10_000);
      await submitCode(page, "Recovery code", recovery[0]);
      if (expected === "site") {
        await waitFor("the site", async () => (await where(page)) === "/", 20_000);
        await signOut(page);
      } else {
        await seeing(page, "That recovery code was not accepted.");
        await signOut(page);
      }
      console.log(`  round ${round}: ${expected}`);
    }
  });

  // The portal keeps a sign-in that waits for its code in memory (docs/portal.md, "Second step"): a restart ends it, and the person
  // starts over from the password. CANOA_E2E_RESTART is the command that restarts the portal.
  if (process.env.CANOA_E2E_RESTART) {
    const methods = (page) => page.run(`fetch('/portal/methods').then(async (r) => r.status + ' ' + (await r.text()))`);
    await check("a restart of the portal ends a sign-in waiting for its code: the screen starts over, a code sent for it is refused, and a new sign-in goes through", async () => {
      const waiting = await screen();
      await passwordStep(waiting);
      const before = await methods(waiting);
      if (!before.includes('"step":"next"')) throw new Error(`before the restart: ${before}`);
      execSync(process.env.CANOA_E2E_RESTART, { stdio: "ignore" });
      const after = await waitFor("the portal's answer", () => methods(waiting).catch(() => null), 30_000);
      if (after.includes('"step"') || !after.startsWith("200 ") || !after.includes("password")) throw new Error(`after the restart: ${after}`);
      // The screen that was waiting for a code posts one: nothing waits for it, so the first step is what the portal offers, and a code is not a method it offers (403, before anything is asked or counted).
      const sent = await waiting.run(`fetch('/portal/login', { method: 'POST', headers: { 'Content-Type': 'application/x-www-form-urlencoded' }, body: 'method=totp&code=${code(secret, 0)}' }).then((r) => r.status + ' ' + r.headers.get('portal-refusal') + ' ' + document.cookie.length)`);
      console.log(`  a code posted after the restart answered: ${sent}`);
      if (!sent.startsWith("403 method-not-offered")) throw new Error(`a code posted after the restart: ${sent}`);
      // A page loaded now starts at the first step, and signing in again, with the next code, goes through.
      const again = await screen();
      await seeingField(again, "Account");
      if ((await fields(again)).join() !== "Account,Password") throw new Error(`fields ${await fields(again)}`);
      await passwordStep(again);
      while (Math.floor(Date.now() / 30000) <= usedStep) await sleep(1000);
      await submitCode(again, "Code", code(secret, 0));
      await waitFor("the site", async () => (await where(again)) === "/", 20_000);
      const answer = await signedInAs(again);
      if (!answer.startsWith("200") || !answer.includes(user)) throw new Error(answer);
      await signOut(again);
    });
  }

  await check("Start again goes back to the first step and the code field is gone", async () => {
    const page = await screen();
    await passwordStep(page);
    await press(page, "Start again");
    await waitFor("the first step", async () => (await fields(page)).join() === "Account,Password", 15_000);
    await signOut(page);
  });
} catch (error) {
  results.push(`FAIL run: ${error.stack ?? error.message}`);
  console.log(results.at(-1));
} finally {
  clearTimeout(watchdog);
  await browser.close();
}

console.log(results.some((line) => line.startsWith("FAIL")) ? "FAILED" : "PASSED");
process.exit(results.some((line) => line.startsWith("FAIL")) ? 1 : 0);
