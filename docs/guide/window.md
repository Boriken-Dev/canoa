# The window

The desktop app is one window: a list of your sessions on the left, the conversation in the middle, and panels (files, a terminal, details) you open beside it. This page follows one session from start to finish. The example is a small repository whose test fails because a function subtracts where it should add.

## Start a session

Press **Ctrl+N** (or choose **New session** at the top of the list). The page asks "What should we work on?":

- **Chat** is a conversation with no folder. **Workspace** gives the agent a folder to work in, which is what you want for code.
- The first menu chooses where it runs (**Local** is this computer, other hosts you added are listed too) and the second chooses the folder. Folders you used recently are listed under **Recent workspaces**, one click away.
- Under the message box you choose the model and effort (they apply once the session starts), the agent, and whether it works in your folder (**Local**) or in a separate git worktree (**Worktree**).

The agent picker offers the agents installed on the host you chose. To install another agent, open **Store** or **Settings, Sources**. If an agent is removed, its existing conversations still show its name and the picker marks it **Not installed**.

![A new session waiting for its first message](../assets/screens/window-new-session-dark.png#only-dark)
![A new session waiting for its first message](../assets/screens/window-new-session-light.png#only-light)

!!! example "Worked example"
    1. Press **Ctrl+N**, choose **Workspace**, and choose the repository's folder.
    2. Pick **Worktree** so the agent's edits stay in a copy of the repository on a branch of their own, and your working folder is left alone.
    3. Type `The sum test fails. Find out why and fix it.` and press **Enter**.

    The session appears in the list as soon as the first message is sent.

## Sessions and tabs

Every session is a row in the list, grouped by what needs you:

| Group | What is in it |
| --- | --- |
| **Needs you** | A session waiting for an answer or an approval. It comes first. |
| **Pinned** | Sessions you pinned from the row's menu (the three dots). |
| **Working** | An agent is busy. |
| **Sessions** | Everything else that is current. |
| **Settled** and **Archived** | Finished and put-away sessions, folded away until you open the heading. |

![The session list and a conversation](../assets/screens/window-sessions-dark.png#only-dark)
![The session list and a conversation](../assets/screens/window-sessions-light.png#only-light)

A session you open becomes a **tab** above the conversation, so you can keep several in view and switch between them without losing your place. A tab and its row in the list choose the same session. Closing the last tab brings back the page for a new session.

The tabs never scroll. When they do not all fit, the ones you are not on get shorter titles, then only their icons or marks, and the last ones are in a **+N** menu at the end, which shows the mark of the one that needs you most. The tab you are on always keeps its title. Right-click a tab (or hold it, or press Shift+F10) for its menu: move it to a window, rename it, close it. Drag a tab, or press Ctrl+Shift with Left or Right, to move it; F2 renames it; the middle button, Delete or the x on it closes it. The tab is a single stop for Tab, and the arrows, Home and End go along the tabs.

![Three sessions as tabs, one of them waiting for an answer](../assets/screens/window-tabs-dark.png#only-dark)
![Three sessions as tabs, one of them waiting for an answer](../assets/screens/window-tabs-light.png#only-light)

On a narrow window, such as a phone or the browser's side panel, the list is a drawer that the menu button opens.

![The session list as a drawer on a phone](../assets/screens/window-sessions-phone-dark.png#only-dark)
![The session list as a drawer on a phone](../assets/screens/window-sessions-phone-light.png#only-light)

## The composer

The box at the bottom of a conversation is the composer.

- **Enter** sends. **+** attaches files or a folder reference, and the microphone dictates.
- Type **`/`** for a list of commands: the ones the agent offers (such as `/compact` and `/review`) and {{ name }}'s own (`/mode`, `/settings`, `/sources`, `/loadout`, `/delegate`).
- Type **`@`** to mention a file or folder from the session's workspace.
- The model button opens the model and effort picker, and the **Mode** button chooses what the agent may do without asking (see [Permissions](permissions.md)).
- When you switch a conversation to another agent or use **Delegate task**, the choices come from the host's installed agents.

![Typing a slash lists the commands](../assets/screens/window-slash-dark.png#only-dark)
![Typing a slash lists the commands](../assets/screens/window-slash-light.png#only-light)

![Typing an at sign lists files to mention](../assets/screens/window-mention-dark.png#only-dark)
![Typing an at sign lists files to mention](../assets/screens/window-mention-light.png#only-light)

![The model and effort picker](../assets/screens/window-models-dark.png#only-dark)
![The model and effort picker](../assets/screens/window-models-light.png#only-light)

## The panels beside a conversation

The buttons at the right of the conversation's header open panels: **Files** for the folder the agent works in, a **Terminal** in that folder, and **Details**. Details shows the machine, folder, branch and worktree, how much of the model's context is used, and the changes so far (uncommitted, in the last turn, or in the whole session) with the files they touch and **Open diff**.

![The details panel of a session](../assets/screens/window-details-dark.png#only-dark)
![The details panel of a session](../assets/screens/window-details-light.png#only-light)

A panel's bar holds its tabs (which never scroll, as above), **+** for another one, and at its end the panel's menu, **Fill the work area** (and **Restore the layout**) and **Close the panel**. The panel's menu holds what the tab you are on can do (for a terminal: split, copy, paste, attach), **Move to the bottom panel** or **Move to the right panel**, **Open in a window** and **Place the panel** (as the width decides, beside, over the page or full screen). Drag the line between a panel and the conversation to resize it: the right panel takes 320 pixels at least and half the window at most, the bottom panel 140 pixels at least and 60% of the window at most. A panel you close or leave keeps what it showed, and so does each session's own.

**Open in a window** (in the panel's menu) moves the whole panel to a window of its own, in a browser too; **Back to the main window** there brings it back. A file or a terminal in that window opens in it. To give a single file or terminal a window of its own, use its own window button in the main window.

Messages from the app, such as an action that failed, appear at the bottom of the window they concern. An error stays until you dismiss it; anything else goes after a few seconds, or stays while the pointer is on it.

!!! example "Back to the example"
    The agent reads `src/calc.js`, proposes the one-line fix and asks before it writes. You answer the card (see [Permissions](permissions.md)), the agent runs the test again, and the Details panel lists `src/calc.js` among the changed files. Open the diff to review it, then merge the worktree's branch as you would any other.

## The assistant

When the host has an assistant (this needs `[host.assistant]` in the host's configuration), a button at the foot of the rail, and **Ctrl+Alt+I** (**Control+Command+I** on a Mac), open it as a panel over the right of the window; the same keys hide it. It is one lasting conversation that every device you use joins. Its composer shows only the source and model its setup chose, with nothing else to pick. Its header can widen the conversation into the middle of the window or open it in a window of its own, as any conversation can, and the conversation is also in the session list like any other. Without `[host.assistant]` the button and the keys are not there.

### The assistant's memories

The assistant keeps what it learns about you as memories, and you can see all of them. The memory button in the assistant's header replaces the conversation with the list, newest first: each memory shows its title (or the start of its text) and when it was written, and **Back to the conversation** returns.

- **Open** a memory (click it) to read its whole text and the earlier revisions kept of it.
- **Forget** removes a memory and its earlier revisions after you confirm. It cannot be undone.
- **A mark** appears on a memory the assistant wrote after it had read something others wrote, such as the body of an email. The mark says what it was exposed to, and that the memory is kept out of the context a new conversation starts with. **Clear the mark** once you have read the memory and trust it: it is written again as yours, and the assistant starts from it again.

If the host has no memory service, the list is replaced by the host's own words saying so, with **Try again**.

## For you

An agent does not have to stop to ask you something. It can leave a question, a thing only you can do, or something to look over, say what it assumes meanwhile, and go on working. **For you**, in the rail, lists what every conversation left, with a count of the ones waiting for you; the **For you** panel beside a conversation lists that conversation's. A conversation with something open has a small inbox mark on its row. That is not **Needs you**, which means the session is stopped until you answer.

Open a card to read everything the agent wrote for you to decide with: the details, what it does meanwhile, when it needs the answer, and the files and addresses it names, which open there. Pick an option (the agent's suggestion is marked **Recommended**), write what you want, or both, and:

- **Answer** sends it. The agent gets it with its next step, or, when its conversation is idle, in a turn of its own that the conversation shows as your answer with a link back to the card. The card says which happened. If it is not known whether the answer arrived, **Send again** sends it; if it waits because the conversation is closed, **Continue now** opens it.
- **Ask back** sends the agent a question about the question.
- **Later** takes it out of the count until the time you choose.
- **Decide yourself** tells the agent to choose.

You never have to open the conversation, though **Open conversation** takes you to it. The lists **Open**, **Answered** and **Settled** keep every ask readable, and a menu narrows them to one folder. An answer you have not sent stays in its card, and one given in another window is shown to you before yours can replace it. The answer is your word on that question only: it gives the agent no permission.

To see and answer **For you** in the browser extension's side panel, turn on **Show what agents left for you in the browser extension** under **Hosting** (off by default; it gives the browser this and no other access). Agents started outside {{ name }} (such as Claude Code, Codex or Antigravity using `{{ program }} mcp-asks`) appear in the same list; because {{ name }} cannot start a turn in a program it does not run, your answer reaches it with its next `canoa-asks` call, or through a hook of its own running `{{ program }} asks waiting` (see [the host](../host.md#asks-from-the-command-line)).

## On a phone-sized window

Everything above works at phone width. The conversation takes the whole window, the list becomes a drawer, and a panel opens over the whole window, with an arrow back to the conversation.

![A new session at phone width](../assets/screens/window-new-session-phone-dark.png#only-dark)
![A new session at phone width](../assets/screens/window-new-session-phone-light.png#only-light)

Next: [Permissions](permissions.md), [The Store](store.md), [Accounts](accounts.md), [Settings](settings.md).
