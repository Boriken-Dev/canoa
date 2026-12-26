# What was measured on desktops

Each script here says how to run it. What a part does is in its own `AGENTS.md`; this is what was seen, where, and what was not.

## Files and links

- **Measured on Windows** 11 (Arm64) with `tool/desktop_test/check.ps1` and the app beside it (`tool/desktop_test/app`, two windows, a drop
  area inside another, one under `Offstage`, a field in a paste area): 62 checks a run, 5 runs, each ending with exit code 0 after the
  second window closed and the main one was closed, with the app's windows behind another program's. Drops: the registered target, found
  as the window's `OleDropTargetInterface` property, is called in the app's process on its own thread with a data object the shell makes
  for real files (`SHCreateDataObject`), and from another process: the target marshalled (`CoMarshalInterface`) and called by the script
  through COM with the shell's data object of its own, which reaches the app through its message loop. Each window's drop reaches that
  window's area alone, the point decides between the two areas, over is told, the effect is copy or none, a source that only moves gets
  none, the hidden area takes nothing, a folder is given with its path and no size and its bytes throw, an `onFiles` that closes its window
  (the target revoked before `Drop` returned) or takes the window's areas away answers copy and the target goes, the target of a closed
  window is gone and the first window still works. Pastes of files (Ctrl+V and
  Shift+Insert), a PNG, a bitmap, text, and text with a bitmap in each window: `WM_KEYDOWN` and `WM_KEYUP` posted to the view's window with
  the thread's keyboard state saying which modifier is down. The pastes read a stand-in that holds the formats in memory, so the person's
  clipboard is left alone; the keys, the reader's choice of format and the areas are the app's own. `check.ps1 -Clipboard` uses the system's
  clipboard, puts its text back, and stops before changing one that holds anything but text.
  `tool/desktop_test/restart.ps1` runs the app under `flutter run` (debug), restarts it three times by writing `R` to its input, and then
  drops a file through each window's registered target and pastes in each window: 21 checks, exit code 0 (25 with the notices' own).
  The engine destroys the windows made in Dart at a restart and the app opens its second window again at each start; with
  `-DartMainWindow` the main window is one of them, made again by the app. Without any area the same run passes, so Flutter's
  windowing alone survives the restarts. With the finalizer left out the first restart ends the app with `0xC000041D`; with the takeover
  left out a drop after the restarts calls the earlier isolate's target and ends it with `0xC0000005`.
  Not measured: a drag with the mouse (`DoDragDrop` from Explorer), the system clipboard (the process that ran the script could not open
  it, a job object limiting it), a long path in the app (in `flutter test` only), a screen of another scale, and x64 Windows.
- **Tested on macOS** 15.7.7 (x86_64, a virtual machine whose display adapter has no Metal), Xcode 16.4: `flutter test` of the Dart side
  with stand-ins for the plug-in (`test/window_files_macos_test.dart`, 25 cases); `tool/desktop_test/macos_native` (44 checks), which
  compiles the plug-in's drop view and pasteboard reader without Flutter, puts the view over a plain view in an `NSWindow` in a logged-in
  session, and calls it as AppKit calls a drag destination with a stand-in `NSDraggingInfo`; and the test app itself, running, in the
  session of the person at the screen. Flutter's engine does not start without a Metal device (`Could not acquire Metal device`), so
  the app runs there over a Metal device that draws nothing (`tool/desktop_test/macos_no_metal/NoMetal.m`, loaded into the test app
  alone with `DYLD_INSERT_LIBRARIES`): `MTLCreateSystemDefaultDevice` answers an object that takes every message of the Metal protocols,
  so frames run through Impeller and nothing is drawn. Dart, layout, hit tests, Flutter's windowing, focus, keys, the channels and the
  plug-in are the real ones; pixels are not, and a picture the engine renders or decodes reads back empty.
  - `tool/desktop_test/check_macos.sh` (the native checks, then the app's `app/lib/check_macos.dart`; it uses the stand-in by itself
    where the Mac has no Metal): 10 runs of 60 checks, each ending with exit code 0, in the app's main window made in Dart and a second
    one made by Flutter's windowing. Drops through each window's drop view as AppKit calls it, the view's calls reaching Dart
    synchronously and the innermost area: over told, copy over an area and none outside every area, none for a source that only moves,
    the drop given once to one area with each path and size, a hidden area taking nothing, files only promised refused, a folder given,
    an `onFiles` that closes its window or takes its areas away. Cmd+V posted to each window as key events (with the left Command
    key's device bit, which the engine reads as the key held), from a pasteboard of the app's: files, files with their names as text
    (decomposed and precomposed), a PNG, a TIFF made into a PNG, files with other text, text alone, text with a picture, Ctrl+V. Drag
    sessions that AppKit runs itself, from a small window of the app's to a point of each Flutter window: AppKit's own search finds the
    drop view and the files come from the session's pasteboard, copy over the inner area and none in the margin. And a quit with a
    drop area in a second window, exit code 0.
  - `tool/desktop_test/restart_macos.sh` (the debug app started by the script, over the stand-in, hot restarted three times through
    `flutter attach`, then the same drops, pastes and drag sessions in both windows): 47 checks, exit code 0; after the restarts the
    app has its two windows and no window of an earlier start.
  - A real drag with the pointer was not made: macOS refuses a program's pointer events without the person's leave (Accessibility;
    `CGPreflightPostEventAccess` false, a posted move did not move the pointer), and no permission was changed. The drag sessions
    place the pointer (`CGWarpMouseCursorPosition`, which posts no event) and post their mouse events to the app's own queue. While
    AppKit runs such a session the main run loop's timers barely fire (once in a second, measured in a plain AppKit program), so an
    area was not always drawn as over before the drop: whether it is with a person's drag is not known.
  - Not seen: pixels, a Mac with Metal, Apple silicon, a sandboxed app's security scope, Finder's own drag or copy, Safari's or
    another app's drag, the general pasteboard (the checks use their own), a person's hand on the mouse or the keyboard.

## The clipboard of every kind

- **Linux** (Fedora 44, Arm64, sway 1.11 headless, release build), `check_linux.sh --only clipboard`: 81 checks a run over Wayland and X11 (Xwayland), 5 runs, none failed. Another GTK program
  copies and pastes: changes told with their kinds, a password manager's as private and not read, the app's own not told as another's; text, HTML, a picture and files both ways; what is too large left out.
  - **Contents fetched at the paste**: a picture of 3,000,000 bytes that takes 1500 ms arrives whole 1.6 to 1.9 s after it was asked for, on both. A source that throws, or gives nothing, gives the paste
    nothing at once, and the app goes on; one that takes more than ten seconds gives nothing then. On X11 two kinds asked for in one request
    (`MULTIPLE`), one of them ready 1.5 s later, both arrive then. Something else copied while a paste waits: that paste gets nothing of it, the next one gets it.
  - **The app ends or is killed while a paste waits**: the paste gets nothing, at once on Wayland, after 31 s on X11, which is GTK's own patience in the program that pastes. Everything the app offered goes
    with it. The app stopped (`SIGSTOP`): the paste waits, and gets the contents as the app goes on.
  - On Wayland with no window of the app in use a read and a write are refused, and what was there stays.
  - Not tried: GNOME, KDE and its clipboard manager, a real X server, a password manager itself (its mark is set by the check's program).
- **macOS** 15.7.7 (x86_64, a virtual machine), `check_macos.sh --only clipboard`: 25 checks a run, 10 runs, none failed, between the app and a program without Flutter, on a pasteboard of its own name; with
  no name, or the name of the person's, the app does not start. Changes told with their kinds, `ConcealedType` and `TransientType` told as private and not read, a TIFF read as a PNG, files, text and HTML
  both ways, contents for later said to be unavailable. What the app copied stays after it. A read between a text and its mark, which
  comes 80 ms later, gives nothing of it; without the second look it gave the text in 5 of 5 runs. AppKit puts the kinds of one copy
  there one after another with the same change count: in 1 of 5 runs a look twice a second fell between two of them, so a change is told when a look 0.1 s later finds the same. In `macos_native` a copy, or a
  mark, that comes between two kinds of one read has it read again. The person's own pasteboard was not used, so nothing was seen of what a newer macOS asks before an app reads it.
- **Windows 11** (Arm64): the rules, the formats and the thread's order over stand-ins for the calls (`test/clipboard_windows_test.dart`). **Not run: the clipboard itself.** `clipboard.ps1` does that on the
  clipboard of the person who starts it, contents fetched at the paste, a hang and an end of the app, and text the app copies by Flutter's own
  `Clipboard.setData` and by `copyText` included. Its questions, a copy made while the first one waits, a clipboard that is held at the end
  and Ctrl+C in the middle were tried over stand-ins for the clipboard, in a console that is not shown: what was there came back each time, unless given up. In a pipe PowerShell killed it at Ctrl+C before that, so it does not start in one. A window station of its own, which would leave the person's alone, was tried: `OpenClipboard`
  is refused there with error 5 although the process has every right to the station (build 28000).

## Keys and pointer

- **Measured on Linux** (Fedora 44, arm64, sway 1.11 headless, release build) with `check_linux.sh --only input`: 5 runs of 69 checks, none failed, and one thing noted in each.
  The keys and the motions are a virtual keyboard's and pointer's; sway has shortcuts of its own on Super+T, Alt+Tab, Alt+F4 and Ctrl+Escape, which say when they run.
  - **Wayland, keys**, in both windows: sway's while nothing asks; the app's with the focus inside; given back by the way out, held again by a click; free as another program's window or the
    app's other one is used, and as the window closes. When sway's user ends the inhibitor and allows it again the value follows. With the app hung sway had its keys five seconds later,
    and the app said so when it went on. An app that ended while holding both left sway its keys.
  - **Wayland, lock**, in both windows: each motion told once, the pointer staying; given back by the way out, as another window is used, and to another program with the app hung.
  - **Picture**, on both backends and in both windows, read from the screen (`grim`): its colour, place and size, two pictures after each other, one of another size, and the pointer's own outside.
  - **X11** (Xwayland): the keys are `unavailable` and sway keeps them. The lock works in the first window. **In the second it was refused in every run.**
  - Hot restart (debug build, `--only restart --apps wayland`), twice in a run: nothing is held after it, sway has its keys and another program the pointer.
- **Windows 11** (Arm64): the hook, the pointer's lock and their ends are tested over stand-ins for the calls (`test/input_keys_test.dart`, `test/input_pointer_test.dart`). Cursors are made and freed for
  real (`test/input_windows_test.dart`): colours and transparency are kept, and 500 leave no handle behind. The engine's `deleteCustomCursor/windows` calls `DeleteObject`, which freed
  none of 200 cursors; `DestroyCursor` freed all.
- **Not seen on Windows: a hook that was set, a pointer that was moved or a picture on the screen.** `remote_keys.ps1` asks a person for each, a hang included. It has not been run.
- Not run: macOS, where the keys and the lock are not available (below) and the picture is drawn in the widget. Not tried: GNOME, KDE, a real X server, a screen of another scale, Windows+L, a person's mouse.

### The pointer's lock on macOS: what is known without a mouse that moves

- macOS 15.7.7 (x86_64, a virtual machine), `check_macos.sh --only lock --no-motion`: a plain AppKit program, no Flutter, without the permission to post events
  (`CGPreflightPostEventAccess` false). 7 checks, none failed, the facts the same in each of 5 runs.
  - Parting the mouse (`CGAssociateMouseAndMouseCursorPosition`), hiding the pointer and undoing both are answered with success. The pointer stays where it is as the mouse is
    parted; another program can still put it elsewhere (`CGWarpMouseCursorPosition`).
  - **The pointer a program hid stays hidden 4 seconds after its main thread stopped**, while it is in front. As another program comes to the front, which the hung one does not hinder, and
    after `kill -9`, it is shown again.
  - A second thread of the hung program is still answered: a watcher's call to join the mouse succeeded 3 seconds after the main thread stopped, and the pointer was shown.
  - Shown or hidden is what `CGCursorIsVisible` told another program, not what was seen on the screen.
- Events with a motion of their own, posted by the program to its own queue, come once each to a local `NSEvent` monitor with the same `deltaX` and `deltaY`. `CGGetLastMouseDelta` stays 0 for them.
- **Not known, since no mouse was moved**: whether a real motion comes to the monitor once and whole while the mouse is parted; what `CGGetLastMouseDelta` gives when read twice; and whether a mouse that a
  hung, a background or a killed program parted moves the pointer again. `check_macos.sh --only lock` says which motion it waits for and judges each. Only its rehearsal ran (11 checks passed, over events of its own), and five
  holders broken on purpose, each of which it failed. With nobody at the mouse it fails. While the mouse is parted it cannot see a motion that is lost: it prints
  the sum, for whoever knows how far the mouse went. It does not try the lock in a Flutter app, a hot restart or the way out: caney has no lock there yet.

## Size and place

- **Linux**, `check_linux.sh --only places` (the test app with `CANEY_DESKTOP_PLACES`; 37 checks a run with `--wm`, 5 runs), on Fedora 44 (Arm64): the main window made in Dart and an opened one. In a headless sway 1.11 on
  Wayland both open in the sizes asked for, a size given by sway is in the store as the app ends, and three more starts open in it to the pixel, with nothing written over; no place is
  kept. On an X server with no window manager (Xwayland 24.1 in a window of its own): the same, and the place as well, to the pixel; windows left on a display that is not there come whole
  into the one that is, and what was kept stays. Under openbox 3.6 there (`--wm`) the same again, and a window that was maximised opens maximised and keeps the size and place it goes back to. The main window's closing ends the app with exit code 0 while nothing else happens in it.
- **macOS** 15.7.7 (x86_64, a virtual machine with no Metal, one display of 1920 by 1200), `check_macos.sh --only places` (19 checks a run of nine starts, 5 runs): the
  same two windows, sized, zoomed and closed by the app's own runner through AppKit (`setContentSize`, `performZoom`, `performClose`), open again in their sizes, and the zoomed one zoomed; zoomed
  back it has the size from before. No place is in the store. Not seen: a person's hand on the window, tiling (macOS 15's halves of the screen), two displays, Cmd+Q, a Mac with Metal.
- **Windows**: the rules over stand-ins for the windows and the displays (`test/window_places_test.dart`), and the displays read from the system. The app itself was not run: `places.ps1` does that on
  the screen, with a second display of another scale if there is one.
- Not measured: a maximised window on Wayland (sway maximises none), X11 with another window manager, two displays.

## Full screen on macOS

- `tool/desktop_test/check_macos.sh --only fullscreen` on macOS 15.7.7 (x86_64, a virtual machine with no Metal, one display of 1920 by
  1200): 54 checks a run, 5 runs, exit code 0. The app's main window made in Dart (700 by 500) and a second one (500 by 350), one after the
  other: in and out by `WindowFullscreen.request`, with no display named and with its own; by the menu item that sends `toggleFullScreen:`,
  pressed through AppKit; by the green button (`performClick`); and in by the call and out by the menu or the button. Each time `value`
  is right, listeners hear it once each way, the window is as large as the display, the other window is not full screen, and the frame AppKit
  gives afterwards is the one before to the point.
- AppKit animates each change, and a window's style says full screen as the animation begins. A change asked for before it ends is dropped: asked back
  after one second, the window was still full screen and `value` still true. The check waits for AppKit's `didEnter` and `didExit`. A change took 2.5 to 11 seconds there, over a Metal device that draws nothing: no measure of a real Mac.
- Not seen: pixels, a Mac with Metal, two displays, Apple silicon, a person's hand on the button.

## Tiled windows on Linux

- Fedora 44, arm64, sway 1.11 headless, Mesa 26.2.5 drawing with the processor (`llvmpipe`), release builds. "Hung" is the engine's deadlock of `lib/src/windows/AGENTS.md`, known by the
  stacks of the app's threads. **A plain Flutter app, without caney**, on Wayland:

  | The app's window | Flutter of `tool/flutter.lock` | the same, `FLUTTER_LINUX_RENDERER=software` | Flutter 3.52.0-0.2.pre |
  | --- | --- | --- | --- |
  | tiled as it opens, made in Dart, animating | hung in 4 of 10 starts, and in 2 of 10 more | 0 of 20 | 0 of 20 |
  | tiled as it opens, made in Dart, still | 1 of 10 | | |
  | tiled as it opens, the runner's, animating | 1 of 10 | 0 of 20 | 0 of 20 |
  | tiled as it opens, the runner's, still | 0 of 10 | | |
  | floating as it opens (three kinds) | 0 of 30 | | |
  | the runner's, tiled and resized 40 times, animating | 8 of 8 | 0 of 8 | 0 of 8 |
  | the runner's, tiled and resized 40 times, still | 3 of 8 | | |

  The smallest repeat: a page that animates, tiled by sway, and `swaymsg gaps outer current set N` with another N a few times a second.
- **caney's windows**, `check_linux.sh --only tiled`: the main window (the runner's and one made in Dart) and a second one, drawn to the edges of the tile, a press near the far corner
  and a key, as they open, after two resizes by sway and after the second closed; with the default renderer and the software one on Wayland, and on X11 (Xwayland).
  6 runs of 120 checks on the Flutter of `tool/flutter.lock`, none failed; the engine hung in 6 of the 18 starts with the default renderer and in none of
  the 12 with the software one. The script counts such a start, says so, and makes
  another. On Flutter 3.52.0-0.2.pre, Wayland alone, 8 runs: no hang in the 16 starts with the default renderer; one check failed, a frame that came late, for which the script now waits up to 15 seconds.
- Under Xwayland a press in a tiled window came at another point than where it was made, in a GTK program without Flutter too, so there the script asks the main window only whether it
  heard one, and the second nothing about presses and keys.
- Not tried: a computer with a graphics card, a compositor other than sway, a screen of another scale while tiled.

## Notices when no window is looked at

- Measured on Windows 11 (Arm64): `tool/desktop_test/notify.ps1` runs the app with the runner's main window and with one made in Dart
  (a runner with no view), 27 checks each, exit code 0: leave and ask write nothing, the first show registers the id, Windows' history
  (`GetHistoryWithId`) holds the toast, the same id replaces it, text of any kind is shown, withdraw and dispose take each away, a click
  while the main window is minimized gives the id once with the window restored, a notifier made in `main()` before the first window is
  `given` once it is there, the app started again from itself with `CANEY_TOAST_HANDLER` inherited shows and withdraws a notice and ends
  with exit code 0 (`0xC0000005` when the variable is read whoever wrote it), the toast that child left is still in the history after it
  ended, `forget` releases its `ToastNotifier` and a live notifier registers the id again after it, and `forget` leaves neither key.
  `restart.ps1`, with either main window (`-DartMainWindow`), leaves a toast shown across three hot restarts and clicks the earlier
  isolates' toasts after them (25 checks, exit code 0; with the takeover left out those clicks answer no `S_OK`). The click was made as
  Windows makes it, through the delegate's proxy from a helper isolate in the MTA with the real toast as sender: the session was locked
  (`SHQueryUserNotificationState` 1), when Windows draws no banner; `notify.ps1` invokes the banner through UI Automation when it is
  drawn. Not measured: a person's click, the thread Windows raises `Activated` on, the foreground after a click, a click on a toast
  whose app has ended (it needs the notification centre opened, and the session was locked), x64 Windows.
- Tested on macOS 15.7.7 (x86_64, a virtual machine with no Metal), Xcode 16.4. `test/notify_macos_test.dart` (28 cases, on any
  platform): the rules over a stand-in centre, and the channel. `tool/desktop_test/macos_native` (32 checks of `CaneyNotices.swift`
  beside the drop view's, no Flutter): over a stand-in centre (`CentreStandIn.swift`) that answers from a thread of its own and calls
  caney's delegate as the centre does, with notifications and responses made by UserNotifications' own constructors: nothing before
  the first use, the settings read again as the app becomes active, the question only while not determined, an error of it and a refusal with an error, the
  request's identifier, words and sound, replacing, removing pending and delivered, `forget` leaving the app's own requests, the
  delegate that was there kept and given what is not caney's, presenting while active, a click sent once on the main thread, a
  dismissal and another app's notice not sent, a window miniaturized and one behind another brought forward, nothing sent after
  termination, and a process with no bundle answered `unavailable` without ending. The test app over the Metal stand-in, both windows
  open, through the real plug-in and channel over the stand-in centre (`check_macos.sh`, 20 checks in each of 5 runs): nothing before
  first use, `leave` `notAsked` before the answer, a show before `ask` false, one question, the app's delegate kept until caney's
  first show and given its own notice, presented while active, a click while the main window is miniaturized and the second in front
  and one while the second is in front (after each the main window is key and main, not miniaturized, the second not key; the id given
  once), a dismissal, withdraw, a change of the settings read as the app became active, dispose, and a quit with a notice shown (exit
  code 0). `restart_macos.sh` (4 checks after three hot restarts): a click on a notice of an earlier isolate gives nothing, and one
  shown after the restarts gives its id once. `check_macos.sh --centre` only reads the real centre: before anybody was asked,
  `getNotificationSettings` of the ad-hoc signed test app answered not determined (status 0, alerts 0, style 0): `notAsked`.
  With a person at the screen (`check_macos.sh --ask`, 19 checks, once, the clicks made with the virtual machine's own mouse): macOS put its
  question for the ad-hoc signed app, and after Allow `ask` gave `given`, as a later start of the app read it. Three notices were clicked:
  one in Notification Center while the app was in front, and two banners through `NotifyWhenAway` while the app was hidden, and while it was
  hidden with its window in the Dock. Each gave its id once and left the main window in front with the focus. A second notice of an id was
  one notice, and `withdraw` and `forget` left none in the centre.
  Not seen: a refusal by a person, a click that starts the app, an app signed with a developer identity or sandboxed, Apple silicon, a
  newer macOS, and the stock runner's main window.
- Measured on Linux (WSL `FedoraLinux-44`, Arm64): `test/notify_linux_test.dart` (rules over a stand-in, run on Windows and WSL Linux) and
  `tool/desktop_test/notify_linux_bus_test.dart` (6 cases, run 5 times consecutively) inside a private `dbus-run-session`
  (`tool/desktop_test/dbus_session.conf`) against a stand-in `org.freedesktop.Notifications` server
  (`tool/desktop_test/notify_linux_server.dart`): nothing on the bus before first use, no server, `$XDG_RUNTIME_DIR/bus`, `show`,
  `replaces_id`, `withdraw`, `ActionInvoked`, `ActivationToken`, `NotificationClosed`, `dispose`, minimal-capabilities server, server
  restart (`NameOwnerChanged`), and unanswered call timeout.
- Seen in real GTK windows with `tool/desktop_test/check_linux.sh` (same WSL, a headless sway 1.11 with Xwayland, a private
  `dbus-run-session` and the stand-in server, `tool/desktop_test/notify_linux_serve.dart`), the test app on Wayland and on X11, with the
  runner's main window and with one made in Dart: a notice shown, another program's window put over the main one with the focus, and
  `ActionInvoked` sent by the server. The id is given once, the app goes on and the notice is closed. On Wayland the server sent the
  compositor's own `xdg_activation_v1` token (asked by a GTK program in a click) as `ActivationToken`, and the main window came forward
  with the focus; with no token it stayed behind and the other window kept the focus. On X11 it came forward with the focus without one.
  The sway of the check focuses a window that asks to be activated (`focus_on_window_activation focus`; sway's own default only marks
  it urgent), so whether a desktop brings it forward is the desktop's rule.
- Seen on GNOME 40 (Rocky 9.8, x86-64, a virtual machine), whose shell is the notification server, with a pointer and keys made by a
  program: on X11 (`tool/desktop_test/check_gnome.sh`) a click on the banner gave the id and brought the main window forward with the
  focus. On Wayland it gave the id, but this GNOME sends no `ActivationToken`, so the window stayed behind and GNOME said it "is ready".
  On both, files dragged and copied from GNOME's file manager reached both windows. Not seen: KDE, a newer GNOME, a person's click.
