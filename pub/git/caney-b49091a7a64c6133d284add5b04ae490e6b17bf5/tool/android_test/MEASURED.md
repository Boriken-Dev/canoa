# Measured on Android

Waydroid (Android 13, API 33, arm64, a screen of 3270x2084 at 360 dpi) in WSL on an arm64 Windows laptop: no real device and no video decoder.
Flutter's upstream commit c0205700e0 (the one of `tool/flutter.lock`), Impeller over Vulkan, a release build for `android-arm64`.

## Again

`make.sh FOLDER` makes the app: `caney create`, then the files of `app/` over it. Its picture is a platform view over a `SurfaceView` on which a
thread draws a counter and a moving bar, and which logs when it is made and disposed and when its surface is made and destroyed.

```sh
flutter pub get                                    # in this package
DART=FLUTTER/bin/dart sh tool/android_test/make.sh FOLDER
# in FOLDER: flutter build apk --release --target-platform android-arm64, then adb install -r the apk
DEVICE=SERIAL bash tool/android_test/drive.sh OUT start cmd:second:on sleep:2 shot:second log
```

`drive.sh` names its steps at its head; the app's commands are in `app/lib/main.dart`.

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

On the Google TV Streamer (OpenGL ES) and in Waydroid (Vulkan) the first drew too. Whether it is Vulkan on this device or its Android was not tried.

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
