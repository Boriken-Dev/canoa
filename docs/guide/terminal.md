# The terminal

{{ name }} runs in a terminal as well as in the window, the web page and the phone. The sessions are the same ones.

## Start

`{{ program }}_tui` with no program opens the host through `{{ program }} link`, in the current folder. It uses `{{ program }}` beside that program, or the one on `PATH`. `--host PROGRAM` names another.

`--agent NAME` chooses an agent. One agent, or the one this folder last used, skips the list. `--resume` lists earlier sessions of this folder, newest first, and `--resume ID` opens one. With a program and its arguments, it talks to that program.

`--plain`, a dumb terminal, or output that is not a terminal prints numbered lines and does not redraw.
Chat uses the terminal's foreground and background colours. The `+` and `-` on diff lines show what was added or removed, and reverse video marks the changed text within those lines. Set `NO_COLOR` to turn off styling while keeping redraws.

## While you type

Type `/` for the agent's commands. Tab completes the marked one, or the first. Type `@` for files and folders of this folder. A folder ends with `/`. Twenty are listed, and the rest are counted. The arrows move the mark. A digit stays in what you are writing. Enter sends it.

When the agent has said them, one line under the prompt shows the model, the mode and what is left of its usage.

While the agent works, its plan is a numbered checklist: done, in progress, to do, or cancelled. That checklist changes with the plan. The finished text keeps a copy when the plan ends, or when the steps change as a whole, and not on every status.

Enter during that work queues what you wrote, and the lines that wait are shown. Alt+S sends it now into the running turn, when the agent can take it. Alt+U takes the last waiting line back into an empty draft. Esc stops the turn and keeps what waits.

`/model`, `/mode` and the session's other options, except an agent, are listed with the agent's own commands. The agent's command wins when the name is the same. Each one opens a list of what the session offers. `/help` lists the keys and these commands. `/new` starts another conversation, and `/resume` opens an earlier one of this folder, without leaving the program. Both need the host. A line names the conversation as it opens.

Long code lines and single long words stay whole so copying them from the terminal does not split them, while prose wraps at spaces. Type `/copy` to copy the agent's last reply as Markdown to the clipboard through the terminal (OSC 52, including over SSH and tmux), or `/copy code` for its last code block. In plain mode, `/copy` says it needs a terminal.

Up on the first row and Down on the last row walk what you sent in this conversation. In the middle of a message they move between its rows. A paste of many lines shows as one line that says how many, and Enter sends the whole paste.

Drop a PNG, JPEG, GIF or WebP file into the terminal, or use Alt+V to paste an image from the clipboard. An attachment appears as `[image 1: name.png]`. Erase that marker to remove the attachment. Images can be up to 5 MiB each, with up to eight per message. Queued messages keep their images. Recalling a message drops any marker whose image is no longer available. When the agent cannot take images, the terminal says so and sends the text.

Alt+E opens the draft in `VISUAL` or `EDITOR`, including arguments such as `code --wait`. The terminal returns to the conversation when the editor exits.

## Open conversations

When you use the host, `/new` starts a conversation and `/resume` opens an earlier one. The conversation you leave keeps working, with its own words, draft and queued messages.

Type `/sessions` or press Alt+O to see what is open. Conversations that need an answer come first, then turns that finished or failed since you last looked, then working and idle conversations. Each row shows its title, agent, state and any folder different from the one where you started the terminal. Type a number or move with the arrows, then press Enter to switch. Esc goes back.

Page Up and Page Down browse the messages of the current conversation. If you switch with Alt+O, {{ name }} keeps your place in those messages. Press Esc to return to the prompt.

When another conversation asks for an answer, {{ name }} shows how many need you, writes one notice and rings the terminal bell. `--quiet` silences the notice and bell. In plain mode, type a row number and press Enter. Use **Back** to return. Each conversation's new output appears only while you are viewing it.

Use `/close` to end the conversation you are viewing, or choose **Close a conversation** from the list to end one by number. When you quit the terminal, shared conversations stay open on the host until its idle limit, the agent exits or the host stops. The others end with their links. A line says what happens to the conversations you were away from.

### Open the same conversation in {{ name }}

Type `/open` to see **Desktop app** and **Web page**. The list explains any unavailable choice. Choose **Desktop app** to launch it or bring its window forward on this conversation. Choose **Web page** to open your browser, or copy the address printed in the terminal. If ask notices have a separate address for your phone, {{ name }} shows that too. The browser needs its usual access to the host.

The conversation stays open here while you use the other screen. Both clients see the turn and the first permission answer settles it for both. Messages queued here stay in this terminal. Type here to continue, or use `/resume` later to pick a conversation in this folder, including one started on another screen. In plain mode, enter the number of the choice you want.

## Subagents

When an agent hands off work, {{ name }} shows a row with the task's title, agent or model when known, state, and elapsed time. The row updates while the task runs. A failed task shows the reason when one is available. The status line counts working subagents.

Type `/subagents` to see the conversation's task tree. Within each branch, tasks waiting for you come first, followed by working and finished tasks. Move with the arrows and press Enter to read the task's brief, replies, tools, and result or error when available. Press Esc to go back. A permission shows which subagent asks and counts toward the conversation needing you in `/sessions`.

In the tree, press S to stop the selected task or T to stop it and the tasks it started. Only the agent that started one of its own subagents can stop it.

In plain mode, {{ name }} prints a line at the start and end of each task. Type `/subagents` for the numbered tree and `/subagents 2` to read its second entry.

## For you

When an agent leaves something that needs your attention, {{ name }} shows a notice and counts the items waiting under the prompt. Type `/foryou` to read them. Your workspace comes first, with open items before answered ones. Items from other workspaces show their folder.

Type an item's number or move to it with the arrows, then press Enter. The item shows who asked, what they wrote, their references, and the conversation so far. Select a choice by number. If several choices are allowed, select each one you want. Choose **Your words** to write your own answer or a follow-up, then press Enter to return to the actions. Choose **Answer** to send your answer or **Ask back** to send a follow-up without answering.

Choose **Later** to put an item off for an hour, until tomorrow morning, or for a week. **Decide yourself** leaves the decision to the agent. You can reopen a dismissed item. If an item changes before you send, review the newer version and choose again. Esc goes back and keeps your chat draft. In plain mode, enter the numbers on the printed lines and use **Back**. For you needs a host that offers the service.

## Accounts, roles and usage

Type `/usage` to see each account the host knows, with the current conversation's account first and marked. Each limit sits on one line with a short bar, the percent left, and when it refills in your own time. Metered API keys show what went through {{ name }} today and in the last 30 days. Unreported limits say so and are never shown as 0% or full. Opening `/usage` shows what the host holds at once, then refreshes each account on its own so one failure does not hold up the others. Press R to read again or Esc to return. When the tightest limit of the current account runs low, the status line under the prompt names what is left.

Type `/accounts` to see every account, its state (ready, signed out, refused, or held by another program) and which agents use it. Choose an account to read its details. Where the host lets this conversation go on with another account, choose **Use for this conversation** to switch now for your next message. Signing in is not done in the terminal; each row names where to sign in ({{ name }}'s desktop app, its web page, or `{{ program }} accounts` on the command line, whichever this host offers).

Type `/roles` to see each role, which member serves it now, and why the others cannot in the host's own words. Choose a role to inspect its members or start a new conversation on it. When the host moves a conversation to another member of its role, {{ name }} notes the move in one line. When a role asks before moving, the question and its choices appear like a permission and close if settled elsewhere.

In plain mode, `/usage`, `/accounts` and `/roles` print numbered lines. If an agent announces a command of the same name, the agent's command wins.

## Keyboard shortcuts

Type `/keys` to see the current bindings and the IDs you can set in `{{ config_file }}`. Reopen the terminal after editing the file. Put `stop_turn_esc` and `show_changes` in `[shortcuts]` to share them with the desktop. Put the other terminal IDs in `[terminal_shortcuts]`. That includes `recall_prompt` and `paste_file`, which have fixed gestures on the desktop.

```toml
[shortcuts]
show_changes = "F6"

[terminal_shortcuts]
editor = "Alt+G"
unqueue = "none"
```

Use `none` to unbind a shortcut. Entries without an ID in `/keys`, such as Tab completion and Ctrl+A to move to the start of a draft, are fixed. A single startup line names unknown IDs, chords the terminal cannot send, and bindings that claim the same chord. Those shortcuts keep their defaults. Starting the client with an agent command uses the default bindings. In plain mode, Enter still submits each input line.

## Notices and changes

When the terminal reports that its window is in the background, a finished turn or a new question sends a terminal notice. A plain terminal that reports focus writes a line instead. Use `--quiet` to turn off notices.

Tool updates and permission questions show the lines an edit removes and adds. When the preview is truncated, press F4 to write the whole available change into the transcript. One that another window answered first closes here, with a line that says so.
