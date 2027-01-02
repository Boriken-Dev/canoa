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
  it, a job object limiting it), a long path in the app (in `flutter test` only), and a screen of another scale.
- **Windows Server 2025, x86-64, a virtual machine**, a release build, with the runner's main window and with one made in Dart: `check.ps1` twice with the stand-in and twice with `-Clipboard`,
  8 runs of 68 checks, none failed, each ending with exit code 0. The text field then still pasted from the system's clipboard in both; since it reads the stand-in without `-Clipboard`, one run of each with the
  runner's main window (68 checks, none failed), the first with another text on the system's clipboard, which stayed.
  Hot restart, a debug build: three, then drops and pastes in both windows and the notices of the starts before, 31 checks with each kind of main window, none failed, exit code 0. There is no Flutter on that computer, so `restart.ps1` itself
  did not run there: the app was started with the variables it sets, and `R` was given to a `flutter attach --debug-url` on another computer.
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

## Saving a file

- `test/window_files_save_test.dart`, on real files in a folder of each test's own: Windows 11 (Arm64, NTFS, Flutter 3.51.0-1.0.pre-291) and Linux (Fedora, Arm64, in WSL, Flutter 3.52.0-0.2.pre,
  as a user with `sudo` and as root). A full disk and a share that goes are a failure put in after some bytes; a ReplaceFileW that fails (with 1175, 1176, 1177, 59 or no code at all), a file beside that
  Windows does not make, an owner or rights that cannot be given, and a share that is slow or does not answer are stand-ins.
- Windows, `ReplaceFileW`: the file keeps its attributes, named streams, creation time and access list. It fails with error 32 where another program holds the chosen file without sharing its removal,
  or holds the new one at all, and with 5 on a read-only file. Saves of one file at once, unordered, were seen to get 1175 and 1177 from it, and one of them then to fail: hence one at a time.
- Windows, `GetLastError` asked right after a failed call by `dart:ffi` can read 0, under `flutter test` (compiled as it runs): 3 of 800 saves of a file another program held failed for it after
  `ReplaceFileW`, and 4 of 2,400 saves in a folder where no file can be made after `CreateFileW`, each with no code at all. A compiled (AOT) program gave the code in 150 and 300 calls. So a failed
  call is known by what it returns, and what is done next by what is on the disk: the same 800 and 2,400 saves then all ended well.
- A volume without hard links (a FAT12 image mounted in WSL): a new file and a folder save are written in place, a replaced file is replaced, and a name taken meanwhile is passed by or refused.
- Windows, `File.writeAsBytes`: it refuses a hidden or system file (error 5) and drops a file's named streams; a save writes in place without cutting the file first, which keeps both.
- Windows: opening a file for writing asks to read its access list too, so a list that cannot be read is a file that cannot be written.
- Linux, `fs.protected_symlinks` and `fs.protected_regular` at 1: another user's link in a sticky folder all may write refuses to be followed (EACCES), and another's file there to be opened for
  writing as `dart:io` opens it, so a save of it fails as a write would.
- Linux and macOS: `FileStat` says a device is not found, so `access` asks whether anything is there. macOS' `copyfile` brings the old file's times, which a save of no bytes then keeps: they are set.
- Linux, a rename refused after the new file is written, tried by hand with `sudo`: a file mounted on its own (EBUSY) was written in place, with nothing left beside it.
- Windows, over this computer's own `\\localhost\C$`: a file there, and one a link names by that path, were replaced whole. Dart resolves such a link to a `\\?\UNC\` path.
- macOS' `copyfile`, read in Apple's source and not run: with `COPYFILE_STAT | COPYFILE_XATTR` it gives no access list of the old file's, and puts an entry of its own on the new one while it works,
  so the old list is set after it.
- Not run: macOS with a save that writes a new file for its owner alone, sets the old file's access list, counts names, gives a second name to what it moves, takes a list away to remove a file and flushes the folder
  (only an earlier save ran there); a real full disk or a share that went, another computer's share, FAT and exFAT on Windows, a Windows file of another owner, encrypted or compressed files, a sandboxed macOS app, a Flatpak, Apple silicon,
  x86-64 Windows and Linux, the save dialogs of a running app with this write, a power cut.

## Open, folder and save dialogs on Windows

- **Measured on Windows** 11 (Arm64), a release build of `tool/desktop_test/app` on a desktop that is never shown, with
  `tool/desktop_test/files.ps1 -Hidden`, which drives the dialogs by window messages: 77 cases with the runner's own window, 83 with a
  main window made in Dart and 2 with one that its closing hides, all passed. One file and several with the filter asked for, the suggested name, the extension added, the
  question before writing over a file (no and yes), cancel and the close button, names outside ASCII, paths of about 370 characters, a
  network path (`\\localhost\C$`), a second dialog for one window refused, a dialog each for two windows answered out of order with both
  windows drawing, the asking window closed by the app and by `WM_CLOSE` (with the question about writing over open too), and the app
  ended with a dialog open (`exitApplication`, the main window closed with its own or another's dialog, `exit`): each ended with code 0.
  An exit that was asked for and refused left the dialog open.
- **The suggested name.** One with `%NAME%`, `<` and `>` and one of 316 characters were suggested with `_` for each and cut to 255, and saved under the
  name the box showed. The box lets 259 characters be typed.
- **A folder** (`pickFolder`): the dialog opens at `start`, also one written with forward slashes and one of 342 characters, and one
  that is not there opens the dialog as none does. A folder typed comes whole, with a name outside ASCII, of 342 characters and of a
  network share.
- **A path typed in the folder dialog** is gone into at the first press of its button and chosen at the next. For a network share the
  box still held the typed path, and each further press went there again; with the box emptied the press chose the folder shown. Driven
  by window messages: not tried by hand.
- **Its window taken away otherwise.** The second window destroyed past caney (`DestroyWindow`, as a plug-in might): its dialog was
  cancelled, the main window's stayed and the app went on. The asking window minimised by `ShowWindow`: the dialog left the screen
  unanswered and came back as the window was restored. A `WM_SYSCOMMAND` to minimise, posted to a window that its dialog holds disabled,
  did nothing. A main window made in Dart hidden by `MainWindowHandle.hide`, or closed where its closing hides it: its dialog was
  cancelled, the other window's stayed, and none was given while it was hidden.
- **The plug-in's dialogs** (`file_selector_windows` 0.9.3+6), same app, before these: with no window of the runner's, `pickFiles` and
  `saveFile` each ended the app with `0xC0000005`. With the runner's window a second window's dialog was owned by the main window, and
  while any dialog was open no window drew and Dart answered nothing.
- **A thread of its own.** A modal box shown by an FFI call on the app's thread (`MessageBoxW`) stopped every window's drawing and all
  Dart until it closed, and a second one waited for the first.
- **Closing from inside.** `IFileDialog::Close` called from a timer of the dialog's thread answers `S_OK` and the dialog stays; a
  `WM_COMMAND` with `IDCANCEL` posted to its window closes it.
- **Long paths.** For a path over 260 characters the shell answers an open dialog with short names (`CANEY-~1.TXT`) and a save dialog
  with the `\\?\` mark.
- **What is held.** From the 6th dialog to the 26th, threads, GDI and USER objects and handles other than to processes ended at most
  10 above where they began.
  Each showing of the open dialog leaves 7 to 9 handles to the program's own process. They are not caney's: a plain C++ program that shows and cancels
  `IFileOpenDialog` was left with 34 of them by 4 showings, after a first round of 4; .NET's `OpenFileDialog` in a PowerShell of its own, on a hidden
  desktop, leaves 7 each time. Whether that is Windows' dialog or an add-on to the shell on this computer is not known.
- **A dialog that answers nothing** (`files.ps1 -Stuck`: its thread is suspended, standing in for a share or an add-on to the shell that does not
  come back). Its window closed, by the app or by `WM_CLOSE`: the app answered again after 3.2 to 3.7 seconds and opened another window, the dialog
  stayed on the screen, and once its thread went on it answered cancelled and went.
- **Ending the app with such a dialog.** With nothing to end the process for it, the app was still running 20 seconds after `exitApplication` or the
  closing of its main window, with each kind of main window (6 cases of 6); so too after `exitApplication` with a main window that has an `onClosed`,
  in a runner that makes no window. Ended by caney, it was gone with `dart:io`'s `exitCode` at `exitApplication`, at `quitApp`, and at the closing of
  the main window with its own dialog held, another window's, or one given up as that window closed: 6.4 to 12.3 seconds later (6 of them caney's two
  waits, as the window goes and as the engine ends), and once in 24.6. So it did with `AppTray` set up, at `exitApplication` and at `quitApp`;
  a desktop that is never shown has no taskbar, so no icon was on one. `exit` of `dart:io` ended it in under a second.
- **A dialog only slow to close** (its thread let go 3.8 seconds after `exitApplication` or the closing of the main window) was waited for as the
  engine ended, and the app ended with code 0, not by force.
- **With no window left** (a runner that makes none, `MainWindow(onClosed:)`, the second window closed with its dialog given up and then the main
  one), `quitApp` and `exitApplication` ended it too: the engine says that it is ending through the destruction handler of its plug-in registrar,
  whether or not a window is left. With that handler taken out, and a window that goes without caney having closed it taken as the engine ending
  instead, `files.ps1 -Stuck` with a main window made in Dart passed 12 of 17: a second window destroyed past caney ended the app, and with no
  window left neither call ended it within 40 seconds, nor did the closing of the main window after the second.
- **A dialog still opening** takes longer to go than one that waits for the person: with the processor at 93 to 100%, one closed just after it was asked
  for took 1.4 to 3.2 seconds, 2 of 9 more than 3.
- **On a screen, x86-64** (Windows Server 2025, build 26404): with real keys a save under a typed name, the extension added, was right. There a save
  dialog showed a text set by `WM_SETTEXT` and saved under the name it had suggested until the box around it was told (`EN_CHANGE`), which the script does.
- **A debug build** registers no handler. Not run: a held dialog in a debug build.
- **A busy computer is slow to take a process away.** With the processor at 100% and builds paging, 24 endings by caney took a median of 3.3 and at
  most 10.7 seconds; the same app with the same dialog, killed from outside in turn with them, took a median of 0.15 and at most 10.6 seconds.
- **`flutter test integration_test -d windows` with a runner that makes no window** (a throwaway app, on a desktop that is never
  shown) runs, clean-up included, and `FLUTTER_TEST` is not set in the app, so the dialogs are caney's. The engine still tells Dart of
  an implicit view, 0 by 0 and with no window: `pumpWidget` as usual builds there and `find` finds, but a `tap` changes nothing, and
  `pickFiles` answers `PickRefused`. A test that starts the app (its `main`, with `WindowsHost.run(mainWindow:)`) and then pumps taps
  in the window it opens; `pumpWidget(View(view: thatView, child: …), wrapWithView: false)` draws in that window. Clean-up does not
  close the window: each later call of `main` adds one.
- **Not measured:** a dialog on a screen and a person's hand on it (`files.ps1` without `-Hidden` shows them there, and sends no input),
  x86-64 Windows but for that one save, Windows 10, a hot restart with a dialog open, a share that does not answer (a suspended thread stands in for one), a person's
  clicks and keys in the app's other windows while a dialog answers nothing (Windows joins the input of a window's thread and of the thread of a
  window it owns, so they may be held back), a screen of another scale.

## The clipboard of every kind

- **Linux** (Fedora 44, Arm64, sway 1.11 headless, release build), `check_linux.sh --only clipboard`: 135 checks a run over Wayland and X11 (Xwayland), 2 runs, none failed. Another GTK program
  copies and pastes: changes told with their kinds, a password manager's as private and not read, the app's own not told as another's; text, HTML, a picture and files both ways; what is too large left out.
  - **Contents fetched at the paste**: a picture of 3,000,000 bytes that takes 1500 ms arrives whole 1.6 to 1.9 s after it was asked for, on both. A source that throws, or gives nothing, gives the paste
    nothing at once, and the app goes on; one that takes more than ten seconds gives nothing then. On X11 two kinds asked for in one request
    (`MULTIPLE`), one of them ready 1.5 s later, both arrive then. Something else copied while a paste waits: that paste gets nothing of it, the next one gets it.
  - **The app ends or is killed while a paste waits**: the paste gets nothing, at once on Wayland, after 31 s on X11, which is GTK's own patience in the program that pastes. Everything the app offered goes
    with it. The app stopped (`SIGSTOP`): the paste waits, and gets the contents as the app goes on.
  - On Wayland with no window of the app in use a read and a write are refused, and what was there stays.
  - **A picture that came late was the check's own doing, not caney's.** One run in nine had three failures around a picture for later, which took 14.5 s in place of 1.6, and a later one took 16.3 s, whole each time. In one that took 5.8 s
    the app's main thread had computed for 3.2 s: the test app made its 3 MB as a list of numbers. It also wrote its log to a disk that other builds kept busy: the same small append took up to 5.1 s there (18 of 22,922 over 0.3 s) and
    18 ms at most in memory. With the picture written in place and the run's folder in memory, 80 pastes beside six busy loops took 1.61 s at most, before 3.72 s; the 14 and 16 s themselves were not caught at it.
  - **The pieces on X11**: 3 MB go in 14, all in 3 to 495 ms over 80 pastes, by the display server's own times; the check prints them, with what was waited for on each side.
  - **A computer without free memory holds everything up.** With other builds of 2 GB each, every process stood still for some 70 s in all within 40 minutes, by the kernel's count (`/proc/pressure/memory`). In a run of that time the app stood still up to 8.9 s, and
    was given up after 30 s, just as its windows came. The check now waits longer for an app that is slow and has not hung, and writes with a failure what the computer did. Two things seen before that fit it, and are not shown
    to be it: an app on X11 that took more than 10 s to say that it may use the clipboard, and a paste that came after a secret's 2.5 s, asked for 0.35 s after the copy when nothing else runs.
  - The engine's hang as an app starts on Wayland came three times in a row, and ended the run, in 4 of 80 runs of `--only hang`, 3 of them beside busy loops.
  - **The keyboard goes from one window of the app to another on Wayland, and the app is behind.** GTK then has none of its windows in use for a moment, though the compositor's word that one is has come. A read or a write
    asked for just then waits for it, half a second at most. Shown with the app stopped, a click from its second window into its first, and the app let go on; without the wait at least one read of 60 in a row was refused
    in 15 rounds of 15, and one write in 11 of 15. With it, in 25 rounds (5 runs, 3 of `--only hang --apps wayland` and 2 of `--only clipboard`), none failed: 60 reads and 60 writes in a row, none refused; a write over
    a text field's own earlier copy taken. A real Ctrl+C in a text field, pressed while the app stood and handled after the write was asked for, stayed and had the write refused, with another program's copy, caney's
    or the field's earlier one there before: 25 of each. As the keyboard went to another program that copied while the app stood, the write was refused and that copy stayed, 25 times.
  - **GTK tells the app's own contents again as the keyboard passes between its windows**, in an event whose `type`, `send_event`, `owner` and `reason` are those of a Ctrl+C: so a text field's copy is
    known by its contents, not by the changes told. A command sent to a stopped app was mostly read before GTK had heard of either window, so for a single write the check has the app look for the moment at each turn.
  - **A secret that goes again** (`copySecret`), 10 checks for each of Wayland and X11, 2 runs of 129 checks in all, none failed: marked as not to be kept, pasted by another program, given to nobody once its time was up with that
    program in use, an empty copy in its place once the app was in use again, and what the other program copied after it still there. Not tried: a desktop that keeps the last copy (GNOME, KDE), the app closed or killed before the time.
  - Not tried: GNOME, KDE and its clipboard manager, a real X server, a password manager itself (its mark is set by the check's program).
- **macOS** 15.7.7 (x86_64, a virtual machine), `check_macos.sh --only clipboard`: 25 checks a run, 10 runs, none failed, between the app and a program without Flutter, on a pasteboard of its own name; with
  no name, or the name of the person's, the app does not start. Changes told with their kinds, `ConcealedType` and `TransientType` told as private and not read, a TIFF read as a PNG, files, text and HTML
  both ways, contents for later said to be unavailable. What the app copied stays after it. A read between a text and its mark, which
  comes 80 ms later, gives nothing of it; without the second look it gave the text in 5 of 5 runs. AppKit puts the kinds of one copy
  there one after another with the same change count: in 1 of 5 runs a look twice a second fell between two of them, so a change is told when a look 0.1 s later finds the same. In `macos_native` a copy, or a
  mark, that comes between two kinds of one read has it read again. The person's own pasteboard was not used, so nothing was seen of what a newer macOS asks before an app reads it.
- **Windows 11** (Arm64): the rules, the formats and the thread's order over stand-ins for the calls (`test/clipboard_windows_test.dart`). **Not run there: the clipboard itself.** `clipboard.ps1` does that on the
  clipboard of the person who starts it, contents fetched at the paste, a hang and an end of the app, and text the app copies by Flutter's own
  `Clipboard.setData` and by `copyText` included. Its questions, a copy made while the first one waits, a clipboard that is held at the end
  and Ctrl+C in the middle were tried over stand-ins for the clipboard, in a console that is not shown: what was there came back each time, unless given up. In a pipe PowerShell killed it at Ctrl+C before that, so it does not start in one. A window station of its own, which would leave the person's alone, was tried: `OpenClipboard`
  is refused there with error 5 although the process has every right to the station (build 28000).
- **Windows Server 2025, x86-64, a virtual machine**, a release build, `clipboard.ps1` on the system's own clipboard: 45 passed, none failed. Whether a private text stays out of the clipboard's history was **not seen**: that Windows kept none, also with the
  setting on (`IsHistoryEnabled` was false). The check that an ordinary text is in the history first came after that run.
  - **A program that answers and is slow to give the one text it promised**, 20 s, as seen in these runs: `readClipboard` was `ClipboardUnanswered` as its `timeout` ended, a read meanwhile `ClipboardRefused`, one after it had the text. The app's window closed by a
    person meanwhile was gone within 0.1 s, but its process ended only as the program gave the text (15 s, both kinds of main window), and with one that takes 60 s after 30 s. Exit code 0 each time. Not tried: several kinds promised, whose waits may add up.
  - **A copied secret whose time ran out behind a locked screen**: in the one run of it, the clipboard could be opened again as the password was asked for, and the secret was gone 1.7 s after that, 13 s before the session was open. With no lock it was gone after 12.0 s of 12.

## A terminal

- **Measured on Linux** (Fedora 44, arm64, sway 1.11 headless, release build) with `check_linux.sh --only terminal`: 10 runs of 18 checks, none failed.
  A virtual keyboard types letters, a shifted sign, Enter and Ctrl+C into a terminal in each of two windows, through the engine's text input. On Wayland each window's program gets them, once and
  alone, the first window again after the second. On X11 (Xwayland) the first window's does, with the second open; the second window's was **not driven**, since the X input focus does not
  move between two windows of one program in this sway. On Wayland an Enter that is held here and let go in another program's window is followed by one Enter, once, at the next press.
- **What output may ask for**: `tool/terminal_sweep.dart` with xterm2 5.6.0 and at most 600 MB: 185,303 control sequences and strings without an end, none took more than its second, threw or changed
  the size. The longest that one part of any output took at 400 by 100 cells was 47 ms.
- **Windows Server 2025, x86-64, a virtual machine**: `terminal_keys.ps1` passed (one run, 5 steps), with the keys of the machine's own keyboard. Not run on Windows for Arm64 nor on macOS, and no input method was used on a desktop.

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
- **Windows Server 2025, x86-64, a virtual machine**, `remote_keys.ps1` with the machine's own keyboard and mouse, one run: 18 steps passed, and the 6 questions were answered from pictures of the screen.
  - While the keys are held the Windows key, Alt+Tab, Alt+F4, Ctrl+Escape and Windows+D come to the app and nothing of Windows was seen to open. After the way out the Windows key opens Start, and the app has the keys again as its window comes back from it.
  - With the app hung Start opened within about a second, and the keys were held again after it. An app that was ended while it held them left Windows its keys.
  - The locked pointer went, a motion was told, and it was back where it was clicked. How far the motions add up was not checked. The pictures as pointers were sharp, a red and then a blue square.
- Not run on Windows for Arm64: `remote_keys.ps1`.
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

## Whether the person is there

- **Windows 11** (Arm64), `test/person_windows_test.dart`, on a desktop in use, nothing pressed, locked or put to sleep: `GetLastInputInfo` gave a time that grew with the clock. The hidden window
  told a lock, a sleep, a wake and an unlock once each, from messages the test sent and posted to it, each twice. Started and stopped twenty times, no window was left.
  A registration that is refused was a stand-in's: it was asked for again, and `reach` said no until then. A test that ended while it
  listened ended.
- **Windows Server 2025, x86-64, a virtual machine**, `person.ps1`: 9 passed, none failed. The session was locked with Windows+L for 40 s and opened with the password: the lock and the unlocking were told once each and in order, `WhenAway` called away and back once,
  `untouchedFor` started anew, and `readClipboard` was refused while the session was locked and answered after it.
- **Not yet run on Windows for Arm64: a real lock.** `person.ps1` asks a person for it, and for a sleep only with `-Sleep`. With `-Play` the release app's own messages stood for both, each posted twice: on a desktop
  that is never shown, each was told once, `WhenAway` called away and back once, and no back came before the unlocking. A played lock in the way meant for a person fails, since Windows knew of none.
- From a process on another desktop than the screen's, `readClipboard` on Windows is refused with or without a lock: the window that holds the clipboard cannot be asked from there (error 1400).
- **Linux** (Fedora 44, Arm64, sway 1.11 headless), `check_linux.sh --only person`, the test app in one window on Wayland and on X11, with stand-ins for logind, the screen saver and GNOME's compositor on a
  private bus: 6 runs of 26 checks, none failed (starts that hung in the engine, as "Tiled windows on Linux" has it, were started again). An app started before the system's bus was there promised no sleep, and heard one once it was. A lock told by two services at once, an unlock, a sleep and a wake came once each; a screen locked before was told; no connection was left. The time is the app's own on
  Wayland and in Xwayland, which has no `MIT-SCREEN-SAVER`, and the computer's in an X server of its own (Xvfb 21.1), where a motion outside the app ended it. What logind and the desktop say within a
  millisecond may come in either order, as they are two connections.
  A bus that goes while it is listened to is a stand-in's (`test/person_linux_test.dart`).
- **Not run: macOS, not at all**, neither compiled nor tried. Only what Dart makes of the plug-in's messages is tested (`test/person_macos_test.dart`).
- Not seen on any system: a real sleep, a remote desktop session, another person's sign-in, a registration that Windows refused, a system's count over a sleep. Not tried: GNOME, KDE, a real logind. The wrap of Windows' tick count is tested in numbers alone.

## Windows opened and resized while a frame is drawn

- **Windows 11, Arm64**, `opening.ps1` (a release build, on a desktop that is never shown): with the runner's main window and with one made in Dart, a window opened from a
  post-frame callback of the first frame and of a later one, from `initState` of the first build and by a call outside a frame, and a window and a quick window given another
  size from a post-frame callback. Every point held in all 12 starts, each with exit code 0, nothing on the shown desktop and no keyboard. The engine still drew a frame inside
  `open` called outside a frame, with the window listed by then.
- **The same check on the code as it was before a window was listed while it is made**, on the same computer:
  - `open` outside a frame: 2 frames drawn inside it; a callback of one found no window listed and opened a second, so 2 were listed and 1 drawn, and "Null check operator
    used on a null value" was reported twice.
  - `open` from a post-frame callback, `setSize` of a window and of a quick window from one: 1 frame inside the call, neither of the 2 callbacks left in the outer frame ran,
    and the same error twice.
  - `open` from a post-frame callback of the first frame: nothing reported, and **no frame was ever drawn again**, in 15 of 15 starts with the main window made in Dart and 2
    of 15 with the runner's (0 of 15 each as it is now). By reading `SchedulerBinding`: the engine's frame comes within the warm-up frame, which puts it off to a callback of a
    frame that is then not asked for.
  - `open` from `initState` of the first build drew no frame inside it and reported nothing, then as now: what a first build does with such a frame was seen in `flutter
    test` over Flutter's own binding alone.
- The quick window was run with the lock check answering "not locked", since the screen of the person may be locked while this runs. It opened `behind`, as that desktop has
  no keyboard to give.
- Not tried: full screen, `activate` of a maximised window, a kept place on a display of another scale, x86-64, Linux, macOS.

## How an app ends

- **Windows Server 2025, x86-64, a virtual machine**, with `end.ps1` (a release build): 24 ways to end. The main window is the stock runner's, one made in Dart on a runner that makes none, or one made in Dart beside the runner's own, which is never
  shown; a person closes it, or the app calls `exitApplication` (`required` or `cancelable`), with a second window open, with none, and with the main one hidden.
  - As it is: 24 of 24, and the 8 of the stock runner twice more, 16 of 16. Each ended with exit code 0, `onClosed` of the second window ran, and the copied secret was off the clipboard.
  - Without `guardMainEnd` and the work done at once as the main window goes: 7 of 24. **Every end by a call on the stock runner, and every end of a Dart-made main window beside the runner's own, was a crash (0xC000041D), with one window as with two.** `onClosed` did not
    run there. After `required` the secret stayed on the clipboard, on a runner with no window too. A person's closing of the stock runner's window was right before as well.
  - The dump says why: the runner ends its message loop, destroys its `FlutterViewController` and only then its window. The engine's `FlutterWindowsViewController::Destroy` lets go of the view, whose window is a child of the runner's; Windows tells the
    parent (`WM_PARENTNOTIFY`; with that one kept back, `WM_ERASEBKGND`), the runner passes it to `FlutterDesktopViewControllerHandleTopLevelWindowProc`, and that asks the view that is gone for its engine.
  - `close.ps1` there: passed with both kinds of main window.
  - A runner whose window's class has another name: with a call 0 of its 3 ends without the line of `lib/src/windows/AGENTS.md`, and with it all 8, and all 8 of a main window made in Dart beside it.
- **Windows 11** (Arm64), `end.ps1 -Hidden` (a release build, on a desktop that is never shown, one run): 24 of 24; without `guardMainEnd` and the work done at once 10 of 24, by the same crash. Not seen there: a person's click on the X, and the clearing of the secret.

- **Windows 11, Arm64**, `end.ps1 -Hidden` (a release build, on a desktop that is never shown, no secret copied): 43 of 43. The same 24, `quitApp` in 9 more, and with a main window made in Dart, which has a `lastWork`, 10 more: a person
  closes it twice and the app is asked to end twice while a work of 2 seconds runs; a work that never ends and a closing after 6 seconds of it; `WM_ENDSESSION`. The work was done once at every end but by `exitApplication(required)`, which
  does not run it, and the one that never ends did not keep the app. The sizes given just before the end were kept
  by a store that takes 0.4 seconds to write, the main window's alone and with a second one: at every closing of a main window made in Dart, every request, `quitApp` and `WM_ENDSESSION`. **They were lost at every
  `exitApplication(required)`, and where a person closed the stock runner's window with another open**: nothing is waited for there. Not tried: a real signing out.

## An app that lives on with no window

- **Windows 11, Arm64**, `life.ps1` (a release build, on a desktop that is never shown), six starts, every point held and exit code 0. The app is told that the person can get a hidden window back, or cannot.
  - With its window, with none, and with one that is hidden before its first frame: closed as a person closes it the window is hidden and the app goes on, `attended` is false, a hidden window still draws, hidden and shown three times, minimised
    and not hidden while it is out of reach, `quitApp` waits for its last work once. The starts without a window showed none, looked at from outside every 10 ms. `raise` said false after half a second, which is true: that desktop has no
    keyboard to give.
  - Out of reach: with none, and a place kept as maximised, the window is minimised after 10 seconds, and maximised only as it is restored; one hidden before its first frame is minimised and was at no time on the screen.
  - Asked for its end by `exitApplication(cancelable)` and refused by an `AppLifecycleListener` it goes on, its last work not done and the listener asked once; asked again the same; then `quitApp` ends it.
- **Windows 11, Arm64**, `life.ps1` with foreground ownership checked by caney: seven starts, 69 passing checks, exit code 0 each.
  None appeared on the shown desktop or got its keyboard.
- **Windows Server 2025, x86-64, a virtual machine**, `life.ps1` (a release build): 3 of 3, every point of the six starts held. Before caney took a close of the main window first it was 0 of 6: closed as a person closes it, the
  app did its last work and ended, where the window had to be hidden. Flutter's engine makes a close of the only window of the process a request to end the app (`windows_lifecycle_manager.cc`), and counts every window without a parent or
  an owner. There the app's was the only one, looked at from outside; on the Windows 11 above Windows had put one of its own into the process (`CicLoaderWndClass`), so it was never seen there.
  - With `onClosed`, a `lastWork` and no other window: `onClosed` was called once, `main` was null, the app went on, and `quitApp` did the last work 3.4 seconds later. `close.ps1` passed, and `end.ps1`, 43 of 43.
  - On its shown desktop, the main window hidden, minimised, or closed while it was out of reach, another program's maximised window in front, and a click on a notice with the machine's own pointer, once each: the window was back and over the other
    program, `shown` true. Windows refused it the front each time, so it did not have the keyboard.
- **Windows 11, Arm64**, a debug build under `flutter run`, on a desktop that is never shown: three hot restarts, and after each start the close hid the window and it was shown again; then `quitApp` ended it with its last work.
- **Linux** (Fedora 44, Arm64, sway 1.11 headless, release build): the first three starts over Wayland and X11 (Xwayland), all points held. `raise` was right, true with the focus after some 20 ms. sway has no minimised windows: that part was not seen.
  - The refused end, as on Windows: the second `exitApplication(cancelable)` fails there with "Request already in progress", as every one after a refused one does in this Flutter, and `quitApp` ended the app with exit code 0 all the same.
  - SIGTERM, 5 times on each: the last work was done and the app ended after it, with exit code 0 on Wayland each time; over X11 the process stayed twice, once seen in the hang below. Not tried: a real signing out.
  - Over X11 with Flutter's software renderer, one process of three hung after the app had ended, and 4 of 26 before: `main` had returned, and the clean-up of the graphics driver that WSL lends from Windows
    (`qcgpuarm64compilercore.so`, `cleanupLLVM`) waited for a lock for good. Nothing of the app or of Flutter was on that stack. With `LIBGL_ALWAYS_SOFTWARE=1`, as `tray_linux.py` has it for X11 too, no such driver is loaded, and 5 of 5 ended. Not seen on Wayland, and not tried with a real graphics card.
- **macOS 15.7.7** (x86_64, a virtual machine with no Metal device, over a stand-in for it, so nothing is said of pixels), by hand in an app of another project with real clicks and keys; `check_macos.sh` beside it: 98 native points and 86 of the app.
  - The start with no window: with the way back there it is never visible (looked every 10 ms; for some 80 ms it is on the system's list with alpha 0); without, it is minimised after 10 seconds. The red button hides the window with the way back and
    minimises it without. The Dock brings it back from each, with the mouse and the keyboard.
  - Cmd+Q, pressed three times quickly too, and the Dock's Quit: the last work of 2 seconds done once and in full, exit code 0. A click during it did not reach the app; a listener of `HardwareKeyboard` still hears the keys.
  - A `CloseGuard`, an `onExitRequested` and both, refusing and then not, at Cmd+Q and at a closing that ends the app: each asked once a Quit, a refusal holds, the next Quit asks again. A hidden window is shown for its guard's question.
  - A log out went through at the first asking, the last work done in full. A SIGTERM ends the app with code 0, nothing asked and no last work.
  - The size, and zoomed, are there again after a new start; the place is not kept. Not tried: a sleep of the computer, two displays, a Mac with a graphics device.
- **A minimise and a closing set while the app runs** (`CANEY_DESKTOP_LIFE_START=minimize`), **Linux** (Fedora 44, Arm64, sway 1.11 headless, release build of Flutter 3.52.0-0.2.pre), and the starts `window`, `none`, `early` and `refused` beside it.
  - Over X11, on an Xwayland in a window of its own with openbox 3.6.1: every point held. With `minimizeHides` the window's iconifying by `gtk_window_iconify`, which asks the window manager what its button does, hid it, and it came back at its size, maximised if it was; the
    app's own `minimize` stayed one, also with `show` at once; out of reach it stayed minimised and was hidden as the icon came. openbox marked the window (`WM_STATE`) after GTK first called it minimised. Without `gtk_window_deiconify` before it is shown, a window hidden while
    minimised did not come back. Not tried: a press on a title bar's button, a show desktop, another desktop.
  - Under i3 4.x with `workspace_layout tabbed`, a second Xwayland (`tabs`): behind another tab GTK called the window minimised, and it was left; so on another workspace and in the scratchpad. With the system's word alone for a minimise, another tab hid it. `window` and
    `none` there fail one point, "and shown", with and without what is said above: GTK goes on calling a window minimised that was shown after being minimised, as i3 minimises nothing.
  - Over Wayland nothing tells of a minimise, so nothing was hidden.
- **macOS 15.7.7 (x86_64, a virtual machine with no Metal, over the stand-in for it)**, `CANEY_DESKTOP_LIFE_START=minimize` with a main window made in Dart: the 18 points it had on macOS held; it leaves out the maximised window there, and did not yet look whether the window can be seen through. With real input (`=keys`; the machine's own pointer and keyboard): the title bar's yellow button, Cmd+M
  and Option+Cmd+M hid the window, each time it was tried; Cmd+H and Mission Control did not. F11 was pressed and nothing followed: whether it showed the desktop was not seen. The machine tells of a minimise up to 10 seconds after the window is in the
  Dock, and of a large window's up to 40, in a program of AppKit alone too: how long a window is seen in the Dock on a real Mac is not said by this. `orderOut` of a minimised window leaves it in the Dock, which is why it is brought out unseen first.
- **macOS 15.7.7 (as above), what follows a hide or a show of a minimised window at once**, 2026-12-28, the same start of the life check, which now has these orders and reads the window's alpha, and `macos_native/Orders.swift` (`check_macos.sh`), which calls `CaneyMainWindow` with real windows.
  - AppKit alone: a minimised window says `isMiniaturized` until `didDeminiaturize`, some 0.6 s after it was asked back. Asked twice (`deminiaturize` twice, or with `makeKeyAndOrderFront` or `orderFront`), it says once that the window is there and shows it once more some 2 s
    later, undoing an `orderOut` done meanwhile; asked once, the window stays as it was left. So caney asks once.
  - Hidden while minimised, then hidden again, or shown and hidden, or shown or raised from the Dock and hidden, all at once: the window stays away. Over the code before, it came back with `shown` false. What no Mac here does (AppKit done only after the 3 s patience, or never
    saying) is seen with a window that stands in for it, **not on a Mac that is slow in itself**.
  - The life check, 25 points: on Flutter 3.52.0-1.0.pre-438 all held; on 3.52.0-0.2.pre 24, `raised at once after the person's minimise` being left in the Dock, and all of its then 26 in the run before. Over the code before these mends 4 failed.
  - **A hide, show or raise that comes while macOS is still putting the window into the Dock can leave it there.** This is as AppKit does: in a program of AppKit alone, one `makeKeyAndOrderFront` 1.3 s after `miniaturize` left the window minimised 3 times in 10, and `deminiaturize` with it 6 times in 10.
- **Windows Server 2025, x86-64, a virtual machine**, a release build, `minimize.ps1` with real keys and the pointer: 19 cases held and none failed, as in `lib/src/windows/LIFE.md`. Every way that hides sends the window `SC_MINIMIZE`, Win+Down too; Win+D, Win+M, Win+Home, the app's own
  `minimize` and another program's `ShowWindow` send none. Raised by the tray's icon or a second start it was in front, by a notice it was on the screen and not in front. The script did not find the taskbar's button by its name: clicked by hand, it hid the window. A shake of another window
  did nothing there. `life.ps1` on the same machine: all seven starts passed. Not run: Windows 11, a second display, a lock while it is hidden.

## The tray

- **Linux** (Fedora 44, Arm64, sway 1.11 headless with swaybar, release build), `tray_linux.py --only tray`, over Wayland and X11, none failed: the icon is registered once and drawn in its colour, as looked for on a picture of the screen; a click of a virtual
  pointer raises the window with the focus; the menu's lines, those beside it too, as a program on the bus reads them; a line does what it says, after a new menu came as well; `update` changes the icon; with the bar gone the app says `noTray` within 4 seconds and its window
  is there, and a new bar gets the icon; Quit takes it away. As a session bus of its own ended, the app did its last work and ended with exit code 0 (`--only bus`). swaybar draws no menu, so **none was seen drawn**. That build looked for a panel that comes or goes on the same watcher every 10 seconds only; that it hears of one at once is seen in `test/tray_linux_test.dart` alone. Not tried: KDE, GNOME with its extension, waybar, XFCE, Cinnamon.
- **Windows Server 2025, x86-64, a virtual machine**, `tray.ps1` (a release build, the real tray, the pointer moved by the script): 6 runs of 23 checks, none failed (in 3 of 5 before, the script's click met nothing just as what is behind the arrow closed, and the app was not asked). Started with no window; the icon behind the arrow, by its name; a click brings the window up with the
  keyboard, and Windows names it as the one in front; closing hides it; the other button opens the menu, its words as written and of now each time, and a line does what it says; Escape closes it; a second start is handed over, and its window
  shown but not in front, as `raised` says, since a script in the background may not give the front; Explorer made to leave for good, and a hidden window was there minimised after 3 or 4 seconds; Explorer started, and the icon was there again and the window hidden; at Quit the last work of 10 seconds runs with the icon there, every line of its menu off
  but Quit; exit code 0, and the icon is gone.
  - By the machine's own mouse, another program in front, once each: started with no window, behind that program, and minimised, a click brought the window to the front. So no more than `raise` is needed there.
  - A real signing out (`shutdown /l`), once each: a last work of 3 seconds was done in full before the session went; one of 10 seconds began, and was cut off some 5 seconds after.
  - .NET's UI Automation gives the open menu with no lines; MSAA has all of them, with their names and what is off. No screen reader was run. Not tried: a taskbar at another side, a second display, another scale, dark, an app run as administrator.
- **Windows 11, Arm64: the real tray was never asked.** `test/tray_windows_test.dart` runs all but `Shell_NotifyIcon`, with real windows, messages and threads of the process's own.
- **macOS 15.7.7** (x86_64, a virtual machine with no Metal device), an earlier state of this, by hand: the plug-in compiled with no warning. A start with `--background` showed no window and took its place in the menu bar; the Dock's icon was
  there too, also while the window was hidden. A click brought the window up, in front; the other button opened the menu, its divider and the arrow of the menu beside it there, and a line did what it says. After Cmd+Q the icon was gone.
  **Not seen: the icon's picture**, a place of 38 points that looked empty, where that machine draws nothing through Metal. Not tried: the Quit of the menu and of the Dock, the lines of the menu beside it, a light and a dark bar, a menu open
  while `update` comes, VoiceOver. Not run together with the main window as it is now, above.
  Later: with the menu open the app hears a second start within 0.03 seconds; when the menu was opened from the button's own click it heard nothing until the menu closed. Quit from the menu ended it.
- **macOS 15.7.7** (as above), `macos_native/Orders.swift`, 2026-12-28, the real item in the menu bar, its button clicked by the check (`performClick`, **no pointer**): two clicks before the menu opens open it once; an answer that comes while it is open leaves no menu on the icon; an icon taken away before
  its menu opens opens none, and one taken away with its menu open closes it. Over the code before, each of the four failed.

## One running app

- **Windows 11, Arm64**, `one_app.ps1` (a release build, on a desktop that is never shown, nothing in the tray), 5 rounds, none failed: of 10 starts at once one is first and 9 are handed over with their words whole; a start made while the first does its last work (3
  seconds) is the next first, once that is done; after a kill the next start is first; one that is halted is said to hang, and answers again as it goes on. A program of low integrity that has the pipe's name first is not spoken to: the start says `otherRights`, and 0 bytes came. Such a program opens the first's pipe for nothing, neither to read nor to write, and a start is handed over beside it (3 rounds of the script as it is now). Whether the first then comes in front cannot be seen there.
- **Windows Server 2025, x86-64, a virtual machine**: the same script in an earlier state, 3 rounds, none failed. A first with administrator's rights and a start of the same person without, and the other way round, once each: `otherRights`, and a start of the first's own rights still reached it. So it was with a pipe of that name that another person made and opened to all: nothing was sent. A second start typed into Windows' own Run box, a terminal in front: the first's window came to the front with the keyboard, once.
- **Linux** (as above), `tray_linux.py --only one`, 5 rounds over Wayland and 5 over X11 with 8 starts at once: the same. The token a launcher gives a start reaches the first, and its window has the focus.
  - On a computer that did too much, 1 or 2 of the 8 starts were told `hung` wrongly in three runs. The times that `times-PID.txt` gives now showed two ways. The first had the place and then
    answered nothing for 9 seconds, busy with its first window; so a start gives one that is only starting until it is 30 seconds old. And the whole computer stood still for some 18 seconds, the asking start as well; so the patience is counted in tries, and the wait for the first's own word in short waits. In that
    run a start made while the first quit was not first within 20 seconds, once, in what may have been the same stillness: that was not shown.
    Since both: 2 runs with nothing beside them, 2 with 3 busy loops, and one where all of it had a fifth of one processor (`--quota 20`), 10 rounds each, none failed.
  - A lock file there that the starts may read and not write, as root leaves one: 8 starts at once, 150 times, over the place alone in a program of its own. One was first and 7 found it each time. Not tried with a real root.
  - In the first of those runs, 2026-12-26, sway's socket went away later, and every start after that ended with "cannot open display". Not explained, and not seen again.
- Not tried: a computer under full load since then, two sessions of one person at once, a sandbox (Flatpak, Snap), a home on a network.
- **macOS 15.7.7** (as above): a second start with `one "two words"` ended with exit code 7, its words arrived whole and the first's window came back in front. Started through `sudo` without `TMPDIR` it was `OneAppUnguarded` ("The folder for
  running programs is not there, or others may open it."), with it right. Not tried: an app's sandbox, starts at once, one that hangs.

## Keys that work in every program

- **Windows 11, Arm64**: `test/anywhere_keys_windows_test.dart` and `anywhere.ps1` (a release build, on a desktop that is never shown). `RegisterHotKey` gives Ctrl+Alt+Shift+F24, which no keyboard here has, and refuses it to a second one meanwhile: `taken`; it is
  free again once it is let go. The press was a `WM_HOTKEY` put into the queue of the thread, **never a key**: that holding it is one press, and that the app may then come to the front, is Windows' own word (`MOD_NOREPEAT`, the documentation of `SetForegroundWindow`).
  An app that ends at once (`AppExitType.required`) with its keys still its own ends with exit code 0.
- **Windows, x86-64**: the app was built and started, over ssh, where the session has no desktop and Windows gives no keys (error 1459): **no key was ever had there**. That such a refusal is `notHere` and not `taken`
  is in `test/anywhere_keys_windows_test.dart` over a stand-in.
- **Linux, X11** (Fedora 44, Arm64, Xwayland 24.1 in a headless sway 1.11, release build, told that its session is of X11), `tray_linux.py --only anywhere`, 3 runs, none failed: Ctrl+Alt+K of a virtual keyboard, held for 1.5 seconds, is heard once, twice each with no
  lock, Caps Lock, Num Lock and both, while a key held in a text there repeats; a second program is told `taken`. The keys were pressed while a window of X11 had the keyboard. Not tried: a real session of X11, another layout.
  - `test/anywhere_keys_x11_test.dart` there on an X server of its own (`--tests`), with keys pressed by XTEST: what is typed while the chord is held goes to the program in front and not to this one, two chords after another, and the keys are free
    as the app stops, as a hot restart ends the isolate that hears, and as the isolate that asked ends.
    Typed while the chord was held for 1.5 seconds, and so repeating, one or both letters were lost in 5 of 69 holds: X gives the app the whole keyboard at each repeat until it answers.
    With the keyboard kept until the letter is let go, none of the letters typed meanwhile arrived. With Ctrl and Alt let go first the letter alone repeats, and typed itself into the program in front until the app took it with fewer modifiers as well.
- **Linux, Wayland**: sway has no GlobalShortcuts portal, and the app says `notHere`. The portal itself is a stand-in on a bus of its own in `test/anywhere_keys_linux_test.dart`: **no real one was asked**, neither KDE's nor GNOME's.
- **macOS 15.7.7 (x86_64, a virtual machine with no Metal, over the stand-in for it)**, `CANEY_DESKTOP_ANYWHERE` with Ctrl+Alt+Shift+K on the machine's own keyboard, an American one, Finder in front: each of some 20 presses came once. Not tried: a chord that is taken, another layout, a key held down. The refusals are in
  `test/anywhere_keys_macos_test.dart`, over a stand-in for the plug-in.

## The quick window

- `test/quick_window_test.dart`, with a hidden build before layout, a resize and one view-focus event: a bare field, a `MaterialApp`
  and a `WidgetsApp` get their autofocus field. A later Navigator route gets its field with no new view-focus event. A kept window
  restores the last field, and a focus choice made by the contents is kept. The `MaterialApp` test app mode is for a run with real keys.
- **Windows 11, Arm64**, `anywhere.ps1` as above: 6 runs, none failed. The press opens it three times and the same press raises it where it has no keyboard: with no title and no border, over the others, in no list of windows, in the middle and a fifth down on the display the pointer is on, within a pixel, drawn to its edges, and never
  on the screen of the person. It grows downwards, its contents are new each time, and closed it is off the desktop. The app was told that nobody has the computer locked.
  Another window of the app takes over from it: `WM_ACTIVATE` tells the quick window so while Windows still names it the active one, and no more after the message, which is why it is judged a second time. Beside the stock runner's window
  the app has the same windows after a quick window as before the first. **That the runner's window then asks its `CloseGuard` was read in Flutter's engine and not seen**: on that desktop Windows has windows of its own in the app, also with no quick
  window, and the engine asks the last window of a process only.
  That desktop has no keyboard to give; the next line is of one that has.
- **Windows 11, Arm64**, `anywhere.ps1 -NoHotkeyMessage`: three starts, 39 passing checks, exit code 0 each. The shortcut calls the app
  directly. No quick window appeared before its opening, and none of the starts appeared on the shown desktop or got its keyboard.
- **Windows Server 2025, x86-64, a virtual machine**, a release build, real keys and the pointer, Notepad in front: some 25 openings, each with the keyboard and none behind. What is typed goes into it, Escape and a second press give Notepad the keyboard back, and the keys held for 3 seconds open it once.
  It goes on a click into Notepad, on the app's own window or its button in the taskbar, on Alt+Tab and on a lock. It opens with the app's main window closed, and over Chrome in full screen, which has the keyboard again after it.
  A letter typed 0.03 seconds after the keys went to Notepad, each of six typed after 0.06 to 0.5 seconds into the quick window. Of letters typed soon after Escape some are in neither window: 5 of 5 after about 0.08 seconds, 1 of 7 after 0.03 to 0.5 seconds.
  Beside the stock runner's window the first click on its X asks the `CloseGuard`, before any quick window and after one. Not tried: a window of an administrator's in front, a game with the screen to itself, two displays.
- **Linux** (as above), `tray_linux.py --only anywhere`, 3 runs over Wayland and X11, none failed, 75 checks each. It opens with the focus, floating, 640 by 60, and drawn; what is typed goes into it, and it is empty the next time; it grows; Escape closes it, and the window before has
  the focus; it goes as another window gets it; it opens and closes with the app's main window hidden, and the app goes on. On X11 a second press of the keys closes it, and it stays closed.
  - Its place: sway puts it into the middle of the screen, over X11 too, whatever it asks for. On an X server with no window manager (Xwayland, 1000 by 700) it is in the middle and a fifth down, within a pixel, and grows downwards. Not tried: a window manager of X11, two displays, a
    scale, GNOME and KDE.
  - **The process may be ended by a signal after `main` returned** (Wayland, Mesa's software drawing; exit code -6 or -11), with all work done: Flutter's raster thread goes on drawing (`eglSwapBuffers`) while `exit` takes the libraries down. After a quick window was
    used it was 19 of 53 ends while its hidden window was still there, and 3 of 67 with that window destroyed before the end; with no quick window 1 of 24, and with a plain second window 1 of 60.
    Since the process ends as C's `exit` begins (`lib/src/windows/linux_exit.dart`): none of 60 with the main window alone and none of 40 after a quick window, whose hidden window is still there, against 13 of 40 of the same app without it.
    There (glibc 2.43) `fflush(NULL)`, `fcloseall` and C's `exit` itself never return while another thread waits for a line of the standard input.
    An app that calls `exitApplication(AppExitType.required)` itself has Flutter's end as it was. Not tried: a real graphics card.
  - Opened as the app starts, before the app's main window had come, it often lost the keyboard to that window and went, and `open` answered `behind`.
- **macOS 15.7.7 (x86_64, a virtual machine with no Metal, over the stand-in for it)**, opened by the key as above with Finder in front, 9 times: it is over the others, in the middle and a fifth down, has the keyboard, what is typed goes into it, and it is empty the next time. Escape closes it, and Finder is in front again; so does a second press.
  It goes on a click on the desktop, on the app's own window, and as Spotlight opens. Not tried: a program in full screen, a lock, a sleep, two displays, Stage Manager.
- **macOS 15.7.7** (as above), `macos_native/Orders.swift`, 2026-12-28, Finder put in front: a quick window opened from another, as that one is closed giving the keyboard back, has the keyboard and keeps it, and closed in its turn Finder is in front again. Over the code before, the app stayed in front.

## The start at sign-in

- **Windows 11, Arm64**: `test/login_start_windows_test.dart` and `anywhere.ps1`, in registry keys of their own that no sign-in reads. **No real entry was made, and nobody signed in**; what the Task Manager writes was written by the test.
- **Windows Server 2025, x86-64, a virtual machine**: turned on, the app is in the Task Manager's list of start-up apps; turned off there, `status` and `turnOn` say `offByPerson`; turned on there again, a person signed out and in and the app ran, with `begun` true. Turned off, its entry is gone.
- **Linux**: `test/login_start_test.dart`, in a folder of its own. No desktop read the entry.
- **macOS 15.7.7** (as above): `off`, turned on `on`, turned off `off`, each read again. **Nobody signed in**, so neither the start nor what `begun` says of it was seen.

## Size and place

- **Linux**, `check_linux.sh --only places` (the test app with `CANEY_DESKTOP_PLACES`; 37 checks a run with `--wm`, 5 runs), on Fedora 44 (Arm64): the main window made in Dart and an opened one. In a headless sway 1.11 on
  Wayland both open in the sizes asked for, a size given by sway is in the store as the app ends, and three more starts open in it to the pixel, with nothing written over; no place is
  kept. On an X server with no window manager (Xwayland 24.1 in a window of its own): the same, and the place as well, to the pixel; windows left on a display that is not there come whole
  into the one that is, and what was kept stays. Under openbox 3.6 there (`--wm`) the same again, and a window that was maximised opens maximised and keeps the size and place it goes back to. The main window's closing ends the app with exit code 0 while nothing else happens in it.
- **macOS** 15.7.7 (x86_64, a virtual machine with no Metal, one display of 1920 by 1200), `check_macos.sh --only places` (19 checks a run of nine starts, 5 runs): the
  same two windows, sized, zoomed and closed by the app's own runner through AppKit (`setContentSize`, `performZoom`, `performClose`), open again in their sizes, and the zoomed one zoomed; zoomed
  back it has the size from before. No place was kept there yet. Not seen: a person's hand on the window, tiling (macOS 15's halves of the screen), two displays, Cmd+Q, a Mac with Metal.
- **Windows Server 2025** (x86-64, a virtual machine, one display of 1280 by 800), `places.ps1` (9 checks, one run): the main window made in Dart and an opened one, moved and sized by their handles, open three times in the same place and size,
  to the pixel, with nothing written over; a maximised one opens maximised and keeps the size and place it goes back to; windows left on a display that is gone come whole into sight. The rules over stand-ins: `test/window_places_test.dart`.
  Not run: a second display of another scale, which the script takes the windows to where there is one, and Arm64.
- **The icon** on Windows Server 2025 (x86-64, a virtual machine), with an icon 101 whose every size had a colour of its own: a main window made in Dart and the stock runner's show the app's own, alike. At 100 % the title bar has the 16 px
  picture as it is, the taskbar and Alt+Tab the 32 px one made smaller (to 24 and 16); at 150 % the title bar has the 24 px one as it is, the taskbar and Alt+Tab the 48 px one made smaller (to 36 and 24).
  When the scale changes to 125 % under an open window its title bar has the 16 px one made larger (to 20), until the app starts again.
- **macOS** 15 (x86_64, a virtual machine with no Metal, one display of 1920 by 1200 at 1.0), 2026-12-30, one run of each. `check_macos.sh --only place`, no point
  failed: a window opens at the place asked for to the point and is there, not yet shown, as its contents are first built; `setPlace` moves it, restores a zoomed one
  and moves it at once, answers false for a minimised, full screen or closed one, and brings a place out of reach into the work area; a move alone draws no frame
  inside the call, a move with another size one; a window made to fill the work area is taken for a zoomed one; the windows of last time open again after `quitApp`,
  a close of the main window and a kill, in their places, the zoomed one zoomed. `--only places`, 22 points held, none failed: the sizes and places of both windows are
  kept through the starts, zoomed and back, and the main window left hanging with its top at 915, the work area ending at 1115, opens at 447, inside it, with the
  store keeping 915. AppKit brings such a window in as it shows it, which is why a window's corner is read again once it is on the screen.
- **Windows 11** (Arm64, one display of 3270 by 2180 at 200 %, Flutter 3.52 e54f9a8d5d, release build), `place.ps1` on a desktop never shown, one run, with the runner's main window and with one made in
  Dart, no point failed. A window opens at the place asked for to the pixel, and is there, not yet shown, as its contents are first built. `setPlace` moves it, restores a maximised one first, answers false for a
  minimised, full screen or closed one, and brings a place out of reach into the work area; asked in a frame it answers true with the window still where it was, and moves it after. **A move alone draws no frame
  inside the call; a move with another size draws one.** Then seven starts: two windows left open by `quitApp`, by a `WM_CLOSE` to the main window and by ending the process at once each open again at the next
  start, where and in the state they were, and a closed one does not. Not measured: two displays, or two scales; a move onto another scale is by the engine's source alone (`WM_DPICHANGED`, then a new size).
- **Linux** (Debian 13, sway 1.10 headless with Xwayland, openbox 3.6, one display of 1600x1000 at 1.0, the software renderer), `check_linux.sh --only place`, one run, on Wayland and on X11, the X11 app
  alone and under openbox, with the runner's main window and with one made in Dart, no point failed. **X11** opens and moves a window to the pixel; asked in a frame, `setPlace` answers true with the
  window still where it was, and moves it after; no frame is drawn inside a move, alone or with another size; under openbox a maximised window is restored and moved, and a minimised or full screen one
  answers false. **Wayland** opens the window and `setPlace` answers false. The windows of last time open again after `quitApp`, after a close of the main window by the window manager and after a kill:
  their places on X11, and under openbox the maximised one maximised. `--only places` passed in the same run. On X11 with `GDK_SCALE=2` under openbox, one start of the app alone: every point held in
  GTK's logical pixels.
- **The title bar on X11** (the same system, 2026-12-30), `check_linux.sh --only place` with the point "with its title bar in the work area too", which asks GDK
  where a window brought back into a work area of 1600x1000 ends: without the window manager's frame counted it ended at 1025 under openbox, with the runner's main
  window and with one made in Dart; counted, at 1000, also with no window manager and with `GDK_SCALE=2`. `--only place` and `--only places` had no point failed.
- **Displays that come and go on X11** (Debian 13, sway 1.10 headless with Xwayland, 2026-12-30, one run): two outputs of 1280 by 720 at 1.0, unplugged and
  plugged under a running app of one window made for this. Moved to each output, the window was given that output's work area for the display Flutter said it
  was on, 7 times of 7, the engine's displays 2 and 3 at GDK's places 0 and 1 among them.
- Not measured: a maximised window on Wayland (sway maximises none), X11 with another window manager, two displays of different sizes or scales.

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

- Fedora 44, arm64, sway 1.11 headless, Mesa 26.2.5 drawing with the processor (`llvmpipe`), release builds. "Hung" is a deadlock of Flutter's engine (flutter/flutter#196945, mended in 3.52.0-0.1.pre), known by the
  stacks of the app's threads. **A plain Flutter app, without caney**, on Wayland:

  | The app's window | Flutter 3.51.0-1.0.pre-291 | the same, `FLUTTER_LINUX_RENDERER=software` | Flutter 3.52.0-0.2.pre |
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
  6 runs of 120 checks on Flutter 3.51.0-1.0.pre-291, none failed; the engine hung in 6 of the 18 starts with the default renderer and in none of
  the 12 with the software one. The script counts such a start, says so, and makes
  another. On Flutter 3.52.0-0.2.pre, Wayland alone, 8 runs: no hang in the 16 starts with the default renderer; one check failed, a frame that came late, for which the script now waits up to 15 seconds.
- Under Xwayland a press in a tiled window came at another point than where it was made, in a GTK program without Flutter too, so there the script asks the main window only whether it
  heard one, and the second nothing about presses and keys.
- Not tried: a computer with a graphics card, a compositor other than sway, a screen of another scale while tiled.

## Notices when no window is looked at

- `test/attended_test.dart`, with foreground ownership supplied by the test: another process in front makes the app unattended even
  while Flutter is resumed. A missing foreground window keeps the answer. A window of the app's process withdraws the notice within
  one poll, even while Flutter is inactive. This check uses a stand-in notice centre.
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
  drawn.
- **Windows Server 2025, x86-64, a virtual machine**, `notify.ps1 -ByHand` (release, one run): 88 checks, none failed, with ten clicks of the machine's own mouse, five for each kind of main window. With the window minimized, behind
  a smaller window of another program, behind a maximised one, and minimized behind that, the click gave the id and brought the window over the other program. The window did not have the keyboard after any of
  them. Run again with the main window made in Dart and what each click asked written down (44 checks, none failed): `SetForegroundWindow` was refused, and the window in front was that of Windows' notices (class `Windows.UI.Core.CoreWindow`) before and after.
  - **The person gone on to the other program while the app was busy for 15 s**, 14 runs with the main window made in Dart: in 9 that program stayed in front and the app's window behind it. In 4 Windows granted `SetForegroundWindow`, so the app had the front
    and the keyboard; in each of these the notice had been clicked some 5 s after it came. In 1 Windows said that its own notice was in front, and caney raised the window; what the person's second click had done then was not recorded, and it did not come again.
  - A COM activator (`CustomActivator`, tried in a small program of its own) is refused the foreground as well, 4 of 4 clicks. An old notice of an app that has ended opens nothing, with the value alone.
  - UI Automation finds no banner there although one is drawn; the click of `notify.ps1` without `-ByHand` is then made through the proxy, and passes.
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

## Android

- **Measured on Waydroid** (Android 13, arm64, a container on Fedora 44) with an app of `caney create --platforms android`, Flutter c0205700, windowing on, a release build for arm and arm64, and keys
  sent with `adb shell input keyevent`. It starts in 1.3 to 2.7 s, Impeller on Vulkan, with nothing in the log from Flutter or the app as an error; 233 MB (PSS). Back at the first screen goes to the
  launcher, and the process is the same when the app is opened again. At 1920 by 1080 with a density of 2 (960 wide, a television's size) it has the narrow rail and the list beside its detail.
- **Android's own focus frame**: with the first arrow a green line around the whole view, which stays. With `android:defaultFocusHighlightEnabled` false in the theme the same keys draw none.
- **32-bit ARM was built and not run**: the APK has `libflutter.so` and `libapp.so` for `armeabi-v7a` and `arm64-v8a`, and there is no 32-bit device here.
- Not tried: a television, a finger, the clipboard, dialogs, the keyboard on the screen, text at 200 %, TalkBack.

## Keeping the screen on, on macOS

macOS 15.7.7 (x86_64, a virtual machine), `flutter test test/keep_awake_macos_test.dart`, 2026-12-27: while `KeepAwake` holds, `pmset -g assertions` lists `PreventUserIdleDisplaySleep` of the
process with the reason, and after `release` it is gone. `pmset` prints a letter outside ASCII in the reason wrong. Not seen: a screen that would have gone dark.
The same held on 2026-12-28 with Flutter 3.52.0-0.2.pre and 3.52.0-1.0.pre-438.

## A newer Flutter on macOS

macOS 15.7.7 (x86_64, a virtual machine with no Metal, over the stand-in for it), 2026-12-28: Flutter 3.52.0-1.0.pre-438 (commit `1077695f12`, engine `2ebd4b405d`) beside 3.51.0-1.0.pre-291, the same sources on both.

- `flutter analyze` found nothing, and `flutter test` had 3208 passed and 27 skipped, on each.
- The test app built. `check_macos.sh --shown --runs 2`, `--only fullscreen`, `--only places` and `--only clipboard`: none failed, on either; 128 native points, 19 of the places and 25 of the clipboard on both, and on the newer one 86 of the app in each run and 54 in full screen.
- That Flutter says that a later one will require a Mac of Apple silicon to build apps.
- Safari, with the page built on the newer one: `tool/browser_test/MEASURED.md`.
