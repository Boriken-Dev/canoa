#!/bin/bash
# drive.sh OUT STEP...: drives the app make.sh made, over adb, and writes pictures of its screen into OUT.
# DEVICE is the adb serial to use, and is needed: a step may act on anything on it. The first adb call that fails ends the script
# with its code. A STEP is one of:
#   start            stop the app, empty the log and start it
#   cmd:NAME         ask the running app for NAME (main.dart's commands)
#   front            bring the app to the front again, as it was
#   sh:COMMAND       run COMMAND on the device
#   shot:NAME        OUT/NAME.png
#   tap:X,Y          a press at those pixels
#   swipe:X1,Y1,X2,Y2,MS   a drag, or a long press where both points are one
#   key:CODE         a key event (BACK, HOME, APP_SWITCH, ...)
#   text:WORDS       typed into the field that has the focus (%s for a space)
#   sleep:S          wait
#   log              print what the app logged since the last `log`
set -u
package=dev.boriken.caneycheck
out=${1:?drive.sh OUT STEP...}
shift
: "${DEVICE:?set DEVICE to the adb serial of the device to drive}"
adb() { command adb -s "$DEVICE" "$@" || exit; }
mkdir -p "$out"
for step in "$@"; do
  value=${step#*:}
  case $step in
    start)
      adb shell am force-stop $package
      adb logcat -c
      started=$(adb shell am start -W -n $package/.MainActivity) || exit
      grep -E 'Status|TotalTime' <<<"$started"
      sleep 3
      ;;
    cmd:*)
      adb shell am broadcast -a $package.CMD -p $package --es cmd "$value" >/dev/null
      sleep 1.5
      ;;
    front)
      adb shell am start -n $package/.MainActivity >/dev/null
      sleep 2
      ;;
    sh:*)
      adb shell "$value"
      sleep 1.5
      ;;
    shot:*) adb exec-out screencap -p >"$out/$value.png" ;;
    tap:*)
      adb shell input tap ${value//,/ }
      sleep 1.5
      ;;
    swipe:*)
      adb shell input swipe ${value//,/ }
      sleep 1.5
      ;;
    key:*)
      adb shell input keyevent "$value"
      sleep 1.5
      ;;
    text:*)
      adb shell input text "$value"
      sleep 1.5
      ;;
    sleep:*) sleep "$value" ;;
    log)
      logged=$(adb logcat -d -v time -s flutter:V caneycheck:V AndroidRuntime:E DEBUG:F PlatformViewsController:V) || exit
      grep -v '^---------' <<<"$logged"
      adb logcat -c
      ;;
    *) echo "no step $step" >&2 ;;
  esac
done
