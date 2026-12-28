#!/bin/sh
# Hot restarts the test app on macOS and then checks drops and pastes in both its windows.
#
#   (in tool/desktop_test/app, with windowing on)  FLUTTER_WINDOWING=true flutter build macos --debug
#   sh tool/desktop_test/restart_macos.sh --shown [--restarts 3] [--flutter path/to/flutter] [--launch 'command prefix']
#
# It opens windows on the screen, and starts only with --shown. Run it from the repository root, in a logged-in session; over ssh, give the command that starts a program in the session of the
# person at the screen as `--launch` (`sudo launchctl asuser <uid> sudo -u <user>`): only the app is started through it, and
# `flutter attach` runs as whoever runs the script, over the app's local Dart VM service. It starts the debug app itself with
# CANEY_DESKTOP_RESTART naming a new folder (over the Metal stand-in where the Mac has none, which `flutter run` would not pass on
# to the app) and attaches `flutter attach` to the Dart VM service the app prints. At each start the app opens its second window
# and says it is ready; the script then writes `R` to flutter's input, a hot restart. After the last restart the app
# (check_macos.dart, runMacRestartCheck) checks drops and pastes in both windows and closes its main window. It passes when no
# line is FAIL, one is DONE and the app ends with exit code 0; the last line is `DONE <passed> passed, <failed> failed, exit code
# <code>`, and the script's exit code is 1 when anything failed, 2 when something could not start.
set -u
here=$(cd "$(dirname "$0")" && pwd)
restarts=3
flutter=flutter
launch=""
shown=0
while [ $# -gt 0 ]; do
  case "$1" in
    --shown) shown=1; shift ;;
    --restarts) restarts=$2; shift 2 ;;
    --flutter) flutter=$2; shift 2 ;;
    --launch) launch=$2; shift 2 ;;
    *) echo "unknown argument: $1"; exit 2 ;;
  esac
done
[ $shown = 1 ] || { echo "could not run: it opens windows on this screen. Start it with --shown where that is wanted."; exit 2; }
binary="$here/app/build/macos/Build/Products/Debug/caney_desktop_test.app/Contents/MacOS/caney_desktop_test"
if [ ! -x "$binary" ]; then
  echo "no debug app at $binary: build it first (see the top of this script)"
  exit 2
fi

# In /tmp, which an app started as another user (--launch) reaches; a user's own TMPDIR is closed to others.
work=$(mktemp -d /tmp/caney-restart.XXXXXX) || exit 2
app_pid=""
attach_pid=""
folder=""
# A key written after flutter attach has ended is lost, not fatal.
trap '' PIPE
finish() {
  [ -n "$app_pid" ] && kill "$app_pid" 2> /dev/null
  [ -n "$attach_pid" ] && kill "$attach_pid" 2> /dev/null
  exec 3>&-
  # What the app wrote is its user's, in a folder of ours.
  # shellcheck disable=SC2086
  [ -n "$launch" ] && [ -n "$folder" ] && $launch find "$folder" -mindepth 1 -delete
  rm -rf "$work"
}
trap finish EXIT

insert=$(sh "$here/macos_no_metal/standin.sh" "$work") || exit 2
[ -n "$insert" ] && echo "NOTE no Metal device: the app runs over a stand-in that draws nothing"

# The app may run as another user (--launch): its folder is open to it, and the variables are set by env, after any sudo.
folder="$work/run"
mkdir -m 777 "$folder"
chmod a+rx "$work"
# shellcheck disable=SC2086
$launch /usr/bin/env CANEY_DESKTOP_RESTART="$folder" CANEY_DESKTOP_RESTARTS="$restarts" \
  ${insert:+DYLD_INSERT_LIBRARIES="$insert"} "$binary" > "$work/app.log" 2>&1 &
app_pid=$!

# Waits up to $2 seconds for the command $1 to succeed while the app runs.
wait_for() {
  waited=0
  while ! eval "$1"; do
    if [ "$waited" -ge "$2" ] || ! kill -0 "$app_pid" 2> /dev/null; then return 1; fi
    sleep 1
    waited=$((waited + 1))
  done
}

if ! wait_for 'grep -q "Dart VM service is listening on" "$work/app.log"' 60; then
  echo "the app did not say where its Dart VM service is"
  sed 's/^/  app: /' "$work/app.log" | tail -20
  exit 2
fi
url=$(grep -o 'http://127\.0\.0\.1:[0-9]*/[^ ]*' "$work/app.log" | head -1)
mkfifo "$work/input"
(cd "$here/app" && FLUTTER_WINDOWING=true "$flutter" attach -d macos --debug-url "$url" < "$work/input" > "$work/attach.log" 2>&1) &
attach_pid=$!
exec 3> "$work/input"
if ! wait_for 'grep -q "Flutter run key commands" "$work/attach.log"' 300; then
  echo "flutter attach did not attach"
  sed 's/^/  attach: /' "$work/attach.log" | tail -20
  exit 2
fi

restart=1
while [ "$restart" -le "$restarts" ]; do
  if ! wait_for '[ -f "$folder/starts.txt" ] && [ "$(wc -l < "$folder/starts.txt")" -ge "$restart" ]' 120; then
    echo "start $restart: the app did not say it was ready"
    sed 's/^/  app: /' "$work/app.log" | tail -20
    sed 's/^/  attach: /' "$work/attach.log" | tail -20
    exit 1
  fi
  echo "start $restart: ready; restarting"
  printf 'R' >&3
  restart=$((restart + 1))
done

wait_for '[ -f "$folder/results.txt" ] && grep -q "^DONE " "$folder/results.txt"' 180
waited=0
while kill -0 "$app_pid" 2> /dev/null && [ "$waited" -lt 60 ]; do
  sleep 1
  waited=$((waited + 1))
done
if kill -0 "$app_pid" 2> /dev/null; then
  echo "the app did not end"
  kill "$app_pid"
fi
wait "$app_pid"
code=$?
app_pid=""
# flutter attach ends with the app; q ends it otherwise.
kill -0 "$attach_pid" 2> /dev/null && printf 'q' >&3
results="$folder/results.txt"
[ -f "$results" ] || : > "$results"
sed 's/^/  /' "$results"
fails=$(grep -c '^FAIL ' "$results")
dones=$(grep -c '^DONE ' "$results")
passed=$(grep -c '^PASS ' "$results")
echo "--- flutter attach, last lines"
sed 's/^/  /' "$work/attach.log" | tail -8
ok=0
if [ "$fails" = 0 ] && [ "$dones" = 1 ] && [ "$code" = 0 ]; then ok=1; fi
if [ "$ok" = 0 ]; then
  echo "--- the app, last lines"
  sed 's/^/  /' "$work/app.log" | tail -30
fi
echo "DONE $passed passed, $fails failed, exit code $code"
[ "$ok" = 1 ]
