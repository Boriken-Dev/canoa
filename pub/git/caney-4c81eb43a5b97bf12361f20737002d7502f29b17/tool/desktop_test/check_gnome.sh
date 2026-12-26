#!/bin/bash
# Checks the Linux test app on GNOME itself: GNOME Shell on an Xvnc display, a session bus and a home folder of the check's own.
# Files dragged and copied from GNOME's file manager reach both windows, and a click on the banner GNOME draws for a notice
# brings the main window forward with the focus (a window presented with no time stays behind, and GNOME says it "is ready").
#
#   bash tool/desktop_test/check_gnome.sh [--bundle DIR] [--display N]
#
# Needs gnome-shell, nautilus, Xvnc, xdotool, dbus-run-session and an app built with `flutter build linux`. The app draws with
# the engine's software renderer: over OpenGL a second window ends it on a virtual X server (see lib/src/windows/AGENTS.md). Prints one line a
# check, then `DONE passed P failed F`, and exits 0 only when nothing failed.
set -u
here=$(cd "$(dirname "$0")" && pwd)
bundle=$(ls -d "$here"/app/build/linux/*/release/bundle 2>/dev/null | head -1)
display=77
stage=outer
while [ $# -gt 0 ]; do
  case $1 in
    --bundle) bundle=$2; shift 2 ;;
    --display) display=$2; shift 2 ;;
    --stage) stage=$2; shift 2 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done

if [ "$stage" = outer ]; then
  [ -x "$bundle/caney_desktop_test" ] || { echo "no app at '$bundle': flutter build linux in $here/app" >&2; exit 2; }
  work=$(mktemp -d) || exit 2
  mkdir -m 700 "$work/run"
  mkdir -p "$work/home/Files" "$work/app"
  unset WAYLAND_DISPLAY XAUTHORITY DBUS_SESSION_BUS_ADDRESS
  export HOME=$work/home XDG_RUNTIME_DIR=$work/run WORK=$work
  Xvnc ":$display" -SecurityTypes None -localhost yes -geometry 1600x1000 -depth 24 >"$work/xvnc.log" 2>&1 &
  screen=$!
  sleep 2
  DISPLAY=:$display XDG_CURRENT_DESKTOP=GNOME XDG_SESSION_TYPE=x11 \
    dbus-run-session -- bash "$0" --stage session --bundle "$bundle" 2>"$work/session.log"
  code=$?
  kill "$screen"
  sleep 1
  rm -rf "$work"
  exit $code
fi

export NO_AT_BRIDGE=1 GDK_BACKEND=x11
app=$WORK/app
printf one >"$HOME/Files/one.txt"
printf two >"$HOME/Files/two words %.txt"
gsettings set org.gnome.desktop.interface enable-animations false
gsettings set org.gnome.desktop.session idle-delay 0
gnome-shell --x11 >"$WORK/shell.log" 2>&1 &
shell=$!
sleep 15
: >"$app/commands.txt"
CANEY_DESKTOP_CHECK=$app FLUTTER_LINUX_RENDERER=software "$bundle/caney_desktop_test" >"$app/app.log" 2>&1 &
sleep 8
nautilus --new-window "$HOME/Files" >/dev/null 2>&1 &
manager=$!
sleep 6
xdotool key Escape

passed=0
failed=0
check() { # check NAME COMMAND...
  local name=$1
  shift
  if "$@"; then
    echo "PASS $name"
    passed=$((passed + 1))
  else
    echo "FAIL $name"
    since | tail -8 | sed 's/^/  /'
    failed=$((failed + 1))
  fi
}
window() { # the drawn window titled $1
  local each
  for each in $(xdotool search --onlyvisible --name "^$1\$"); do
    [ "$(xdotool getwindowgeometry --shell "$each" | sed -n 's/^WIDTH=//p')" -gt 300 ] && echo "$each"
  done | tail -1
}
place() { xdotool windowsize "$1" "$4" "$5" windowmove "$1" "$2" "$3"; sleep 0.5; }
at() { xdotool getwindowgeometry --shell "$1" | sed -n 's/^[XY]=//p' | paste -sd' '; }
seen=0
mark() { seen=$(wc -l <"$app/heard.txt"); }
since() { tail -n +$((seen + 1)) "$app/heard.txt" | grep -v ' hover '; }
heard() { since | grep -qF -- "$1"; }
active() { [ "$(xdotool getactivewindow)" = "$1" ]; }
drag() { # drag X Y TO_X TO_Y
  local step
  xdotool mousemove "$1" "$2"; sleep 0.2
  xdotool mousedown 1; sleep 0.2
  for step in 1 2 3 4 5 6; do xdotool mousemove $(($1 + step * 5)) $(($2 - step * 5)); sleep 0.04; done
  for step in $(seq 1 15); do
    xdotool mousemove $(($1 + ($3 - $1) * step / 15)) $(($2 + ($4 - $2) * step / 15)); sleep 0.05
  done
  sleep 0.5; xdotool mousemove $(($3 + 2)) "$4"; sleep 0.4
  xdotool mouseup 1; sleep 1.5
}
select_all() { # both files of the file manager
  xdotool windowactivate --sync "$files" mousemove $((fx + 600)) $((fy + 350)) click 1; sleep 0.3
  xdotool key ctrl+a; sleep 0.4
}

main=$(window caney_desktop_test)
second=$(window 'caney files')
files=$(window Files)
if [ -z "$main" ] || [ -z "$second" ] || [ -z "$files" ]; then
  echo "FAIL the app's two windows and the file manager are drawn"
  tail -5 "$app/app.log" "$WORK/shell.log"
  kill "$shell"
  exit 1
fi
place "$main" 860 40 640 420
place "$second" 100 40 640 420
place "$files" 300 500 942 480
read -r mx my <<<"$(at "$main")"
read -r sx sy <<<"$(at "$second")"
read -r fx fy <<<"$(at "$files")"

xdotool windowactivate --sync "$files"; sleep 0.5
mark
drag $((fx + 317)) $((fy + 130)) $((mx + 80)) $((my + 85))
check "a file dragged from the file manager to the main window" heard "view 0 inner dropped one.txt"
check "... with its path" heard "| $HOME/Files/one.txt | size 3"
select_all
mark
drag $((fx + 317)) $((fy + 130)) $((sx + 350)) $((sy + 160))
check "two files dragged to the second window" heard "view 1 outer dropped one.txt, two words %.txt"

select_all
xdotool key ctrl+c; sleep 0.5
xdotool windowactivate --sync "$main" mousemove $((mx + 60)) $((my + 205)) click 1; sleep 0.5
mark
xdotool key ctrl+v; sleep 2
check "files copied in the file manager and pasted in the main window" heard "| $HOME/Files/two words %.txt | size 3"
xdotool windowactivate --sync "$second" mousemove $((sx + 60)) $((sy + 205)) click 1; sleep 0.5
mark
xdotool key ctrl+v; sleep 2
check "... and in the second window" heard "view 1 pasted one.txt"

place "$files" 760 60 942 602
xdotool windowactivate --sync "$files"; sleep 0.5
mark
echo "notify a" >>"$app/commands.txt"; sleep 2.5
check "a notice is shown" heard "notice a shown true"
check "... while another program's window has the focus" active "$files"
# GNOME draws the banner at the top of the screen, in the middle.
xdotool mousemove 800 75; sleep 0.4
xdotool click 1; sleep 2
check "a click on its banner gives the id" heard "opened a"
check "... and brings the main window forward with the focus" active "$main"

echo quit >>"$app/commands.txt"; sleep 2
kill "$manager" 2>/dev/null
kill "$shell"
echo "DONE passed $passed failed $failed"
[ "$failed" -eq 0 ]
