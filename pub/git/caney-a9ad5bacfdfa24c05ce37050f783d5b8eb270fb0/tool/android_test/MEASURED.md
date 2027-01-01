# Measured on Android

Waydroid (Android 13, API 33, arm64, a screen of 3270x2084 at 360 dpi) in WSL on an arm64 Windows laptop: no real device and no video decoder.
Flutter's upstream commit c0205700e0 (3.51.0-1.0.pre-291), Impeller over Vulkan, a release build for `android-arm64`.

## Again

`make.sh FOLDER` makes the app: `caney create`, then the files of `app/` over it. Its picture is a platform view over a `SurfaceView` on which a
thread draws a counter and a moving bar, and which logs when it is made and disposed and when its surface is made and destroyed.

```sh
flutter pub get                                    # in this package
DART=FLUTTER/bin/dart sh tool/android_test/make.sh FOLDER
# in FOLDER: flutter build apk --release --target-platform android-arm64, then adb install -r the apk
DEVICE=SERIAL bash tool/android_test/drive.sh OUT start cmd:second:on sleep:2 shot:second log
```

`drive.sh` names its steps at its head; the app's commands are in `app/lib/main.dart`. What only a remote does is in `app/lib/remote.dart`:
`cmd:remote`, `cmd:escape`, `cmd:notice:first`, `cmd:short`, `cmd:rows` and `cmd:reach:television` (or `desk`, `arrows`, `automatic`).
`hold:KEY,S` holds a key on a remote made with Android's `hid`: `sendevent` is refused on both televisions below.

## A widget as a player's picture

The widget in a `WidgetPicture`, with each way Flutter has of making an Android platform view. "Kept": the same native view, never detached, its
surface never destroyed, so its thread drew on throughout.

| | `initAndroidView` | `initSurfaceAndroidView` | `initExpensiveAndroidView` |
| --- | --- | --- | --- |
| How it is composed (`dumpsys display`) | a virtual display, as a `SurfaceView` cannot be a texture layer | hybrid composition | hybrid composition |
| A newer surface takes it | kept | kept | kept |
| The newer surface leaves the tree, nothing in its place | made anew; no picture for 0.55 s | made anew; 0.38 s | made anew; 0.71 s |
| A surface replaced by another in the same build | kept | kept | kept |
| The screen turned and back, the surface in a `Row` that becomes a `Column` | kept, resized | kept, resized | kept, resized |
| A surface moved with a `GlobalKey` | kept | kept | kept |
| A shell panel with a surface opens, then closes | kept, resized | kept, resized | kept, resized |
| Every surface hidden (its section not shown, `KeptAlive`) | kept | kept | kept |
| A dialog; a `ToolMenu` | drawn above it | drawn above it | drawn above it |
| `ClipOval`; `BoxFit.cover` | cut to the shape and the box | cut | cut |
| Partly scrolled out of a `ListView` | kept, cut at the list | kept, cut | kept, cut |
| Scrolled far out of the `ListView` | the surface is unmounted: disposed, made anew on the way back | the same | the same |
| A tap on it, `takesPointer` false; true | the detector around gets it; does not | the same | the same |
| Home, and back to the app | kept; surface destroyed and made again on return | kept; surface destroyed about 1.7 s after the pause, made again on return | as `initSurfaceAndroidView` |
| The screen turned (`user_rotation`) and back | kept, resized | kept, resized | kept, resized |

So `move` answers `continuous`: the view is kept while both places are in the tree and when one surface is built in place of another, and the
widget stays in the tree while no surface shows it. The times are from the log, in one run each.

Not counted: the screen's frames during a move (Waydroid has no screen recording).

## caney's parts

The same app. Phone: `wm size 1080x2400`, density 420 (411 dp wide). Tablet: 1600x2560 at 320 (800 dp). Wide: the screen's own (1453 dp). No
exception from Dart or Java reached the log.

| | What happened |
| --- | --- |
| Frame, phone | the sections in a bottom bar; a panel takes the page, with a close button |
| Frame, tablet | the sections in a drawer behind a menu button; a panel takes the page |
| Frame, wide | the labelled rail; the right panel beside the page |
| Sign-in screen, dialog, menu, command palette | all fit at phone and tablet width; on the phone the dialog is a bottom sheet |
| A field low on a page, with the on-screen keyboard | not covered (phone, tablet); the phone's bottom bar stays above the keyboard |
| The sign-in password; a field in a dialog | not covered |
| Cut, copy, paste in a field | work from the toolbar over the selection |
| `copyText`, `clipboardText` | `true`; `PastedText` with the text |
| Text at 200 % (`font_scale 2.0`, phone) | frame, bar, panel, sign-in, settings, dialog, palette, menu and field fit; the palette's hint ends in an ellipsis, `SegmentedChoice` becomes a button with a list |

Back, with the manifest as `caney create` leaves it (no `enableOnBackInvokedCallback`, target API 36; Android 13 uses the old Back):

| Open | Back |
| --- | --- |
| a dialog | closes it |
| the command palette | closes the keyboard, then the palette |
| a panel over the page (phone) | closes it |
| the sections' drawer | closes it |
| a pushed page | returns from it |
| `ListDetail`'s detail (phone) | returns to the list |
| the sign-in screen's list of methods | closes it |
| a `ToolMenu` | closes it; the next leaves the app |
| a `MenuArea`'s menu, opened by a held finger | closes it; the next leaves the app |
| `SegmentedChoice`'s list (text at 200 %) | closes it; the next leaves the app |
| one of those three menus, on a page whose `PopScope(canPop: false)` asks (wide) | closes it and the page is not asked; the next one asks |
| a panel beside the page (wide); a section other than the first; the first page | leaves the app |

| Called | Answered |
| --- | --- |
| `AppNotifier` | `leave` and `ask` `unavailable`, `show` false, `lastProblem` "Notices are not available on android yet.", `withdraw` and `dispose` end |
| `personHere` | `reach()`: no time without a touch, no lock, no sleep; `untouchedFor()` null |
| `pickFiles` | Android's document picker (blank on Waydroid, which has no shared storage); Back: `PickCancelled` |
| `saveFile` | without `folder`: `SaveRefused`; with one: `Saved`, at that path |
| `openLink` | `true`, and the browser came to the front |
| `AppWindows`, `WindowFullscreen.of` | `available` false, `open` null with `lastRefusal` `unavailable`, `attended` true; null |
| `SystemKeysArea` | `systemKeys.value` is `unavailable` |
| `PointerLock` | `available` false, `request` and `release` end, `value` false, no motion |

None threw, and none was left waiting but the picker, for the person.

## Not measured

Real hardware; a video decoder (`MediaCodec` hangs on Waydroid) and so no player package; the green edge some televisions draw over a
decoder's buffer in a texture; 32-bit ARM; a television or a real remote; `initHybridAndroidView` and predictive Back (Android 14 and later);
a file picked in the picker; passkeys; what the native view does with a tap it is given; a physical keyboard. A `WidgetPicture` in no web or
desktop app, and a platform view moved between two windows on no system.

## A television

Google TV Streamer, Android 14, 32-bit ARM only (`armeabi-v7a`), 1920x1080 (960x540 logical), Flutter c0205700e0, Impeller over OpenGL ES, 2026-12-27. The same app, built for a remote:

```sh
flutter build apk --release --target-platform android-arm --dart-define=TELEVISION=true
```

Steered by `adb shell input keyevent` (`DPAD_*`, `BACK`): not by its own remote, whose keys come from a device and not from none.

| | What happened |
| --- | --- |
| Start | 0.5 to 0.8 s to the first frame, 192 MB (PSS) with the picture on |
| A platform view in a `WidgetPicture`; menus, a dialog and the rail opening over it | drawn, and drawn above it |
| What has the focus: rail, rows, menu entries, tool buttons, Flutter's buttons and switch, a segmented choice | seen on every page |
| Up and down through the settings | each row, whatever the place of its control |
| OK on a field, typing with the on-screen keyboard, Back | the keyboard opens at OK alone, and Back closes it first |
| Back in a menu, a dialog, a detail, at the first page | closes one thing at a time, then leaves the app |

NVIDIA Shield Android TV, Android 11, arm64, 1920x1080, Impeller over Vulkan, the same day and Flutter, the app built for a pointer (`android-arm64`): frame, settings and a dialog drawn; 283 MB (PSS). The
platform view over a `SurfaceView`:

| `initAndroidView` | `initSurfaceAndroidView` | `initExpensiveAndroidView` |
| --- | --- | --- |
| **nothing drawn**, at the start and again after the others; its thread drew on, on a virtual display | drawn | drawn |

On the Google TV Streamer (OpenGL ES) and in Waydroid (Vulkan) the first drew too. It is Vulkan on this device: below.

Not tried: a video decoder, the remote's play and channel keys, a second display.

## The screen kept on

`KeepAwake` on the Shield (Android 11), its screen timeout at 5 minutes and its screen saver on, nothing pressed meanwhile, 2026-12-27; `cmd:awake:on` and `cmd:awake:off` of the
same app. Whether the window holds the screen is what `dumpsys power` says (`SCREEN_BRIGHT_WAKE_LOCK 'WindowManager'`).

| | What happened |
| --- | --- |
| `hold`, `release` | held and `active` true at once; not held at once |
| 7 minutes after a `hold` | awake, the app in front |
| 7 minutes after the `release` | the screen saver |
| Home, and the app brought back | not held, `active` false; held again, `active` true |
| Back, which ends the app | not held |

The two rows of 7 minutes were seen with the window's own flag, which Android makes of the view's wish too.

Not tried: a window made anew under a running app; a telephone.

## What plays, and its keys

`NowPlaying` on the Shield (Android 11), 2026-12-27; `cmd:playing:live`, `cmd:playing:film`, `cmd:playing:off`, and `cmd:silence:on`, a track of silence, which Android counts as a sound.
What the system has is read with `dumpsys media_session`.

| | What happened |
| --- | --- |
| a live channel with a picture of bytes | title, artist and picture there, no position; play, pause, next, previous, stop |
| a film at 10 minutes | position 600000 and the keys to skip |
| `cmd media_session dispatch` of each key, the app in front | each came to its callback once |
| a remote's keys (`input keyevent`: pause, play, next, play/pause), the app in front | each came once. Without the session given to the window (`Activity.setMediaController`) **none** did: Flutter passes a key it did not use back to the window alone |
| the same with the app behind (pause, play, next) | each came once |
| any of them in an app that had played no sound | none from outside: Android gives them to the app that played last |
| `clear` | no session |

Not tried: a key that the app takes itself; the keys of a real remote, a headset, an assistant; a telephone; Android before 11.

## The newer Flutter, on both televisions

Flutter 3.52.0-1.0.pre-438, 2026-12-29: the Google TV Streamer and the Shield above, one release build for `android-arm,android-arm64`. What
differed between the two, or from the sections above, was tried with 3.51.0-1.0.pre-291 (c0205700e0) too.

| | Streamer (Android 14, OpenGL ES) | Shield (Android 11, Vulkan) |
| --- | --- | --- |
| Start (`am start -W`); memory (PSS) with the picture on | 0.5 to 0.8 s; 178 MB | 0.4 to 1.7 s; 176 MB |
| A widget as a player's picture, each row of the table above | as there | `initSurfaceAndroidView` and `initExpensiveAndroidView` as there |
| `initAndroidView` | as there | draws nothing; its surface is destroyed and made again at every resize and return. The same with the older Flutter |
| Dart or Java errors in the log | none | none |

- **The Shield's blank picture is Impeller over Vulkan.** A profile build with the manifest's `ImpellerBackend` at `opengles` draws; the same build at
  `vulkan` does not. A release build ignores that flag.
- **While the app is away, `initAndroidView` logs `BufferQueue has been abandoned`** tens of times a second until the return, on both televisions
  (and with the older Flutter on the Shield): its thread draws on into a buffer nobody takes. On the Shield the two other ways logged none.

### A remote

Keys by `input keyevent`, held ones by `hold`. The same on both televisions.

| | What happened |
| --- | --- |
| OK on a home that hears its keys itself, `Steering.automatic` | the dialog opens with its first button marked, and arrows steer from then |
| OK held (`hold`, `--longpress`) as the dialog opens | nothing in it is pressed |
| Channel Up held (`repeats: false`); Channel Down held (repeating) | one channel; one after another until let go |
| Back and Escape, short and held, on a page in `EscapeLeaves` | one page left, once |
| a notice replaced by another, a `NoticeView.plain` over a picture | the new one in the old one's place, over the picture |
| a settings row of one line: pointer; arrows, `automatic` | 48; 56 logical pixels |
| what has the focus: rail, segmented choice, switch row, tool button, menu entry, field | marked |
| OK on a field, typing, Back | the keyboard comes at OK, not before; Back closes it and the app stays |
| the sign-in screen at the Shield's own size (`reach:television`, `signin`): Down, then Right from the password, then OK | the method's tab, the account, the password, the eye button, each marked; OK shows the password |

Twice on the Shield, in long runs, the first injected OK after a start never reached the app, not even `HardwareKeyboard`; it did in eleven tries after.

### caney's parts, and sizes

Phone and tablet as above by `wm size` and `wm density`; wide at 240 dpi (1280 dp: the labelled rail, the right panel beside the page). At the
screen's own 320 dpi (960 dp) the rail is narrow and the panel a sheet.

| | What happened |
| --- | --- |
| Frame, sign-in, dialog, menu, command palette; text at 200 % | as above, on both |
| A field low on a page, or in a phone's bottom sheet, with the on-screen keyboard | **under it** on the Streamer, whose keyboard reports an inset of no height, so no app is told to make room; the sign-in password is not covered. The Shield's keyboard reports the same |
| Cut, copy, paste from a field's toolbar | work on the Streamer. Not seen on the Shield, where no injected hold on a field opened a toolbar |
| `copyText`, `clipboardText`, `AppNotifier`, `personHere`, `saveFile`, `AppWindows`, `WindowFullscreen`, `SystemKeysArea`, `PointerLock` | answered as above, on both |
| `AppTray`, `LoginStart` | `notHere` |
| `pickFiles`, left with Back | `PickCancelled`: the Streamer asks first which app takes documents, the Shield shows the system's picker |
| Back, each row of the table above | as there on the Streamer. On the Shield too, for what opened there: at the phone's size no injected tap opened the sign-in screen's list of methods (cause not found), and no injected hold a held-finger menu, alone or on the page that asks (alone, with the older Flutter neither) |

### The screen kept on, and what plays

Both televisions, the screen timeout at 5 minutes for the run. `KeepAwake` did each row of the Shield table above (awake 7 minutes after a `hold`,
the screen saver 7 minutes after the `release`, Home, back and Back). `NowPlaying` with a track of silence: the live channel and the film there as
above; each key of `cmd media_session dispatch` with the app in front, and each of a remote's (`input keyevent`: in front pause, play, next and
play/pause; behind pause, play and next), came once; `clear` left no session.

Not tried: the keys of a real remote, `openLink` (it would open a browser of the television's owner), a file picked, a video decoder, a second display.

## A picture with controls that go by themselves

`cmd:frame` (`app/lib/frame.dart`) on the Shield (Android 11, the old Back), Flutter 3.52.0-1.0.pre-447, 2026-12-30, after `cmd:reach:television` and again after `cmd:reach:automatic`; the
same in both. Keys by `input keyevent`, the held one by `hold`.

| | What happened |
| --- | --- |
| OK on the bare picture | the controls come, the focus marked at the one with `autofocus`; Right moves it |
| no key for 4 s, the focus in the controls (`hideWhileFocused`) | they go; the next OK brings them back at that control, and one more presses it |
| `cmd:list:walks`, a list with `walk: false`: Down, OK | it hears both, from the first |
| Back in `cmd:list:channels`, whose `onBack` takes the first | one step a press: the list's own, the list, the page, the app |
| Back held for 2 s | one step, as it comes up |

With the steering of a pointer the same steps work and nothing is marked: Android takes keys that come from no device for an on-screen keyboard's.
Not tried: a real remote, predictive Back.

## An app opened by a link

A Shield TV (Android 11), a release build for television, Flutter 3.52.0-1.0.pre-447. `app/lib/address.dart`, a list and its channels over
`ScreenAddress`; keys by `input keyevent`, the held one by `hold`.

| | What happened |
| --- | --- |
| `link:caneycheck://app/channel/3` with the app closed | it opens on channel 3; `show` gets the whole link, scheme and host too |
| Back, and Back again | the list, then the app is left |
| a dialog over the channel, Back | the dialog closes, the channel stays |
| `link:caneycheck://app/channel/5` while it runs | channel 5; Back goes to the list, not to the channel before |
| Back held for a second | one step |

An address given as `am start --es route /channel/3` opened the app at its first screen. By Flutter's source (`IntentUtils`), a release build
takes an address from another program only as a `VIEW` of a link the manifest declares; a debug or profile build takes any.
Not tried: a real remote, predictive Back, `https` links Android has verified.
The list's channel had a `PopScope` then; with its `BackHandler` this was not run again.

## Where a remote begins

A Shield TV (Android 11), a release build for television, Flutter 3.52.0-1.0.pre-447. `app/lib/first.dart`; keys by `input keyevent`.

| | What happened |
| --- | --- |
| `cmd:first:late`, rows that come after a second, a field above them | the field is marked as the rows come, no keyboard; Down goes to the first row |
| OK on a row, whose rows are replaced | the new page's first control is marked, no keyboard |
| OK on the field | the keyboard comes; Back takes it away and leaves the page |
| `cmd:first:empty`, an `EmptyState` with a button | the button is marked |
| `cmd:dialog`, a field first | the field is marked, no keyboard; OK brings it |

Not tried: a real remote.
