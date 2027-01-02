#!/bin/bash
# Checks drops, pastes and notices of the Linux test app (`app/`, built with `flutter build linux`) in a desktop of its own: a
# headless sway with Xwayland, in a user, mount and network namespace, on a private D-Bus session bus (`dbus-run-session`) with a
# stand-in notification server (`notify_linux_serve.dart`). A virtual pointer and keyboard (`linux_native/input.c`) move, press
# and type, and a GTK program (`linux_native/source.c`) offers files by drag and on the clipboard as another program does. The
# app is told of locks, sleeps and idle time by stand-ins for the services that know (`person_linux_serve.dart`). The
# app's windows take typed text in two terminals, go full screen and back, asked by the app and by sway, hold sway's own keys and
# the pointer, and are tiled and resized by sway. The person's displays, clipboard and session bus are never touched.
#
#   sh tool/desktop_test/check_linux.sh [--runs N] [--bundle DIR] [--work DIR] [--flutter DIR] [--only drops|pastes|scale|fullscreen|places|place|input|terminal|tiled|clipboard|hang|notices|person|restart]
#       [--apps "wayland x11"] [--debug-bundle DIR] [--wm COMMAND]
#
# `--wm openbox` checks where windows open again under that X11 window manager too, which is not needed otherwise.
#
# Needs sway, Xwayland, Xvfb for one check, grim, jq, eu-stack (elfutils), python3, dbus-run-session, unshare, wayland-scanner, cc, and GTK 3's and xkbcommon's headers. Flutter
# (the pinned one) is taken from `--flutter DIR` or PATH, for the notification server. Prints one line a check, then
# `DONE runs R passed P failed F`, and exits 0 only when nothing failed. The logs of a run are in `run-N` of `--work`, those of runs
# before it in `kept-DATE-TIME-run-N`, until somebody deletes them.
set -u

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
stage=outer
runs=1
bundle=$here/app/build/linux/arm64/release/bundle
debug_bundle=$here/app/build/linux/arm64/debug/bundle
work=$root/build/check_linux
only=
flutter=
ids=
apps="wayland x11"
wm=
while [ $# -gt 0 ]; do
  case $1 in
    --runs) runs=$2; shift 2 ;;
    --bundle) bundle=$2; shift 2 ;;
    --debug-bundle) debug_bundle=$2; shift 2 ;;
    --work) work=$2; shift 2 ;;
    --only) only=$2; shift 2 ;;
    --apps) apps=$2; shift 2 ;;
    --wm) wm=$2; shift 2 ;;
    --flutter) flutter=$2; shift 2 ;;
    --stage) stage=$2; shift 2 ;;
    --ids) ids=$2; shift 2 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done
args=(--bundle "$bundle" --debug-bundle "$debug_bundle" --work "$work" --only "$only" --flutter "$flutter" --apps "$apps" --wm "$wm")

# ---------------------------------------------------------------------------------------------------------------- outer
if [ "$stage" = outer ]; then
  mkdir -p "$work/bin"
  if [ ! -x "$work/bin/caney-source" ] || [ ! -x "$work/bin/caney-input" ] || [ ! -x "$work/bin/caney-xplace" ]; then
    (
      cd "$work/bin" &&
        wayland-scanner client-header "$here/linux_native/virtual-pointer.xml" vp.h &&
        wayland-scanner private-code "$here/linux_native/virtual-pointer.xml" vp.c &&
        wayland-scanner client-header "$here/linux_native/virtual-keyboard.xml" vk.h &&
        wayland-scanner private-code "$here/linux_native/virtual-keyboard.xml" vk.c &&
        cc -O1 -I. -o caney-input "$here/linux_native/input.c" vp.c vk.c -lwayland-client -lxkbcommon &&
        cc -O1 -o caney-xplace "$here/linux_native/xplace.c" -lX11 &&
        cc -O1 -o caney-source "$here/linux_native/source.c" $(pkg-config --cflags --libs gtk+-3.0) -lX11
    ) || { echo "could not build the native helpers" >&2; exit 2; }
  fi
  if [ -z "$flutter" ]; then flutter=$(dirname "$(dirname "$(command -v flutter)")"); fi
  if [ ! -f "$root/.dart_tool/package_config.json" ]; then
    (cd "$root" && "$flutter/bin/flutter" --no-version-check pub get --offline >/dev/null) ||
      { echo "flutter pub get in $root failed" >&2; exit 2; }
  fi
  args=(--bundle "$bundle" --debug-bundle "$debug_bundle" --work "$work" --only "$only" --flutter "$flutter" --apps "$apps" --wm "$wm")
  if [ "$only" = restart ] && [ ! -x "$debug_bundle/caney_desktop_test" ]; then
    echo "no debug app at $debug_bundle: flutter build linux --debug in $here/app" >&2
    exit 2
  elif [ "$only" != restart ] && [ ! -x "$bundle/caney_desktop_test" ]; then
    echo "no app at $bundle: flutter build linux in $here/app" >&2
    exit 2
  fi
  passed=0
  failed=0
  for run in $(seq 1 "$runs"); do
    [ -d "$work/run-$run" ] && mv "$work/run-$run" "$work/kept-$(date -r "$work/run-$run" +%Y%m%d-%H%M%S)-run-$run"
    mkdir -p "$work/run-$run"
    echo "run $run"
    # -r -m: root in a namespace of its own, to mount a /tmp/.X11-unix of its own; -n: Xwayland's abstract sockets and everything else stay in this namespace; -m: a /tmp/.X11-unix of its own.
    unshare -r -m -n --propagation private -- bash "$0" --stage namespace "${args[@]}" --work "$work/run-$run" --ids "$(id -u) $(id -g)" \
      </dev/null 2>"$work/run-$run/stderr.log" | tee "$work/run-$run/result.txt"
    p=$(grep -c '^PASS' "$work/run-$run/result.txt")
    f=$(grep -c '^FAIL' "$work/run-$run/result.txt")
    grep -q '^END' "$work/run-$run/result.txt" || { echo "FAIL run $run did not reach its end"; f=$((f + 1)); }
    passed=$((passed + p))
    failed=$((failed + f))
  done
  echo "DONE runs $runs passed $passed failed $failed"
  [ "$failed" -eq 0 ]
  exit
fi

# ------------------------------------------------------------------------------------------------------------ namespace
if [ "$stage" = namespace ]; then
  ip link set lo up 2>/dev/null
  # A /tmp of its own, whose .X11-unix is a folder (wlroots takes no symbolic link, which WSLg makes it).
  mount -t tmpfs -o mode=1777 tmpfs /tmp || { echo "FAIL no /tmp of our own"; exit 1; }
  mkdir -m 1777 /tmp/.X11-unix
  # The person's own ids again, in a namespace inside this one, as a program running under them expects.
  read -r uid gid <<<"$ids"
  # The run's folder is in memory until the run is over: the app writes its log as it goes, and a disk busy with a build held it up for seconds.
  mkdir /tmp/kept && mount --bind "$work" /tmp/kept && mount -t tmpfs tmpfs "$work" || { echo "FAIL no folder in memory"; exit 1; }
  unshare -U --map-user="$uid" --map-group="$gid" -- \
    dbus-run-session --config-file="$here/dbus_session.conf" -- bash "$0" --stage session "${args[@]}"
  cp -a "$work/." /tmp/kept/ 2>/dev/null
  exit
fi

# -------------------------------------------------------------------------------------------------------------- session
bin=${work%/run-*}/bin
log=$work/log
mkdir -p "$log"
unset DISPLAY WAYLAND_DISPLAY SWAYSOCK WAYLAND_SOCKET
export XDG_RUNTIME_DIR=$work/xdg
mkdir -p "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"
export NO_AT_BRIDGE=1 GTK_A11Y=none GSETTINGS_BACKEND=memory

pids=()
cleanup() {
  for pid in "${pids[@]}"; do kill "$pid" 2>/dev/null; done
  sleep 0.3
  for pid in "${pids[@]}"; do kill -9 "$pid" 2>/dev/null; done
}
trap cleanup EXIT

pass() { echo "PASS $*"; }
fail() { echo "FAIL $*"; }
check() { # check NAME COMMAND...: PASS when the command succeeds within 3 seconds; a failure's context goes to failures.txt
  local name=$1
  shift
  if until_ok 3 "$@"; then
    pass "$name"
  else
    fail "$name"
    # What every thread of the app did as it failed.
    [ -n "$app" ] && eu-stack -p "$app" >>"$appdir/failed-stacks.txt" 2>/dev/null
    {
      echo "== $name ($(date +%T), load $(cut -d' ' -f1 /proc/loadavg)${said:+, last answer: $said}${got:+, last paste: $got})"
      echo "since the app began: $(strained "$begun_with")"
      echo "in use for sway: $(tree 2>/dev/null | jq -r '[recurse(.nodes[]?, .floating_nodes[]?) | select(.focused)][0].name' 2>/dev/null)"
      since 2>/dev/null | grep -v ' hover ' | tail -12
      echo "-- with their times"
      grep -v ' hover ' "$appdir/times.txt" 2>/dev/null | tail -12
      echo "-- source"
      source_said 2>/dev/null | tail -6
    } >>"$work/failures.txt"
  fi
}
say() { echo "NOTE $*"; }

# until TIMEOUT_SECONDS COMMAND...: waits for the command to succeed.
until_ok() {
  local end=$((SECONDS + $1))
  shift
  while ! "$@" 2>/dev/null; do
    [ $SECONDS -ge $end ] && return 1
    sleep 0.05
  done
}

cat >"$work/sway.conf" <<EOF
xwayland force
output HEADLESS-1 resolution 1600x1000 position 0 0 scale 1
default_border none
default_floating_border none
focus_follows_mouse no
focus_on_window_activation focus
for_window [title="^caney_desktop_test\$"] floating enable, resize set 640 560, move position 0 0
for_window [title="^caney files\$"] floating enable, resize set 640 560, move position 700 0
for_window [title="^caney-source-wayland\$"] floating enable, resize set 240 200, move position 700 580
for_window [title="^caney-source-x11\$"] floating enable, resize set 240 200, move position 960 580
for_window [title="^caney-cover\$"] floating enable, resize set 400 300, move position 100 100
for_window [title="^caney full screen check( 2)?\$"] floating enable
for_window [title="^caney places (main|side)\$"] floating enable
for_window [title="^(place [abc]|run|log|gone)\$"] floating enable
EOF
WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 sway -c "$work/sway.conf" >"$log/sway.log" 2>&1 &
pids+=($!)
until_ok 10 test -S "$XDG_RUNTIME_DIR/wayland-1" || { fail "sway started"; echo END; exit 1; }
export WAYLAND_DISPLAY=wayland-1
export SWAYSOCK
SWAYSOCK=$(ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock 2>/dev/null | head -1)
until_ok 10 swaymsg -t get_version >/dev/null || { fail "sway answers"; echo END; exit 1; }
swaymsg exec "echo \$DISPLAY > $work/display" >/dev/null
until_ok 5 test -s "$work/display"
xdisplay=$(cat "$work/display")
mkfifo "$work/input.in"
"$bin/caney-input" <"$work/input.in" >"$log/input.log" 2>&1 &
pids+=($!)
exec 7>"$work/input.in"
until_ok 5 grep -q ready "$log/input.log" || { fail "virtual pointer and keyboard"; echo END; exit 1; }
pointer_sent=0

# ---------------------------------------------------------------------------------------------------------- the desktop
tree() { swaymsg -t get_tree; }

# The content's rectangle of the window titled $1, in the layout's logical pixels: "x y width height".
window_rect() {
  tree | jq -r --arg t "$1" '[recurse(.nodes[]?, .floating_nodes[]?) | select(.name == $t)][0]
    | if . == null then empty else "\(.rect.x + .window_rect.x) \(.rect.y + .window_rect.y) \(.window_rect.width) \(.window_rect.height)" end'
}

# Whether the window titled $1 has the focus.
focused() {
  [ "$(tree | jq -r --arg t "$1" '[recurse(.nodes[]?, .floating_nodes[]?) | select(.name == $t)][0].focused')" = true ]
}

# The floating windows of the workspace from the bottom to the top.
stacking() {
  tree | jq -r '[recurse(.nodes[]?) | select(.type == "workspace" and .name != "__i3_scratch")][0].floating_nodes[].name' |
    paste -sd'|'
}

layout=
layout_size() { # the layout's width and height in logical pixels
  swaymsg -t get_outputs | jq -r '.[0].rect | "\(.x + .width) \(.y + .height)"'
}
pointer() { # pointer COMMAND: sends a command to the virtual pointer and keyboard and waits until the compositor has it
  echo "$*" >&7
  pointer_sent=$((pointer_sent + 1))
  until_ok 5 eval '[ "$(grep -c "^ok" "$log/input.log")" -ge "$pointer_sent" ]'
}
move_to() { # move_to X Y, in the layout's logical pixels
  [ -z "$layout" ] && layout=$(layout_size)
  pointer move "$1" "$2" $layout
}
press() { pointer press; }
release() { pointer release; }

click() { # click X Y
  move_to "$1" "$2"
  sleep 0.1
  press
  sleep 0.05
  release
  sleep 0.1
}

# settle TITLE X Y: moves the window away and back, so that an X11 window's own idea of where it is matches sway's: Xwayland
# keeps the X position a window was mapped at when sway's rule places it, and puts a press inside it at the wrong X point.
settle() {
  swaymsg "[title=\"^$1\$\"] move position $(($2 + 1)) $3" >/dev/null
  sleep 0.1
  swaymsg "[title=\"^$1\$\"] move position $2 $3" >/dev/null
  sleep 0.2
}

# ----------------------------------------------------------------------------------------------------------------- app
app=
begun_with="0 0 0 0"
appdir=
backend=
heard_at=0

heard() { cat "$appdir/heard.txt"; }

# The lines the app wrote since the last mark.
since() { tail -n +"$((heard_at + 1))" "$appdir/heard.txt"; }
mark() { heard_at=$(wc -l <"$appdir/heard.txt"); }
heard_since() { since | grep -qF -- "$1"; }
wait_heard() { until_ok "${2:-5}" heard_since "$1"; }

command() { echo "$*" >>"$appdir/commands.txt"; }
ask() { # ask COMMAND ANSWER: sends a command and waits for the line that answers it
  command "$1"
  wait_heard "$2"
}

views() { cat "$appdir/views.json"; }
view_of() { views | jq -r --arg t "$1" '.[] | select(.title == $t) | .view'; }
ratio_of() { views | jq -r --arg v "$1" '.[] | select(.view == ($v | tonumber)) | .ratio'; }

# point VIEW BOX DX DY: the layout's point of (DX, DY) from the top left of BOX in VIEW; a negative DX or DY counts from its end.
point() {
  local title rect
  title=$(views | jq -r --arg v "$1" '.[] | select(.view == ($v | tonumber)) | .title')
  rect=$(window_rect "$title")
  views | jq -r --arg v "$1" --arg b "$2" --argjson dx "$3" --argjson dy "$4" --arg r "$rect" '
    ($r | split(" ") | map(tonumber)) as $w
    | .[] | select(.view == ($v | tonumber)) | .[$b]
    | ($w[0] + .left + (if $dx < 0 then .width + $dx else $dx end) | floor | tostring) + " "
      + ($w[1] + .top + (if $dy < 0 then .height + $dy else $dy end) | floor | tostring)'
}

both_windows() { { [ -n "${one_window:-}" ] || [ -n "$(window_rect "$second_title")" ]; } && [ -n "$(window_rect "$main_title")" ]; }
# Whether the app is in the hang of Flutter's engine over Mesa's software drawing on Wayland: the raster thread waits in Mesa for a
# free buffer with the engine's lock held, and GTK's thread waits for that lock (see lib/src/files/AGENTS.md).
engine_hang() {
  command -v eu-stack >/dev/null && [ -n "$app" ] && eu-stack -p "$app" 2>/dev/null >"$appdir/stack.txt"
  grep -q swrast_update_buffers "$appdir/stack.txt" 2>/dev/null && grep -q g_mutex_lock_slowpath "$appdir/stack.txt"
}

start_app() { # start_app wayland|x11 [dart]: the app with its two windows; started again after the engine's own hang, at most twice
  local attempt
  for attempt in 1 2 3; do
    start_once "$@" && return 0
    engine_hang && [ $attempt -lt 3 ] || return 1
    say "$1 app: Flutter's engine hung as the app started, waiting for a buffer of Mesa's software drawing; started again"
    kill -9 "$app" 2>/dev/null
    wait "$app" 2>/dev/null
    app=
  done
}

drawn() { [ -s "$appdir/views.json" ] && both_windows; }

start_once() {
  backend=$1
  appdir=$work/app-$backend${2:+-$2}
  # What an earlier start left is kept beside it.
  [ -d "$appdir" ] && mv "$appdir" "$appdir-earlier-$(ls "$work" | grep -c earlier)"
  mkdir -p "$appdir"
  : >"$appdir/commands.txt"
  heard_at=0
  local env=(CANEY_DESKTOP_CHECK="$appdir" GDK_BACKEND="$backend" LIBGL_ALWAYS_SOFTWARE=1)
  # Xwayland has no GBM here, and its GLX refuses Flutter's context: the engine's software renderer draws instead.
  [ "$backend" = x11 ] && env+=(DISPLAY="$xdisplay" FLUTTER_LINUX_RENDERER=software)
  [ "${2:-}" = dart ] && env+=(CANEY_DESKTOP_MAIN=dart)
  [ -n "${app_env:-}" ] && env+=($app_env)
  env "${env[@]}" "$bundle/caney_desktop_test" >"$appdir/app.log" 2>&1 &
  app=$!
  pids+=("$app")
  begun_with=$(strain)
  until_ok 30 drawn
  local ok=$?
  # One that is slow and has not hung gets its time: a computer without free memory may need more than 30 seconds for a start.
  if [ $ok -ne 0 ] && ! engine_hang; then
    until_ok 90 drawn
    ok=$?
    say "$backend app: slow to start; $(strained "$begun_with")"
  fi
  if [ "$backend" = x11 ]; then
    settle caney_desktop_test 0 0
    settle "caney files" 700 0
  fi
  sleep 0.5
  [ $ok -eq 0 ] && ask report reported
  mark
  return $ok
}

app_status=
stop_app() {
  [ -z "$app" ] && return
  command quit
  until_ok 10 bash -c "! kill -0 $app" || kill "$app" 2>/dev/null
  wait "$app" 2>/dev/null
  app_status=$?
  app=
}

# ------------------------------------------------------------------------------------------------------- files offered
files=$work/files
mkdir -p "$files/folder"
printf 'one' >"$files/one.txt"
printf 'two two' >"$files/two words %.txt"
printf 'bad' >"$files/$(printf 'na\xffme.txt')"
printf 'in folder' >"$files/folder/inside.txt"
uri() { # the file address of $1, every byte outside RFC 3986's unreserved set percent-encoded
  python3 -c 'import os, sys, urllib.parse; print("file://" + urllib.parse.quote(os.fsencode(sys.argv[1]), safe="/"))' "$1"
}
printf '%s\r\n' "$(uri "$files/one.txt")" >"$files/one.uris"
printf '%s\r\n' "$(uri "$files/one.txt")" "$(uri "$files/two words %.txt")" "$(uri "$files/folder")" >"$files/several.uris"
printf '%s\r\n' "$(uri "$files/$(printf 'na\xffme.txt')")" >"$files/bad.uris"
printf '%s\r\n' "file://elsewhere.example$files/one.txt" "https://example.com/one.txt" >"$files/foreign.uris"
printf 'copy\n%s' "$(uri "$files/one.txt")" >"$files/copied"
printf '%s' "$files/one.txt" >"$files/path.text"
printf 'hello from elsewhere' >"$files/other.text"
printf 'copied meanwhile' >"$files/meanwhile.text"
printf 'just text' >"$files/alone.text"
printf 'portal-key' >"$files/portal"
# A 2x1 picture as PNG and as BMP.
python3 - "$files" <<'EOF'
import struct, sys, zlib
folder = sys.argv[1]
def chunk(kind, data):
    return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data) & 0xffffffff)
raw = b'\x00' + bytes([255, 0, 0, 0, 0, 255])
png = (b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', 2, 1, 8, 2, 0, 0, 0))
       + chunk(b'IDAT', zlib.compress(raw)) + chunk(b'IEND', b''))
open(folder + '/picture.png', 'wb').write(png)
pixels = bytes([0, 0, 255, 255, 0, 0]) + b'\x00\x00'
header = struct.pack('<IiiHHIIiiII', 40, 2, 1, 1, 24, 0, len(pixels), 2835, 2835, 0, 0)
open(folder + '/picture.bmp', 'wb').write(b'BM' + struct.pack('<IHHI', 14 + len(header) + len(pixels), 0, 0, 54) + header + pixels)
EOF

# One source a display system for the whole run, told what to offer: in this sway an X11 window mapped after another X11 client
# ended may get no press at all.
declare -A source_fd source_x source_y
# Below the app's windows, and inside the layout at scale 2 as well (1280 by 800).
source_x=([wayland]=700 [x11]=960)
source_y=([wayland]=580 [x11]=580)
source_on=
source_log=
source_at=0
start_sources() {
  local on fd
  for on in wayland x11; do
    mkfifo "$work/source-$on.in"
    local env=(GDK_BACKEND="$on")
    [ "$on" = x11 ] && env+=(DISPLAY="$xdisplay")
    env "${env[@]}" "$bin/caney-source" "caney-source-$on" <"$work/source-$on.in" >"$work/source-$on.log" \
      2>"$work/source-$on.err" &
    pids+=($!)
    exec {fd}>"$work/source-$on.in"
    source_fd[$on]=$fd
    until_ok 10 grep -q shown "$work/source-$on.log" && until_ok 5 eval '[ -n "$(window_rect "caney-source-$on")" ]' || return 1
    [ "$on" = x11 ] && settle "caney-source-$on" "${source_x[$on]}" "${source_y[$on]}"
  done
}
# offer ON drag|clipboard ARGS...: what the source on ON offers from now on; its lines are counted from here.
offer() {
  local on=$1
  shift
  source_on=$on
  source_log=$work/source-$on.log
  local before
  before=$(grep -c '^offered' "$source_log")
  source_at=$(wc -l <"$source_log")
  echo "$*" >&"${source_fd[$on]}"
  until_ok 5 eval '[ "$(grep -c "^offered" "$source_log")" -gt "$before" ]'
}
source_said() { tail -n +"$((source_at + 1))" "$source_log"; }
source_rect() { window_rect "caney-source-$source_on"; }

# drag_to X Y: presses in the source, moves to (X, Y) in steps, waits there and lets go.
drag_to() {
  local sx sy rest
  read -r sx sy rest <<<"$(source_rect)"
  sx=$((sx + 120))
  sy=$((sy + 100))
  move_to "$sx" "$sy"
  sleep 0.1
  press
  # A press the source did not see is made again: the first one after it was shown, now and then, and for a few seconds after a
  # drag refused over an X11 window, which sway seems to hold on to meanwhile.
  local attempt
  for attempt in 1 2 3 4 5 6; do
    until_ok 1 eval 'source_said | grep -q "^pressed"' && break
    release
    sleep 1
    move_to "$sx" "$sy"
    sleep 0.1
    press
  done
  sleep 0.1
  local step
  for step in 1 2 3 4 5 6 7 8; do
    move_to $((sx + step * 4)) $((sy - step * 4))
    sleep 0.03
  done
  for step in 1 2 3 4 5 6 7 8 9 10; do
    move_to $((sx + ($1 - sx) * step / 10)) $((sy + ($2 - sy) * step / 10))
    sleep 0.05
  done
  sleep 0.3
  move_to $(($1 + 1)) "$2"
  sleep 0.2
  move_to "$1" "$2"
  sleep 0.3
  release
  until_ok 5 eval 'source_said | grep -qE "^(end|failed)"'
  sleep 0.3
}

# drop "X Y" ON TARGETS...: offers TARGET=FILE from a source on ON (wayland or x11) and drags it to the layout's point (X, Y).
drop() {
  local x y on=$2
  read -r x y <<<"$1"
  shift 2
  offer "$on" drag "$@" || return 1
  mark
  drag_to "$x" "$y"
}

not() { ! "$@"; }
source_failed() { source_said | grep -q '^failed'; }
source_ended_ok() { source_said | grep -q '^end' && ! source_said | grep -q '^failed'; }
# The paths of the files given since the mark, one a line.
given_paths() { since | grep '^file ' | awk -F' [|] ' '{print $3}'; }
given() { [ "$(given_paths)" = "$(printf '%s\n' "$@")" ]; }
nothing_given() { [ -z "$(given_paths)" ] && ! since | grep -q 'dropped\|pasted'; }
field_text() { # field_text VIEW: the text of the view's field, as JSON
  ask "text $1" "text $1 " && since | grep "^text $1 " | tail -1 | cut -d' ' -f3-
}
app_alive() { kill -0 "$app" 2>/dev/null; }
told_once() { [ "$(grep -c -- "$1" "$appdir/app.log")" -eq 1 ]; }

# ------------------------------------------------------------------------------------------------------------- the cases
main_title=caney_desktop_test
second_title="caney files"
m=
v=
know_views() {
  ask report reported
  m=$(view_of "$main_title")
  v=$(view_of "$second_title")
  mark
}

# drops APP SOURCE: drops of every kind on both windows of an app on APP from a source on SOURCE.
drops() {
  local t="$1 app, $2 source:" s=$2
  know_views
  drop "$(point "$m" inner 20 20)" "$s" text/uri-list="$files/one.uris"
  check "$t a file dropped on the main window's inner area is given there" given "$files/one.txt"
  check "$t inner area told over, then not" eval 'heard_since "view $m inner over true" && heard_since "view $m inner over false"'
  check "$t the outer area around it took nothing" not heard_since "view $m outer dropped"
  check "$t the source was told copy" source_ended_ok
  check "$t its size is read" heard_since "| size 3 | dir false"

  drop "$(point "$m" outer 300 110)" "$s" text/uri-list="$files/several.uris"
  check "$t several files and a folder on the outer area, in order" given "$files/one.txt" "$files/two words %.txt" "$files/folder"
  check "$t the folder has no size" heard_since "| $files/folder | size null | dir true"
  check "$t the outer area took them" heard_since "view $m outer dropped"

  drop "$(point "$m" outer -60 40)" "$s" text/uri-list="$files/one.uris"
  check "$t a drop where an Offstage area is goes to the area drawn under it" heard_since "view $m outer dropped"
  check "$t the Offstage area took nothing" not heard_since "view $m hidden dropped"

  drop "$(point "$m" field 20 10)" "$s" text/uri-list="$files/one.uris"
  check "$t a drop outside every area is given to none" nothing_given
  check "$t the source was told none" source_failed

  drop "$(point "$v" inner 20 20)" "$s" text/uri-list="$files/one.uris"
  check "$t a file dropped on the second window is given there alone" eval 'given "$files/one.txt" && heard_since "view $v inner dropped" && ! heard_since "view $m inner dropped"'

  drop "$(point "$m" inner 20 20)" "$s" text/uri-list="$files/bad.uris"
  check "$t a name that is not UTF-8 is given with U+FFFD for the bad byte" given "$files/$(printf 'na\xef\xbf\xbdme.txt')"

  drop "$(point "$m" inner 20 20)" "$s" text/uri-list="$files/foreign.uris"
  check "$t an address of another host and one of no file are not taken" nothing_given
  check "$t ... and the source is told none" source_failed

  drop "$(point "$m" inner 20 20)" "$s" --actions move text/uri-list="$files/one.uris"
  check "$t a source that only moves is not taken" nothing_given

  drop "$(point "$m" inner 20 20)" "$s" application/vnd.portal.filetransfer="$files/portal"
  check "$t files offered only through the desktop portal are not taken" nothing_given

  drop "$(point "$m" inner 20 20)" "$s" application/vnd.portal.filetransfer="$files/portal" text/uri-list="$files/one.uris"
  check "$t beside text/uri-list the portal's type changes nothing" given "$files/one.txt"

  ask "areas $m off" "areas $m off"
  ask report reported
  drop "$(point "$m" inner 20 20)" "$s" text/uri-list="$files/one.uris"
  check "$t with no area in the window nothing is taken" nothing_given
  ask "areas $m on" "areas $m on"
  ask report reported
  drop "$(point "$m" inner 20 20)" "$s" text/uri-list="$files/one.uris"
  check "$t with the areas back a drop is taken again" given "$files/one.txt"

  command "close-on-drop $v"
  drop "$(point "$v" inner 20 20)" "$s" text/uri-list="$files/one.uris"
  check "$t an onFiles that closes its window gets the file" eval 'given "$files/one.txt" && heard_since "closed $v inside the drop"'
  sleep 0.5
  check "$t ... and the app goes on" app_alive
  check "$t ... and its window is gone" eval '[ -z "$(window_rect "$second_title")" ]'
  drop "$(point "$m" inner 20 20)" "$s" text/uri-list="$files/one.uris"
  check "$t after that a drop on the main window is taken" given "$files/one.txt"
  ask open opened
  until_ok 10 eval '[ -n "$(window_rect "$second_title")" ]'
  [ "$backend" = x11 ] && settle "$second_title" 700 0
  sleep 1
  know_views
  drop "$(point "$v" inner 20 20)" "$s" text/uri-list="$files/one.uris"
  check "$t a second window opened again takes drops" given "$files/one.txt"
}

# paste_from ON TARGETS...: a source on ON owns the clipboard with TARGET=FILE (on Wayland after a click in it).
paste_from() {
  local on=$1 x y rest
  shift
  # sway hands an X11 selection to Wayland clients only while an X11 window has the focus.
  [ "$on" = x11 ] && swaymsg '[title="^caney-source-x11$"] focus' >/dev/null && sleep 0.2
  offer "$on" clipboard "$@" || return 1
  if [ "$on" = wayland ]; then
    read -r x y rest <<<"$(source_rect)"
    click $((x + 120)) $((y + 100))
  fi
  until_ok 5 eval 'source_said | grep -q "^owned"'
}

# paste_key VIEW ctrl|shift: clears the view's field, clicks in it and presses Ctrl+V or Shift+Insert.
paste_key() {
  local at
  ask "clear $1" "cleared $1"
  at=$(point "$1" field 20 12)
  click $at
  sleep 0.3

  # The first key after an X11 window gets the focus back is lost in this sway: an arrow goes first.
  pointer keys 106
  sleep 0.2
  mark
  # Evdev codes: left Ctrl and V, left Shift and Insert.
  if [ "$2" = ctrl ]; then pointer keys 29 47; else pointer keys 42 110; fi
  sleep 1
}

# pastes APP SOURCE: pastes of every kind in both windows of an app on APP from a source on SOURCE.
pastes() {
  local t="$1 app, $2 source:" s=$2
  know_views
  if [ "$backend" = x11 ] && [ -n "$(window_rect "$second_title")" ]; then
    # The X input focus does not move between two windows of one X11 client here: the second window is closed meanwhile. And
    # keys reach the app after a click elsewhere only if it had one before: an arrow is typed in its field first.
    ask "close $v" "closed $v"
    sleep 0.5
    click $(point "$m" field 20 12)
    pointer keys 106
  fi
  paste_from "$s" x-special/gnome-copied-files="$files/copied" UTF8_STRING="$files/path.text"
  paste_key "$m" ctrl
  check "$t Ctrl+V of files copied in a file manager gives them" given "$files/one.txt"
  check "$t ... the path beside them is not text, the field gets nothing" eval '[ "$(field_text "$m")" = "\"\"" ]'
  mark
  ask "clipboard $m" "clipboard $m "
  check "$t clipboardFiles with the focus on no area gives the same files" eval 'given "$files/one.txt" && heard_since "clipboard $m 1"'

  paste_from "$s" text/uri-list="$files/one.uris"
  paste_key "$m" shift
  check "$t Shift+Insert of text/uri-list gives the files" given "$files/one.txt"

  paste_from "$s" text/uri-list="$files/one.uris" UTF8_STRING="$files/other.text"
  paste_key "$m" ctrl
  check "$t other text beside files is the field's" eval '[ "$(field_text "$m")" = "\"hello from elsewhere\"" ]'
  check "$t ... and the files are not given" nothing_given

  paste_from "$s" image/png="$files/picture.png"
  paste_key "$m" ctrl
  check "$t a PNG is given as image.png" heard_since "view $m pasted image.png image/png false"
  ask pictures "pictures done"
  check "$t ... with its bytes" heard_since "picture image.png $(stat -c %s "$files/picture.png") 89504e470d0a1a0a"
  mark
  ask "clipboard $m" "clipboard $m "
  check "$t clipboardFiles of a PNG gives image.png" eval 'heard_since "file image.png | image/png | null" && heard_since "clipboard $m 1"'

  paste_from "$s" image/bmp="$files/picture.bmp"
  paste_key "$m" ctrl
  check "$t a BMP is given as image.png" heard_since "view $m pasted image.png image/png false"
  ask pictures "pictures done"
  check "$t ... made into a PNG when read" eval 'since | grep "^picture image.png" | tail -1 | grep -q " 89504e470d0a1a0a$"'

  paste_from "$s" UTF8_STRING="$files/alone.text" text/plain="$files/alone.text"
  paste_key "$m" ctrl
  check "$t text alone goes to the field" eval '[ "$(field_text "$m")" = "\"just text\"" ]'
  check "$t ... and nothing is given" nothing_given
  mark
  ask "clipboard $m" "clipboard $m "
  check "$t clipboardFiles of text alone gives nothing" eval 'heard_since "clipboard $m 0" && [ -z "$(given_paths)" ]'

  if [ "$backend" = x11 ]; then
    say "$t a paste in the second window is not driven: the X input focus stays with the first window typed in"
    return
  fi
  paste_from "$s" x-special/gnome-copied-files="$files/copied"
  paste_key "$v" ctrl
  check "$t a paste in the second window gives the files there" eval 'given "$files/one.txt" && heard_since "view $v pasted"'
}

# clip COMMAND ANSWER [SECONDS]: gives the app a command for the clipboard and waits for the line that answers it, which is in $said.
said=
clip() {
  mark
  command "clip $1"
  wait_heard "clip $2" "${3:-5}"
  local ok=$?
  said=$(since | grep "^clip $2" | tail -1)
  return $ok
}
clip_said() { [ "$said" = "clip $1" ]; }
used=0
use_app() { # use_app [VIEW TITLE]: clicks in the app, in its first window if none is named, and waits until it says that it may use the clipboard, which on Wayland it knows a while after sway
  local since_click=$SECONDS
  click $(point "${1:-$m}" outer 200 130)
  until_ok 3 focused "${2:-$main_title}"
  used=$((used + 1))
  command "clip used $used"
  until_ok 3 grep -qx "clip used $used" "$appdir/heard.txt" && return
  # What every thread of the app does meanwhile, for whoever has to explain it.
  { echo "== used $used ($(date +%T), load $(cut -d' ' -f1 /proc/loadavg))"; eu-stack -p "$app"; } >>"$appdir/slow-stacks.txt" 2>/dev/null
  until_ok 15 grep -qx "clip used $used" "$appdir/heard.txt" && say "the app took $((SECONDS - since_click)) s to say that it is in use: slow-stacks.txt" ||
    say "the app did not say in 18 s that it is in use: slow-stacks.txt"
}
# ask_paste TARGET: the source asks for TARGET as a program that pastes does; pasted SECONDS waits for what it got, in $got.
got=
ask_paste() {
  source_on=$backend
  source_log=$work/source-$backend.log
  source_at=$(wc -l <"$source_log")
  swaymsg "[title=\"^caney-source-$backend\$\"] focus" >/dev/null
  sleep 0.3
  timed "asked for $1"
  echo "paste $1" >&"${source_fd[$backend]}"
}
timed() { echo "$(date +%T.%3N) -- $1" >>"$appdir/times.txt"; }
# strain: in milliseconds so far, how long the app's main thread ran and waited for a processor, and how long every process at once
# waited for memory and for the disk. strained BEFORE: what came since.
strain() {
  echo "$(awk '{print int($1 / 1e6), int($2 / 1e6)}' "/proc/$app/task/$app/schedstat" 2>/dev/null || echo 0 0)" \
    $(awk -F'total=' '/^full/ {print int($2 / 1000)}' /proc/pressure/memory /proc/pressure/io)
}
strained() {
  paste -d' ' <(echo "$1") <(strain) |
    awk '{print "the app ran " $5 - $1 " ms and waited " $6 - $2 " for a processor; everything waited " $7 - $3 " for memory, " $8 - $4 " for the disk"}'
}
pasted() {
  until_ok "$1" eval 'source_said | grep -qE "^(pasted|targets)"'
  got=$(source_said | grep -E '^(pasted|targets)' | tail -1)
  timed "got ${got:-no answer yet}"
}
paste_of() { ask_paste "$1" && pasted "${2:-8}"; }
got_text() { [ "$(cut -d' ' -f3,5 <<<"$got")" = "$(printf '%s' "$1" | wc -c) $(printf '%s' "$1" | sha1sum | cut -d' ' -f1)" ]; }
# On Wayland nothing is an end with no bytes.
got_none() { [[ "$(cut -d' ' -f3 <<<"$got")" =~ ^(none|0)$ ]]; }
got_after() { # got_after LEAST MOST, in milliseconds
  local took
  took=$(cut -d' ' -f4 <<<"$got")
  [ "$took" -ge "$1" ] && [ "$took" -le "$2" ]
}

# copies NAME: text the app copies by Flutter's own call and by `copyText`, alone and beside a write.
copies() {
  local t=$1 how
  for how in engine caney; do
    use_app
    clip "copy $how by-$how" copied
    check "$t the app copies text by $how" clip_said "copied true"
    sleep 0.5
    check "$t ... which is told as nobody else's" eval '! since | grep -q "^clip news [^o]"'
    paste_of UTF8_STRING
    check "$t ... another program pastes it" got_text "by-$how"
    use_app
    clip read read
    check "$t ... and the app reads it" clip_said "read text=by-$how"
  done
  # Two commands at once: the app does not wait for the first.
  use_app
  mark
  printf 'clip copy caney first\nclip write text=second\n' >>"$appdir/commands.txt"
  check "$t copyText and then a write at once: both are done" eval 'heard_since "clip copied true" && heard_since "clip wrote -"'
  paste_of UTF8_STRING
  check "$t ... the write is there" got_text second
  use_app
  mark
  printf 'clip write text=third\nclip copy caney fourth\n' >>"$appdir/commands.txt"
  check "$t a write and then copyText at once: copied" heard_since "clip copied true"
  paste_of UTF8_STRING
  check "$t ... the text of copyText is there" got_text fourth
  use_app
  clip "write text=later:1500:slow" wrote
  clip "copy caney fifth" copied
  paste_of UTF8_STRING
  check "$t copyText takes the place of contents for later" got_text fifth
}

# secrets NAME APP: a secret the app copies, which goes again, and what others copied after it, which stays.
secrets() {
  local t=$1
  use_app
  # Time for two pastes on a busy computer.
  clip "secret hunter2 6000" secret
  check "$t a secret is copied, to go again" clip_said "secret onTime"
  paste_of TARGETS
  check "$t ... it is marked as not to be kept" eval '[[ ",${got#targets }," = *,x-kde-passwordManagerHint,* ]]'
  paste_of UTF8_STRING
  check "$t ... another program pastes it" got_text hunter2
  sleep 6.5
  # Another target: GTK keeps on Wayland what it was given for the first.
  paste_of text/plain
  check "$t ... its time is up while that program is in use: nobody gets it any more" got_none
  # So long that the app tries again seldom: it must do so as its window is in use.
  sleep 8
  use_app
  sleep 1
  paste_of TARGETS
  check "$t ... and an empty copy has its place a second after the app is in use" eval '[[ "${got#targets }" = *x-caney-cleared* && "$got" != *UTF8_STRING* ]]'
  say "$t a secret that is gone: $got"
  use_app
  clip "secret hunter2 2500" secret
  paste_from "$2" UTF8_STRING="$files/other.text"
  sleep 3
  use_app
  sleep 2
  paste_of UTF8_STRING
  check "$t what another program copied after a secret stays" got_text "hello from elsewhere"

  # As one is fetched another window has the keyboard, which asks for a password: nothing is copied there, then something is.
  use_app
  clip "secret hunter2 20000 1500" "secret asked"
  swaymsg "[title=\"^caney-source-$2\$\"] focus" >/dev/null
  sleep 0.7
  use_app
  check "$t a secret that was asked for in another window is copied" wait_heard "clip secret onTime"
  paste_of UTF8_STRING
  check "$t ... another program pastes it" got_text hunter2
  paste_from "$2" UTF8_STRING="$files/other.text"
  use_app
  clip "secret hunter2 2500 2500" "secret asked"
  paste_from "$2" UTF8_STRING="$files/meanwhile.text"
  use_app
  check "$t a secret gives way to what was copied in that window" wait_heard "clip secret not copied"
  paste_of UTF8_STRING
  check "$t ... which stays" got_text "copied meanwhile"
}

# hangs NAME APP: a paste of contents for later while the app is stopped, in an app started for it, which stays (`--only hang`: that alone).
hangs() {
  local t=$1
  start_app "$2" || { fail "$t both windows drawn again"; stop_app; return 1; }
  know_views
  use_app
  clip "write text=ready html=later:500:x" wrote
  check "$t contents for later are written" clip_said "wrote -"
  # GTK tells the display server of the copy once the app's call has returned: by a later command's answer it has.
  clip "used after" "used after"
  kill -STOP "$app"
  ask_paste text/html
  sleep 3
  check "$t the app hangs: a paste waits" eval '! source_said | grep -q "^pasted"'
  kill -CONT "$app"
  pasted 10
  check "$t ... and gets them when the app goes on" got_text '<meta http-equiv="content-type" content="text/html; charset=utf-8">x'
  [ "$2" = wayland ] && between_windows "$t"
}

# between_windows NAME: the app is behind as the keyboard goes from its second window to its first, so that GTK has neither in use for a moment.
# What is asked for then is done all the same, and nothing is taken from a text field of the app, or from another program, that copies meanwhile.
between_windows() {
  local t=$1 each first_window field read=0 written=0 over=0 kept=0 again=0
  local -A stayed=([theirs]=0 [caney]=0 [field]=0) refused=([theirs]=0 [caney]=0 [field]=0)
  first_window=$(point "$m" outer 200 130)
  field=$(point "$m" field 20 12)
  # behind "X Y" COMMAND ANSWER [MEANWHILE...]: the app stands still while the pointer is pressed there, MEANWHILE is run and the command
  # comes. A `gap` command comes before, and waits in the app for the moment with no window in use.
  behind() {
    local at=$1 command=$2 answer=$3
    shift 3
    use_app "$v" "$second_title"
    mark
    if [[ $command == gap\ * ]]; then ask "clip $command" "clip gap waiting"; fi
    kill -STOP "$app"
    click $at
    [ $# -gt 0 ] && "$@"
    [[ $command == gap\ * ]] || command "clip $command"
    kill -CONT "$app"
    wait_heard "clip $answer" 15
    said=$(since | grep "^clip $answer" | tail -1)
  }
  # in_gap CASE: runs it again while its write was made with a window in use: GTK may hear of both windows with no turn of the app's between.
  in_gap() {
    local attempt
    for attempt in 1 2 3 4 5; do
      "$1"
      heard_since "clip gap true" && return
      again=$((again + 1))
    done
    return 1
  }
  copy_field() { pointer keys 29 30 && pointer keys 29 46; } # Ctrl+A and Ctrl+C
  into_field() { # into_field KEYS...: typed in the first window's field, in place of all that is there
    use_app
    click $field
    sleep 0.3
    pointer keys 29 30
    local key
    for key in "$@"; do pointer keys "$key"; done
  }
  # The app's own from before, by its text field, is no reason to refuse.
  over_field() {
    into_field 33 33 33
    copy_field
    paste_of UTF8_STRING
    got_text fff || say "$t the text field did not copy: $got"
    behind "$first_window" "gap write text=over$each" wrote
  }
  # The field copies after the write was asked for, with another program's copy, caney's, or its own earlier one on the clipboard.
  newer_theirs() {
    into_field 33 33 33
    paste_from wayland UTF8_STRING="$files/other.text"
    behind "$field" "gap write text=older$each" wrote copy_field
  }
  newer_caney() {
    into_field 33 33 33
    clip "write text=caneys$each" wrote
    behind "$field" "gap write text=older$each" wrote copy_field
  }
  newer_field() {
    into_field 33 33 33
    copy_field
    pointer keys 106 # Right, then G: the field holds "fffg".
    pointer keys 34
    behind "$field" "gap write text=older$each" wrote copy_field
  }
  to_another() {
    paste_from wayland UTF8_STRING="$files/other.text"
    behind "$((source_x[wayland] + 30)) $((source_y[wayland] + 30))" "gap write text=older$each" wrote \
      paste_from wayland UTF8_STRING="$files/meanwhile.text"
  }
  newer() { # newer NAME TEXT: after newer_NAME, whether the field's TEXT is what stayed
    in_gap "newer_$1" || return
    [ "$said" = "clip wrote refused" ] && refused[$1]=$((refused[$1] + 1))
    sleep 1
    paste_of UTF8_STRING
    got_text "$2" && stayed[$1]=$((stayed[$1] + 1))
  }
  ask "clear $m" "cleared $m"
  for each in 1 2 3 4 5; do
    paste_from wayland UTF8_STRING="$files/other.text"
    behind "$first_window" "often 60 read" often
    clip_said "often 0 refused of 60" && read=$((read + 1))
    paste_from wayland UTF8_STRING="$files/other.text"
    behind "$first_window" "often 60 write text=mine$each" often
    clip_said "often 0 refused of 60" && paste_of UTF8_STRING && got_text "mine$each" && written=$((written + 1))

    in_gap over_field && clip_said "wrote -" && paste_of UTF8_STRING && got_text "over$each" && over=$((over + 1))
    newer theirs fff
    newer caney fff
    newer field fffg
    if in_gap to_another; then
      local answer=$said
      sleep 1
      paste_of UTF8_STRING
      [ "$answer" = "clip wrote refused" ] && got_text "copied meanwhile" && kept=$((kept + 1))
    fi
  done
  say "$t behind as the keyboard went from one window to the other: 60 reads in a row none refused $read times of 5, 60 writes $written times; a write over a text field's copy from before taken $over times; a text field's Ctrl+C after the write was asked for stayed, over another program's copy ${stayed[theirs]} times (the write refused in ${refused[theirs]}), over caney's ${stayed[caney]} (${refused[caney]}), over the field's earlier one ${stayed[field]} (${refused[field]}); another program's copy meanwhile, the write refused and the copy there, $kept times; $again single writes came with a window in use and were made again"
  check "$t behind as the keyboard goes from one of its windows to the other, it reads" [ "$read" = 5 ]
  check "$t ... and writes" [ "$written" = 5 ]
  check "$t ... over what a text field of its own had copied before too" [ "$over" = 5 ]
  local had
  for had in theirs caney field; do
    check "$t ... but not over what one copies meanwhile ($had there before)" eval "[ ${stayed[$had]} = 5 ] && [ ${refused[$had]} -ge 1 ]"
  done
  check "$t ... and as it goes to another program, the write is refused and what was copied there stays" [ "$kept" = 5 ]
}

# clipboards APP: the clipboard of every kind, between an app on APP and the source on the same display system.
clipboards() {
  local t="$1 app, clipboard:" size=3000000 sum how
  printf '<b>caf\xc3\xa9</b>' >"$files/part.html"
  printf 'secret' >"$files/hint"
  sum=$(python3 -c 'import hashlib, sys
n = int(sys.argv[1])
print(hashlib.sha1(b"\x89PNG\r\n\x1a\n" + bytes(at % 251 for at in range(8, n))).hexdigest())' $size)
  start_app "$1" || { fail "$t both windows drawn"; stop_app; return; }
  know_views
  use_app
  clip watch watching
  check "$t it is watched" clip_said "watching true"

  mark
  paste_from "$1" UTF8_STRING="$files/other.text" text/html="$files/part.html"
  use_app
  check "$t another program copies: told, with its kinds" heard_since "clip news html,text"
  clip read read
  check "$t ... and read" clip_said "read text=hello%20from%20elsewhere html=%3Cb%3Ecaf%C3%A9%3C%2Fb%3E"
  clip "read most=15" read
  check "$t ... what is too large is left out and said" clip_said "read html=%3Cb%3Ecaf%C3%A9%3C%2Fb%3E large=text"
  mark
  paste_from "$1" image/png="$files/picture.png" text/uri-list="$files/one.uris"
  use_app
  check "$t a picture and files: told" heard_since "clip news files,picture"
  clip read read
  check "$t ... and read" clip_said "read picture=$(stat -c %s "$files/picture.png") files=$files/one.txt"
  mark
  paste_from "$1" UTF8_STRING="$files/other.text" x-kde-passwordManagerHint="$files/hint"
  use_app
  check "$t what a password manager copies is told as private" heard_since "clip news text private"
  clip read read
  check "$t ... and not read" clip_said "read private"
  clip "read private" read
  check "$t ... unless asked for" clip_said "read text=hello%20from%20elsewhere private"

  use_app
  clip "write text=caf%C3%A9 html=%3Ci%3Ex%3C%2Fi%3E files=$files/one.txt" wrote
  check "$t the app copies" clip_said "wrote -"
  check "$t ... which is told as its own" heard_since "clip news own"
  paste_of UTF8_STRING
  check "$t ... another program pastes its text" got_text "$(printf 'caf\xc3\xa9')"
  paste_of text/html
  check "$t ... its HTML, with a charset" got_text '<meta http-equiv="content-type" content="text/html; charset=utf-8"><i>x</i>'
  paste_of text/uri-list
  check "$t ... its files" eval '[ "$(cut -d" " -f3,5 <<<"$got")" = "$(stat -c %s "$files/one.uris") $(sha1sum <"$files/one.uris" | cut -d" " -f1)" ]'
  mark
  use_app
  sleep 1
  check "$t ... and going back to the app tells of nobody else" eval '! since | grep -q "^clip news [^o]"'

  copies "$t"
  secrets "$t" "$1"
  use_app
  clip "write text=ready picture=later:1500:$size" wrote
  check "$t the app copies a picture for later" clip_said "wrote -"
  mark
  paste_of TARGETS
  check "$t ... it is offered, and marked as not to be kept" eval \
    '[[ ",${got#targets }," = *,image/png,* && ",${got#targets }," = *,x-kde-passwordManagerHint,* ]]'
  paste_of UTF8_STRING
  check "$t ... the text beside it is there at once" eval 'got_text ready && got_after 0 1000'
  check "$t ... and nobody has asked the app for the picture" eval '! since | grep -q "^clip fetch"'
  how=$(strain)
  ask_paste image/png
  sleep 0.5
  ask report reported
  check "$t ... the app goes on while a paste waits" eval '[ -z "$(source_said | grep "^pasted")" ]'
  pasted 4
  if [ -z "$got" ]; then
    { echo "== a picture is slow ($(date +%T.%3N))"; eu-stack -p "$app"; eu-stack -p "$(pgrep -f "caney-source caney-source-$1\$")"; } \
      >>"$appdir/slow-stacks.txt" 2>&1
    pasted 30
  fi
  how="$got; $(source_said | grep '^pieces'); $(strained "$how")"
  check "$t ... the paste gets all of it, once it is there" eval '[ "$(cut -d" " -f3,5 <<<"$got")" = "$size $sum" ] && got_after 1400 9000'
  say "$t a picture of $size bytes that takes 1500 ms: $how"
  paste_of image/png
  check "$t ... the next paste too, fetched once in all" eval \
    '[ "$(cut -d" " -f3,5 <<<"$got")" = "$size $sum" ] && got_after 0 1400 && [ "$(heard | grep -c "^clip fetch picture")" = 1 ]'

  if [ "$1" = x11 ]; then
    use_app
    clip "write text=ready html=later:1500:x" wrote
    source_at=$(wc -l <"$work/source-x11.log")
    echo "several UTF8_STRING text/html" >&"${source_fd[x11]}"
    until_ok 16 eval 'source_said | grep -q "^several"'
    got=$(source_said | grep '^several')
    say "$t two targets in one request, one of them for later: $got"
    check "$t ... both arrive, once the later one is there" eval '[[ "$got" =~ ^several\ 5\ 68\ (1[4-9]|[2-8].)..$ ]]'
  fi

  for how in throw none; do
    use_app
    clip "write text=later:$how" wrote
    paste_of UTF8_STRING
    check "$t a source of contents that ${how/none/gives nothing}: the paste gets nothing, at once" eval 'got_none && got_after 0 2000'
    check "$t ... and the app goes on" ask report reported
  done

  use_app
  clip "write text=later:14000:late" wrote
  paste_of UTF8_STRING 20
  check "$t contents that take too long: the paste gets nothing after ten seconds" eval 'got_none && got_after 9000 12000'
  sleep 5
  # GTK keeps on Wayland what it was given for a target until the clipboard changes: this program is not to be asked twice there.
  if [ "$1" = x11 ]; then
    paste_of UTF8_STRING
    check "$t ... and the next one gets them, once they are there" got_text late
  fi

  use_app
  clip "write text=later:4000:own" wrote
  paste_key "$m" ctrl
  check "$t the app's own field pastes contents still to come: nothing, and no wait" eval '[ "$(field_text "$m")" = "\"\"" ]'
  clip read read 10
  check "$t ... the app's own read waits for them" clip_said "read text=own"

  use_app
  clip "write text=later:3000:first" wrote
  ask_paste UTF8_STRING
  sleep 0.5
  # The source waits for its paste; the app copies something else meanwhile.
  swaymsg "[title=\"^$main_title\$\"] focus" >/dev/null
  use_app
  clip "write text=second" wrote
  check "$t something else is copied while a paste waits" clip_said "wrote -"
  pasted 6
  say "$t the paste that waited then: ${got:-no answer in 6 s}"
  check "$t ... it gets nothing of the other contents" eval '! got_text second'
  sleep 3
  paste_of UTF8_STRING
  check "$t ... and the next paste gets what is there" got_text second

  if [ "$1" = wayland ]; then
    paste_from wayland UTF8_STRING="$files/other.text"
    clip read read
    check "$t with no window of the app in use a read is refused" clip_said "read refused"
    clip "write text=mine" wrote
    check "$t with no window of the app in use a write is refused" clip_said "wrote refused"
    paste_of UTF8_STRING
    check "$t ... and what was there is there" got_text "hello from elsewhere"
  fi

  use_app
  clip "write text=ready html=later:6000:x" wrote
  ask_paste text/html
  sleep 0.5
  stop_app
  check "$t the app ends while a paste waits: exit code 0" eval '[ "$app_status" = 0 ]'
  pasted 35
  say "$t the paste that waited: ${got:-no answer in 35 s}"
  check "$t ... the paste gets nothing" got_none
  paste_of UTF8_STRING 35
  check "$t ... and its contents went with it" got_none

  hangs "$t" "$1" || return
  use_app
  clip "write html=later:6000:x" wrote
  ask_paste text/html
  sleep 0.5
  kill -9 "$app"
  wait "$app" 2>/dev/null
  app=
  pasted 35
  say "$t the app is killed while a paste waits: ${got:-no answer in 35 s}"
  check "$t ... the paste gets nothing" got_none
}

# hover VIEW BOX DX DY: the pointer moved to a point of the view lands there in the view's logical pixels.
hover() {
  local x y wx wy
  read -r x y <<<"$(point "$1" "$2" "$3" "$4")"
  read -r wx wy <<<"$(views | jq -r --arg v "$1" --arg b "$2" '.[] | select(.view == ($v | tonumber)) | .[$b] | "\(.left) \(.top)"')"
  mark
  move_to $((x - 3)) "$y"
  sleep 0.2
  move_to "$x" "$y"
  sleep 0.3
  heard_since "view $1 hover $(awk -v a="$wx" -v d="$3" 'BEGIN { printf "%.1f", int(a + d) }') $(awk -v a="$wy" -v d="$4" 'BEGIN { printf "%.1f", int(a + d) }')"
}

# scale APP: the point of a drop at scale 2, and the pointer's.
scale() {
  local t="$1 app, scale 2:"
  swaymsg output HEADLESS-1 resolution 2560x1600 scale 2 >/dev/null
  layout=
  sleep 1.5
  know_views
  check "$t the main view's ratio" eval '[ "$(ratio_of "$m")" = "$( [ "$backend" = x11 ] && echo 1.0 || echo 2.0)" ]'
  check "$t the pointer lands on the view's own point" hover "$m" inner 7 9
  drop "$(point "$m" inner 1 1)" wayland text/uri-list="$files/one.uris"
  check "$t a drop one pixel inside the inner area is the inner area's" heard_since "view $m inner dropped"
  drop "$(point "$m" inner 162 30)" wayland text/uri-list="$files/one.uris"
  check "$t a drop two pixels outside it is the outer area's" eval 'heard_since "view $m outer dropped" && ! heard_since "view $m inner dropped"'
  swaymsg output HEADLESS-1 resolution 1600x1000 scale 1 >/dev/null
  layout=
  sleep 1.5
  know_views
}

start_sources || { fail "the drag and clipboard sources are shown"; echo END; exit 1; }

if [ -n "${CANEY_CHECK_SHELL:-}" ]; then
  . "$CANEY_CHECK_SHELL"
  echo END
  exit 0
fi

# x11_drag_note: one drag from the X11 source on the main window, told as seen. sway gives an X11 drag no Wayland window as a
# target, and in this sway an X11 window gets no press at all once another client's window was clicked; with neither, the
# drag between two X11 clients was seen taken.
x11_drag_note() {
  drop "$(point "$m" inner 20 20)" x11 text/uri-list="$files/one.uris"
  local seen
  seen=$(source_said | grep -E '^(pressed|end|failed)' | paste -sd' ')
  if given "$files/one.txt"; then
    say "$backend app, x11 source: the drag was taken ($seen)"
  else
    say "$backend app, x11 source: the drag was not taken (source: ${seen:-no press})"
  fi
}

# ------------------------------------------------------------------------------------------------------------- notices
server_in=
server_log=$work/server.log
start_server() {
  mkfifo "$work/server.in"
  (cd "$root" && exec "$flutter/bin/dart" run tool/desktop_test/notify_linux_serve.dart) <"$work/server.in" >"$server_log" \
    2>"$work/server.err" &
  pids+=($!)
  exec {server_in}>"$work/server.in"
  until_ok 60 grep -q '^ready' "$server_log"
}
server_lines() { grep -c "^notify [0-9]* notice $1\$" "$server_log"; }
# server_id NAME COUNT: the server's id for the notice, once it has logged more than COUNT of them.
server_id() {
  local name=$1 count=$2
  until_ok 5 eval '[ "$(server_lines "$name")" -gt "$count" ]'
  grep "^notify [0-9]* notice $name\$" "$server_log" | tail -1 | cut -d' ' -f2
}
on_top() { [ "$(stacking | awk -F'|' '{print $NF}')" = "$1" ]; }

# notices APP [dart]: a notice of the app is opened from the server while the main window is behind another program's window.
notices() {
  local t="$1 app, $([ "${2:-}" = dart ] && echo "main window made in Dart" || echo "the runner's main window"):"
  start_app "$1" ${2:-} || { fail "$t both windows drawn"; stop_app; return; }
  know_views
  local main_made=${2:-runner}
  check "$t the main window is the view Dart made" eval '[ "$main_made" != dart ] || [ "$m" != 0 ]'
  if [ "${2:-}" = dart ]; then
    drop "$(point "$m" inner 20 20)" wayland text/uri-list="$files/one.uris"
    check "$t a file dropped on the main window is given there" eval 'given "$files/one.txt" && heard_since "view $m inner dropped"'
    drop "$(point "$v" inner 20 20)" wayland text/uri-list="$files/one.uris"
    check "$t a file dropped on the second window is given there" eval 'given "$files/one.txt" && heard_since "view $v inner dropped"'
  fi
  local before_a
  before_a=$(server_lines a)
  ask "notify a" "notice a shown"
  check "$t the notice is shown" heard_since "notice a shown true"
  local id
  id=$(server_id a "$before_a")
  # Another program's window over the main one, with the focus.
  swaymsg '[title="^caney-source-wayland$"] move position 100 100, resize set 400 300, focus' >/dev/null
  sleep 0.5
  check "$t the main window is behind another and has no focus" eval 'on_top caney-source-wayland && ! focused "$main_title"'
  local token=
  if [ "$1" = wayland ]; then
    # A token for the program's last press, as a notification server asks the compositor for one.
    click 300 250
    source_on=wayland
    source_log=$work/source-wayland.log
    source_at=$(wc -l <"$source_log")
    echo token >&"${source_fd[wayland]}"
    until_ok 5 eval 'source_said | grep -q "^token "'
    token=$(source_said | grep '^token ' | tail -1 | cut -d' ' -f2)
    [ "$token" = none ] && token=
    check "$t the compositor gave an activation token" test -n "$token"
  fi
  mark
  echo "invoke $id $token" >&"$server_in"
  wait_heard "opened a" 5
  sleep 1.5
  check "$t the id is given once" eval '[ "$(since | grep -c "^opened a$")" = 1 ]'
  check "$t the app goes on" app_alive
  check "$t the notice is closed" grep -q "^close $id\$" "$server_log"
  local focus
  focus=$(tree | jq -r '[recurse(.nodes[]?, .floating_nodes[]?) | select(.focused == true)][0].name')
  say "$t the main window $(on_top "$main_title" && echo came || echo "did not come") forward and $(focused "$main_title" && echo had || echo "did not have") the focus (on top: $(stacking | awk -F'|' '{print $NF}'); focused: $focus)"
  if [ "$1" = wayland ]; then
    # The same without a token: what GTK does with no startup notification id of its own.
    local before_b
    before_b=$(server_lines b)
    ask "notify b" "notice b shown"
    id=$(server_id b "$before_b")
    swaymsg '[title="^caney-source-wayland$"] focus' >/dev/null
    click 300 250
    sleep 0.5
    mark
    echo "invoke $id" >&"$server_in"
    wait_heard "opened b" 5
    sleep 1.5
    check "$t without a token the id is given once as well" eval '[ "$(since | grep -c "^opened b$")" = 1 ]'
    focus=$(tree | jq -r '[recurse(.nodes[]?, .floating_nodes[]?) | select(.focused == true)][0].name')
    say "$t without a token the main window $(on_top "$main_title" && echo came || echo "did not come") forward (on top: $(stacking | awk -F'|' '{print $NF}'); focused: $focus)"
  fi
  swaymsg '[title="^caney-source-wayland$"] move position 700 580, resize set 240 200' >/dev/null
  if [ "${2:-}" = dart ]; then
    # The main window made in Dart ends the app as it closes.
    swaymsg "[title=\"^$main_title\$\"] kill" >/dev/null
    until_ok 10 bash -c "! kill -0 $app"
    wait "$app" 2>/dev/null
    app_status=$?
    app=
    check "$t closing the main window ends the app with exit code 0" eval '[ "$app_status" = 0 ]'
  else
    stop_app
    check "$t ends with exit code 0" eval '[ "$app_status" = 0 ]'
  fi
}

# fullscreens APP: the main window (made in Dart) and a second one go full screen and back, by the app's call and by sway's. The
# app checks what it was told and its size (`fullscreen_check.dart`); sway says here where the window is.
fullscreens() {
  local t="$1 app, full screen:" attempt asked title rect end
  backend=$1
  for attempt in 1 2 3; do
    appdir=$work/app-$1-fullscreen-$attempt
    mkdir -p "$appdir"
    : >"$appdir/asked.txt"
    : >"$appdir/sway.txt"
    local env=(CANEY_DESKTOP_FULLSCREEN="$appdir" CANEY_DESKTOP_FULLSCREEN_SYSTEM=1 GDK_BACKEND="$1" LIBGL_ALWAYS_SOFTWARE=1)
    [ "$1" = x11 ] && env+=(DISPLAY="$xdisplay" FLUTTER_LINUX_RENDERER=software)
    env "${env[@]}" "$bundle/caney_desktop_test" >"$appdir/app.log" 2>&1 &
    app=$!
    pids+=("$app")
    asked=0
    end=$((SECONDS + 90))
    while app_alive && [ $SECONDS -lt $end ]; do
      if [ "$(wc -l <"$appdir/asked.txt")" -gt "$asked" ]; then
        asked=$((asked + 1))
        title=$(sed -n "${asked}p" "$appdir/asked.txt")
        rect=$(window_rect "$title")
        swaymsg "[title=\"^$title\$\"] fullscreen toggle" >/dev/null
        until_ok 3 eval '[ "$(window_rect "$title")" != "$rect" ]'
        echo "$title: $rect -> $(window_rect "$title")" >>"$appdir/sway.txt"
      fi
      sleep 0.05
    done
    app_alive && [ $attempt -lt 3 ] && engine_hang || break
    say "$t Flutter's engine hung, waiting for a buffer of Mesa's software drawing; started again"
    kill -9 "$app" 2>/dev/null
    wait "$app" 2>/dev/null
  done
  app_alive && kill -9 "$app" 2>/dev/null
  wait "$app" 2>/dev/null
  app_status=$?
  app=
  sed -n "s/^pass /PASS $t /p; s/^FAIL /FAIL $t /p" "$appdir/fullscreen.txt" 2>/dev/null
  check "$t the app ends with exit code 0" eval '[ "$app_status" = 0 ]'
  # For each window: in and out by sway, then out by sway after the app's call, always from and to the same place.
  check "$t sway puts each window over the whole screen, and back in its place" eval \
    '[ "$(grep -c -- "-> 0 0 1600 1000$" "$appdir/sway.txt")" = 2 ] && [ "$(sort -u "$appdir/sway.txt" | wc -l)" = 4 ] && [ "$asked" = 6 ]'
}

# places BACKEND [WM]: the app opens again as it was left (`places_check.dart`). `x11` is an X server of its own inside sway, with no window
# manager: sway gives no program the place of its windows, and an X11 one the wrong place.
places_start() { # places_start BACKEND: the app, with the same store as before
  local env=(CANEY_DESKTOP_PLACES="$appdir" GDK_BACKEND="$1" LIBGL_ALWAYS_SOFTWARE=1) attempt
  [ "$1" = x11 ] && env+=(DISPLAY=:77 FLUTTER_LINUX_RENDERER=software)
  for attempt in 1 2 3; do
    rm -f "$appdir/views.json"
    env "${env[@]}" "$bundle/caney_desktop_test" >>"$appdir/app.log" 2>&1 &
    app=$!
    pids+=("$app")
    until_ok 30 eval '[ -n "$(places_rect main)" ] && [ -n "$(places_rect side)" ]' && sleep 1 && return 0
    engine_hang && [ $attempt -lt 3 ] || return 1
    say "places: Flutter's engine hung as the app started; started again"
    kill -9 "$app" 2>/dev/null
    wait "$app" 2>/dev/null
  done
}
places_rect() { # "x y width height" of the main or the side window
  if [ "$backend" = x11 ]; then
    DISPLAY=:77 "$bin/caney-xplace" "caney places $1" get
  else
    window_rect "caney places $1"
  fi
}
places_drawn() { jq -r --arg t "caney places $1" '.[$t] | "\(.[0]) \(.[1])"' "$appdir/views.json"; }
places_size() { # places_size WINDOW WIDTH HEIGHT, as a person dragging an edge
  if [ "$backend" = x11 ]; then
    DISPLAY=:77 "$bin/caney-xplace" "caney places $1" size "$2" "$3"
  else
    swaymsg "[title=\"^caney places $1\$\"] resize set $2 $3" >/dev/null
  fi
  sleep 0.8
}
places_stop() { # closes the main window as a person does: the app ends with it
  if [ "$backend" = x11 ]; then
    DISPLAY=:77 "$bin/caney-xplace" "caney places main" close
  else
    swaymsg '[title="^caney places main$"] kill' >/dev/null
  fi
  until_ok 10 bash -c "! kill -0 $app" || kill -9 "$app" 2>/dev/null
  wait "$app" 2>/dev/null
  app_status=$?
  app=
}
places() {
  local t="$1 app, places${2:+ under $(basename "$2")}:" main side kept start
  backend=$1
  appdir=$work/app-$1-places${2:+-wm}
  mkdir -p "$appdir"
  if [ "$1" = x11 ]; then
    if [ ! -S /tmp/.X11-unix/X77 ]; then
      Xwayland :77 -geometry 1600x1000 -noreset >"$log/xwayland-77.log" 2>&1 &
      pids+=($!)
      until_ok 10 test -S /tmp/.X11-unix/X77
    fi
    if [ -n "${2:-}" ]; then
      DISPLAY=:77 "$2" >"$log/wm.log" 2>&1 &
      kept=$!
      pids+=("$kept")
      sleep 1.5
      kill -0 "$kept" 2>/dev/null || { fail "$t the window manager runs"; return; }
    fi
  fi
  places_start "$1" || { fail "$t the app starts"; return; }
  check "$t the first start opens in the sizes asked for" eval '[ "$(places_drawn main) $(places_drawn side)" = "700.0 500.0 420.0 320.0" ]'
  places_stop
  check "$t the app ends with exit code 0" eval '[ "$app_status" = 0 ]'
  check "$t windows nobody touched keep nothing" eval '[ ! -e "$appdir/places.json" ]'

  places_start "$1"
  places_size main 900 640
  places_size side 510 390
  if [ "$1" = x11 ]; then
    DISPLAY=:77 "$bin/caney-xplace" "caney places main" move 310 120
    DISPLAY=:77 "$bin/caney-xplace" "caney places side" move 40 560
    sleep 0.8
  fi
  main=$(places_drawn main) side=$(places_drawn side)
  kept="$(places_rect main) / $(places_rect side)"
  places_stop
  check "$t the sizes are in the store as the app ends" eval '[ "$(jq -c "[.main.size[], .windows.side.size[]] | map(floor)" "$appdir/places.json")" = "[900,640,510,390]" ]'
  cp "$appdir/places.json" "$appdir/places.kept"
  for start in 1 2 3; do
    places_start "$1"
    check "$t start $start after that opens in the same sizes" eval '[ "$(places_drawn main) $(places_drawn side)" = "$main $side" ]'
    [ "$1" = x11 ] && check "$t ... and in the same places" eval '[ "$(places_rect main) / $(places_rect side)" = "$kept" ]'
    places_stop
  done
  check "$t the store says the same after them" cmp -s "$appdir/places.json" "$appdir/places.kept"
  if [ "$1" != x11 ]; then
    check "$t no place is kept: Wayland tells none" eval '! grep -q "\"at\"" "$appdir/places.json"'
    return
  fi
  if [ -n "${2:-}" ]; then
    places_start "$1"
    DISPLAY=:77 "$bin/caney-xplace" "caney places main" maximise
    sleep 1
    main=$(places_rect main)
    places_stop
    check "$t that a window is maximised is kept" eval '[ "$(jq .main.maximized "$appdir/places.json")" = true ]'
    places_start "$1"
    say "$t maximised it was at $main, opened again it is at $(places_rect main)"
    check "$t a maximised window opens maximised" eval '[ "$(places_rect main)" = "$main" ] && [ "$(echo "$main" | cut -d" " -f3)" = 1600 ]'
    places_stop
    check "$t ... and keeps the size and place it goes back to" eval '[ "$(jq -c "del(.main.maximized)" "$appdir/places.json")" = "$(jq -c . "$appdir/places.kept")" ]'
  fi
  # A display that is gone: the windows were to the right of this one, and below it.
  jq -c '.main.at = [4000, 200] | .windows.side.at = [100, 3000]' "$appdir/places.kept" >"$appdir/places.json"
  cp "$appdir/places.json" "$appdir/places.kept"
  places_start "$1"
  if [ -z "${2:-}" ]; then
    check "$t windows left on a display that is gone come into sight whole" eval '[ "$(places_rect main) / $(places_rect side)" = "700 200 900 640 / 100 610 510 390" ]'
  else
    say "$t windows left on a display that is gone are at $(places_rect main) and $(places_rect side) of 1600x1000"
  fi
  places_stop
  check "$t ... and their places are kept for when it is back" cmp -s "$appdir/places.json" "$appdir/places.kept"
}

# place BACKEND [WM]: windows opened where the app says and moved, then left open and opened again by the next start
# (`place_check.dart`, which checks itself). `x11` is the X server of its own that `places` uses. A start that waits is ended as a
# person ends it, by closing its main window.
place_run() { # place_run BACKEND STEP
  local env=(CANEY_DESKTOP_PLACE="$appdir" CANEY_DESKTOP_PLACE_STEP="$2" GDK_BACKEND="$1" LIBGL_ALWAYS_SOFTWARE=1)
  [ "$3" = dart ] && env+=(CANEY_DESKTOP_MAIN=dart)
  [ -z "$4" ] && env+=(CANEY_DESKTOP_PLACE_STATES=none)
  [ "$1" = x11 ] && env+=(DISPLAY=:77 FLUTTER_LINUX_RENDERER=software)
  rm -f "$appdir/place.txt"
  env "${env[@]}" "$bundle/caney_desktop_test" >>"$appdir/app.log" 2>&1 &
  app=$!
  pids+=("$app")
  until_ok 60 grep -qx done "$appdir/place.txt"
  if [ "$2" = wait ]; then
    if [ "$1" = x11 ]; then
      DISPLAY=:77 "$bin/caney-xplace" caney_desktop_test close
    else
      swaymsg '[title="^caney_desktop_test$"] kill' >/dev/null
    fi
  fi
  until_ok 15 bash -c "! kill -0 $app" || { kill -9 "$app" 2>/dev/null; echo "FAIL: it did not end" >>"$appdir/place.txt"; }
  wait "$app" 2>/dev/null
  app_status=$?
  app=
  echo "exit $app_status" >>"$appdir/place.txt"
  cat "$appdir/place.txt" >>"$appdir/place.all"
}

place() {
  local t="$1 app, place${2:+ under $(basename "$2")}:" main step line wm_pid=
  backend=$1
  appdir=$work/app-$1-place${2:+-wm}
  mkdir -p "$appdir"
  if [ "$1" = x11 ]; then
    if [ ! -S /tmp/.X11-unix/X77 ]; then
      Xwayland :77 -geometry 1600x1000 -noreset >"$log/xwayland-77.log" 2>&1 &
      pids+=($!)
      until_ok 10 test -S /tmp/.X11-unix/X77
    fi
    if [ -n "${2:-}" ]; then
      DISPLAY=:77 "$2" >"$log/wm-place.log" 2>&1 &
      wm_pid=$!
      pids+=("$wm_pid")
      sleep 1.5
      kill -0 "$wm_pid" 2>/dev/null || { fail "$t the window manager runs"; return; }
    fi
  fi
  for main in runner dart; do
  for step in "" quit again wait again kill again; do
    case $step in quit | wait | kill) rm -f "$appdir/last.json" ;; esac
    place_run "$1" "$step" "$main" "${2:-}"
    while IFS= read -r line; do
      case $line in
        "ok: "*) pass "$t $main main, ${step:-places}: ${line#ok: }" ;;
        "FAIL: "*) fail "$t $main main, ${step:-places}: ${line#FAIL: }" ;;
        done | exit\ *) ;;
        *) say "$t $main main, ${step:-places}: $line" ;;
      esac
    done <"$appdir/place.txt"
    grep -qx done "$appdir/place.txt" || fail "$t $main main, ${step:-places}: the app says it is done"
    check "$t $main main, ${step:-places}: the app ends" eval '[ "$app_status" = '"$([ "$step" = kill ] && echo 137 || echo 0)"' ]'
  done
  done
  [ -n "$wm_pid" ] && kill "$wm_pid" 2>/dev/null
}

# attach: `flutter attach` to the debug app just started, its input on attach_fd.
attach() {
  local uri
  until_ok 20 grep -q 'http://127.0.0.1:[0-9]*/' "$appdir/app.log" || return 1
  uri=$(grep -o 'http://127.0.0.1:[0-9]*/[^ ]*' "$appdir/app.log" | tail -1)
  rm -f "$appdir/attach.in"
  mkfifo "$appdir/attach.in"
  (cd "$here/app" && exec "$flutter/bin/flutter" --no-version-check attach -d linux --debug-url "$uri" \
    <"$appdir/attach.in" >"$appdir/attach.log" 2>&1) &
  attach_pid=$!
  pids+=("$attach_pid")
  exec {attach_fd}>"$appdir/attach.in"
  until_ok 240 grep -q 'Flutter run key commands' "$appdir/attach.log"
}
detach() {
  exec {attach_fd}>&-
  until_ok 20 bash -c "! kill -0 $attach_pid" || kill "$attach_pid" 2>/dev/null
  wait "$attach_pid" 2>/dev/null
}
# hot_restart: one hot restart, done once the app has reported its views again.
hot_restart() {
  local before
  before=$(grep -c 'Restarted application' "$appdir/attach.log")
  rm -f "$appdir/views.json"
  echo R >&"$attach_fd"
  until_ok 120 eval '[ "$(grep -c "Restarted application" "$appdir/attach.log")" -gt "$before" ]' &&
    until_ok 30 test -s "$appdir/views.json" && app_alive
}
debug_app() { # debug_app APP [ENV...]: the debug app, attached
  local release=$bundle ok
  bundle=$debug_bundle
  app_env="$*"
  app_env=${app_env#"$1"}
  start_app "$1"
  ok=$?
  bundle=$release
  app_env=
  [ $ok = 0 ] && attach
}

# restart APP: the debug app with its main window alone, hot restarted three times through `flutter attach`, then drops and
# pastes; and with a second window made in Dart, to say whether Flutter's windowing survives a restart.
restart() {
  local t="$1 app, after three hot restarts:" n restarted=0
  one_window=1
  if ! debug_app "$1" CANEY_DESKTOP_WINDOWS=one; then
    fail "$t flutter attach reaches the app"
    one_window=
    stop_app
    return
  fi
  for n in 1 2 3; do hot_restart && restarted=$((restarted + 1)); done
  one_window=
  check "$t restarted three times, the window drawn again" eval '[ "$restarted" = 3 ]'
  heard_at=0
  sleep 1
  [ "$backend" = x11 ] && settle "$main_title" 0 0
  check "$t one main window, none of an earlier start" eval \
    '[ "$(swaymsg -t get_tree | jq "[.. | objects | select(.name? == \"$main_title\")] | length")" = 1 ]'
  ask report reported
  m=$(view_of "$main_title")
  mark
  drop "$(point "$m" inner 20 20)" wayland text/uri-list="$files/one.uris"
  check "$t a file dropped on the inner area is given there" eval 'given "$files/one.txt" && heard_since "view $m inner dropped"'
  check "$t ... and the source was told copy" source_ended_ok
  drop "$(point "$m" outer 4 4)" wayland text/uri-list="$files/one.uris"
  check "$t a file dropped on the outer area is given there" eval 'given "$files/one.txt" && heard_since "view $m outer dropped"'
  paste_from wayland x-special/gnome-copied-files="$files/copied"
  paste_key "$m" ctrl
  check "$t Ctrl+V gives the files" eval 'given "$files/one.txt" && heard_since "view $m pasted"'
  paste_from wayland image/png="$files/picture.png"
  paste_key "$m" shift
  check "$t Shift+Insert gives a picture" heard_since "view $m pasted image.png image/png false"
  stop_app
  check "$t ends with exit code 0" eval '[ "$app_status" = 0 ]'
  detach
  rm -rf "$appdir-restarted"
  mv "$appdir" "$appdir-restarted"

  # Flutter's own windowing, with a window made in Dart.
  if ! debug_app "$1"; then
    fail "$1 app with two windows: flutter attach reaches the app"
    stop_app
    return
  fi
  hot_restart
  sleep 1
  swaymsg "[title=\"^$second_title\$\"] focus" >/dev/null
  sleep 0.5
  swaymsg "[title=\"^$main_title\$\"] focus" >/dev/null
  sleep 1
  if app_alive; then
    say "$1 app with a second window made in Dart: a hot restart and a change of focus left it running"
    stop_app
  else
    wait "$app" 2>/dev/null
    say "$1 app with a second window made in Dart: a hot restart and a change of focus ended it (exit status $?, 139 is SIGSEGV)"
    app=
  fi
  detach
}

# inputs APP: the system's keys, the pointer's lock and its picture, in both windows of the app.
binding() { [ -e "$work/bound" ]; }
bound() { # bound CODE...: presses the keys of a binding of sway's; whether sway had them
  rm -f "$work/bound"
  pointer keys "$@"
  sleep 0.3
  binding
}
box_click() { # box_click VIEW BOX
  local x y
  read -r x y <<<"$(point "$1" "$2" 60 60)"
  click "$x" "$y"
}
last_of() { grep "^$1" "$appdir/heard.txt" | tail -1; } # what the app said last of $1
keys_are() { [ "$(last_of 'keys ')" = "keys $1" ]; }
locked_is() { [ "$(last_of "view $1 locked")" = "view $1 locked $2" ]; }
# colour X Y: the colour of the layout's pixel, the pointer drawn as well: "255 0 0".
colour() {
  grim -c -s 1 -t ppm -g "$1,$2 1x1" - | tail -c 3 | od -An -tu1 | xargs
}
colour_is() { [ "$(colour "$1" "$2")" = "$3" ]; }
chord() { pointer keys 29 56 42 1; }
other_pressed() { # clicks another program's window; whether it was pressed
  local x y rest
  offer wayland drag text/uri-list="$files/one.uris"
  read -r x y rest <<<"$(source_rect)"
  click $((x + 50)) $((y + 50))
  sleep 0.3
  source_said | grep -q "^pressed"
}

# Now and then sway's rule for the size comes before the window's own first size, which then stays and covers the other window.
uncover() {
  swaymsg "[title=\"^$main_title\$\"] resize set 640 560, move position 0 0" >/dev/null
  until_ok 5 eval '[ "$(window_rect "$main_title")" = "0 0 640 560" ]'
  sleep 0.5
}

inputs() {
  local t="$1 app, input:" view x y
  app_env="CANEY_DESKTOP_INPUT=1"
  start_app "$1" || { fail "$t both windows drawn"; app_env=; stop_app; return; }
  app_env=
  uncover
  know_views
  swaymsg 'bindsym Mod4+t exec touch '"$work/bound" >/dev/null
  swaymsg 'bindsym Mod1+Tab exec touch '"$work/bound" >/dev/null
  swaymsg 'bindsym Mod1+F4 exec touch '"$work/bound" >/dev/null
  swaymsg 'bindsym Control+Escape exec touch '"$work/bound" >/dev/null

  if [ "$1" = x11 ]; then
    check "$t the keys are not to be had, and it says so" keys_are unavailable
    box_click "$m" keys
    check "$t ... and sway has them" bound 125 20
  else
    for view in "$m" "$v"; do
      box_click "$view" plain
      check "$t view $view: sway has its keys where nothing asks for them" bound 125 20
      check "$t view $view: ... and the app says so" keys_are free
      box_click "$view" keys
      check "$t view $view: held as the focus is inside" keys_are held
      mark
      check "$t view $view: Super+T, Alt+Tab, Alt+F4 and Ctrl+Esc are not sway's" eval \
        '! bound 125 20 && ! bound 56 15 && ! bound 56 62 && ! bound 29 1'
      check "$t view $view: ... and are the app's" eval \
        'heard_since "view $view down Super" && heard_since "view $view up Super" && heard_since "view $view down Tab" &&
         heard_since "view $view down F4" && heard_since "view $view down Escape"'
      chord
      check "$t view $view: Ctrl+Alt+Shift+Escape gives them back" keys_are free
      check "$t view $view: ... to sway" bound 125 20
      box_click "$view" keys
      check "$t view $view: a click on the place holds them again" keys_are held
    done
    check "$t another program's window is used: free" eval 'other_pressed && keys_are free'
    box_click "$v" keys
    check "$t ... and back: held" keys_are held
    swaymsg "[title=\"^$main_title\$\"] focus" >/dev/null
    check "$t the other window asks for nothing: free" keys_are free
    swaymsg "[title=\"^$second_title\$\"] focus" >/dev/null
    box_click "$v" keys
    check "$t the window is used again: held" keys_are held
    swaymsg 'seat * shortcuts_inhibitor deactivate' >/dev/null
    check "$t the person ends it with sway: the app says so" keys_are free
    swaymsg 'seat * shortcuts_inhibitor activate' >/dev/null
    check "$t the person allows it again: the app says so" keys_are held
    mark
    command hang 9
    wait_heard hangs
    check "$t the app hangs: still held at first" eval '! bound 125 20'
    sleep 5
    check "$t the app has hung for five seconds: sway has its keys" bound 125 20
    until_ok 10 heard_since hung
    check "$t the app goes on and says so" keys_are free
    box_click "$v" keys
    check "$t ... and holds them when asked again" eval 'keys_are held && ! bound 125 20'
  fi

  for view in "$m" "$v"; do
    box_click "$view" lock
    if [ "$1" = x11 ] && ! until_ok 3 locked_is "$view" true; then
      say "$t view $view: the pointer is not locked: $(last_of "view $view locked")"
      continue
    fi
    check "$t view $view: a click locks the pointer" locked_is "$view" true
    mark
    pointer by 10 5
    pointer by -30 0
    check "$t view $view: each motion is told once" eval \
      '[ "$(since | grep "view $view motion" | cut -d" " -f4- | paste -sd"|")" = "10.0 5.0|-30.0 0.0" ]'
    [ "$1" = wayland ] && check "$t view $view: the pointer stays" eval '! since | grep -q hover'
    chord
    check "$t view $view: Ctrl+Alt+Shift+Escape gives it back" locked_is "$view" false
    # Xwayland keeps the pointer where it is until it is drawn again.
    sleep 0.3
    mark
    pointer by 7 7
    check "$t view $view: ... and it moves" eval 'since | grep -q "view $view hover" && ! since | grep -q motion'
  done
  if [ "$1" = wayland ]; then
    box_click "$m" lock
    until_ok 3 locked_is "$m" true
    swaymsg "[title=\"^$second_title\$\"] focus" >/dev/null
    check "$t another window is used: the lock ends" locked_is "$m" false
    box_click "$m" lock
    until_ok 3 locked_is "$m" true
    mark
    command hang 9
    wait_heard hangs
    sleep 5
    check "$t the app has hung for five seconds: another program is clicked" other_pressed
    until_ok 10 heard_since hung
    check "$t the app goes on and says the lock ended" locked_is "$m" false
  fi

  for view in "$m" "$v"; do
    read -r x y <<<"$(point "$view" picture 60 60)"
    move_to $((x - 5)) $((y - 5))
    move_to "$x" "$y"
    for each in "red 255 0 0" "blue 0 0 255" "large 0 160 0"; do
      command picture "${each%% *}"
      check "$t view $view: the pointer is the picture, ${each%% *}" colour_is $((x + 5)) $((y + 5)) "${each#* }"
    done
    command picture red
    check "$t view $view: ... at its place and as large as its scale says" eval \
      'colour_is $x $y "255 0 0" && colour_is $((x + 19)) $((y + 19)) "255 0 0" && colour_is $((x - 1)) $((y - 1)) "224 224 224" &&
       colour_is $((x + 21)) $((y + 21)) "224 224 224"'
    read -r x y <<<"$(point "$view" plain 60 60)"
    move_to "$x" "$y"
    check "$t view $view: the pointer is its own again outside" eval '[ "$(colour $((x + 5)) $((y + 15)))" != "255 0 0" ]'
  done

  if [ "$1" = wayland ]; then
    box_click "$v" keys
    until_ok 3 keys_are held
    ask close closed
    check "$t the window with the keys is closed: free" keys_are free
    box_click "$m" lock
    until_ok 3 locked_is "$m" true
  fi
  stop_app
  check "$t ends with exit code 0 holding both" eval '[ "$app_status" = 0 ]'
  [ "$1" = wayland ] && check "$t ... and sway has its keys" bound 125 20
}

# inputs_restart: a hot restart while the keys and the pointer are held.
# tiled APP [dart]: the app's windows as sway tiles them, with no rule that floats them: drawn to the edges of the tile, with a press and a
# key near its far corner, as they open, after sway made the tile larger and smaller, and as the second window has closed. A start in which
# Flutter's engine hung (engine_hang) is counted and said, and another is made; its checks are not.
fills() { # fills VIEW TITLE: whether the view has the tile's size and draws its first and its last pixels
  local x y w h size first last
  read -r x y w h <<<"$(window_rect "$2")"
  mark
  ask report reported
  size=$(views | jq -r --arg v "$1" '.[] | select(.view == ($v | tonumber)) | "\(.plain.left + .plain.width) \(.plain.top + .plain.height)"')
  first=$(colour $((x + 2)) $((y + 2)))
  last=$(colour $((x + w - 3)) $((y + h - 3)))
  echo "$SECONDS $2: tile $x $y $w $h, view $size, colours $first and $last" >>"$appdir/fills.txt"
  [ "$size $first $last" = "$w $h 176 200 224 255 255 255" ]
}
tiled_window() { # tiled_window NAME VIEW TITLE; a large window drawn by the processor may take seconds, a hang has no end
  until_ok 15 fills "$2" "$3"
  check "$1: drawn to the edges of the tile" fills "$2" "$3"
  # Under Xwayland a press in a tiled window may be told at another point, in a GTK program without Flutter too: the main window is asked
  # only whether it hears one, and the second, which the press may miss, is not asked.
  local box=" plain"
  if [ "$backend" = x11 ]; then
    [ "$2" = "$v" ] && return
    box=
  fi
  mark
  click $(point "$2" plain -30 -30)
  wait_heard "view $2 pressed$box" 15
  check "$1: a press near its far corner arrives" heard_since "view $2 pressed$box"
  if [ "$2" = "$v" ] && [ "$tiled_main" = runner ]; then
    # The engine watches the runner's window alone: as it loses the focus to this one Flutter takes the focus from what was pressed.
    sleep 0.3
    click $(point "$2" plain -30 -30)
  fi
  pointer keys 30
  wait_heard "view $2 down A" 15
  check "$1: ... and a key" heard_since "view $2 down A"
}
tiled_steps() { # tiled_steps NAME
  know_views
  local step
  for step in "as they open" "after sway's resize" "after another"; do
    case $step in
      *resize) swaymsg "[title=\"^$main_title\$\"] resize set width 70 ppt" >/dev/null ;;
      *another) swaymsg "[title=\"^$main_title\$\"] resize set width 35 ppt; gaps outer current set 40" >/dev/null ;;
    esac
    tiled_window "$1 the main window, $step" "$m" "$main_title"
    tiled_window "$1 the second, $step" "$v" "$second_title"
    engine_hang && return
  done
  ask close closed
  until_ok 5 eval '[ -z "$(window_rect "$second_title")" ]'
  tiled_window "$1 the main window, the second closed" "$m" "$main_title"
}
tiled() {
  local t="$1 app, tiled, $([ "${2:-}" = dart ] && echo "main window made in Dart" || echo "the runner's main window")${tiled_env:+, software renderer}:"
  local start hangs=0 done= tiled_main=${2:-runner}
  for start in 1 2 3 4 5 6; do
    app_env="CANEY_DESKTOP_INPUT=1 ${tiled_env:-}"
    if start_once "$1" ${2:-}; then
      tiled_steps "$t" >"$appdir/tiled.txt"
    else
      fail "$t both windows drawn" >"$appdir/tiled.txt"
    fi
    app_env=
    if grep -q '^FAIL' "$appdir/tiled.txt" && engine_hang; then
      hangs=$((hangs + 1))
      kill -9 "$app" 2>/dev/null
      wait "$app" 2>/dev/null
      app=
    else
      done=1
      cat "$appdir/tiled.txt"
      stop_app
      check "$t ends with exit code 0" eval '[ "$app_status" = 0 ]'
    fi
    swaymsg "gaps outer current set 0" >/dev/null
    until_ok 5 eval '[ -z "$(window_rect "$main_title")" ]'
    [ -n "$done" ] && break
  done
  [ -n "$done" ] || fail "$t one start of $start without a hang of Flutter's engine"
  [ $hangs -gt 0 ] && say "$t Flutter's engine hung in $hangs of $start starts"
}
tiled_parts() {
  local floating
  floating=$(<"$work/sway.conf")
  grep -v '^for_window .*\^caney\(_desktop_test\| files\)' <<<"$floating" >"$work/sway.conf"
  swaymsg reload >/dev/null
  swaymsg '[title="^caney-source"] move container to workspace 9' >/dev/null
  sleep 0.5
  for backend in $apps; do
    tiled "$backend"
    tiled "$backend" dart
    if [ "$backend" = wayland ]; then
      # The engine's software renderer has no part in its hang: what fails there is not the engine's hang.
      tiled_env=FLUTTER_LINUX_RENDERER=software
      tiled wayland
      tiled wayland dart
      tiled_env=
    fi
  done
  echo "$floating" >"$work/sway.conf"
  swaymsg reload >/dev/null
  swaymsg '[title="^caney-source"] move container to workspace 1' >/dev/null
  sleep 0.5
}

inputs_restart() {
  local t="wayland app, input, hot restart:" n
  one_window=1
  if ! debug_app wayland CANEY_DESKTOP_INPUT=1 CANEY_DESKTOP_WINDOWS=one; then
    fail "$t flutter attach reaches the app"
    one_window=
    stop_app
    return
  fi
  swaymsg 'bindsym Mod4+t exec touch '"$work/bound" >/dev/null
  know_views
  for n in 1 2; do
    box_click "$m" lock
    check "$t held before restart $n" eval 'keys_are held && locked_is "$m" true'
    check "$t restart $n" hot_restart
    sleep 1
    check "$t nothing is held after it, and sway has its keys" bound 125 20
    ask report reported
    know_views
    check "$t ... and the pointer goes to another program" other_pressed
  done
  one_window=
  stop_app
  check "$t ends with exit code 0" eval '[ "$app_status" = 0 ]'
  detach
}

# terminals APP: letters typed in each of two terminals reach its program and not the other's, through the engine's text input.
typed_is() { [ "$(last_of "view $1 typed")" = "view $1 typed $2" ]; }
terminals() {
  local t="$1 app, terminal:" view other order
  app_env="CANEY_DESKTOP_TERMINAL=1"
  start_app "$1" || { fail "$t both windows drawn"; app_env=; stop_app; return; }
  app_env=
  uncover
  know_views
  # The first, the second, and the first again, whose text input was closed meanwhile.
  order="$m $v $m"
  if [ "$1" = x11 ]; then
    order=$m
    say "$t typing in the second window is not driven: the X input focus stays with the first window typed in"
  fi
  for view in $order; do
    [ "$view" = "$m" ] && other=$v || other=$m
    ask fresh fresh
    mark
    box_click "$view" terminal
    check "$t a click in view $view gives its terminal the keyboard" heard_since "view $view focused true"
    pointer keys 38
    pointer keys 31
    pointer keys 42 4
    pointer keys 28
    check "$t \"ls#\" and Enter reach the program of view $view" typed_is "$view" '"ls#\r"'
    check "$t and not that of view $other" not heard_since "view $other typed"
    pointer keys 29 46
    check "$t Ctrl+C interrupts in view $view" typed_is "$view" '"ls#\r\u0003"'
  done
  if [ "$1" = wayland ]; then
    # Enter goes down here and comes up in another program's window, which this one is not told.
    mark
    ask fresh fresh
    pointer down 28
    check "$t Enter held reaches the program" eval 'last_of "view $m typed" | grep -q "typed \"\\\\r"'
    swaymsg '[title="^caney-source-wayland$"] focus' >/dev/null
    sleep 0.5
    pointer up 28
    swaymsg "[title=\"^$main_title\$\"] focus" >/dev/null
    sleep 2
    mark
    ask fresh fresh
    pointer keys 28
    check "$t ... and back here the next Enter is one Enter" heard_since "view $m typed \"\\r\""
  fi
  stop_app
}

# ------------------------------------------------------------------------------------------------- is the person there
person_in=
person_log=$work/person.log
start_person_server() {
  mkfifo "$work/person.in"
  (cd "$root" && exec "$flutter/bin/dart" run tool/desktop_test/person_linux_serve.dart) <"$work/person.in" >"$person_log" \
    2>"$work/person.err" &
  pids+=($!)
  exec {person_in}>"$work/person.in"
  until_ok 60 grep -q '^ready' "$person_log"
}
tell_person() { # tell_person COMMAND: and waits until the stand-in has done it
  local before
  before=$(wc -l <"$person_log")
  echo "$1" >&"$person_in"
  until_ok 5 eval '[ "$(wc -l <"$person_log")" -gt "$before" ]'
}
bus_count() { tell_person count && tail -1 "$person_log" | cut -d' ' -f2; }
person_says() { # person_says: what the app answers now, "IDLE LOCK SLEEP MILLISECONDS"
  mark
  command "person ask"
  until_ok 10 eval 'since | grep -qE "^person (computer|app|none) "'
  since | grep -E '^person (computer|app|none) ' | tail -1 | cut -d' ' -f2-
}
told_person() { since | grep '^person told ' | cut -d' ' -f3 | paste -sd' '; }

# start_listening APP [NAME]: an app that listens; $before is how many connections the bus had until then. The engine's hang may come right
# after the start too, so an app that does not answer its first question is started again for that, and for nothing else.
start_listening() {
  local attempt
  for attempt in 1 2 3; do
    start_app "$@" || return 1
    before=$(bus_count)
    ask "person listen" "person listens" && return 0
    engine_hang || return 1
    say "$1 app: Flutter's engine hung right after the start, waiting for a buffer of Mesa's software drawing; started again"
    kill -9 "$app" 2>/dev/null
    wait "$app" 2>/dev/null
    app=
  done
  return 1
}

# persons APP: what an app is told of the person, on a desktop that says it by logind and a screen saver.
persons() {
  local t="$1 app:" before says first then
  local one_window=yes app_env="DBUS_SYSTEM_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS CANEY_DESKTOP_WINDOWS=one"
  start_listening "$1" || { fail "$t it is drawn and listens"; stop_app; return; }
  check "$t it listens on a connection to each bus" eval '[ "$(bus_count)" = "$((before + 2))" ]'
  sleep 0.5
  mark
  for each in "saver on" "hint on" "saver on" "hint off" "saver off" "sleep on" "sleep on" "sleep off" "hint on" "hint off"; do
    tell_person "$each"
    # The app hears the two buses on two connections, and what comes on both within a millisecond in either order.
    sleep 0.1
  done
  sleep 0.5
  says=$(told_person)
  check "$t a lock, an unlock, a sleep and a wake are told once each ($says)" \
    test "$says" = "locked unlocked sleeping woke locked unlocked"
  mark
  ask "person stop" "person stopped"
  tell_person "sleep on"
  tell_person "sleep off"
  sleep 0.3
  check "$t stopped, it is told nothing" eval '[ -z "$(told_person)" ]'
  check "$t ... and no connection is left" eval '[ "$(bus_count)" = "$before" ]'
  tell_person "hint on"
  mark
  ask "person listen" "person listens"
  check "$t a screen that is locked already is told" heard_since "person told locked"
  tell_person "hint off"
  ask "person stop" "person stopped"

  move_to 200 200
  move_to 210 210
  first=$(person_says)
  check "$t it can tell a lock, a sleep and its own idle time ($first)" eval '[ "${first% *}" = "app true true" ]'
  sleep 2
  then=$(person_says)
  check "$t the time without a touch grows (${first##* } to ${then##* } ms)" \
    eval '[ "${first##* }" -lt 1500 ] && [ "${then##* }" -ge "$((${first##* } + 1900))" ]'
  move_to 220 220
  # Unheard, it would be more than before, however slow the question is.
  first=$then
  then=$(person_says)
  check "$t a motion ends it (${then##* } ms)" eval '[ "${then##* }" -lt "${first##* }" ]'
  tell_person "idle 90000"
  then=$(person_says)
  check "$t GNOME's compositor is asked where it is there ($then)" test "$then" = "computer true true 90000"
  tell_person "idle none"
  check "$t no connection is left by the questions" eval '[ "$(bus_count)" = "$before" ]'
  ask "person listen" "person listens"
  stop_app
  check "$t it ends with exit code 0 while it listens" eval '[ "$app_status" = 0 ]'
}

# An app that starts before the system's bus is there: it says so, and hears logind once it is.
persons_early() {
  local t="an early app:" says before bus=$work/late-bus
  rm -f "$work/late-bus"
  local one_window=yes app_env="DBUS_SYSTEM_BUS_ADDRESS=unix:path=$bus CANEY_DESKTOP_WINDOWS=one"
  start_listening wayland early || { fail "$t it is drawn and listens"; stop_app; return; }
  says=$(person_says)
  check "$t it promises no sleep while there is no bus ($says)" eval '[ "${says% *}" = "app true false" ]'
  ln -s "$(sed 's/^unix:path=//; s/,.*//' <<<"$DBUS_SESSION_BUS_ADDRESS")" "$bus"
  # It waits a second before the first new try, and twice as long before each next one.
  until_ok 20 eval '[[ "$(person_says)" = "app true true "* ]]'
  mark
  tell_person "sleep on"
  tell_person "sleep off"
  check "$t it hears a sleep once the bus is there" eval '[ "$(told_person)" = "sleeping woke" ]'
  stop_app
}

# An X11 session: an X server of its own that counts, which Xwayland does not. No window manager, and nothing but the app in it.
persons_x_server() {
  local t="an X server's app:" first then
  if [ -z "$(type -P Xvfb)" ]; then
    say "$t no Xvfb in PATH, so an X server's own count is not checked"
    return
  fi
  Xvfb :97 -screen 0 1600x1000x24 -nolisten tcp >"$log/xvfb.log" 2>&1 &
  pids+=($!)
  until_ok 10 test -S /tmp/.X11-unix/X97 || { fail "$t Xvfb started"; return; }
  x_motion() { # the pointer moves to $1 $2
    DISPLAY=:97 python3 -c '
import ctypes, sys
x, t = ctypes.CDLL("libX11.so.6"), ctypes.CDLL("libXtst.so.6")
x.XOpenDisplay.restype = ctypes.c_void_p
d = ctypes.c_void_p(x.XOpenDisplay(None))
t.XTestFakeMotionEvent(d, -1, int(sys.argv[1]), int(sys.argv[2]), 0)
x.XSync(d, 0)' "$1" "$2"
  }
  appdir=$work/app-x-server
  mkdir -p "$appdir"
  : >"$appdir/commands.txt"
  heard_at=0
  env -u WAYLAND_DISPLAY CANEY_DESKTOP_CHECK="$appdir" CANEY_DESKTOP_WINDOWS=one DISPLAY=:97 GDK_BACKEND=x11 XDG_SESSION_TYPE=x11 \
    LIBGL_ALWAYS_SOFTWARE=1 FLUTTER_LINUX_RENDERER=software DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" \
    "$bundle/caney_desktop_test" >"$appdir/app.log" 2>&1 &
  app=$!
  pids+=("$app")
  until_ok 30 test -s "$appdir/views.json" || { fail "$t it is drawn"; stop_app; return; }
  sleep 4
  first=$(person_says)
  check "$t the server's count is the computer's ($first)" \
    eval '[ "${first% *}" = "computer true true" ] && [ "${first##* }" -ge 3900 ]'
  x_motion 1590 990
  then=$(person_says)
  check "$t a motion outside the app ends it (${then##* } ms)" eval '[ "${then##* }" -lt "${first##* }" ]'
  stop_app
}

case_set() { [ -z "$only" ] || [ "$only" = "$1" ]; }

for backend in $apps; do
  if case_set drops || case_set pastes || case_set scale; then
    if start_app "$backend"; then
      pass "$backend app: both windows drawn"
      know_views
      check "$backend app: the pointer lands on the view's own point" hover "$m" inner 7 9
      if [ "$backend" = x11 ]; then
        # Pastes first: after a click in another client's window, no key reaches the X11 app here.
        if case_set pastes; then
          pastes x11 wayland
          pastes x11 x11
          ask open opened
          until_ok 10 eval '[ -n "$(window_rect "$second_title")" ]'
          settle "$second_title" 700 0
          sleep 1
          know_views
        fi
        case_set drops && drops x11 wayland
        case_set drops && x11_drag_note
      else
        case_set drops && drops wayland wayland
        case_set drops && x11_drag_note
        case_set pastes && pastes wayland wayland
        case_set pastes && pastes wayland x11
        case_set scale && scale wayland
      fi
      stop_app
      check "$backend app: ends with exit code 0" eval '[ "$app_status" = 0 ]'
      case_set drops && check "$backend app: a drag offered only through the desktop portal is said once" told_once 'desktop portal'
    else
      fail "$backend app: both windows drawn"
      stop_app
    fi
  fi
done

for backend in $apps; do
  case_set fullscreen && fullscreens "$backend"
  case_set places && places "$backend"
  case_set place && place "$backend"
done
[ -n "$wm" ] && case_set places && places x11 "$wm"
[ -n "$wm" ] && case_set place && place x11 "$wm"

for backend in $apps; do
  case_set input && inputs "$backend"
  case_set terminal && terminals "$backend"
done

case_set tiled && tiled_parts

for backend in $apps; do
  case_set clipboard && clipboards "$backend"
  if [ "$only" = hang ]; then
    hangs "$backend app, clipboard:" "$backend"
    stop_app
  fi
done

if case_set notices; then
  start_server || { fail "the notification server owns its name"; echo END; exit 1; }
fi
for backend in $apps; do
  if case_set notices; then
    notices "$backend"
    notices "$backend" dart
  fi
done

if case_set person; then
  start_person_server || { fail "the stand-ins own their names"; echo END; exit 1; }
  for backend in $apps; do persons "$backend"; done
  [[ $apps = *wayland* ]] && persons_early
  [[ $apps = *x11* ]] && persons_x_server
fi

# The hot restarts are asked for alone (`--only restart`): they need the debug app (`flutter build linux --debug`) and Flutter's tool.
if [ "$only" = restart ]; then
  [[ $apps = *wayland* ]] && inputs_restart
  for backend in $apps; do
    restart "$backend"
  done
fi

echo END
