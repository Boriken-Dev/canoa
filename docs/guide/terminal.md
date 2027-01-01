# The terminal

{{ name }} runs in a terminal as well as in the window, the web page and the phone. The sessions are the same ones.

## Start

`{{ program }}_tui` with no program opens the host through `{{ program }} link`, in the current folder. It uses `{{ program }}` beside that program, or the one on `PATH`. `--host PROGRAM` names another.

`--agent NAME` chooses an agent. One agent, or the one this folder last used, skips the list. `--resume` lists earlier sessions of this folder, newest first, and `--resume ID` opens one. With a program and its arguments, it talks to that program.

`--plain`, a dumb terminal, or output that is not a terminal prints numbered lines and does not redraw.

## While you type

Type `/` for the agent's commands. Tab completes the marked one, or the first. Type `@` for files and folders of this folder. A folder ends with `/`. Twenty are listed, and the rest are counted. The arrows move the mark. A digit stays in what you are writing. Enter sends it.

When the agent has said them, one line under the prompt shows the model, the mode and what is left of its usage.

While the agent works, its plan is a numbered checklist: done, in progress, to do, or cancelled. That checklist changes with the plan. The finished text keeps a copy when the plan ends, or when the steps change as a whole, and not on every status.

A permission shows the lines an edit removes and adds. One that another window answered first closes here, with a line that says so.
