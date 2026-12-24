# The browser extension

The {{ name }} extension for Chrome, Edge and Chromium puts the chat in the browser's side panel, and lets an agent use a tab of the browser when you allow it, one tab at a time. It uses the {{ name }} on the same computer by default, so the agents, sessions and settings are the ones of the desktop app.

![The extension's panel when {{ name }} is not installed on this computer](../assets/screens/ext-panel-dark.png)

The extension's own pages are drawn in one dark scheme whatever the browser prefers, so their pictures have no light copy. The picture shows the panel before {{ name }} is paired: it says so, offers the Store and **Manage sources**, and its own agents still work.

## Get it and pair it

Until a store listing exists, the extension is loaded unpacked:

1. Build it with `python app/tool/build.py chromium`, which packages the chat into the extension's folder, or use `clients/browser/chromium/` from a checkout (see [Getting started](../getting-started.md)).
2. In the browser open `chrome://extensions`, turn on **Developer mode**, choose **Load unpacked** and pick the folder. The extension opens its **Before you start** page once.
3. Let the extension find the app: run `{{ program }} native install` once. The desktop app does the same each time it starts.
4. Pair it with a PIN. In the app open **Hosting**, choose **Pair the browser extension**, and type the six digits it shows in the extension. `{{ program }} pair --native` does the same from a terminal.

When {{ name }} is not running the extension says so and offers **Start {{ name }}**.

![The page the extension opens once, saying what an agent can do with a tab](../assets/screens/ext-welcome-dark.png)

## The panel is chat and nothing else

The panel opens on the conversations of the page in front of it, each with **Resume**, and **New conversation**. When your host has an [assistant](window.md#the-assistant) it is the first one listed. The source and model are already set (the default profile's, else the last ones you used), so you can type at once. The conversation works in a folder of its own for the site, which you are never asked for.

Anything more (a workspace, a terminal, files, Settings, effort or the permission mode) is **Open in {{ name }}**, which opens the whole app on the conversation you are in.

## Move a conversation to a full page

**Open in a full page** in the panel's menu opens the whole app in a tab and hands it the conversation in front, once: what you had written and not sent (with the files you chose and the conversations or files you mentioned in it) and how far you had scrolled. The page loads, connects to your host by itself, opens the conversation, and only then takes them; the panel then empties its box and says where the conversation went, with **Show it** to bring that tab forward. Nothing is kept in step afterwards: from then on the draft is the page's.

If anything goes wrong the panel keeps everything as it was and says why in plain words:

- the page was closed before it took the conversation, or did not answer in time;
- the host shows a conversation to one client only, so the page could not open it;
- the page found the conversation outside the hosts this browser is paired with, or a file over the limits a message has;
- the link between the two pages ended before the page answered: the panel keeps your draft, and the page may have a copy.

A conversation not started yet has nothing to open on, so its page opens as it always did, and so does one whose draft is too long to carry. A full page opened any other way, or loaded again, is an ordinary full page. No key, token or pairing goes between the two pages: the page connects to the host as it always did, and only a page of the extension itself can take part.

## Let an agent use a tab

Nothing is shared until you choose it. When an agent wants to read a page it asks for access with a reason, and the extension opens its own window (a web page cannot draw over it) to ask you: you see the agent's words and where it runs, pick the tab, and pick for how long. Only `http` and `https` tabs can be offered.

!!! example "Worked example: read the page I am looking at"
    1. In the side panel start a session and write `Summarise the page in my current tab.`
    2. The agent asks for access. The window names the agent and its reason; choose the tab and **15 minutes**.
    3. The agent reads the page and answers. If you refuse, or do not answer within two minutes, it gets no access and cannot ask again for 30 seconds.
    4. Navigate the tab to another page, or close it: the grant ends on its own.

What a page says can try to talk an agent into things, and a grant lets it act on that. Share a tab the way you would show it to the agent yourself, and be careful with banking, mail and anything private. Acting in a page (clicking and typing as you) is a separate permission from reading it.

## Take it back

**{{ name }} browser permissions** (from the extension's options) lists every grant with the agent, the tab and the time left, and ends any of them at once. The same page grants access by hand and holds the switch for a program on another machine.

![The browser permissions page](../assets/screens/ext-permissions-dark.png)

## Agents the extension can reach

The **{{ name }} agents** window lists the agents the browser can use: those of {{ name }} on this computer, and ones you add by hand (a name, an address, the agent's peer id and the method it proves by) or find with **Look for agents nearby**. A key is accepted only after you pair it, and a changed key is refused.

![The agents window](../assets/screens/ext-agents-dark.png)

Websites can use your agents through `document.acp`, only for a site you allowed, with the agent's working folder hidden from the page. How that, the grants and the tab tools work in detail is in [Browser integration](../browser.md) and [Browser MCP and DevTools](../browser-mcp.md).
