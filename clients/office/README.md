# Canoa for Office

A task pane for Outlook, Word, Excel and PowerPoint that shows Canoa's chat alone (no workspace, terminal, Store or Settings)
and, first, the sessions that belong to what is open: the mail conversation in Outlook, the document in the other three.
The relation is kept with each session in the app's own list and is never sent to an agent; an agent sees a message or
document only when the person attaches it.

Nothing here is published to a marketplace. You render a manifest for your own host's address and sideload it.

## What is here

| Path | What |
| --- | --- |
| `outlook/manifest.xml.in` | The Outlook manifest (`MailApp`): a Canoa button on a message being read or written, pinnable, `ReadItem` permission, Mailbox 1.5 |
| `documents/manifest.xml.in` | The Word, Excel and PowerPoint manifest (`TaskPaneApp`), `ReadWriteDocument` permission (the tools write when the person allows it in the pane) |
| `render.mjs` | Fills a manifest in for your origin: `node render.mjs outlook --origin https://canoa.example --out outlook.xml` (`documents` takes `--hosts Document,Workbook,Presentation`, all three by default; `--secret-file <home>/office/secret` puts the home's secret in the pane's address) |
| `taskpane/` | The pages the host serves: `taskpane.html` and `taskpane.js` (read the open item through Office.js, frame the chat, carry the sign-in), `relation.js` (the relation of an item and the messages the pane and the app exchange, with no Office.js in it), `dialog.html` and `dialog.js` (the Office dialog that carries a sign-in result back as a string), `launch.js`, `launch.html` and `launch-page.js` (starting a host that is not running, and the secret), `tools.js` with `tools-outlook.js`, `tools-word.js` and `tools-excel.js` (the tools the pane offers) |
| `sideload.ps1` | Registers or removes a rendered manifest for Word, Excel and PowerPoint on Windows (`add`, `remove`, `status`; `-Key` names another registry key, which is how its test runs) |
| `e2e/local.mjs` | A real Chromium against a host with `office_local` over HTTPS, resolving no name but localhost: the pages load Office.js from the host alone, under the policy, and the page's key is accepted with no pairing |
| `e2e/extension.mjs` | A real Chromium with the Canoa extension framing the pane from a static origin with no `[host.web]` loopback server: with the extension, chat and Office write prompts reach the local host via `document.acp`; without it, the pane falls back and says so |
| `e2e/static.mjs` | The static site `build.py office` makes, served from a folder in a real Chromium: Office.js and the chat-only app load with every request to the site's own origin |
| `test/` | `npm test` runs `node --test` over `relation.js`, `launch.js`, `tools.js` and the tool modules (against stand-ins for Office.js), `render.mjs` and `sideload.ps1` (the last on a scratch registry key, skipped without PowerShell on Windows) |

For a custom build, pass the same brand file to `build.py office --brand FILE` and `render.mjs --brand FILE` after the manifest kind and origin. Both also read `BRAND_FILE`. Set `BRAND_FILE` when compiling a host that serves the pane. The pane and launcher then ask for that build's configuration file.

The pages are compiled into `canoa-host` and answered under `/office/` only when the configuration says so; the manifests are not
served by it. The app they frame is the web app the host already serves, under `/office/app/`. Both the standalone host
(`canoa serve --web`) and the portal (`canoa portal`) serve them.

## The web add-in or the COM add-in

Two add-ins show the chat and offer the open item to Canoa's sessions. This directory is the web add-in. The COM add-in
(`extensions/canoa-office`) is a DLL that classic desktop Office on Windows loads; `canoa office install` registers it.

| | Web add-in (this directory) | COM add-in (`canoa-office`) |
| --- | --- | --- |
| Runs in | The new Outlook for Windows, Outlook on the web and the Mac, Word, Excel and PowerPoint on the web and on the desktop that load web add-ins | Classic desktop Outlook, Word, Excel and PowerPoint on Windows |
| Where the code runs | A page in Office's browser control, sandboxed by Office.js | Inside the Office process, with its whole object model |
| Reads | The open item, and what Office.js gives a pane: no mailbox search, no folders | The open item, and the mailbox (folders, search, any message by id, attachments), the document, workbook or slides |
| Finds the host | One address in the manifest (`https://localhost:7800`, a portal's, or a static origin with the browser extension) | The host's door in Canoa's home, no address; starts the recorded host when none runs |
| Asks the person before a change | In the pane | In a message box in Office |
| Needs | `[host.web]` with `office = true` (and `office_local = true` on this computer) | `[host.web]` with `office = true` and `office_local = true`; `canoa office install` |
| Tools of the sessions | `canoa-outlook`, `canoa-word`, `canoa-excel` while the pane is open | `canoa-outlook`, `canoa-word`, `canoa-excel`, `canoa-powerpoint` while the application runs |

Both can be installed on one computer. A session sees one provider for each application: whichever registered first keeps it
until it leaves.

## On this computer, without a loopback web listener (Office on the web + Canoa extension)

In Outlook, Word and Excel on the web in a Chromium browser with the Canoa extension, no `[host.web]` loopback server or `localhost` certificate is needed. Once the person grants the pane's origin to the extension (`allFrames: true`), `taskpane.js` sees `document.acp` offering `dev.boriken.canoa` when `/canoa.cfg` is absent, connects the Office tools over the extension's `@tools` bridge (`tool-provider.js`, still asking every write in the pane's `#ask` prompt), and loads `/office/app/?mode=chat` using `document.acp` to reach the local host. Without both `/canoa.cfg` and the extension, the pane falls back cleanly and says so.

## From any static origin

`python app/tool/build.py office` builds the pane's pages as a folder, `target/canoa-office/`, that any static host can serve: `office/taskpane.html` and its scripts, `office/app/` (the chat-only app built for that path, with its fonts and no service worker), `office/js/` (Office.js and the files it loads, taken from the deps mirror and checked against `tools/office_js.json`; nothing is fetched) and `office/icon-N.png`. Every request of the pages goes to the origin that serves them. Where it is published is your choice; no address is assumed. `node render.mjs outlook|documents --origin https://YOUR-ORIGIN` renders the manifest for it, and `e2e/static.mjs` loads the folder in a real browser and checks that nothing is requested from any other origin. The pages reach the local Canoa through the browser extension (above), so the origin needs no `[host.web]`; it must be an origin Office on the web may load an add-in from, and its response headers (framing by Office, the app's content security policy) are the publisher's to set.

## Turn it on

The host has to be reachable over HTTPS at a name the browser trusts (Office on the web loads no other page).

A host of your own (`canoa serve --web`), in canoa.cfg:

```toml
[host.web]
listen = "0.0.0.0:8443"
cert = "web.crt"
key = "web.key"
hosts = ["canoa.example"]
office = true
# office_frames = ["https://*.officeapps.live.com"]   # more origins that may frame the pages, once you have seen which
```

The portal (`canoa portal`, each person signing in with their account on the machine), in its settings file:

```toml
hosts = ["canoa.example"]
office = true
# office_frames = ["https://*.officeapps.live.com"]
# office_handoff_seconds = 60                          # how long a finished sign-in waits for the pane to claim it
```

`office` is off by default and every route but the add-in's keeps its headers: see "The Office add-in's routes" in
`crates/canoa-host/AGENTS.md` for exactly what differs where. A proxy in front of either must not add `X-Frame-Options` or
its own `Content-Security-Policy` to `/office/` paths. The web app's page connects to the host's entries, which listen on
loopback, so a browser on another machine needs a proxy that carries them as well (the portal relays them itself).

Office.js comes from the host too. The task pane and the dialog load `/office/js/office.js`, which the `canoa` you run carries with the files
Office.js loads from there (the file of the Office application and platform, the strings of the person's language, a helper), so a pane
asks Microsoft for nothing and the pages' policy names no origin but the host's. That is how a build is made unless it is told otherwise;
`CANOA_OFFICE_JS=cdn` at build time (`build.py desktop --office-js cdn`) has the pages name Microsoft's CDN and the policy allow that one
origin instead, and carries none of the files. Not carried either way: the repository's telemetry scripts (Office.js's code treats one it cannot
load as telemetry off; no client has run this) and its sign-in token calls (`Office.auth`), which the add-in does not use. The files are the
OfficeDev/office-js repository's, at the commit `tools/office_js.json` pins, as published; its copy is older than the one Microsoft's CDN
serves now (see `docs/offline-deps.md`), and it holds no `microsoftajax.js`, which the CDN's newer loader asks the folder for.

### Notice

Canoa carries the Microsoft Office JavaScript (Office.js) API Library, unmodified, from github.com/OfficeDev/office-js, and uses it under
Microsoft's license terms for that library, whose text is `licenses/OFFICE_JS_LICENSE.md` in the repository and `/office/js/LICENSE.md` on a host.
Microsoft is not responsible for maintaining, updating or supporting Canoa. The license terms allow the library to be used only in apps
that work with Microsoft 365.

Render the manifests for your address once (Node 20 or later, no packages to install):

```sh
node clients/office/render.mjs outlook   --origin https://canoa.example --out outlook.xml
node clients/office/render.mjs documents --origin https://canoa.example --out documents.xml
```

Check the host answers before you sideload: `https://canoa.example/office/taskpane.html` loads (a bar and a Sign in button on a
portal), and `https://canoa.example/office/icon-32.png` shows the icon.

## Sideload it

Which account each client needs is part of each step. None needs a store, an Azure registration or an administrator, except
where a step says so.

### Outlook on the web

Account: a **Microsoft 365 or Exchange Online mailbox** (work, school or a Microsoft 365 plan with Exchange Online). Whether a
personal Outlook.com mailbox accepts a custom add-in from a file is not confirmed. If your organisation has turned off custom
add-ins for users, the option below is missing: an administrator uploads `outlook.xml` instead (Microsoft 365 admin center,
Settings, Integrated apps, Add-ins, Deploy Add-in, upload the file; it can take up to 72 hours to appear).

1. Open `https://aka.ms/olksideload` in the browser where you are signed in to Outlook on the web. It opens **Add-Ins for Outlook**.
2. Under **Custom Add-ins** choose **Add a custom add-in**, **Add from File**, and pick `outlook.xml`. Accept the warning that
   the add-in is not from the store. There is no "Add from URL": use the file.
3. Open a message. Choose **Canoa** on its toolbar (or in the **...** menu). The pane opens on the right.
4. Pin the pane (the pin at its top) to keep it open while you move between messages: the sessions listed first follow the
   message's conversation, with no reload.
5. First use: see "The first time in the pane", below.

An add-in sideloaded on the web also appears in new Outlook and classic Outlook on Windows and in Outlook on Mac for the same
mailbox; classic Outlook on Windows may take up to a day to show it.

### Word and Excel on the web (and PowerPoint)

Account: a **Microsoft account** (a document in OneDrive) or a **Microsoft 365 work or school account** (a document in OneDrive or
SharePoint). Use the same account the document is open under.

1. Render `documents.xml` (above).
2. In the browser, open or create a document in Word on the web (or a workbook in Excel on the web).
3. **Home**, **Add-ins**, **More Settings**, then **Upload My Add-in**. Choose **Browse**, pick `documents.xml`, **Upload**.
4. Canoa is on the ribbon (Home), or under Add-ins. Choose it: the pane opens beside the document, with the sessions of this
   document first.
5. First use: see "The first time in the pane", below.

Office keeps the uploaded manifest in that browser's local storage: clearing site data, a private window or another browser
means uploading it again.

### Word and Excel on Windows (and PowerPoint), through a shared-folder catalog

Account: any Office on Windows that runs add-ins (Microsoft 365 apps, retail Office, Office LTSC 2021 or 2024), signed in with
whatever account you use; the add-in itself needs none. This route is for testing: Microsoft does not support it for
production deployment.

1. Make a folder for the catalog, for example `C:\OfficeAddins`, and copy `documents.xml` into it.
2. Share it: right-click the folder, **Properties**, **Sharing**, **Share**, and add yourself with **Read** permission. Note the
   network path it shows, `\\YOUR-COMPUTER\OfficeAddins`.
3. In Word or Excel: **File**, **Options**, **Trust Center**, **Trust Center Settings**, **Trusted Add-in Catalogs**. In
   **Catalog URL** type that network path, choose **Add catalog**, tick **Show in Menu**, **OK**, **OK**.
4. Close every Office window and open Word or Excel again (the catalog is read at start).
5. Open a document. **Home**, **Add-ins**, **Advanced**, the **SHARED FOLDER** tab, choose **Canoa**, **Add**. The pane opens
   beside the document. (Older builds have it under **Insert**, **My Add-ins**.)
6. First use: see "The first time in the pane", below.

An add-in from a shared folder is listed under **My Add-ins**, **SHARED FOLDER** each time; it does not show on the ribbon.
Windows hosts the pane in WebView2, which is installed with Office; the pane's address is HTTPS, so no certificate step is needed
for a host behind a public certificate. A host behind a certificate your computer does not trust needs that certificate trusted
on the computer first.

### Outlook on Windows and on the Mac

Sideload through Outlook on the web (above): the add-in is registered on the mailbox and shows up in the desktop clients. Word,
Excel and PowerPoint on the Mac read a manifest copied to `~/Library/Containers/com.microsoft.<App>/Data/Documents/wef`
(`Word`, `Excel`, `Powerpoint`). Mobile Outlook takes an add-in only through an administrator's deployment and is not covered.

## The first time in the pane

**Behind a portal** (`canoa portal`, for example `https://canoa.example`): the pane opens with a **Sign in** button.

1. Choose **Sign in**. Office opens a small window with the portal's sign-in page: sign in as you would in a browser, by
   password (from inside the network) or by certificate. Any second step the portal asks for is asked here.
2. The window closes by itself and the chat appears with the sessions of what is open first. You are signed in for the portal's
   session time (eight hours by default); after that, **Sign in** again.
3. Nothing else is paired: the portal introduces the pane's own key to your host.

**A host of your own** (`canoa serve --web`): the chat opens, and the host turns the pane's key away until you pair it. The pane
then shows a card **Pair this pane with its host**:

1. On the host's computer run the command the card shows, `canoa pair --method noise --origin https://canoa.example` (the
   origin is the pane's).
2. It prints an address (`ws://...`) and a six-digit PIN. Type both into the card and choose **Pair**. A PIN is good for one try.
3. The pane starts over, connected. `canoa accept <id>` after `canoa peers` is the other way: it pairs the key the pane showed.

A key made in an ordinary browser tab is not the pane's: storage in a frame is partitioned by the top-level site, so each Office
client (and each browser) has a key of its own and pairs once.

## On this computer: Word and Excel on Windows, against the Canoa running here

Nothing here needs an account, a sign-in or a PIN. The add-in finds the Canoa on the same computer by its address (a fixed
loopback origin, `https://localhost:7800`, which the manifest names and which never changes), and the host accepts the key of the
page it serves itself, for a request from this computer: see "Who can reach a loopback origin" below. Office has no native
messaging as the browser extension does, so the address is the whole of the discovery.

Microsoft's pages say HTTPS is "strongly recommended" for every add-in and "While not strictly required in all add-in
scenarios" (Office Add-ins manifest, "Hosting requirements"; the same sentence is on "Requirements for running Office Add-ins");
Office on the web requires it. They do not say Office on Windows refuses a plain-HTTP localhost page, and this has not been tried
with one, so the steps serve HTTPS with a certificate the web view trusts, which is what every Microsoft sample does.

1. **A certificate for `localhost`, trusted by Windows** (your step: it changes the trust store, which Canoa never does).
   Microsoft's tool makes a development CA and a `localhost` certificate under `~/.office-addin-dev-certs` and installs the CA:
   `npx office-addin-dev-certs install` (valid 30 days unless `--days` says more; `verify` and `uninstall` undo and check it).
   Any other certificate for `localhost` that Windows trusts does as well.
2. **canoa.cfg**, in a file of its own for this trial. `[host.control]` is the channel the page keeps its session list on; the
   agent entries are the ones you already use (here one Claude Code entry):

   ```toml
   [host.agents.claude]
   harness = "claude"

   [host.control]
   listen = "127.0.0.1:0"

   [host.web]
   listen = "127.0.0.1:7800"
   cert = 'C:\Users\<you>\.office-addin-dev-certs\localhost.crt'
   key = 'C:\Users\<you>\.office-addin-dev-certs\localhost.key'
   office = true
   office_local = true
   ```

   `office_local` is refused unless `office` is on and `listen` is a loopback address. A `canoa` built with the web app inside needs
   no `dir`; otherwise add `dir = '<a flutter build web --csp output>'`.
3. **Start the host**: `canoa serve --config +<that file>` (the `+` keeps your own and the installed files under it). Only one host
   runs on a home, and the desktop app's host holds yours while the app is open and does not serve the web app, so either close the
   app or give the trial its own home with the `AGENTIC_PEER_HOME` variable. Open `https://localhost:7800/office/taskpane.html`
   in a browser: a bar with "Loading Canoa" and no certificate warning means step 1 worked.
4. **Render the manifest** for the origin, for Word and Excel (`--hosts` takes `Document`, `Workbook`, `Presentation`):
   `node clients/office/render.mjs documents --origin https://localhost:7800 --hosts Document,Workbook --out <manifest.xml>`
5. **Register it**: with Office closed, `pwsh clients/office/sideload.ps1 add -Manifest <manifest.xml>` (`-WhatIf` says what it
   would write). It writes one value under `HKCU\Software\Microsoft\Office\16.0\WEF\Developer`, named by the add-in's id, with the
   manifest's path as its data, which is what Microsoft's own debugging tool writes; `remove` and `status` do what they say. Run
   it yourself: the script touches nothing else, and nothing in the repository runs it for you.
6. **Open Word or Excel**, then Home, Add-ins (and Advanced) and look for Canoa. Where Office lists an add-in made this way is not
   in a Microsoft page that was read; the manifest has no ribbon button of its own. Choose it: the pane opens beside the document.
7. **There is nothing to pair.** The pane connects once, the host accepts its key because the request is its own page's, from this
   computer, and the chat opens: no PIN, no sign-in, no `canoa accept`. If Canoa is stopped the pane says so and says what starts
   it, and loads the chat again when it answers.
8. **Undo**: `pwsh clients/office/sideload.ps1 remove -Manifest <manifest.xml>`, stop the host, delete the manifest and the
   trial's canoa.cfg and home, and, if you will not use it again, `npx office-addin-dev-certs uninstall`. Office keeps a cache of
   an add-in's files: Microsoft's "Clear the Office cache" page says how.

If Canoa stops while the pane is open, the pane says so and loads the chat again when it answers. A page cannot start a program,
so starting Canoa from the pane is the job of the small launcher below, not of the page.

### Who can reach a loopback origin

The pane's page is `https://localhost:7800/...` and talks to the host's entries on `ws://127.0.0.1:...`. In a real Chromium
browser (Edge) this was run: the page loads over HTTPS, the WebSocket entries are reachable from it, nothing is refused by the
policy, and the key is accepted with no pairing (`e2e/local.mjs`). The web view inside Office is the same engine, but its version
and its own settings are not measured here.

| Who | What stops them |
| --- | --- |
| A web page in any browser of yours | `POST /office/admit` is refused unless `Origin` is the host's own origin, which a page of another origin cannot send, and a page cannot read an answer from another origin either. Chromium also asks the person before a public page may reach a loopback address (Chrome's "Local Network Access" permission, from Chrome 138, for `fetch` and sub-resources; its own page says WebSockets are not yet gated). The key lives in the page's own origin storage, which another origin cannot read. |
| A page that points its own name at this computer (DNS rebinding) | The `Host` of the request must be a loopback name, and the web server turns away any other. |
| Another computer | The listener is loopback, and `office_local` is refused on any other address. A proxy on this computer in front of a loopback listener would make every request look local: the proxied request carries the public name in `Host` and the browser's `Origin`, which fail the checks, but do not set `office_local` behind a proxy. |
| A program of yours on this computer, one an agent runs included | Nothing, and nothing is meant to: it can read the host's home and trust store directly, run `canoa accept`, and send any header. |
| Another account on this computer | Nothing by default. It can connect to the loopback port, connect with a key of its own, and send the headers the page sends, and so get that key accepted and run an agent as you, or offer tools to your sessions. With `office_secret = true` (below) it also needs the secret in your home, which it cannot read. |
| A program that listens on the port while Canoa is stopped | Office loads `https://localhost:7800`, and a program without the certificate's key cannot answer it. The key is a file in your own profile. |

Microsoft documents that WebView2 keeps its own browser data in a user data folder per host application ("Manage user data
folders"), and Chromium partitions storage by top-level site and an "ancestor bit" for a cross-site frame (Privacy Sandbox,
"Storage partitioning"): the pane and the app it frames are one origin, so they are one partition, and the key stays between
launches. Whether Office keeps its web view's data between launches is not stated in what was read.

## The secret, for a computer more than one account uses

Off by default: the computer is yours, and nothing here asks you to prove it. On a computer another account can also log in to,
add `office_secret = true` beside `office_local`. The host then makes `<home>/office/secret` (64 random hexadecimal digits, mode
`0600` where the system has modes, in your profile elsewhere) and refuses `POST /office/admit`, the pane's tools and the launcher's
`POST /office/launch` unless the request carries it in the `X-Canoa-Office-Key` header. The pane learns it from its own address:
render the manifest with it,

```sh
node clients/office/render.mjs documents --origin https://localhost:7800 --secret-file <home>/office/secret --out <manifest.xml>
```

which makes the pane's address `https://localhost:7800/office/taskpane.html?office_key=<secret>`, and sideload that manifest again.
The pane passes it to the app in the frame's address and to its own requests; a page that is not given one (a manifest rendered
without it) is refused with a message that says so. Keys the host admitted before the secret was turned on are not held again: the
page asks again, with it. The secret is in the manifest, a file you can read: do not share the manifest.

## Starting Canoa from the pane

Office loads the pane's first page from the address in the manifest, and a pane whose server is not running has no page to say
anything: Office shows its own error. So the offer to start Canoa has to be served by something that holds that address while Canoa
does not. That is `canoa office-launcher`, a small program you leave running. It reads the same canoa.cfg
as the host (`[host.web]` with `office` and `office_local`, the same `listen`, `cert` and `key`).

- **At sign-in.** `canoa office-launcher --install` registers it for this user, and only on your word: a Run value
  (`CanoaOfficeLauncher` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`) on Windows, a LaunchAgent
  (`~/Library/LaunchAgents/dev.boriken.canoa.office-launcher.plist`) on macOS, an autostart entry
  (`$XDG_CONFIG_HOME/autostart/dev.boriken.canoa.office-launcher.desktop`, else `~/.config/autostart/`) elsewhere. Nothing needs
  elevation. The entry runs `canoa office-launcher` and, when `--config` or `CANOA_CONFIG` named a canoa.cfg, `--config` with that
  file made absolute (named nothing, it reads the same default files as every other command). It starts at the next sign-in, not
  now; run `canoa office-launcher` once for this session. `--install` again replaces the entry, `--uninstall` deletes that one
  entry and nothing else, and `--status` says whether it is registered, whether it is what `--install` would write now, and
  whether a launcher answers at the add-in's address (something answers there and no host holds the home, which is the only time
  the launcher holds it). `--install` refuses a canoa.cfg with no `[host.web]` that has `office` and `office_local`. On Windows
  `canoa.exe` is a console program, so the Run value adds `--detach`: the launcher then starts itself again with no console and
  the first process ends, which leaves a window for a moment at sign-in and none after. The launcher's lines go to
  `launcher.log` in the `office` folder of the home. Run `canoa office-launcher --detach` by hand for the same on any system; on Windows the launcher holds every
  handle its starter held, so a program that reads the starter's output through a pipe waits until the launcher ends (send the
  output to a file).

- While a host holds the home it does nothing but look every half second. A host that starts takes the home before it binds, the
  launcher lets go of the address at its next look, and a host that finds the address held waits for it a few seconds, so neither
  has to be started first.
- With no host it takes the address after a few looks that found none (a host restarting is not met) and answers the pane's page
  with one that says Canoa is not running and has a **Start Canoa** button, and `/canoa.cfg` with `launcher = "/office/launch"`.
  Nothing else of the host is served.
- The button posts `/office/launch`; the launcher lets go of the address and starts the host the home recorded with `canoa native
  install` (the same program and arguments the browser extension's relay starts), else this program with `serve`, detached from the
  launcher. The page then waits for the host to answer and loads the pane.
- A pane already open when Canoa stops shows the same button, as soon as the launcher holds the address.

A `canoa:` link handler would not do: it is reached from a page that has loaded, and the case that matters is the pane that could
not. A launcher that stops (logout) leaves a running host alone.

## Restarts

The host keeps the keys it admitted in its state database, `<home>/state.sqlite3` (their ids only, which the trust store already holds). After a
restart a key the trust store still accepts is held as the page's key again at once, with the control grants it had, so the chat
reconnects with no reload and no new request. `canoa revoke` takes the key out of the trust store and so out of what is held at the
next start. The pane, for its part, looks at the host every five seconds and loads the chat again when it answers after being away,
and the tools below register again by themselves.

## Tools the pane offers

While the pane is open in Outlook, Word or Excel, the Canoa on this computer offers every session it starts that application's tools
as an MCP server of its own: `canoa-outlook`, `canoa-word`, `canoa-excel`. The pane registers with the host's `@tools` door, as the
browser extension does for `canoa-browser`, but carried by the page's own requests (`/office/tools/open`, `poll`, `send`, `close`)
and not by a proven link: the page is the host's own, on this computer, from its own origin (and with the secret, when one is
asked for), which is the standing the host gives it everywhere else. A pane that stops asking for 45 seconds, or closes, takes its
tools away from every session; a session started while it is closed has no such server, and one that outlives it is told the
list changed.

A request the browser drops loses nothing. The host numbers what it sends a pane, from 1, and keeps each message until a poll
names its number: `poll?session=S&after=N` says the pane has handled everything up to `N`, and the answer is `{"first": F,
"messages": [...]}`, message `i` being number `F + i`. A poll whose answer never arrived is followed by one that names the same
`N`, and gets the same messages again; the pane drops a number it has handled, so a call runs once. What the host keeps is bounded
(256 messages or 16 MiB, the oldest going first), and a pane that fails a poll asks again for the same session, a little later each
time, until the host answers or says it has forgotten the session.

| Application | Reads | Asked in the pane first |
| --- | --- | --- |
| Outlook (`ReadItem`) | `outlook_open_item`: which message is open, by identifiers alone (Internet message id, Exchange item id, conversation id), never its text. `outlook_get_item`: subject, sender, recipients, dates, body as text, attachment names, conversation id. `outlook_get_attachment` | `outlook_draft_reply`: opens Outlook's reply form with the text; nothing is sent |
| Word (`ReadWriteDocument`) | `word_get_text`, `word_get_selection`, `word_list_comments` | `word_insert_text`, `word_replace_selection`, `word_add_comment` |
| Excel (`ReadWriteDocument`) | `excel_get_selection`, `excel_list_tables`, `excel_get_table`, `excel_read_range` | `excel_write_range` (must fit its range) |

Office.js gives a pane the open item and nothing of the rest of the mailbox, and the conversation as an id only, so there are no
tools here to search mail or list a thread's other messages: with a mail account in `[host.services.mail]` the host's `canoa-mail` tools do
that, and `outlook_open_item` is how they start from the open message (its Internet message id is `message_id` of `mail_related`).
The host tells every session that has the Outlook server so when it starts, in its own words; the identifiers come back as data
when the agent asks, so a header a sender wrote never reaches the model as an instruction. A read answers at once, and says which item it came from (the same kind and
hashed key the app relates sessions by). A write shows a bar in the pane naming the agent, where it runs (the host's word, a claim)
and what it would do, with **Allow** and **Don't allow**; with no answer in two minutes it is refused, and so is one whose open item
changed while the person was asked. Each call is asked on its own; what the person allowed once is not remembered.

## How the relation is made

`relation.js` turns what Office.js gave the pane into a kind and a key:

- Mail: `conversation`, the key a hash (128 bits of SHA-256) of `item.conversationId`, so every message of a conversation,
  sent or received, gets the same one. A new message has no conversation id until it has a subject and is saved, and
  has no relation until then; a reply whose subject is changed gets a new id and so a new relation. The subject is the
  label the sessions list shows and is kept only in the app's own list.
- Document: `document`, the key a hash of the Office application and `Office.context.document.url` without its fragment
  (its query is kept, so two openings that differ in one are not related: the safe way to be wrong). A document not saved yet
  has no address and no relation. The file name in the address is the label.

The pane puts the first relation in the address of the frame (`/office/app/?mode=chat&relation=<kind>:<key>&label=`), which is
how the app reads it at load. After that it tells the app through a message (`{"canoa":"relation","relation":{...}}`, a string
posted to the frame, which accepts it only from the page that frames it and of its own origin). The app says `ready` once it
listens, and again if it starts over. So in a pinned Outlook pane moving between messages switches the list of related sessions,
and the open conversation stays where it is. The pane offers nothing about the open session itself. The address also carries
`client=outlook`, `word`, `excel` or `powerpoint` (what Office.js says the host is), since a Word and an Excel document relate alike:
the app sends that kind to the host, whose canoa.cfg may give each kind a default loadout (`[defaults.clients]`).

## Sign-in carried through the Office dialog

Behind a portal the chat is the portal's site, and its session cookie is `SameSite=Strict`: a browser does not send it from
inside Outlook's page, which is another site. A sign-in page cannot be framed either. So:

1. The pane asks `GET /office/session` (it answers JSON, `401` when the frame has no session; a host with no portal answers its own
   page, and the chat is shown as it is).
2. **Sign in** opens `/office/dialog.html?start=/office/signin` in an Office dialog, a separate browser instance. The portal
   marks that browser as signing in for the dialog and sends it to its sign-in page, which ends at
   `/office/dialog.html#done=<string>` instead of the site. The dialog sends the string to the pane with `messageParent` and
   closes. The string names a sign-in that waits in the portal's memory for a minute and is good for one claim; no session was
   made in the dialog.
3. The pane posts the string to `POST /office/session` from its own frame. The portal opens a session for it, as a sign-in at the
   site would have, and sets the frame's own cookie, `SameSite=None; Secure; HttpOnly; Partitioned`: a third-party frame can
   carry it, and a browser that blocks third-party cookies keeps one for this top-level site alone.
4. The chat is loaded.

A host that does not serve a portal never goes through this.

## Not confirmed

None of this has run in an Office client. Microsoft's pages describe the behaviours; these points they do not settle, and
the code does not guess them:

0. The tools and the launcher: that `fetch` long polls (20 seconds) are not cut by Office's web view, that `pagehide` runs in a
   closing pane (the host takes the tools away after 45 seconds of silence when it does not), that the Word and Excel APIs the tools
   call exist at the version a client has (Word 1.4 for comments, Excel 1.1), that Office loads the pane's address again after
   the launcher has answered it, and that a pane opened while the launcher holds the address shows its page at all.

1. Which origins frame a task pane in each client. The list in the host is a start (Outlook on the web's own addresses and
   two wildcards); check the browser console's blocked-frame report in each client and add with `office_frames`.
2. Whether Office.js, served by the host, needs anything beyond it in each client (`script-src` and `connect-src` name the host alone);
   a violation or a failed request shows in the console of the pane. The set the host carries was read from the loader of the pinned
   office-js commit and checked in a real Chromium with every other name refused; no Office client has loaded it. Whether a client needs
   `MicrosoftAjax.js`, which the pinned copy has no file for and whose address (`ajax.aspnetcdn.com`) the policy refuses, is open too.
3. Whether one `TaskPaneApp` manifest may name Word, Excel and PowerPoint together; if Office refuses it, render one host
   at a time with `--hosts`.
4. Whether Office accepts the one icon (192 pixels, scaled) where the manifest asks for 16, 32, 64 and 80.
5. Whether a personal Outlook.com mailbox accepts a custom add-in from a file.
6. WebTransport, WebSocket and the non-extractable X25519 key in each client's web view (WKWebView, WebView2, Android
   System WebView); Microsoft states only which engine each uses.
7. Whether the old loopback exemption error (`We can't open this add-in from localhost`) still occurs with WebView2.
8. Whether `Partitioned` cookies are accepted by every client's web view. Chromium (Edge, Chrome, WebView2) does; Firefox
   partitions third-party cookies by itself; Safari and WKWebView (Outlook and Office on the Mac, iOS) block third-party cookies
   and are not expected to keep the pane's session. If a client signs in and the pane asks again at once, look in its console
   for the cookie being rejected.
9. Whether the dialog's link to the pane survives the sign-in pages in every client: the portal sends no
   `Cross-Origin-Opener-Policy` while a browser signs in for the dialog, since Office blocks a message from a dialog that sends
   `same-origin` (error 12006). Check `messageParent` arrives in each client.
10. Mobile Outlook (a mobile form factor in the manifest) and iPad are not covered.
11. Whether the `Cross-Origin-Resource-Policy: same-origin` the pane and the app keep is accepted by every client that frames
    them.
12. Whether Office's own page lets a frame of another site post a message to its parent in every client (the app's `ready` and
    `signin` messages), and whether the dialog opens from a click inside the frame in each browser's popup rules.
13. How the chat-only app shows a key the host has not accepted: it has no Hosts section, so the PIN pairing of the full app is
    not reachable in the pane. On the computer that runs the host, `office_local` accepts the page's key by itself; on any other
    host the host-side `canoa accept` is the route.
14. Whether Office on Windows refuses a plain-HTTP localhost page (Microsoft says HTTPS is strongly recommended and not strictly
    required in every scenario), and whether the web view inside Office has the same loopback and mixed-content rules as Edge,
    which is what `e2e/local.mjs` ran in.
15. Where Office on Windows lists an add-in registered under `WEF\Developer`: not in a page that was read.
16. Whether Office keeps its web view's storage (the pane's key) between launches, and so whether the key is made again each time:
    the host accepts a new one in the same way, and the old one stays in the trust store until `canoa peers` removes it.
