#!/bin/sh
# Checks caney's drops and pastes on macOS: first, in plain AppKit (macos_native), the drop view and pasteboard reader, the notices and the
# rare orders of the main window, the icon in the menu bar and the quick window (which puts Finder in front); then the test app's own checks
# (app/lib/check_macos.dart) in its two windows, each run a new start of the app.
#
#   (in tool/desktop_test/app, with windowing on)  FLUTTER_WINDOWING=true flutter build macos
#   sh tool/desktop_test/check_macos.sh --shown [--runs 5] [--app path/to/caney_desktop_test.app] [--no-native]
#       [--centre | --ask | --only fullscreen | --only places | --only place | --only clipboard | --only lock [--no-motion | --rehearse]]
#
# `--only fullscreen` checks full screen alone (app/lib/fullscreen_check.dart): each of the app's two windows goes in and out by the
# app's call, by the View menu's item and by the window's green button. The screen is covered while it runs: some 24
# changes, each as long as macOS animates it.
#
# `--only places` checks that windows open again in the size they were left in, and zoomed when they were, and that one left
# hanging over the bottom of the work area is brought into it (app/lib/places_check.dart): eleven starts of the app, which sizes,
# moves, zooms and closes its own windows, so nothing asks for a permission. Each start prints where its windows were before
# and after it, the store it left and its exit code.
#
# `--only place` checks windows opened where the app says and moved, then left open and opened again by the next start
# (app/lib/place_check.dart, which checks itself): seven starts of the app for each run. Each prints what it saw, the store among
# it, and its exit code.
#
# `--only clipboard` checks the clipboard of every kind (app/lib/clipboard_check.dart) between the app and macos_native/board.swift as the
# other program, on a pasteboard of this check's own name: the app does not start without one, and the plug-in takes no name for no pasteboard.
#
# `--only lock` checks what a lock of the pointer would stand on, without the app and without a permission (macos_lock/main.swift): the
# mouse parted from the pointer, what its events tell then, and what becomes of both as the program hangs, loses the front or is
# killed. It wants the mouse moved: a line beginning with WAIT says how, one with STOP that it is enough. Whose hand moves it is the
# same to it. Nine such lines, about three minutes; Ctrl+C gives the mouse back. `--no-motion` runs what needs no hand,
# `--rehearse` tries the judging with events of its own and says nothing about macOS.
#
# The notices shown by these checks go through a centre of the runner's own (macos_native/CentreStandIn.swift), which asks the person
# nothing. `--centre` runs none of them: it starts the app once with CANEY_DESKTOP_NOTIFY, and the app reads the real notification
# centre's settings (getNotificationSettings, nothing more: no question is put, no notice shown), prints them and ends.
# `--ask` wants a person at the screen: macOS asks them to allow the app's notifications, and the lines beginning with WAIT, printed
# as they come, say which notice to click. It is started with `open`, as a person starts an app. macOS does not ask for an app
# in a temporary folder: copy it to the person's Applications folder and name it with --app. The answer stays in System Settings.
#
# It opens windows on the screen, and starts only with --shown. Run it in a logged-in session of a Mac, from the repository root. Where the Mac has no Metal device (a virtual machine's display
# adapter) the engine cannot start, so the app runs over a Metal device that draws nothing (macos_no_metal/NoMetal.m, built here
# and loaded into the app alone): all is real but the pixels. Over ssh, start it in the session of the person at the screen (`sudo launchctl asuser <uid> sudo -u <user> sh ...`). Each app run
# starts the app with CANEY_DESKTOP_CHECK naming a new folder, waits for it to end (it closes its main window when done), and reads
# its results.txt. A run passes when no line is FAIL, one is DONE and the app ends with exit code 0. The app pastes from a
# pasteboard of its own and drags with one of its own: the general pasteboard is left alone. The app comes to the front to take
# the keys it posts.
#
# The last line is `DONE <runs> run(s), <failed> failed, native <passed> passed <failed> failed`; the exit code is 1 when anything
# failed, 2 when something could not start.
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
runs=1
app="$here/app/build/macos/Build/Products/Release/caney_desktop_test.app"
native=1
centre=0
ask=0
only=
lock=
shown=0
while [ $# -gt 0 ]; do
  case "$1" in
    --shown) shown=1; shift ;;
    --runs) runs=$2; shift 2 ;;
    --app) app=$2; shift 2 ;;
    --no-native) native=0; shift ;;
    --centre) centre=1; native=0; shift ;;
    --ask) ask=1; native=0; shift ;;
    --only)
      only=$2
      case "$only" in
        fullscreen | places | place | clipboard | lock) ;;
        *) echo "--only takes fullscreen, places, place, clipboard or lock, not $only"; exit 2 ;;
      esac
      native=0
      shift 2
      ;;
    --no-motion | --rehearse) lock=$1; shift ;;
    *) echo "unknown argument: $1"; exit 2 ;;
  esac
done
[ $shown = 1 ] || { echo "could not run: it opens windows on this screen. Start it with --shown where that is wanted."; exit 2; }

work=$(mktemp -d "${TMPDIR:-/tmp}/caney-check.XXXXXX") || exit 2
trap 'rm -rf "$work"' EXIT

if [ "$only" = lock ]; then
  xcrun swiftc -O -o "$work/lock" "$here/macos_lock/main.swift" || { echo "the lock check did not compile"; exit 2; }
  "$work/lock" $lock
  exit $?
fi

native_passed=0
native_failed=0
if [ "$native" = 1 ]; then
  sources="$root/macos/caney/Sources/caney"
  if ! xcrun swiftc -O -o "$work/native" "$sources/CaneyFiles.swift" "$sources/CaneyClipboard.swift" "$sources/CaneyNotices.swift" \
    "$sources/CaneyMainWindow.swift" "$sources/CaneyTray.swift" "$sources/CaneyQuickWindow.swift" \
    "$here/macos_native/DraggingStandIn.swift" "$here/macos_native/Clipboard.swift" "$here/macos_native/CentreStandIn.swift" \
    "$here/macos_native/Notices.swift" "$here/macos_native/Orders.swift" "$here/macos_native/main.swift"; then
    echo "the native check did not compile"
    exit 2
  fi
  "$work/native" > "$work/native.txt" 2>&1
  native_code=$?
  grep -v '^PASS ' "$work/native.txt" | sed 's/^/  native: /'
  native_passed=$(grep -c '^PASS ' "$work/native.txt")
  native_failed=$(grep -c '^FAIL ' "$work/native.txt")
  if [ "$native_code" != 0 ] && [ "$native_failed" = 0 ]; then native_failed=1; fi
fi

binary="$app/Contents/MacOS/caney_desktop_test"
if [ ! -x "$binary" ]; then
  echo "no app at $app: build it first (see the top of this script)"
  exit 2
fi

# Without a Metal device the app is started over the stand-in.
insert=$(sh "$here/macos_no_metal/standin.sh" "$work") || exit 2
[ -n "$insert" ] && echo "NOTE no Metal device: the app runs over a stand-in that draws nothing"

if [ "$ask" = 1 ]; then
  folder="$work/ask"
  mkdir -p "$folder"
  : > "$folder/results.txt"
  tail -f "$folder/results.txt" &
  tailing=$!
  open -n -W --stdout "$folder/app.log" --stderr "$folder/app.log" --env CANEY_DESKTOP_NOTIFY="$folder" \
    --env CANEY_DESKTOP_NOTIFY_ASK=1 ${insert:+--env DYLD_INSERT_LIBRARIES="$insert"} "$app"
  sleep 1
  kill "$tailing"
  wait "$tailing" 2> /dev/null
  if grep -q '^FAIL ' "$folder/results.txt" || ! grep -q '^DONE ' "$folder/results.txt"; then
    tail -20 "$folder/app.log" | sed 's/^/  log: /'
    exit 1
  fi
  exit 0
fi

if [ "$centre" = 1 ]; then
  folder="$work/centre"
  mkdir -p "$folder"
  /usr/bin/env CANEY_DESKTOP_NOTIFY="$folder" ${insert:+DYLD_INSERT_LIBRARIES="$insert"} "$binary" > "$folder/app.log" 2>&1 &
  pid=$!
  waited=0
  while kill -0 "$pid" 2> /dev/null && [ "$waited" -lt 60 ]; do
    sleep 1
    waited=$((waited + 1))
  done
  if kill -0 "$pid" 2> /dev/null; then kill "$pid"; echo "the app did not end in 60 s; stopped"; fi
  wait "$pid"
  code=$?
  sed 's/^/  /' "$folder/results.txt" 2> /dev/null
  echo "the centre's settings read, exit code $code"
  if grep -q '^FAIL ' "$folder/results.txt" 2> /dev/null || ! grep -q '^DONE ' "$folder/results.txt" 2> /dev/null || [ "$code" != 0 ]; then
    tail -20 "$folder/app.log" | sed 's/^/  log: /'
    exit 1
  fi
  exit 0
fi

# places_start STEP: one start of the app, over the same store; sets `before` and `after`, how its windows were around the step,
# and `began` and `ended`, where they were.
places_start() {
  rm -f "$folder/told.txt"
  : > "$folder/start.log"
  if [ -n "$insert" ]; then
    CANEY_DESKTOP_PLACES="$folder" CANEY_DESKTOP_PLACES_STEP="$1" DYLD_INSERT_LIBRARIES="$insert" "$binary" > "$folder/start.log" 2>&1 &
  else
    CANEY_DESKTOP_PLACES="$folder" CANEY_DESKTOP_PLACES_STEP="$1" "$binary" > "$folder/start.log" 2>&1 &
  fi
  pid=$!
  waited=0
  while kill -0 "$pid" 2> /dev/null && [ "$waited" -lt 90 ]; do
    sleep 1
    waited=$((waited + 1))
  done
  if kill -0 "$pid" 2> /dev/null; then kill "$pid"; echo "  the app did not end in 90 s; stopped"; fi
  wait "$pid"
  code=$?
  before=$(sed -n 1p "$folder/told.txt" 2> /dev/null)
  after=$(sed -n 2p "$folder/told.txt" 2> /dev/null)
  began=$(sed -n 3p "$folder/told.txt" 2> /dev/null)
  ended=$(sed -n 4p "$folder/told.txt" 2> /dev/null)
  echo "--- run $run, $1"
  echo "  before: $before; at $began"
  echo "  after:  $after; at $ended"
  echo "  store:  $([ -e "$folder/places.json" ] && cat "$folder/places.json" || echo none)"
  echo "  exit code $code"
  [ -e "$folder/told.txt" ] && [ "$code" = 0 ] || tail -20 "$folder/start.log" | sed 's/^/  log: /'
  cat "$folder/start.log" >> "$folder/app.log"
}

places_is() { # places_is WHAT FOUND WANTED
  if [ "$2" = "$3" ]; then
    places_passed=$((places_passed + 1))
    echo "  PASS $1"
  else
    places_failed=$((places_failed + 1))
    echo "  FAIL $1: $2, not $3"
  fi
}

# Where the main window's top is kept, and where it would be with its bottom at the work area's.
kept_top() { sed -nE 's/.*"main":\{[^}]*"at":\[[^,]*,([0-9]+)[.0-9]*\].*/\1/p' "$folder/places.json" 2> /dev/null; }
inside_top() { # inside_top FRAMES: of `began` or `ended`
  echo "$1" | awk -F' / ' '{ split($1, window, /[ ,x]/); split($3, area, /[ ,x]/); print area[4] + area[6] - window[4] }'
}

# The store without the places in it: where a window is put is the system's choice.
placeless() { sed -E 's/,"at":\[[^]]*\]//g' "$1" 2> /dev/null; }

if [ "$only" = place ]; then
  failed=0
  run=1
  while [ "$run" -le "$runs" ]; do
    folder="$work/place-$run"
    mkdir -p "$folder"
    for step in places quit again window again kill again; do
      case $step in
        places) asked= ;;
        *) asked=$step ;;
      esac
      case $step in quit | window | kill) rm -f "$folder/last.json" ;; esac
      echo "--- run $run, $step"
      rm -f "$folder/place.txt"
      : > "$folder/start.log"
      /usr/bin/env CANEY_DESKTOP_PLACE="$folder" CANEY_DESKTOP_PLACE_STEP="$asked" \
        ${insert:+DYLD_INSERT_LIBRARIES="$insert"} "$binary" > "$folder/start.log" 2>&1 &
      pid=$!
      waited=0
      while kill -0 "$pid" 2> /dev/null && [ "$waited" -lt 300 ]; do
        sleep 1
        waited=$((waited + 1))
      done
      if kill -0 "$pid" 2> /dev/null; then kill "$pid"; echo "FAIL: the app did not end in 300 s"; failed=1; fi
      wait "$pid"
      code=$?
      sed 's/^/  /' "$folder/place.txt" 2> /dev/null
      echo "  exit code $code"
      # The start that kills itself ends by signal 9.
      wanted=0
      [ "$step" = kill ] && wanted=137
      if grep -q '^FAIL' "$folder/place.txt" 2> /dev/null || ! grep -qx done "$folder/place.txt" 2> /dev/null || [ "$code" != "$wanted" ]; then
        failed=1
        tail -20 "$folder/start.log" | sed 's/^/  log: /'
      fi
      cat "$folder/start.log" >> "$folder/app.log"
    done
    run=$((run + 1))
  done
  [ "$failed" = 0 ] && echo "DONE $runs run(s), place PASSED" || echo "DONE $runs run(s), place FAILED"
  [ "$failed" = 0 ]
  exit
fi

if [ "$only" = places ]; then
  places_passed=0
  places_failed=0
  run=1
  while [ "$run" -le "$runs" ]; do
    folder="$work/places-$run"
    mkdir -p "$folder"
    asked="700.0 500.0 false / 420.0 320.0 false"
    sized="900.0 640.0 false / 510.0 390.0 false"
    places_start leave
    places_is "the first start opens in the sizes asked for" "$before" "$asked"
    places_is "the app ends with exit code 0" "$code" 0
    places_is "windows nobody touched keep nothing" "$([ -e "$folder/places.json" ] && cat "$folder/places.json")" ""
    places_start size
    places_is "a start after that still opens in the sizes asked for" "$before" "$asked"
    places_is "both windows are sized" "$after" "$sized"
    places_is "the sizes are in the store" "$(placeless "$folder/places.json")" \
      '{"main":{"size":[900.0,640.0]},"windows":{"side":{"size":[510.0,390.0]}}}'
    places_is "a place is kept for each" "$(grep -o '"at":' "$folder/places.json" 2> /dev/null | grep -c .)" 2
    cp "$folder/places.json" "$folder/places.kept" 2> /dev/null
    for start in 1 2 3; do
      places_start leave
      places_is "start $start after that opens in the same sizes" "$before" "$sized"
      places_is "... and the store says the same" "$(cat "$folder/places.json" 2> /dev/null)" "$(cat "$folder/places.kept" 2> /dev/null)"
    done
    places_start zoom
    zoomed=$after
    echo "  NOTE zoomed, the windows are $zoomed"
    places_is "the main window is zoomed" "$(echo "$zoomed" | cut -d' ' -f3)" true
    places_is "that it is zoomed is kept, with the size it goes back to" "$(placeless "$folder/places.json")" \
      '{"main":{"size":[900.0,640.0],"maximized":true},"windows":{"side":{"size":[510.0,390.0]}}}'
    places_start leave
    places_is "it opens zoomed" "$before" "$zoomed"
    places_start zoom
    places_is "... and once more" "$before" "$zoomed"
    places_is "zoomed back, it has the size from before" "$after" "$sized"
    places_start leave
    places_is "... and opens in it" "$before" "$sized"
    places_is "the store says that too" "$(cat "$folder/places.json" 2> /dev/null)" "$(cat "$folder/places.kept" 2> /dev/null)"
    places_start hang
    if [ "$(kept_top)" -gt "$(inside_top "$ended")" ] 2> /dev/null; then
      cp "$folder/places.json" "$folder/places.hung" 2> /dev/null
      places_start leave
      brought=$(inside_top "$began")
      places_is "one left hanging over the bottom is brought into the work area" \
        "$(echo "$began" | sed -E 's/^[0-9-]+,([0-9-]+) .*/\1/')" "$brought"
      places_is "... and the store keeps where it was left" "$(cat "$folder/places.json" 2> /dev/null)" \
        "$(cat "$folder/places.hung" 2> /dev/null)"
    else
      echo "  NOTE the system held the window to the work area ($ended): nothing hangs over to bring in"
    fi
    run=$((run + 1))
  done
  echo "DONE $runs run(s), places $places_passed passed $places_failed failed"
  [ "$places_failed" = 0 ]
  exit
fi

if [ "$only" = clipboard ]; then
  xcrun swiftc -O -o "$work/board" "$here/macos_native/board.swift" || { echo "the other program did not compile"; exit 2; }
  board="caney.check.$$"
  other() { "$work/board" "$board" "$@"; }
  clip_passed=0
  clip_failed=0
  is() { # is WHAT FOUND WANTED
    if [ "$2" = "$3" ]; then
      clip_passed=$((clip_passed + 1))
      echo "  PASS $1"
    else
      clip_failed=$((clip_failed + 1))
      echo "  FAIL $1: $2, not $3"
    fi
  }
  heard() { # heard BEGINNING [TENTHS]: sets `said` to the last line since `before` that begins so, waiting for it 6 seconds at most
    waited=0
    while [ "$waited" -lt "${2:-60}" ]; do
      said=$(tail -n +"$((before + 1))" "$folder/heard.txt" | grep "^$1" | tail -1)
      [ -n "$said" ] && return
      sleep 0.1
      waited=$((waited + 1))
    done
  }
  # clip COMMAND ANSWER: gives the app a command; sets `said` to the line of its answer.
  clip() {
    before=$(wc -l < "$folder/heard.txt")
    echo "$1" >> "$folder/commands.txt"
    heard "$2"
  }
  copied() { # copied ARGUMENTS OF THE OTHER PROGRAM: sets `said` to the news of it
    before=$(wc -l < "$folder/heard.txt")
    other copy "$@"
    heard news
  }
  clip_start() { # clip_start PASTEBOARD: the app; sets `pid`
    folder="$work/clip-$run-$1"
    mkdir -p "$folder"
    : > "$folder/commands.txt"
    : > "$folder/heard.txt"
    if [ -n "$insert" ]; then
      CANEY_DESKTOP_CLIPBOARD="$folder" CANEY_DESKTOP_PASTEBOARD="$1" DYLD_INSERT_LIBRARIES="$insert" "$binary" > "$folder/app.log" 2>&1 &
    else
      CANEY_DESKTOP_CLIPBOARD="$folder" CANEY_DESKTOP_PASTEBOARD="$1" "$binary" > "$folder/app.log" 2>&1 &
    fi
    pid=$!
    before=0
  }
  printf 'one' > "$work/one.txt"
  # As a file address reads back: no /private, no doubled slash.
  one=$(echo "$work/one.txt" | sed 's|^/private||; s|//|/|g')
  run=1
  while [ "$run" -le "$runs" ]; do
    for name in "" general; do
      clip_start "$name"
      wait "$pid"
      is "the app does not start with the pasteboard '$name'" "$? $(cat "$folder/heard.txt")" "3 no pasteboard of its own"
    done
    clip_start "$board"
    heard ready 300
    is "the app starts" "$said" ready
    clip watch watching
    is "the pasteboard is watched" "$said" "watching true"
    sleep 1
    copied text=hello 'html=<b>x</b>'
    is "another program copies: told, with its kinds" "$said" "news html,text"
    clip read read
    is "... and read" "$said" "read text=hello html=%3Cb%3Ex%3C%2Fb%3E"
    clip "read most=6" read
    is "... what is too large is left out and said" "$said" "read text=hello large=html"
    copied "file=$work/one.txt" tiff
    is "a file and a TIFF: told" "$said" "news files,picture"
    clip read read
    is "... and read, the TIFF as a PNG" "$(echo "$said" | sed 's/picture=[1-9][0-9]*/picture=some/; s|files=/private|files=|; s|//|/|g')" \
      "read picture=some files=$one"
    for mark in ConcealedType TransientType; do
      copied text=secret "mark=org.nspasteboard.$mark"
      is "$mark is told as private" "$said" "news text private"
      clip read read
      is "... and not read" "$said" "read private"
    done
    copied text=secret "ask=$folder/commands.txt" late=org.nspasteboard.ConcealedType
    is "a mark that comes a moment after the text: told as private" "$said" "news text private"
    heard read
    is "... and a read in between gives nothing of it" "$said" "read private"
    clip "read private" read
    is "... unless asked for" "$said" "read text=secret private"
    clip "write text=caf%C3%A9 html=%3Ci%3Ey%3C%2Fi%3E picture=3000 files=$work/one.txt" wrote
    is "the app copies" "$said" "wrote -"
    heard news
    is "... which is told as its own" "$said" "news own"
    is "... another program pastes it" "$(other paste | sed 's|file=/private|file=|; s|//|/|g')" \
      "text=café html=<i>y</i> png=3000 file=$one"
    clip "write text=later:0:x" wrote
    is "contents for later are said to be unavailable" "$said" "wrote unavailable never=- later=text"
    is "... and what was there is there" "$(other paste | cut -d' ' -f1)" "text=café"
    clip "write text=later:300:fetched private now" wrote
    is "... unless they are to be fetched at once" "$said" "wrote text"
    is "... with the mark" "$(other paste)" "text=fetched private"
    echo quit >> "$folder/commands.txt"
    wait "$pid"
    is "the app ends with exit code 0" "$?" 0
    is "... and what it copied stays" "$(other paste)" "text=fetched private"
    run=$((run + 1))
  done
  other release
  echo "DONE $runs run(s), clipboard $clip_passed passed $clip_failed failed"
  [ "$clip_failed" = 0 ]
  exit
fi

limit=240
[ "$only" = fullscreen ] && limit=600
failed_runs=0
run=1
while [ "$run" -le "$runs" ]; do
  folder="$work/run-$run"
  mkdir -p "$folder"
  if [ "$only" = fullscreen ]; then
    export CANEY_DESKTOP_FULLSCREEN="$folder" CANEY_DESKTOP_FULLSCREEN_SYSTEM=1
  else
    export CANEY_DESKTOP_CHECK="$folder"
  fi
  if [ -n "$insert" ]; then
    DYLD_INSERT_LIBRARIES="$insert" "$binary" > "$folder/app.log" 2>&1 &
  else
    "$binary" > "$folder/app.log" 2>&1 &
  fi
  pid=$!
  waited=0
  while kill -0 "$pid" 2> /dev/null && [ "$waited" -lt "$limit" ]; do
    sleep 1
    waited=$((waited + 1))
  done
  if kill -0 "$pid" 2> /dev/null; then
    kill "$pid"
    echo "run $run: the app did not end in $limit s; stopped"
  fi
  wait "$pid"
  code=$?
  results="$folder/results.txt"
  # The full screen check writes its file once, at its end.
  if [ -f "$folder/fullscreen.txt" ]; then
    sed 's/^pass /PASS /' "$folder/fullscreen.txt" > "$results"
    echo "DONE $(grep -c '^PASS ' "$results") passed, $(grep -c '^FAIL ' "$results") failed" >> "$results"
  fi
  [ -f "$results" ] || : > "$results"
  done_line=$(grep '^DONE ' "$results" | head -1)
  fails=$(grep -c '^FAIL ' "$results")
  dones=$(grep -c '^DONE ' "$results")
  if [ "$fails" = 0 ] && [ "$dones" = 1 ] && [ "$code" = 0 ]; then
    verdict=ok
  else
    verdict=FAILED
    failed_runs=$((failed_runs + 1))
  fi
  echo "run $run: ${done_line:-no DONE}, exit code $code, $verdict"
  if [ "$run" = 1 ] || [ "$verdict" = FAILED ]; then
    grep -v '^DONE ' "$results" | sed 's/^/  /'
    [ -s "$results" ] || sed 's/^/  log: /' "$folder/app.log" | tail -20
  fi
  run=$((run + 1))
done

echo "DONE $runs run(s), $failed_runs failed, native $native_passed passed $native_failed failed"
if [ "$failed_runs" -gt 0 ] || [ "$native_failed" -gt 0 ]; then exit 1; fi
exit 0
