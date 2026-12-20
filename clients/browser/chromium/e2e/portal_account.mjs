// The portal's own pages are reachable from the app it serves, in a real browser: the browser signs in on the app's own sign-in
// screen, the app's code (app/tool/signin_page.dart, a web target served at /page/) reads what `GET /portal/account` says the
// signed-in person may open, opens the one-time code page in the same tab, and the portal's pages link to each other and back to
// the app. A signed-out browser is told nothing.
//
// The portal serves from the lib test `serve_the_account_pages_for_a_browser` (Linux: the portal module is Unix-only; it prints the
// line this reads from CANOA_E2E_SERVING) with the app built into the folder it is given and the page built into its `page` folder:
//
//   python app/tool/build_noise.py; in app/:
//   flutter build web --release --csp --no-web-resources-cdn --output <site>
//   flutter build web --release --csp --no-web-resources-cdn --base-href=/page/ -t tool/signin_page.dart --output <site>/page
//   CANOA_TEST_SITE=<site> CANOA_TEST_SERVE_UNTIL=/tmp/stop cargo test -p canoa-host --features portal --lib serve_the_account_pages_for_a_browser -- --ignored --nocapture
//   CANOA_E2E_BROWSER=<msedge or chrome> CANOA_E2E_URL=http://localhost:PORT CANOA_E2E_USER=<account> \
//   CANOA_E2E_PASSWORD=<its password> [CANOA_E2E_SHOTS=<directory for screenshots>] node e2e/portal_account.mjs
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";

import { appReady, fields, seeingField, signInByPassword, startBrowser, waitFor } from "./signin_app.mjs";

const need = (name) => {
  const value = process.env[name];
  if (!value) throw new Error(`set ${name}`);
  return value;
};
const executable = need("CANOA_E2E_BROWSER");
const base = need("CANOA_E2E_URL");
const password = need("CANOA_E2E_PASSWORD");
const user = need("CANOA_E2E_USER");
const shots = process.env.CANOA_E2E_SHOTS;
if (shots) mkdirSync(shots, { recursive: true });

const results = [];
async function check(name, run) {
  try {
    await run();
    results.push(`ok   ${name}`);
  } catch (error) {
    results.push(`FAIL ${name}: ${error.message}`);
  }
  console.log(results.at(-1));
}

const browser = await startBrowser(executable);
const page = await browser.open();
const violations = [];
page.socket.addEventListener("message", (event) => {
  const message = JSON.parse(event.data);
  if (message.method === "Log.entryAdded" && /Content Security Policy/i.test(message.params.entry.text)) violations.push(message.params.entry.text);
});
await page.call("Log.enable");

const text = () => page.run("document.body.innerText");
const where = () => page.run("location.pathname");
const until = (expression, what, ms = 30_000) => waitFor(what, () => page.run(expression), ms);
async function go(pathname) {
  await page.call("Page.navigate", { url: base + pathname });
  await until(`location.pathname === ${JSON.stringify(pathname.split("?")[0])} && document.readyState === 'complete'`, pathname);
}
async function click(selector) {
  await page.run(`document.querySelector(${JSON.stringify(selector)}).click()`, { gesture: true });
}
async function shot(name) {
  if (!shots) return;
  const { data } = await page.call("Page.captureScreenshot", { format: "png" });
  writeFileSync(path.join(shots, `${name}.png`), Buffer.from(data, "base64"));
}
const links = () => page.run("[...document.querySelectorAll('nav.pages a, a')].map((a) => a.getAttribute('href'))");
// The app's page, asked for what its Sign-in page lists.
const account = async () => {
  await until("window.canoaReady === true", "the app's page");
  return JSON.parse(await page.run("canoaSigninAccount()"));
};

await check("a browser with no session is not told what its person may open, and is shown the app's sign-in", async () => {
  const answer = await fetch(`${base}/portal/account`);
  if (answer.status !== 401) throw new Error(`status ${answer.status}`);
  const site = await fetch(`${base}/`, { redirect: "manual" });
  const body = await site.text();
  if (site.status !== 200 || !body.includes("flutter_bootstrap.js")) throw new Error(`the site answered ${site.status} to a signed-out browser`);
  await go("/portal/login");
  await appReady(page);
  await seeingField(page, "Account");
});

await check("a password signs in on the app's screen and the app's page lists the code, the certificate and sign out as the portal says", async () => {
  await signInByPassword(page, user, password);
  await until("location.pathname === '/'", "the site");
  await go("/page/index.html");
  const listed = await account();
  if (listed.error) throw new Error(JSON.stringify(listed));
  if (listed.user !== user) throw new Error(JSON.stringify(listed));
  if (listed.code.path !== "/portal/factor" || !listed.code.allowed || listed.codeSetUp) throw new Error(JSON.stringify(listed.code));
  if (listed.passkeys.path !== undefined) throw new Error(`a portal with no passkey provider listed passkeys: ${JSON.stringify(listed.passkeys)}`);
  if (listed.certificate.path !== "/portal/certificate") throw new Error(JSON.stringify(listed.certificate));
  await shot("app");
});

await check("the app opens the code page in the same tab, and it offers to set a code up", async () => {
  await page.run("canoaSigninOpen('code')");
  await until("location.pathname === '/portal/factor'", "the code page");
  await until("document.readyState === 'complete'", "the code page's load");
  const body = await text();
  if (!body.includes("No code is set up") || !body.includes("show who you are again")) throw new Error(body);
  await shot("factor");
});

await check("the code page links to the certificate page and back to the app, and not to itself", async () => {
  const hrefs = await links();
  if (!hrefs.includes("/portal/certificate") || !hrefs.includes("/")) throw new Error(JSON.stringify(hrefs));
  if (hrefs.includes("/portal/factor")) throw new Error(`the page links to itself: ${JSON.stringify(hrefs)}`);
});

await check("the certificate page links to the code page, and the link opens it", async () => {
  await click("nav.pages a[href='/portal/certificate']");
  await until("location.pathname === '/portal/certificate' && document.readyState === 'complete'", "the certificate page");
  const hrefs = await links();
  if (!hrefs.includes("/portal/factor") || !hrefs.includes("/")) throw new Error(JSON.stringify(hrefs));
  await click("nav.pages a[href='/portal/factor']");
  await until("location.pathname === '/portal/factor' && document.readyState === 'complete'", "the code page again");
});

await check("Continue returns to the app, signed in: it does not ask for the sign-in again", async () => {
  await click("nav.pages a[href='/']");
  await until("location.pathname === '/'", "the app");
  await appReady(page);
  const asked = await page.run(`fetch('/portal/session').then((r) => r.status)`);
  if (asked !== 200) throw new Error(`the session answered ${asked}`);
  const names = await fields(page);
  if (names.includes("Account") || names.includes("Password")) throw new Error(`the sign-in is asked again: ${names}`);
});

await check("signing out from the app's session leaves the app's question unanswered", async () => {
  await page.run(`fetch('/portal/logout', { method: 'POST', redirect: 'manual' }).then(() => 0)`);
  const status = await page.run(`fetch('/portal/account').then((r) => r.status)`);
  if (status !== 401) throw new Error(`status ${status}`);
});

await check("no page broke the content security policy", async () => {
  if (violations.length) throw new Error(violations.join("; "));
});

await browser.close();
if (results.some((line) => line.startsWith("FAIL"))) {
  console.log("FAILED");
  process.exit(1);
}
console.log("PASSED");
