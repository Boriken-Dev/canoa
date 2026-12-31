#!/bin/bash
# Text streams through three resizes, then a permission question is answered.
# Usage: stream_and_resize.sh DIR   (DIR holds the compiled program as `tui` and `agent.py`)
D=$(cd "$1" && pwd) || exit 2; T="tmux -L canoatry"
trap 'tmux -L canoatry kill-server 2>/dev/null' EXIT
chmod +x $D/tui; export LANG=C.UTF-8
$T -f /dev/null new-session -d -s a -x 100 -y 24 "bash --norc"
$T set -g history-limit 5000
$T send-keys -t a "cd $D; PS1='PROMPT> '; clear; ./tui python3 agent.py" Enter; sleep 2
$T send-keys -t a "a long one" Enter; sleep 1.5
$T resize-window -t a -x 60 -y 20; sleep 1.5
$T resize-window -t a -x 38 -y 14; sleep 1.5
echo "=== while streaming at 38 x 14"; $T capture-pane -t a -p | cat -A | sed 's/\$$//' | tail -14 | cut -c1-110
$T resize-window -t a -x 110 -y 26; sleep 5
$T capture-pane -t a -p -J -S - > $D/all.txt
echo "=== lines of the long answer: first seen, count of each"; grep -oE "Line [0-9]{3}" $D/all.txt | sort | uniq -c | awk '{n[$1]++} END {for (k in n) print k" time(s): "n[k]" lines"}'
grep -oE "Line [0-9]{3}" $D/all.txt | awk '{print $2}' > $D/o; sort -c $D/o && echo "in order"
echo "=== hints or prompt rows left in history"; $T capture-pane -t a -p -J -S - -E -1 > $D/history.txt; grep -cE "Working|to stop" $D/history.txt; grep -cE "^› *$" $D/history.txt
$T send-keys -t a "a step" Enter; sleep 2.2
echo "=== question"; $T capture-pane -t a -p | tail -16
$T send-keys -t a "2" ; sleep 0.3; $T send-keys -t a Enter; sleep 1
echo "=== after the answer"; $T capture-pane -t a -p | tail -6
$T send-keys -t a "draft" ; sleep 0.3; $T send-keys -t a C-d; sleep 0.3; $T send-keys -t a C-c; sleep 0.3; $T send-keys -t a C-c; sleep 0.8
echo "=== after Ctrl+D with a draft, Ctrl+C, Ctrl+C"; $T capture-pane -t a -p | tail -5; $T display -p -t a 'cursor shown: #{cursor_flag}, wrap: #{wrap_flag}, alternate: #{alternate_on}'
$T send-keys -t a "./tui python3 agent.py" Enter; sleep 1.5; P=$(pgrep -f "^python3 agent.py" | tail -1); kill -9 $P; sleep 1.2
echo "=== after the agent was killed"; $T capture-pane -t a -p | tail -4; $T display -p -t a 'cursor shown: #{cursor_flag}'
