#!/bin/bash
# Ctrl+C stops a turn, clears a draft, leaves an agent that does not stop, and never reaches the agent as a signal.
# Usage: ctrl_c.sh DIR   (DIR holds the compiled program as `tui` and `agent.py`)
D=$(cd "$1" && pwd) || exit 2; T="tmux -L canoatry"
trap 'tmux -L canoatry kill-server 2>/dev/null' EXIT
chmod +x $D/tui; export LANG=C.UTF-8
$T -f /dev/null new-session -d -s a -x 90 -y 20 "bash --norc"
$T send-keys -t a "cd $D; PS1='PROMPT> '; stty -a > before; clear; ./tui python3 agent.py" Enter; sleep 2
$T send-keys -t a "a long one" Enter; sleep 1.2; $T send-keys -t a C-c; sleep 0.6
echo "=== Ctrl+C in a turn: the agent lives:"; pgrep -fc "^python3 agent.py"
$T send-keys -t a "draft"; sleep 0.3; $T send-keys -t a C-d; sleep 0.2; $T send-keys -t a C-z; sleep 0.3; $T send-keys -t a C-c; sleep 0.5
echo "=== draft cleared, still running:"; pgrep -fc "^python3 agent.py"; $T capture-pane -t a -p | grep -v '^$' | tail -3
$T send-keys -t a "a deaf long one" Enter; sleep 0.8; $T send-keys -t a C-c; sleep 0.7; echo "=== deaf agent:"; $T capture-pane -t a -p | grep -v "^$" | tail -2; $T send-keys -t a C-c; sleep 0.9; $T send-keys -t a "stty -a > after; cmp before after && echo same modes" Enter; sleep 0.5
echo "=== ended:"; pgrep -fc "^python3 agent.py"; $T capture-pane -t a -p | grep -v '^$' | tail -3
