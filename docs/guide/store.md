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

## Install, Update and Update all

A press on **Install**, **Update** or **Update all** is the yes: the work starts at once, with no plan to confirm first. What the plan would have shown is said while it runs (what a program changes outside {{ name }}'s folder, what it runs, a file the publisher gives nothing to check, the publisher's notices, an overlay's manifest that changes) and stays readable afterwards: in the program's progress, in the job's page of the tasks bar, or in the summary of **Update all**.

To read the plan first, open the small arrow beside the button (or the item's **…** menu) and choose **See what changes first**. It shows the plan with a button of its own, and nothing changes until you press it.

Only three things still ask before they run: a choice only you can make (the values an MCP server needs, the form of a model's file, a question the host's job asks while it runs), the first install of a file the publisher gives nothing to check it against (an update of what is already installed does not ask again), and removing something. An overlay's preparation, which runs outside any agent, is asked about as before.

## Update all

When **Installed** lists updates for the current type (such as **Overlays**, skills or programs), **Update all** starts at once: each item is planned and applied as one step, and the next one is planned while the one before it downloads, so the first change comes after the first plan and not after all of them. You can close the screen and the run goes on; choose **Minimize** on any Store page (including **Overlays** on a host without program stores) to keep working elsewhere; the tasks bar shows its progress, opens it again on click, and removes the finished run once closed.

Any item that becomes updatable as a result of the run is checked and applied in the same run. An item that cannot be updated stays listed with its reason instead of failing silently or offering the same update again.
