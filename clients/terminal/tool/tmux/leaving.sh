#!/bin/bash
# Five ways out: the terminal's settings, cursor and exit code afterwards.
# Usage: leaving.sh DIR   (DIR holds the compiled program as `tui` and `agent.py`)
D=$(cd "$1" && pwd) || exit 2; T="tmux -L canoatry"
trap 'tmux -L canoatry kill-server 2>/dev/null' EXIT
chmod +x $D/tui
try() { # name, keys to send
  $T -f /dev/null new-session -d -s "$1" -x 90 -y 24 "bash --norc"
  $T send-keys -t "$1" "cd $D; stty -g > $1.0; ./tui python3 agent.py; echo code \$?; stty -g > $1.1" Enter; sleep 1.5
}
end() { sleep 1.2; cmp $D/$1.0 $D/$1.1 && echo "$1: modes put back, $($T display -p -t $1 'cursor #{cursor_flag} wrap #{wrap_flag}'), $($T capture-pane -t $1 -p | grep -o 'code [0-9]*' | tail -1)"; }
try eof; $T send-keys -t eof C-d; end eof
try intr; $T send-keys -t intr C-c; end intr
try agentgone; kill -9 $(pgrep -f '^python3 agent.py' | tail -1); end agentgone
try term; kill $(pgrep -f '^./tui python3' | tail -1); end term
try deaf; $T send-keys -t deaf "a deaf long one" Enter; sleep 0.6; $T send-keys -t deaf C-c; sleep 0.8; $T send-keys -t deaf C-c; end deaf
echo left running: $(pgrep -fc '^python3 agent.py')
