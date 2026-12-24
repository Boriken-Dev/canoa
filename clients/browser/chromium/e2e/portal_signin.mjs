// The portal's sign-in in a real browser, on the app's own screen (caney's `SignInFlow`, which the portal serves at /portal/login
// to anyone): the password fields, the certificate method, a refused certificate, a 429 counting down, enrolling a certificate on the
// portal's own page, and screenshots of the screen at desktop and phone width, light and dark.
//
// The portal runs elsewhere (a Linux machine with accounts and a test certificate setup, serving the built app as its site) behind a
// front that stands in for the proxy; the browser sets the header the real proxy would, so the certificate method is exercised end to
// end:
//
//   CANOA_E2E_BROWSER=<msedge or chrome> CANOA_E2E_URL=http://localhost:PORT \
//   CANOA_E2E_USER=<account> CANOA_E2E_PASSWORD=<its password> CANOA_E2E_OTHER_USER=<a second account> \
//   CANOA_E2E_TRUSTED=<file with a trusted certificate as base64 DER> CANOA_E2E_UNTRUSTED=<file with an unknown one for the same account> \
//   [CANOA_E2E_EXPIRED=<file with an expired certificate as base64 DER>] \
//   CANOA_E2E_SHOTS=<directory for screenshots> node e2e/portal_signin.mjs
//
// The trusted certificate is accepted by the portal's provider as it stands; the untrusted one is accepted only after the account
// enrols it, which the run does and then undoes.
//
// With CANOA_E2E_OUTSIDE=<an address outside 10.0.0.0/8> the portal runs the sign-in policy "a password only from 10.0.0.0/8, a
// certificate from anywhere" (docs/portal.md) behind a front that takes the browser's address from the X-Test-Address header
// (e2e/portal_front.py, whose default is 10.1.2.3), and the run also checks what the screen offers, and what a session does, once
// the browser is outside.
//
// A password sign-in that carries a certificate to enrol is answered `200` with `Portal-Offer: certificate`: the app asks, on its own
// screen, whether to use the certificate ("Use this certificate" opens `/portal/certificate`, "Continue without it" goes on to the site),
// and the run walks both.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

import {
  appReady, autofillInputs, control, fields, press, sayingText, seeing, seeingField, signInByPassword, sleep, startBrowser, waitFor,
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
const other = need("CANOA_E2E_OTHER_USER");
const trusted = readFileSync(need("CANOA_E2E_TRUSTED"), "utf8").trim();
const untrusted = readFileSync(need("CANOA_E2E_UNTRUSTED"), "utf8").trim();
const shots = need("CANOA_E2E_SHOTS");
const outside = process.env.CANOA_E2E_OUTSIDE;
mkdirSync(shots, { recursive: true });

const results = [];
async function check(name, run) {
  try {
    await run();
    results.push(`ok   ${name}`);
  } catch (error) {
    results.push(`FAIL ${name}: ${error.message}\n     last answers: ${page.statuses.filter((status) => status.startsWith("/portal/")).slice(-6).join(", ")}`);
    await signOut().catch(() => {});
  }
  console.log(results.at(-1));
}

const browser = await startBrowser(executable);
// One tab, so the headers set for it reach every request of the screen and of the pages.
const page = await browser.open();
await page.call("Log.enable").catch(() => {});

const mode = async ({ width, height, dark, mobile }) => {
  await page.call("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile });
  await page.call("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: dark ? "dark" : "light" }] });
};
// Where the front says the browser is: unset is the front's own default, inside 10.0.0.0/8.
let at;
const header = (cert) =>
  page.call("Network.setExtraHTTPHeaders", { headers: { ...(cert ? { "X-Client-Cert": cert } : {}), ...(at ? { "X-Test-Address": at } : {}) } });
const text = () => page.run("document.body.innerText");
const until = (expression, what, ms = 30_000) => waitFor(what, () => page.run(expression), ms);
async function go(pathname) {
  const { loaderId } = await page.call("Page.navigate", { url: base + pathname });
  await waitFor(pathname, async () => {
    const { frameTree } = await page.call("Page.getFrameTree");
    return frameTree.frame.loaderId === loaderId && await page.run(`location.pathname === ${JSON.stringify(pathname.split("?")[0])} && document.readyState === 'complete'`);
  });
}
// The sign-in screen, drawn and with its accessibility tree on.
async function screen() {
  await go("/portal/login");
  await appReady(page);
}
async function click(selector) {
  await page.run(`document.querySelector(${JSON.stringify(selector)}).click()`, { gesture: true });
}
async function shot(name) {
  const { data } = await page.call("Page.captureScreenshot", { format: "png" });
  writeFileSync(path.join(shots, `${name}.png`), Buffer.from(data, "base64"));
}
const signedIn = () => waitFor("the signed-in page and session", async () => {
  const answer = await page.run(`location.pathname === '/' && document.readyState === 'complete' && fetch('/portal/session').then(async (r) => r.status + ' ' + (await r.text()))`);
  return typeof answer === "string" && answer.startsWith("200 ") ? answer : null;
});
const signOut = async () => {
  await page.call("Network.clearBrowserCookies");
};
async function fill(name, value) {
  await page.run(`(() => { const e = document.querySelector('[name=${name}]'); e.focus(); e.value = ${JSON.stringify(value)}; })()`);
}
// The first step by password on the screen, and the certificate method by its tab and the screen's button.
const passwordSignIn = async (account, secret) => {
  await seeingField(page, "Account");
  await signInByPassword(page, account, secret);
};
const certificateSignIn = async () => {
  const note = "This connection is signed in with a certificate";
  const method = await waitFor("the certificate method", async () => {
    if ((await sayingText(page)).includes(note)) return "selected";
    return (await control(page, "Certificate")) ? "tab" : null;
  });
  if (method === "tab") await press(page, "Certificate");
  await seeing(page, note);
  await press(page, "Try again");
};

const looks = [
  ["desktop-light", { width: 1280, height: 800, dark: false, mobile: false }],
  ["desktop-dark", { width: 1280, height: 800, dark: true, mobile: false }],
  ["phone-light", { width: 390, height: 844, dark: false, mobile: true }],
  ["phone-dark", { width: 390, height: 844, dark: true, mobile: true }],
];

await check("the methods list a password and a certificate for the proxy's connection, and say whether this request carried one", async () => {
  const methods = await (await fetch(`${base}/portal/methods`)).json();
  if (JSON.stringify(methods.methods) !== JSON.stringify(["password", "certificate"]) || methods.next !== false || methods.certificate !== false) throw new Error(JSON.stringify(methods));
});

await check("a request with no certificate gets the password fields alone, under a strict policy, in four looks; one with a certificate gets both methods", async () => {
  await header(trusted);
  await screen();
  await waitFor("a method on the screen", async () => (await control(page, "Password")) || (await control(page, "Certificate")));
  if (!(await control(page, "Certificate")) || !(await control(page, "Password"))) throw new Error(`a certificate was sent and both methods are not there: ${await sayingText(page)}`);
  await header(undefined);
  await screen();
  await seeingField(page, "Account");
  if (await control(page, "Certificate")) throw new Error(`a Certificate method with no certificate sent: ${await sayingText(page)}`);
  const names = await fields(page);
  if (names.join() !== "Account,Password") throw new Error(`fields ${names}`);
  const policy = await page.run(`fetch('/portal/login').then((r) => r.headers.get('content-security-policy'))`);
  const scripts = policy.split(";").map((part) => part.trim()).find((part) => part.startsWith("script-src")) ?? "";
  if (!scripts || scripts.includes("'unsafe-inline'") || scripts.includes("'unsafe-eval'")) throw new Error(policy);
  for (const [name, look] of looks) {
    await mode(look);
    await sleep(600);
    await shot(`signin-${name}`);
    if (await page.run("document.documentElement.scrollWidth > document.documentElement.clientWidth")) throw new Error(`${name} scrolls sideways`);
  }
  await mode(looks[0][1]);
});

await check("a password signs in", async () => {
  await screen();
  await passwordSignIn(user, password);
  const answer = await signedIn();
  if (!answer.startsWith("200") || !answer.includes(user)) throw new Error(answer);
  await signOut();
});

await check("signing in at an address of the site with a query lands on that address with the app drawn, not on the sign-in page", async () => {
  await header(undefined);
  await go("/?mode=chat");
  await appReady(page);
  await seeingField(page, "Account");
  await signInByPassword(page, user, password);
  const landed = () => waitFor("the app at the address it was asked for", async () => {
    const state = await page.run(`({ at: location.pathname + location.search, view: Boolean(document.querySelector('flutter-view, flt-glass-pane')),
      account: Boolean(document.querySelector('input[aria-label=Account]')), ready: document.readyState })`);
    return state.at === "/?mode=chat" && state.ready === "complete" && state.view && !state.account ? state : null;
  }, 60_000);
  await landed();
  const answer = await page.run(`fetch('/portal/session').then(async (r) => r.status + ' ' + (await r.text()))`);
  if (!answer.startsWith("200") || !answer.includes(user)) throw new Error(answer);
  // The app has started and is not the sign-in again: nothing sends the browser back to it, and no field of it is on the page.
  await sleep(4000);
  await landed();
  await appReady(page);
  const shown = await sayingText(page);
  if (shown.includes("Show password") || (await fields(page)).includes("Account")) throw new Error(`the sign-in is on the screen: ${shown.slice(0, 300)}`);
  await signOut();
});

await check("a password manager's fields are in the page: username and current-password inputs, laid out in the middle of their fields, at desktop and phone width", async () => {
  await header(undefined);
  for (const [name, look] of [looks[0], looks[2]]) {
    await mode(look);
    await screen();
    await seeingField(page, "Account");
    const plain = await browser.open(`${base}/portal/login`, { viewport: { width: look.width, height: look.height, mobile: look.mobile } });
    try {
      const found = await autofillInputs(page, plain, ["Account", "Password"]);
      for (const [label, words] of [["Account", "username"], ["Password", "current-password"]]) {
        if (!found[label].words.some((each) => each.startsWith(words))) throw new Error(`${name}: ${label} has ${JSON.stringify(found[label].words)}`);
        if (!found[label].atCentre(words)) throw new Error(`${name}: ${label}'s ${words} input is not at the field: ${JSON.stringify(found[label].inputs)}`);
      }
    } finally {
      plain.close();
    }
  }
  await mode(looks[0][1]);
});

await check("a wrong password reads the same for an account that exists and one that does not", async () => {
  const seen = [];
  for (const account of [user, "nobodyatall"]) {
    await screen();
    await passwordSignIn(account, "definitely-wrong");
    await seeing(page, "The account or password was not accepted.");
    seen.push((await sayingText(page)).split("\n").find((line) => line.endsWith("was not accepted.")));
  }
  if (seen[0] !== seen[1] || seen[0] !== "The account or password was not accepted.") throw new Error(JSON.stringify(seen));
  await signOut();
});

await check("a trusted certificate signs in by the certificate method", async () => {
  await header(trusted);
  await screen();
  await certificateSignIn();
  const answer = await signedIn();
  if (!answer.startsWith("200") || !answer.includes(user)) throw new Error(answer);
  await signOut();
});

await check("an unknown certificate is refused and the password fields are still there", async () => {
  await header(untrusted);
  await screen();
  await certificateSignIn();
  await seeing(page, "This certificate is not set up for any account.");
  if (!(await control(page, "Password"))) throw new Error("the Password method is gone");
  await shot("certificate-refused-desktop-light");
  await mode(looks[2][1]);
  await sleep(500);
  await shot("certificate-refused-phone-light");
  await mode(looks[0][1]);
  await press(page, "Password");
  await seeingField(page, "Account");
  await seeingField(page, "Password");
  await signOut();
});

await check("a browser that stops sending its certificate is told so, and the tries are not counted", async () => {
  // The screen is drawn while the browser still sends it; the certificate is gone when the person tries again.
  await header(trusted);
  await screen();
  await header(undefined);
  // More tries than the failure limit allows: none of them counts, so none is answered 429.
  for (let i = 0; i < 6; i++) {
    const refused = page.statuses.filter((status) => status === "/portal/login 401").length;
    await certificateSignIn();
    await waitFor("a new certificate refusal", () => page.statuses.filter((status) => status === "/portal/login 401").length > refused);
    await seeing(page, "Your browser sent no certificate.");
    const shown = await sayingText(page);
    if (!shown.includes("restart the browser") || shown.includes("Too many")) throw new Error(shown);
    await sleep(300);
  }
  await shot("certificate-none-desktop-light");
  await mode(looks[2][1]);
  await sleep(500);
  await shot("certificate-none-phone-light");
  await mode(looks[0][1]);
  await signOut();
});

const expired = process.env.CANOA_E2E_EXPIRED && readFileSync(process.env.CANOA_E2E_EXPIRED, "utf8").trim();
if (expired) {
  await check("an expired certificate is told so", async () => {
    await header(expired);
    await screen();
    await certificateSignIn();
    await seeing(page, "The certificate has expired.");
    await shot("certificate-expired-desktop-light");
    await signOut();
  });
}

const offered = "Your browser offered a certificate that does not sign you in yet. Use it to sign in next time?";
await check("a password sign-in with a certificate the account does not use yet offers it on the app's screen, and Continue without it goes on to the site", async () => {
  await header(untrusted);
  await screen();
  await passwordSignIn(user, password);
  await seeing(page, offered);
  if (!(await control(page, "Use this certificate"))) throw new Error("no Use this certificate button");
  await shot("certificate-offer-step-desktop-light");
  // The session is made already: the offer is a step of the screen, and the site is one press away.
  const status = await page.run(`fetch('/portal/session').then((r) => r.status)`);
  if (status !== 200) throw new Error(`session ${status}`);
  await press(page, "Continue without it");
  const answer = await signedIn();
  if (!answer.includes(user)) throw new Error(answer);
  // Nothing was pinned: the certificate page still offers to pin it (a failed certificate sign-in would count against the address).
  await go("/portal/certificate");
  if (!(await text()).includes("Use this certificate to sign in")) throw new Error(await text());
  await signOut();
});

await check("a password sign-in with the browser's new certificate lets the certificate page pin it, so it signs in alone, and removing it undoes that", async () => {
  await header(untrusted);
  await screen();
  await passwordSignIn(user, password);
  await seeing(page, offered);
  await press(page, "Use this certificate");
  await waitFor("the certificate page", async () => (await page.run("location.pathname").catch(() => "")) === "/portal/certificate");
  await waitFor("the page", () => page.run("document.readyState === 'complete'"));
  const shown = await text();
  if (!shown.includes("Use this certificate to sign in") || !shown.includes("SHA-256") || !shown.includes("Subject")) throw new Error(shown);
  for (const [name, look] of looks) {
    await mode(look);
    await shot(`certificate-offer-${name}`);
  }
  await mode(looks[0][1]);
  await click("form:has([value=enrol]) button");
  await until("document.body.innerText.includes('now signs you in')", "the confirmation");
  await shot("certificate-pinned-desktop-light");
  await signOut();
  await screen();
  await certificateSignIn();
  if (!(await signedIn()).includes(user)) throw new Error("not signed in as the account");
  // A session a certificate opened can see and remove the pin, and cannot add one.
  await go("/portal/certificate");
  const page2 = await text();
  if (!page2.includes("signs you in") || page2.includes("Use this certificate to sign in")) throw new Error(page2);
  await click("form:has([value=remove]) button");
  await until("document.body.innerText.includes('is removed')", "the removal");
  await signOut();
  await screen();
  await certificateSignIn();
  await seeing(page, "This certificate is not set up for any account.");
  await signOut();
});

await check("a certificate that was not offered with the password sign-in asks for the password again before it is pinned", async () => {
  await header(undefined);
  await screen();
  await passwordSignIn(user, password);
  await signedIn();
  await header(untrusted);
  await go("/portal/certificate");
  if (!(await page.run("!!document.querySelector('form [name=password]')"))) throw new Error("no password field");
  // The certificate page's policy allows no fetch, so the bare post comes from the site's own page.
  await go("/");
  const bare = await page.run(`fetch('/portal/certificate', { method: 'POST', headers: { 'Content-Type': 'application/x-www-form-urlencoded' }, body: 'action=enrol' }).then(async (r) => r.status + ' ' + (await r.text()))`);
  if (!bare.startsWith("403") || !bare.includes("Enter your password")) throw new Error(bare.slice(0, 200));
  await go("/portal/certificate");
  await fill("password", password);
  await click("form:has([value=enrol]) button");
  await until("document.body.innerText.includes('now signs you in')", "the confirmation");
  await click("form:has([value=remove]) button");
  await until("document.body.innerText.includes('is removed')", "the removal");
  await signOut();
});

if (outside) {
  await check("outside the network the screen offers the certificate alone, in four looks", async () => {
    at = outside;
    await header(undefined);
    const methods = await page.run(`fetch('/portal/methods').then((r) => r.text())`).catch(async () => {
      await go("/portal/login");
      return page.run(`fetch('/portal/methods').then((r) => r.text())`);
    });
    const first = JSON.parse(methods);
    if (JSON.stringify(first.methods) !== JSON.stringify(["certificate"]) || first.next !== false) throw new Error(methods);
    await screen();
    await seeing(page, "This connection is signed in with a certificate");
    const names = await fields(page);
    if (names.length) throw new Error(`fields outside the network: ${names}`);
    for (const [name, look] of looks) {
      await mode(look);
      await sleep(600);
      await shot(`signin-outside-${name}`);
    }
    await mode(looks[0][1]);
  });

  await check("a password posted from outside is refused before anything is asked", async () => {
    at = outside;
    await header(undefined);
    await go("/portal/login");
    const refused = await page.run(`fetch('/portal/login', { method: 'POST', headers: { 'Content-Type': 'application/x-www-form-urlencoded' }, body: ${JSON.stringify(`method=password&user=${user}&password=${password}`)} }).then((r) => r.status + ' ' + r.headers.get('set-cookie') + ' ' + r.headers.get('portal-refusal'))`);
    if (refused !== "403 null method-not-offered") throw new Error(refused);
    // Nothing counted: the same address still gets the certificate in. The earlier checks may have replaced or removed the pin,
    // so the account pins the trusted certificate again from inside, as its owner would.
    at = undefined;
    await header(trusted);
    await screen();
    await passwordSignIn(user, password);
    // The trusted certificate may be unpinned by now: then the app offers it, and the offer is taken.
    const offer = await waitFor("the offer or the site", async () => ((await sayingText(page).catch(() => "")).includes(offered) ? "offer" : (await page.run("location.pathname").catch(() => "")) === "/" ? "site" : null));
    if (offer === "offer") {
      await press(page, "Use this certificate");
      await waitFor("the certificate page", async () => (await page.run("location.pathname").catch(() => "")) === "/portal/certificate");
      await waitFor("the page", () => page.run("document.readyState === 'complete'"));
    } else {
      await go("/portal/certificate");
    }
    if (await page.run("!!document.querySelector('form:has([value=enrol]) button')")) {
      await click("form:has([value=enrol]) button");
      await until("document.body.innerText.includes('now signs you in')", "the confirmation");
    }
    await signOut();
    at = outside;
    await header(trusted);
    await screen();
    await certificateSignIn();
    const answer = await signedIn();
    if (!answer.startsWith("200") || !answer.includes(user)) throw new Error(answer);
    const index = await page.run(`fetch('/canoa.cfg').then((r) => r.status)`);
    if (index !== 200) throw new Error(`/canoa.cfg ${index}`);
    await signOut();
  });

  await check("a session a password opened inside ends when the browser is seen outside", async () => {
    at = undefined;
    await header(undefined);
    await screen();
    await passwordSignIn(user, password);
    await signedIn();
    const inside = await page.run(`fetch('/canoa.cfg').then((r) => r.status)`);
    if (inside !== 200) throw new Error(`inside: ${inside}`);
    at = outside;
    await header(undefined);
    const moved = await page.run(`fetch('/canoa.cfg').then((r) => r.status)`);
    if (moved !== 401) throw new Error(`outside: ${moved}`);
    at = undefined;
    await header(undefined);
    const back = await page.run(`fetch('/canoa.cfg').then((r) => r.status)`);
    if (back !== 401) throw new Error(`back inside: ${back}`);
    await signOut();
  });
}

await check("failed passwords end in a 429 whose wait counts down and holds the button", async () => {
  at = undefined;
  await header(undefined);
  for (let i = 0; i < 4; i++) {
    await screen();
    await passwordSignIn(other, `wrong-${i}`);
    await waitFor("a refusal or the wait", async () => /was not accepted\.|Try again in|Too many/.test(await sayingText(page)), 20_000);
  }
  const first = await waitFor("the countdown", async () => (await sayingText(page)).match(/Try again in (\d+) seconds?\./)?.[0], 20_000);
  if (!(await sayingText(page)).includes("Too many attempts.")) throw new Error(await sayingText(page));
  await sleep(2200);
  const second = (await sayingText(page)).match(/Try again in (\d+) seconds?\./)?.[0];
  const button = await control(page, "Sign in");
  if (!button?.disabled || first === second) throw new Error(`${first} / ${second} / disabled=${button?.disabled}`);
  await shot("throttled-desktop-light");
  await mode(looks[3][1]);
  await sleep(500);
  await shot("throttled-phone-dark");
});

await browser.close();
console.log(results.join("\n"));
if (results.some((line) => line.startsWith("FAIL"))) process.exit(1);
