# The Store

The Store is where you add to what your agents can use. It is the last icon of the rail at the left of the window, and **Settings, Store** has the button that opens it.

Everything in the Store is listed in a catalog, and a catalog is a source you choose: {{ name }} reads the entries from it, shows what each one is and where it comes from, and installs nothing until you say so. A catalog entry is one of these:

| Type | What it adds |
| --- | --- |
| **Overlays** | A folder of rules, skills, MCP servers and settings that an agent starts with. |
| **Skills** | Instructions an agent loads when they apply. |
| **MCP servers** | Tools an agent can call. |
| Others | A library can add a type of its own, such as programs ({{ name }} installs Node.js, Python, PowerShell and others as Store programs) or speech models. |

![The Store: installed overlays and what Discover offers](../assets/screens/store-loadouts-dark.png#only-dark)
![The Store: installed overlays and what Discover offers](../assets/screens/store-loadouts-light.png#only-light)

Each type has **Installed** and **Discover** tabs and a search box. Open an entry to see what it says about itself, what it carries (rules, requirements, scripts it runs), where it comes from and the digest it was checked against.

![An overlay's page: what the catalog says, and what the overlay says about itself](../assets/screens/store-overlay-dark.png#only-dark)
![An overlay's page: what the catalog says, and what the overlay says about itself](../assets/screens/store-overlay-light.png#only-light)

!!! example "Worked example: give an agent a team's review rules"
    1. Open the Store, choose **Overlays**, and open that type's settings with the button at the top of the page. Under its catalogs, add your team's catalog by the address it gives. The Store reads it; nothing is installed yet.
    2. Back in the Store's **Overlays**, go to **Discover** and open the entry named `review`.
    3. Read what the catalog says and what the overlay says about itself. If the two disagree, or the digest does not match, {{ name }} says so on the page.
    4. Install it, then start a session. The agent starts with the overlay's rules and skills.

    Removing it from **Installed** takes it away again.

Each Store type lists its own catalogs, and you add one in that type's settings. Catalogs and what they may install are also settings of the host, which [the host's page](../host.md) describes for people who run one.

## Update all

When **Installed** lists updates for the current type (such as **Overlays**, skills or programs), **Update all** checks what each update changes, asks once for confirmation across every listed item, and applies them together. While a run is in progress, choose **Minimize** on any Store page (including **Overlays** on a host without program stores) to keep working elsewhere; the tasks bar shows its progress, opens it again on click, and removes the finished run once closed.

Any item that becomes updatable as a result of the run is checked and applied in the same run. An item that cannot be updated (or whose planned target changed before it ran) stays listed with its reason instead of failing silently or offering the same update again.
