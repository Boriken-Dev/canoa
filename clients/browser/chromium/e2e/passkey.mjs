// Passkeys in a real browser, with a virtual authenticator (the DevTools WebAuthn domain) in the place of a person's device: the
// sign-in is the app's own screen (caney's `SignInScreen`, which runs `navigator.credentials` for real) and the Passkeys page is the
// portal's, whose script does the same to add one. A person signs in by password, adds a passkey on the Passkeys page after typing
// the password again, signs out, and signs in by passkey with no name typed; a device that does not verify the person is refused;
// and no page breaks the Content-Security-Policy.
//
// The portal serves from the lib test `serve_a_passkey_portal_for_a_browser` (Linux: the portal module is Unix-only; it prints the
// line this reads from CANOA_E2E_SERVING), with the loopback network where 10.0.0.0/8 is and the built app as its site:
//
//   CANOA_TEST_SITE=<flutter build web --release --csp --no-web-resources-cdn output> CANOA_TEST_SERVE_UNTIL=/tmp/stop \
//   cargo test -p canoa-host --features portal --lib serve_a_passkey_portal_for_a_browser -- --ignored --nocapture
//   CANOA_E2E_BROWSER=<msedge or chrome> CANOA_E2E_URL=http://localhost:PORT CANOA_E2E_USER=<account> \
//   CANOA_E2E_PASSWORD=<its password> [CANOA_E2E_SHOTS=<directory for screenshots>] node e2e/passkey.mjs
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";

import { appReady, control, press, seeing, seeingField, signInByPassword, startBrowser, waitFor } from "./signin_app.mjs";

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
// One tab does it all, so the virtual authenticator, which belongs to a tab, is the one the screen and the pages use.
const page = await browser.open();
// What the browser says about the page's own breaches of its policy.
const violations = [];
page.socket.addEventListener("message", (event) => {
  const message = JSON.parse(event.data);
  // A request answered 401 or 404 is logged too, and some of these are asked to see them refused: only the policy's own are counted.
  if (message.method === "Log.entryAdded" && /Content Security Policy|Refused to/i.test(message.params.entry.text)) violations.push(message.params.entry.text);
});
await page.call("Log.enable");
await page.call("WebAuthn.enable");
// A phone or a laptop's own unlocking: it holds discoverable credentials, verifies the person, and answers at once.
const { authenticatorId } = await page.call("WebAuthn.addVirtualAuthenticator", {
  options: { protocol: "ctap2", transport: "internal", hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true },
});

const where = () => page.run("location.pathname + location.search");
const text = () => page.run("document.body.innerText");
const until = (expression, what, ms = 30_000) => waitFor(what, () => page.run(expression), ms);
async function go(pathname) {
  await page.call("Page.navigate", { url: base + pathname });
  await until(`location.pathname === ${JSON.stringify(pathname.split("?")[0])} && document.readyState === 'complete'`, pathname);
}
// The sign-in screen, drawn and with its accessibility tree on.
async function screen() {
  await go("/portal/login");
  await appReady(page);
}
async function click(selector) {
  await page.run(`document.querySelector(${JSON.stringify(selector)}).click()`, { gesture: true });
}
async function fill(name, value) {
  await page.run(`(() => { const e = document.querySelector('[name=${name}]'); e.focus(); e.value = ${JSON.stringify(value)}; })()`);
}
async function shot(name) {
  if (!shots) return;
  const { data } = await page.call("Page.captureScreenshot", { format: "png" });
  writeFileSync(path.join(shots, `${name}.png`), Buffer.from(data, "base64"));
}
const mode = (width, height, dark, mobile) =>
  Promise.all([
    page.call("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile }),
    page.call("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: dark ? "dark" : "light" }] }),
  ]);
const session = () => page.run(`fetch('/portal/session').then(async (r) => r.status + ' ' + (await r.text()))`);
const signOut = async () => {
  await page.run(`fetch('/portal/logout', { method: 'POST', redirect: 'manual' }).then(() => 0)`);
  const answer = await session();
  if (!answer.startsWith("401")) throw new Error(`still signed in: ${answer}`);
};
const credentials = async () => (await page.call("WebAuthn.getCredentials", { authenticatorId })).credentials;
// The passkey method is a tab of the screen, and its button is on that tab.
const passkeySignIn = async () => {
  await press(page, "Passkey");
  await press(page, "Use a passkey");
};
const passwordSignIn = async () => {
  await screen();
  await seeingField(page, "Account");
  await signInByPassword(page, user, password);
  await until("location.pathname === '/'", "the site");
};

await check("the screen offers a passkey button beside the password fields, and the page's policy allows what it does", async () => {
  await screen();
  await seeingField(page, "Account");
  if (!(await control(page, "Passkey"))) throw new Error("no Passkey method");
  await press(page, "Passkey");
  await waitFor("the passkey button", () => control(page, "Use a passkey"), 10_000);
  const policy = await page.run(`fetch('/portal/login').then((r) => r.headers.get('content-security-policy'))`);
  if (!policy.includes("script-src 'self'") || !policy.includes("connect-src 'self'") || /script-src[^;]*'unsafe-inline'/.test(policy)) throw new Error(policy);
  await shot("login-desktop-light");
});

await check("the methods list a password and a passkey from the network the portal treats as inside", async () => {
  const methods = await (await fetch(`${base}/portal/methods`)).json();
  if (JSON.stringify(methods) !== JSON.stringify({ methods: ["password", "passkey"] })) throw new Error(JSON.stringify(methods));
});

await check("a password signs in and the Passkeys page shows none yet and asks for the password again", async () => {
  await passwordSignIn();
  await go("/portal/passkeys");
  const body = await text();
  if (!body.includes("No passkey is set up") || !body.includes("show who you are again")) throw new Error(body);
  if (await page.run("!!document.querySelector('form[data-passkey=create]')")) throw new Error("a passkey may be added with no proof");
  await shot("passkeys-ask-desktop-light");
});

await check("a passkey is added after the password is typed again, by the browser's own prompt", async () => {
  await page.run(`(() => { const form = document.querySelector('form:has([name=password])'); form.querySelector('[name=password]').value = ${JSON.stringify(password)}; })()`);
  await click("form:has([name=password]) button[type=submit]");
  await until("!!document.querySelector('form[data-passkey=create]')", "the form that adds one");
  await fill("label", "e2e laptop");
  await shot("passkeys-ready-desktop-light");
  await click("form[data-passkey=create] button[type=submit]");
  await until("document.body.innerText.includes('This passkey now signs you in.')", "the confirmation");
  const held = await credentials();
  if (held.length !== 1 || held[0].rpId !== "localhost" || !held[0].isResidentCredential) throw new Error(JSON.stringify(held));
  const body = await text();
  if (!body.includes("e2e laptop") || !body.includes("never used")) throw new Error(body);
  await shot("passkeys-added-desktop-light");
});

await check("adding another asks again, and a passkey shown again is what lets it", async () => {
  const before = await text();
  if (!before.includes("show who you are again")) throw new Error(before);
  // The ways to show it are tabs of the page, each a link: the passkey's is the one that asks the device.
  await click("a[role=tab][href*='method=passkey']");
  await until("!!document.querySelector('form[data-passkey=get]')", "the passkey tab").catch(() => {});
  if (!(await page.run("!!document.querySelector('form[data-passkey=get]')"))) throw new Error(`no passkey form: ${before.replace(/\s+/g, " ").slice(0, 400)}`);
  await click("form[data-passkey=get] button[type=submit]");
  await until("!!document.querySelector('form[data-passkey=create]')", "the form that adds one, after the passkey").catch(async (error) => {
    throw new Error(`${error.message}; at ${await where()}; status ${JSON.stringify(await page.run("document.querySelector('[data-passkey-status]')?.innerText"))}; ${(await text()).replace(/\s+/g, " ").slice(0, 300)}`);
  });
});

await check("signing out leaves no session, and the screen's passkey button signs in with no name typed", async () => {
  await signOut();
  await screen();
  await seeingField(page, "Account");
  await passkeySignIn();
  await until("location.pathname === '/'", "the site, after the passkey", 20_000);
  const answer = await session();
  if (!answer.startsWith("200") || !answer.includes(user)) throw new Error(answer);
  const held = await credentials();
  if (held[0].signCount < 1) throw new Error(`the credential was not used: ${JSON.stringify(held)}`);
});

await check("the Passkeys page then says when the passkey was used", async () => {
  await go("/portal/passkeys");
  const body = await text();
  if (!body.includes("used 20")) throw new Error(body);
});

await check("a device that does not verify the person is refused, and one that does signs in again", async () => {
  await signOut();
  await page.call("WebAuthn.setUserVerified", { authenticatorId, isUserVerified: false });
  await screen();
  await seeingField(page, "Account");
  await passkeySignIn();
  // The browser may refuse before the portal is asked (the screen says the passkey was not used) or the portal refuses its answer.
  const said = await waitFor("the refusal", async () => {
    const shown = await page.run("document.body.innerText");
    return /not used|not accepted|Sign in failed/.test(shown) ? shown : null;
  }, 20_000).catch(async () => `nothing said; screen: ${JSON.stringify(await page.run("[...document.querySelectorAll('flt-semantics')].map((n) => n.getAttribute('aria-label') || n.textContent).join('|')"))}`);
  const answer = await session();
  if (!answer.startsWith("401")) throw new Error(`signed in: ${answer}`);
  if ((await where()) !== "/portal/login") throw new Error(await where());
  results.push(`     (the unverified device was told: ${String(said).replace(/\s+/g, " ").slice(0, 120)})`);
  await page.call("WebAuthn.setUserVerified", { authenticatorId, isUserVerified: true });
  await screen();
  await seeingField(page, "Account");
  await passkeySignIn();
  await until("location.pathname === '/'", "the site, once verified", 20_000);
});

await check("removing the passkey ends the session it opened, and the screen falls back to the password", async () => {
  await go("/portal/passkeys");
  await click("form:has([value=remove]) button[type=submit]");
  await until("document.body.innerText.includes('The passkey is removed.')", "the removal");
  const answer = await session();
  if (!answer.startsWith("401")) throw new Error(`still signed in after removing the passkey that signed in: ${answer}`);
  await screen();
  await seeingField(page, "Account");
  const before = await credentials();
  if (before.length !== 1) throw new Error("the device should still hold its credential");
  await passkeySignIn();
  await seeing(page, "That passkey was not accepted.", 20_000);
  if ((await session()).startsWith("200")) throw new Error("a removed passkey signed in");
});

await check("the pages in four looks do not scroll sideways, and none broke the content security policy", async () => {
  await passwordSignIn();
  for (const [name, look] of [
    ["desktop-light", [1280, 800, false, false]],
    ["desktop-dark", [1280, 800, true, false]],
    ["phone-light", [390, 844, false, true]],
    ["phone-dark", [390, 844, true, true]],
  ]) {
    await mode(...look);
    for (const pathname of ["/portal/passkeys", "/portal/certificate"]) {
      await go(pathname);
      if (await page.run("document.documentElement.scrollWidth > document.documentElement.clientWidth")) throw new Error(`${pathname} scrolls sideways at ${name}`);
      if (pathname === "/portal/passkeys") await shot(`passkeys-${name}`);
    }
  }
  if (violations.length) throw new Error(violations.join("; "));
});

await browser.close();
if (results.some((line) => line.startsWith("FAIL"))) {
  console.log("FAILED");
  process.exit(1);
}
console.log("PASSED");
