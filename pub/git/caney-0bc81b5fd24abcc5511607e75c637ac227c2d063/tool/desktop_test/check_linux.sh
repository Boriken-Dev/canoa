#!/bin/bash
# Checks drops, pastes and notices of the Linux test app (`app/`, built with `flutter build linux`) in a desktop of its own: a
# headless sway with Xwayland, in a user, mount and network namespace, on a private D-Bus session bus (`dbus-run-session`) with a
# stand-in notification server (`notify_linux_serve.dart`). A virtual pointer and keyboard (`linux_native/input.c`) move, press
# and type, and a GTK program (`linux_native/source.c`) offers files by drag and on the clipboard as another program does. The
# person's displays, clipboard and session bus are never touched.
#
#   sh tool/desktop_test/check_linux.sh [--runs N] [--bundle DIR] [--work DIR] [--flutter DIR] [--only drops|pastes|scale|notices|restart]
#       [--apps "wayland x11"] [--debug-bundle DIR]
#
# Needs sway, Xwayland, jq, eu-stack (elfutils), python3, dbus-run-session, unshare, wayland-scanner, cc, and GTK 3's and xkbcommon's headers. Flutter
# (the pinned one) is taken from `--flutter DIR` or PATH, for the notification server. Prints one line a check, then
# `DONE runs R passed P failed F`, and exits 0 only when nothing failed.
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
while [ $# -gt 0 ]; do
  case $1 in
    --runs) runs=$2; shift 2 ;;
    --bundle) bundle=$2; shift 2 ;;
    --debug-bundle) debug_bundle=$2; shift 2 ;;
    --work) work=$2; shift 2 ;;
    --only) only=$2; shift 2 ;;
    --apps) apps=$2; shift 2 ;;
    --flutter) flutter=$2; shift 2 ;;
    --stage) stage=$2; shift 2 ;;
    --ids) ids=$2; shift 2 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done
args=(--bundle "$bundle" --debug-bundle "$debug_bundle" --work "$work" --only "$only" --flutter "$flutter" --apps "$apps")

# ---------------------------------------------------------------------------------------------------------------- outer
if [ "$stage" = outer ]; then
  mkdir -p "$work/bin"
  if [ ! -x "$work/bin/caney-source" ] || [ ! -x "$work/bin/caney-input" ]; then
    (
      cd "$work/bin" &&
        wayland-scanner client-header "$here/linux_native/virtual-pointer.xml" vp.h &&
        wayland-scanner private-code "$here/linux_native/virtual-pointer.xml" vp.c &&
        wayland-scanner client-header "$here/linux_native/virtual-keyboard.xml" vk.h &&
        wayland-scanner private-code "$here/linux_native/virtual-keyboard.xml" vk.c &&
        cc -O1 -I. -o caney-input "$here/linux_native/input.c" vp.c vk.c -lwayland-client -lxkbcommon &&
        cc -O1 -o caney-source "$here/linux_native/source.c" $(pkg-config --cflags --libs gtk+-3.0)
    ) || { echo "could not build the native helpers" >&2; exit 2; }
  fi
  if [ -z "$flutter" ]; then flutter=$(dirname "$(dirname "$(command -v flutter)")"); fi
  if [ ! -f "$root/.dart_tool/package_config.json" ]; then
    (cd "$root" && "$flutter/bin/flutter" --no-version-check pub get --offline >/dev/null) ||
      { echo "flutter pub get in $root failed" >&2; exit 2; }
  fi
  args=(--bundle "$bundle" --debug-bundle "$debug_bundle" --work "$work" --only "$only" --flutter "$flutter" --apps "$apps")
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
    rm -rf "$work/run-$run"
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
  exec unshare -U --map-user="$uid" --map-group="$gid" -- \
    dbus-run-session --config-file="$here/dbus_session.conf" -- bash "$0" --stage session "${args[@]}"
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
    {
      echo "== $name"
      since 2>/dev/null | grep -v ' hover ' | tail -12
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
# free buffer with the engine's lock held, and GTK's thread waits for that lock (see "Files and links" in AGENTS.md).
engine_hang() {
  command -v eu-stack >/dev/null && [ -n "$app" ] && eu-stack -p "$app" 2>/dev/null >"$appdir/stack.txt"
  grep -q swrast_update_buffers "$appdir/stack.txt" 2>/dev/null && grep -q g_mutex_lock_slowpath "$appdir/stack.txt"
}

start_app() { # start_app wayland|x11 [dart]: the app with its two windows; started again after the engine's own hang, at most twice
  local attempt
  for attempt in 1 2 3; do
    start_once "$@" && return 0
    [ $attempt -lt 3 ] && engine_hang || return 1
    say "$1 app: Flutter's engine hung as the app started, waiting for a buffer of Mesa's software drawing; started again"
    kill -9 "$app" 2>/dev/null
    wait "$app" 2>/dev/null
    app=
  done
}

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
  until_ok 30 test -s "$appdir/views.json" && until_ok 15 both_windows
  local ok=$?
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

if case_set notices; then
  start_server || { fail "the notification server owns its name"; echo END; exit 1; }
fi
for backend in $apps; do
  if case_set notices; then
    notices "$backend"
    notices "$backend" dart
  fi
done

# The hot restarts are asked for alone (`--only restart`): they need the debug app (`flutter build linux --debug`) and Flutter's tool.
if [ "$only" = restart ]; then
  for backend in $apps; do
    restart "$backend"
  done
fi

echo END
