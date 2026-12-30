#!/bin/bash
# drive.sh OUT STEP...: drives the app make.sh made, over adb, and writes pictures of its screen into OUT.
# DEVICE is the adb serial to use, and is needed: a step may act on anything on it. The first adb call that fails ends the script
# with its code. A key, a press or a word goes to the app alone: with another in front the script ends with 3. A STEP is one of:
#   start            stop the app, empty the log and start it
#   cmd:NAME         ask the running app for NAME (main.dart's commands)
#   link:ADDRESS     open the app by a link (caneycheck://app/...), or hand it one as it runs
#   front            bring the app to the front again, as it was
#   sh:COMMAND       run COMMAND on the device
#   shot:NAME        OUT/NAME.png
#   tap:X,Y          a press at those pixels
#   swipe:X1,Y1,X2,Y2,MS   a drag, or a long press where both points are one
#   key:CODE         a key event (BACK, HOME, APP_SWITCH, ...)
#   hold:KEY,S       KEY (select, channelup, channeldown, escape, back) held for S seconds on a remote of its own, made with
#                    Android's `hid` and gone after: Android repeats a held key itself, which `input` does not.
#   text:WORDS       typed into the field that has the focus (%s for a space)
#   sleep:S          wait
#   log              print what the app logged since the last `log`
set -u
package=dev.boriken.caneycheck
# Of `hold`'s remote: a consumer control (report 1, one usage in 16 bits) and a keyboard (report 2, one key).
remote_descriptor=5,12,9,1,161,1,133,1,21,0,38,255,3,25,0,42,255,3,117,16,149,1,129,0,192
remote_descriptor=$remote_descriptor,5,1,9,6,161,1,133,2,5,7,25,0,41,101,21,0,37,101,117,8,149,1,129,0,192
hid() { printf '{"id":1,"command":"%s",%s}\n' "$1" "$2"; }
out=${1:?drive.sh OUT STEP...}
shift
: "${DEVICE:?set DEVICE to the adb serial of the device to drive}"
adb() { command adb -s "$DEVICE" "$@" || exit; }
mkdir -p "$out"
in_front() {
  adb shell 'dumpsys window | grep mCurrentFocus=' | grep -q " $package/" && return
  echo "$1: the app is not in front" >&2
  exit 3
}
for step in "$@"; do
  value=${step#*:}
  case $step in tap:* | swipe:* | key:* | hold:* | text:*) in_front "$step" ;; esac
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
    link:*)
      adb shell am start -W -a android.intent.action.VIEW -d "$value" $package | grep Status
      sleep 3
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
    hold:*)
      IFS=, read -r name seconds <<<"$value"
      up=1,0,0
      case $name in
        select) down=1,65,0 ;;
        channelup) down=1,156,0 ;;
        channeldown) down=1,157,0 ;;
        back) down=1,36,2 ;;
        escape) down=2,41 up=2,0 ;;
        *) echo "no key $name" >&2; exit 2 ;;
      esac
      {
        hid register '"name":"caney check remote","vid":4660,"pid":22136,"bus":"usb","descriptor":['$remote_descriptor']'
        hid delay '"duration":1500'
        hid report "\"report\":[$down]"
        hid delay "\"duration\":$((seconds * 1000))"
        hid report "\"report\":[$up]"
        hid delay '"duration":500'
      } | adb shell hid - || exit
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
