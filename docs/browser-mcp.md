# Browser MCP and Chromium DevTools

The Chromium extension has an **MCP JSON-RPC handler** and a grant-checked browser tool dispatcher. Nothing listens in the browser: it reaches an agent over a proven link, either declared to a session of {{ name }}'s own chat or standing for a program on a paired machine, as [browser integration](browser.md) describes. The peer is what the link's proof showed. Do not expose the handler through website messages or accept a caller-supplied peerId as verification.

## Available MCP methods

The handler supports initialize (2025-06-18 and 2025-11-25 profiles), ping, tools/list and tools/call, with logging/setLevel for a program with no session, whose server sends one log message: the one saying a person turned it off. Listing is filtered by the verified peer's browser-owned grants; each call is separately authorized by peer, origin, tab ID and capability.

## An agent outside any session

`{{ program }} mcp-config --browser edge` prints the entry for the browser on this computer, for any client that starts stdio MCP servers; `--browser chrome` the one for Chrome, and `--ssh HOST` the one for a browser on a computer you reach by `ssh`:

```json
{ "mcpServers": { "canoa-edge": { "type": "stdio", "command": "/abs/path/{{ program }}", "args": ["browser-mcp", "--browser", "edge"], "env": { "AGENTIC_PEER_HOME": "/home/ana/{{ home_dir }}" } } } }
```

The same as commands, with the browser on another computer in the second of each pair:

```sh
claude mcp add --scope user canoa-edge -- {{ program }} browser-mcp --browser edge
claude mcp add --scope user laptop-edge -- ssh -T -o BatchMode=yes laptop {{ program }} browser-mcp --browser edge
codex mcp add canoa-edge -- {{ program }} browser-mcp --browser edge
codex mcp add laptop-edge -- ssh -T -o BatchMode=yes laptop {{ program }} browser-mcp --browser edge
```

`--scope user` gives the entry to every session of Claude Code on this computer, but for those a website opens through {{ name }}: which agents start without your own servers there, and which cannot, is in [browser integration](browser.md#from-a-terminal-claude-code-codex-and-any-other-mcp-client).

What an agent has when {{ name }} or the browser is not there, and who can use it, is in [browser integration](browser.md#agents-that-drive-the-whole-browser). A call whose connection ended before its answer is not sent again: the agent is told that whether it was done is not known.

## The tools of a machine that drives the browser

| For | Tools |
| --- | --- |
| Tabs and windows | `browser_list_tabs`, `browser_new_tab`, `browser_activate_tab`, `browser_close_tab`, `browser_close_window`, `browser_release_tab`, `browser_resize` |
| Going somewhere | `browser_navigate`, `browser_history` (back, forward, reload) |
| Reading | `browser_snapshot` (the accessibility tree, with a reference for each element, its frames included), `browser_read_page` (text), `browser_screenshot` (the view, an element or the whole page) |
| Acting, by reference, selector or point | `browser_click`, `browser_hover`, `browser_drag`, `browser_scroll`, `browser_type`, `browser_press`, `browser_fill`, `browser_fill_form`, `browser_select`, `browser_check`, `browser_upload` |
| Dialogs and waiting | `browser_dialog` (a page's alert, confirm or prompt never hangs the tab), `browser_wait` (a text, an element or a quiet network) |
| Looking inside | `browser_evaluate`, `browser_console`, `browser_network`, `browser_devtools` (any DevTools command) |
| What a site offers | `browser_list_webmcp`, `browser_call_webmcp`, `browser_discover_mcp` |

A long result is cut, says how much was left out, and takes an `offset` to go on. In the build without the debugger, clicks and keys are the page's own events and not the browser's, there is no console, network or DevTools tool, and a frame of another site is read through scripts.

## Installing the build with the debugger

Driving a browser with real clicks and keys needs the build whose manifest has the `debugger` permission. It is loaded unpacked, from a folder of its own that is not a checkout:

```sh
python app/tool/build.py chromium --debug --install   # builds, and puts the files in ~/{{ home_dir }}/browser-extension (or --install DIR)
python app/tool/install_extension.py [--to DIR]       # the files alone, from a build made before
```

To another computer, any copy will do: `scp -r build/chromium-debug/. laptop:{{ home_dir }}/browser-extension/`.

**Once in each browser, by hand** (a browser lets no script do these):

1. Open `chrome://extensions` or `edge://extensions` and turn on **Developer mode**. Leave it on: without it Chrome turns an unpacked extension off the next time that loads itself again, as each update does.
2. **Load unpacked**, and choose the folder.
3. In the extension's details, turn on **Allow access to file URLs**, if agents are to hand files to pages.
4. On the extension's permissions page, with {{ name }} running, type the PIN that `{{ program }} pair --native` shows, and turn on **Let agents on** NAME **drive this browser**.

**By a script:** building, putting the files there and every later update, `{{ program }} native install` (which registers {{ name }} with the browsers, for your account), `{{ program }} pair --native` (which prints the PIN) and `{{ program }} mcp-config --browser`.

**Updates.** Run the same command again. The extension looks at its folder each minute and loads the new build itself, once every file is the one the build names, no agent has worked for a minute and no page of the extension is open; its permissions page has **Start it now**. The manifest's `key` keeps the extension's id, so its key, its pairing and what you chose stay. An update that asks for a new permission can make the browser turn the extension off until you accept it.

**What the browser shows.** While an agent uses a tab, a bar across the browser's windows says that the extension started debugging this browser. It goes when the agent rests. **Cancel** on it stops every agent and turns the switches off. Developer mode's own reminder about unpacked extensions may show when the browser starts.

## A program on a paired machine, one tab at a time

`{{ program }} mcp-config --peer <browser peer id>` prints an entry for any stdio MCP client, with no secret in it:

```json
{ "mcpServers": { "canoa-browser": { "type": "stdio", "command": "/abs/path/{{ program }}", "args": ["mcp-shim", "--peer", "sha256:…"], "env": {} } } }
```

Before a person allows a tab, `tools/list` answers `browser_request_access` alone. With nothing connected, `initialize` is answered with a JSON-RPC error saying so, and the server exits. The official SDK's stdio client and real Claude Code were both run from this entry against real Edge.

The Browser Permissions page requests actual Chrome host access and then stores a short-lived browser-owned grant. A cryptographically verified peer is still required before the MCP handler accepts any request. Granting a PeerId typed into the page does not automatically pair it.

Read and interaction tools include browser_list_tabs, browser_read_page, browser_click, browser_fill, browser_list_webmcp, browser_call_webmcp and browser_discover_mcp. Website MCP hints are read but never connected automatically.

## Elevated Chromium DevTools

The normal manifest has **no debugger permission**. For diagnostics, run `python app/tool/build.py chromium --debug` from the repository root. This writes a separate unpacked extension to `build/chromium-debug/`, using `manifest.debug.json` as its manifest; [Installing the build with the debugger](#installing-the-build-with-the-debugger) says how to load it. For an agent given one tab, a second browser.debug grant is still required for the authenticated peer and specific tab and origin.

browser_debug_command uses chrome.debugger.attach/sendCommand with an allowlisted subset of the Chrome DevTools Protocol: Runtime.enable, Runtime.evaluate, Runtime.getProperties, DOM.getDocument, DOM.querySelector, DOM.describeNode, CSS.getComputedStyleForNode, Log.enable, Network.enable, Network.getResponseBody, Performance.enable, Performance.getMetrics and Page.captureScreenshot.

Runtime.evaluate can execute arbitrary JavaScript in the inspected tab and may access sensitive page data; it is an elevated permission, not ordinary browser.read. Responses are size bounded. The adapter detaches on tab close and navigation. browser_debug_detach releases the attachment. browser_debug_events retrieves bounded console logs, JavaScript exceptions and network events from an active CDP attachment (after enabling the respective CDP domains). Unsupported CDP commands are rejected by default.

This is a diagnostic implementation, not a production remote debugging endpoint. A service worker cannot be treated as a trusted principal merely because it receives a message from a {{ name }} page. An agent pairing UI, an audit trail and a run against a real agent are still required. The extension now includes a local Browser Permissions page under its Options menu, allowing explicit per-peer, tab, origin, capability and expiry grants; this page is not itself proof of an authenticated remote agent.

## Browser differences

Chrome and Edge share the Chromium adapter. Firefox has different debugger/DevTools APIs, and Safari has separate extension limitations; neither is implemented by this Chromium-specific CDP path.

See Chrome's debugger API documentation: https://developer.chrome.com/docs/extensions/reference/api/debugger/
