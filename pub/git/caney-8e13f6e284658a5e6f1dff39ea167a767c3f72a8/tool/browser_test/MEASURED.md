# What was measured in browsers

Each script here says how to run it. What a part does is in its own `AGENTS.md`; this is what was seen, where, and what was not.

## The page's address

- Measured with `tool/browser_test/address.mjs` (the test app's address page; 13 cases) in Chrome 159, Edge 159 and Firefox 162.0,
  headless: a link into the app, navigation, replacement, back, forward, a hash typed, a reload with the router's state beside another
  script's, the path strategy under `/some/prefix/` with a reload, a navigation made in a pop-up, and the page in one view. Back, forward,
  reload and the address typed are the driver's (`Page.navigateToHistoryEntry`, `browsingContext.traverseHistory`); clicks are the
  browser's own pointer input. Not measured: Safari.

## Addresses that follow the screen

- `screens.mjs` (the test app with `window.caneyScreens` set; 50 cases) in Chrome 159.0.8154, Edge 159.0.4402 and Firefox 162.0.2, headless on Windows 11 (Arm64), release build, served under
  `/some/prefix/`: all 50 pass in Firefox, and 49 in Chrome and Edge, whose driver has no command that duplicates a tab. `PageStack` in a page of views and in a page of one view, fourteen cases each: a push and the app's back, the browser's back and forward, two backs of the browser at once, two of the
  app at once, a reload in the middle and then back, an address written another way than the app writes it, ten quick pushes, a page with an address in a dialog, a typed address and the app's back to what it was typed over, an entry replaced in place by `location.replace` and by a link to the address shown, a script's `pushState`, an entry whose state a script cleared, the browser's back from a page that refuses to be left. In a page of views alone: Back held down
  (`history.back()` eight times, 33 ms apart), a new foot, a filter that changes the address, `history.state`, the keys `GoBack` and `BrowserBack`, the path strategy with a reload, a reload
  and then the browser's back twice, pages in a circle, 56 pushes with no press by a person and back to the start, the same and then 40 entries back, one more page and the app's back to what the history dropped, the app's back and `history.back()` in one turn, a tab closed and restored, a tab duplicated. `ScreenAddress`: channels passed and watched, ten passed quickly, a dialog with an address, two channels and a Back that goes home, the Back of a watched
  channel with a `PopScope` (the app's and the browser's), and an entry under that says nothing of the app's with another document before it.
- A tab is restored by the driver: Chrome and Edge are closed and started again on their profile with `--restore-last-session`, Firefox is asked to undo the closing (`SessionStore.undoCloseTab`). Firefox also duplicates one (`gBrowser.duplicateTab`).
- The same cases once with `window.navigation` hidden in Chrome, as a browser without the Navigation API: 47 pass. The app's back and `history.back()` in one turn go two entries, out of the app. The restored tab's
  case does not measure it: the restored page had the API again, its entries written without.
- In a tab Chrome restored from the session before, `navigation.traverseTo` rejects (`InvalidStateError`, "Invalid key") the key of an entry `navigation.entries()` lists; `history.go` goes there, and is what
  caney does then. Firefox takes the key.
- Firefox 162 goes on listing in `navigation.entries()`, first, what its history of 50 has dropped (61 listed, `history.length` 50), and `traverseTo` rejects (`InvalidStateError`) a key of one. caney leaves out
  as many as are listed beyond `history.length`. After the address shown is loaded again by its path, Firefox lists one more too, so the first entry is left out then, and a back of the app's takes the place of the
  entry and does not go back to it.
- Where the app takes a step of the browser's back at once (a page that refuses), Firefox's `browsingContext.traverseHistory` may time out waiting for the entry: the cases read the page instead.
- Without the Navigation API a history does not say what an entry lies over: the app knows an entry was added over the one shown by `history.length` having grown. In a page of one view the engine writes after the call, so the length is
  read once it has answered `selectMultiEntryHistory`, which it takes in its turn.
- Flutter's own provider gives no `state` at the start: with it alone, after a reload in a page of one view, a back in the app replaces the entry and does not go back. `pageRouteInformationProvider` gives the entry's state at the start.
- An address is written before the frame that gives the app's `Navigator` the new page: a pop made in between, by a script, pops the page that was on top before.
- The remote's keys are events the script makes, which the page cancels (`defaultPrevented`). Not measured: a television's browser, whether it sends those keys and whether cancelling them stops its own Back; a
  person's clicks on the browser's buttons (the driver's `Page.navigateToHistoryEntry` and `browsingContext.traverseHistory` stand for them); Safari; a phone's browser and its back gesture.
- `address.mjs` with these changes: 13 of 13 in all three.

## Shortcuts in a release build

- `tool/browser_test/shortcuts.mjs` (the test app opened with `?shortcuts`; 7 cases) in Chrome, Edge and Firefox, headless on Windows 11
  (Arm64). With chords told apart by `debugDescribeKeys`, which is empty in a release build, 5 of the 7 fail in Chrome: of the shortcuts
  bound together one is left, and `takenBy` says a free chord is taken. Not measured: Safari, a Mac's Command chords.

## A window that asks before it closes

- Measured with `tool/browser_test/close_guard.mjs` (the test app opened with `?guard`; 5 cases) in Chrome 159, Edge 159 and Firefox 162, headless: the browser's question comes for a window that holds something, which
  stays or goes as it is answered; not for one that holds nothing, nor when the app closes it; and for the page, for what it or a window of it holds. The close is the driver's, made to ask as for a person.

## Size and place

- `places.mjs` (the test app with `?places`; 5 cases, twice), headless on Windows 11 (Arm64): in Firefox 162 a pop-up sized with `resizeTo` is kept, opens again in that size twice and after a
  reload, another kind opens in the size asked for, and one nobody sized keeps nothing. Chrome 159 and Edge 159 give every headless window a size of their own: the size the browser gave
  the window over the DevTools protocol is kept, and what the page then asks `window.open` for is that size.
- `placed.mjs` (the test app with `?placed`; 7 cases: a pop-up at the place asked for, moved, a place out of reach, and the windows of last time offered after a reload and opened by one click and
  the next). On Debian 13, on an X server of its own (1600x1000) under openbox: 7 of 7 in Chromium 156, each pop-up at the place asked, to the pixel. That browser, driven, gives a pop-up a size of
  its own whatever is asked (`places.mjs` passed there on what was asked, 5 of 5), so no size on a screen was measured. Firefox 162 headless on Windows 11 (Arm64): 7 of 7. Chrome 159 and Edge 159
  headless there put every window at 0,0: the four cases of reopening pass, the three of places cannot be judged.
- Not measured: a Chrome or Edge window on a screen opening in the size kept, a browser a person drives, Safari, a second display, a pop-up the person maximised (a page is not told: it is kept as a
  large one).

## Links

- Measured with `tool/browser_test/tabs.mjs` (the test app opened with `?tabs`; 6 cases) in Chrome 159, Edge 159 and Firefox 162, headless on Windows, where the browser asks for its menu as the button
  is let go: the right button on a tab, a link and a row in a `MenuArea`, Shift+F10 there (the menu key in Chrome and Edge alone), a window from a tab's menu, a tab dragged and one closed by the middle button, a link in a new tab at its route. Not measured: macOS and Linux, where it
  is asked for as the button goes down.

## A terminal

- Measured with `tool/browser_test/terminal.mjs` (the test app opened with `?terminal`; 13 cases in the page, in a pop-up beside it and in the page again, without and with semantics: 78) in Chrome 159,
  Edge 159 and Firefox 162, headless on Windows 11 (Arm64): letters, Enter, an input method's text once it is chosen, pastes with the clipboard's read permission denied, the question about lines, copies
  by key and by a program, a key held (also on a button that gives the keyboard back), an app's key, the menu, the search, the text's size by keys the browser zooms with, a link opened in a tab from the menu, and a terminal that takes no input. The other
  terminal got nothing of it each time. Keys and clicks are the browser's own input, the clipboard is the headless browser's own, and a composition is the driver's.
- With semantics on Flutter types only into a field of the semantics tree, and its engine hears no composition there: without the terminal's own field and `composing_web.dart` an input method's text
  was lost, or typed before it was chosen. A node of text over that field takes the click and with it the keyboard: the lines a screen reader reads let clicks through.
- The compiled page has nothing of `xterm2` outside the late library's part file (345 KB uncompressed, 3.1 MB for the rest).
- Not measured: Safari, a phone, a person's keyboard, input method or screen reader.

## A table of rows

- Measured with `tool/browser_test/item_table.mjs` (the test app opened with `?table`; 9 cases, a `SegmentedChoice` and a `CommandLine` in the same page) in Chrome 159, Edge 159
  and Firefox 162, headless: the thumb of the scroll bar pulled through 100,000 rows of several heights and back in 80 steps builds at most 46 rows a step and shows the rows of the pointer's place, a command's copy button has its name and "Copied" is announced, the right button and Shift+F10 open a row's menu and no menu of the browser's, the middle button opens the tab from the click, the keyboard's row is in view, and with semantics on `document.activeElement` is that row's element. Not measured:
  Safari, a touch screen, a person's screen reader.

## A tree

- Measured with `tool/browser_test/item_tree.mjs` (the test app opened with `?tree`; 11 cases) in Chrome 159, Edge 159 and Firefox 162, headless: a folder that is asked for, empty and failed, the keys, typing,
  a double press, a row dragged out, the filter; with semantics on the computed role `list` with its name, `button` with "src/, level 1, 1 of 5, closed", `aria-expanded` of the arrows, `aria-current`
  of the row chosen, no stop without a name, and `document.activeElement` is the keyboard's row. In a release build children without an end stop at 500 levels and the page goes on.
- The longest frame's own time (`FrameTiming.buildDuration`), three rounds each, one busy Windows ARM64 computer, release build: an arrow key 2 to 4 ms with 200 rows and with 50,000. Opening or closing a folder
  of two: Chrome 11 to 16 ms with 200 rows open, 18 to 37 with 50,000; Firefox 20 to 41 and 50 to 118. A letter of the filter: Chrome 3 to 21 ms with 200 items, 14 to 36 with 50,000;
  Firefox 8 to 69 and 52 to 136. So over 50,000 items a letter takes more than a frame.
- Not measured: Safari, a touch screen, a person's screen reader.

## Text selected and copied

- Measured with `tool/browser_test/copy.mjs` (the test app opened with `?copy`; 9 cases) in Chrome 159, Edge 159 and Firefox 162, headless on Windows 11 (Arm64): a drag over words of a section, a dialog and a
  panel out in a window, then Ctrl+C; Ctrl+A in the part last pressed; a button and a row that take their press; a field that keeps its caret and copies its own; a right press on selected words, on a `MenuArea`'s too;
  no element of the page made for a selection. Clicks and keys are the browser's own input; `writeText` is a stand-in and each `copy` event is cancelled, so the computer's clipboard is not touched.
- Firefox on Windows reads a selection out of the page with that system's line ends.
- Not measured: Safari, a phone's browser, a touch screen, a person's screen reader, the browser's own Copy chosen from its menu.

## Frame and panels

- Measured with `tool/browser_test/shell_frame.mjs` (the test app opened with `?shell`; 8 cases) in Chrome 159, Edge 159 and Firefox 162.0 on Windows,
  headless: the panel's menu sends it out to a pop-up in the click, the page gives its room back, typing reaches the panel's field in the pop-up,
  the pop-up's own button and the driver closing the pop-up each bring the panel back beside the main view, and typing reaches it there; what was typed goes out and
  comes back with it. With semantics turned on by a click on the engine's placeholder, Tab reaches the selected rail entry and Down and Up the next
  and back, and `document.activeElement` is that entry's element each time. Clicks, keys and
  typing are the browser's own input. Not measured: Safari, a person closing the window by its title bar (the driver closes it).

## Files and links

- **Measured** with `tool/browser_test/window_files.mjs` (81 cases in Chrome 159 and Edge 159; 75 in Firefox 162.0.2, 6 not measurable), each in the page
  and in an undocked window, the app drawn by `tool/browser_test/app` with `?files`. What is the browser's own and what the test makes:
  over the DevTools protocol the drop is the browser's own drag input (`Input.dispatchDragEvent`); over WebDriver BiDi there is none, so the
  test makes `dragenter`, `dragover` and `drop` events with a `DataTransfer` that holds the files, which is weaker (a browser opens nothing for
  such events, so "the file does not open" is read from the events' `defaultPrevented`, and the drop effect from the drag's data). Every paste is an
  event made by the test, and the chooser's cancel over the DevTools protocol is a `cancel` event made by the test. Firefox cancels the input as
  WebDriver takes its dialog, before the driver sets the files, so a chosen file cannot be told from a cancel there: the four "chosen" cases, and the two of a clipboard refused by a setting its driver cannot make, are
  not measurable, and "called later" is measured by the chooser opening. Clicks are the browser's own pointer input. Not measured: a real
  clipboard in Chromium and Firefox (a person's paste of a picture), a real drag from the operating system into Firefox, a page in a frame.
  In Safari 18.6 on macOS 15.7, by hand-written calls to its driver, from the page and from a window: `openLink` and `openLinkWhen` open the
  tab, whose page has no `opener`; a file on the system clipboard pasted with Cmd+V reaches the area, also when the clipboard holds the
  file's name as text beside it, which Safari leaves out of the paste. Not measured there: drops, `pickFiles`, `saveFile`.
- **A file copied on a Mac** (`tool/browser_test/mac_paste.mjs`, 12 cases, the page and a pop-up, macOS 15.7 on x86_64): Finder puts a file's name on the
  clipboard as text beside the file. Chrome for Testing 159.0.8154.112, Firefox 162.0.2 and Safari 18.6, each with windows on the screen, leave that text out: the paste
  event's `types` are `["Files"]`, its one item is `file text/plain` and `getData("text/plain")` is empty, so the file is given and the field gets
  nothing, with a name of accents written either way and with `alsoWithText` too. Of two files copied Chrome and Safari give both,
  Firefox the first alone. Text alone is the field's. The key is the driver's Cmd+V (over the DevTools protocol with the `paste` command a Mac's menu
  gives) and the event the browser's own (`isTrusted`). The clipboard is the system's, filled by the script with an item for each file, its address and its name as
  text: Finder itself was not driven, since macOS asks the person first.

## The clipboard of every kind

- `tool/browser_test/clipboard.mjs`, on Linux (Fedora 44, Arm64) with no display, so that no person's clipboard is there: Chromium 156 and Firefox 162, 3 runs each, none failed, from the page and
  from a window: text, HTML and a picture written and read back; files, and contents fetched at the paste, said to be unavailable; with `fetchNow` fetched once, as they are written, one that gives nothing left out and the others there; and in Chromium
  a change made past caney, by a script of the page, told with its kinds, the app's own not told as another's.
  A write that waits for its contents gives way to a later one: Firefox refuses the older by itself, Chromium let it take the later one's place until caney refused it.
- Not run: Safari, Edge, and any browser on Windows or macOS. A headless Chrome or Edge, and a headless Firefox on Windows, keep a clipboard of their own (read in their sources: `HeadlessClipboard`); of Firefox on macOS it was not looked up. Not seen: a change by another program.
- **The question a browser asks before a read**, by `clipboardText` and `readClipboard`, from the page and from a window, of text copied by a page of another origin:
  - Firefox opens a "Paste" of its own at the pointer, which can be pressed after about a second. Pressed, the text is there 40 to 60 ms later, also after 8 s. Closed, the read is refused within 90 ms, and the next press asks again. Left alone it stays
    open: the read ends at its time, and a press on it afterwards gives the app nothing. With windows on a screen (sway) a click beside it or on the app's own button closes it, and that click does nothing else.
  - Chromium without a screen refuses at once where it would ask. With one it shows a bubble with "Block" and "Allow" that stays until it is answered.
  - `clipboardFiles` had no end of its own while the question was open; that was shown with a stand-in for the browser's clipboard (`test/clipboard_web_test.dart`), not in a browser.
  - Six runs of the script in Firefox: five without a fault here; in one, on a computer that stood still for want of memory, the question was not seen once within 15 s. Closed and pressed, it was asked for 7 times more in each of the four ways without a fault.
  - Not measured: the Escape key on Firefox's question, Edge, Safari.

## A secret shown and copied

- `tool/browser_test/secret.mjs` (the test app opened with `?secret`), on Linux (Fedora 44, Arm64) with no display and the browser's own clipboard, from the page and from a window: Chromium 156 (18 cases, 1 run) and
  Firefox 162 (19 cases, 1 run), none failed. Chromium clears in time; Firefox clears by the button alone. Another page copied and the first was in front again at once, 60 times in Chromium: what it copied was there each time. On Windows 11 (Arm64) with a
  stand-in for the clipboard, so that nobody's is touched: Chrome 159, Edge 159 and Firefox 162, 10 cases, 1 run each, none failed.
- A field (`SecretField`), in the same script on Windows 11 (Arm64) with the stand-in: Chrome 159, Edge 159 and Firefox 162, 21 cases, 1 run each, none failed. In the page and in a window, with semantics and without: Ctrl+C, Ctrl+Insert and the browser's copy command copy, Ctrl+X and
  Shift+Delete cut, a refused cut leaves the text, dots are not copied, and the browser makes no copy of its own. A press counted at the write in each.
  - The engine leaves the `<input>` of a field that is revealed as it is typed in at `type="password"`, of which Chrome and Edge send no `copy` event: `SecretField` puts it right before the key or the browser's menu acts.
  - The button in the field that reveals it, with semantics on (Flutter 3.51.0-1.0.pre-291): 20 presses of a mouse, a touch, a screen reader's click and Tab with Enter and Space, in a window and in the page, 8 cases, 1 run each in the same three browsers, none failed. The typing is in the field
    after every press but the keyboard's, which leaves the focus on the button. Without caney's hook each of the 20 presses failed, in the window and in the page, in all three, by an error of the engine's ("Null check operator used on a null value", 8, 7 and 1 times in the window's 20) or by
    the typing gone from the field; a touch lost it too, and in the page the screen reader's click. A plain `TextField` does the same: the press takes the browser's focus, the engine's `blur` listener lets go of the field's element (`semantics/text_field.dart`, `_detachElement`), and the
    `TextInput.updateConfig` that reveals it then finds none (`text_editing/text_editing.dart`, `applyConfiguration`). A click at whole coordinates makes the engine focus the button itself (`platform_dispatcher.dart`, `_isLikelyAssistiveTechnologyActivation`).
  - Not measured: the browser's own menu pressed by a person, a screen reader itself (its click is the script's), Safari, browsers on phones, the primary selection on Linux.
- Why a window that was left clears nothing: with an earlier rule, by which `clipboardchange` told of others' copies, Chromium 156 was silent about one three times in some fifteen returns made at once, and it was cleared. Without caney, in a page of nothing else,
  it told of 248 of 248. Why is not known.
- What a page may write: in Chromium one in front at any time, pressed or not, and one behind never (`NotAllowedError`); in Firefox only just after a press, one behind too. An empty text empties both.
- Not measured: Safari, the clipboard of Windows or macOS in a browser, a clipboard manager, a browser's own history of copies.

## Keys and pointer

- Measured with `tool/browser_test/input.mjs` (the test app opened with `?input`), headless on Windows, in the page and in a window of the app: Chrome 159 and Edge 159, 26 cases
  each; Firefox 162, 18 (it has no keyboard lock).
  - **Keys** (Chrome, Edge): asked for outside full screen they are `needsFullScreen`; in the full screen of the view's own document `held`, given back as the focus leaves, by the way
    out and as the window closes. Alt+Tab and Escape came to the app and full screen stayed. **F11 did not come**, though the lock was granted: it left full screen. After the way out
    the chord's own Escape left full screen too. Firefox: `unavailable`.
  - **Lock**: `document.pointerLockElement` is the view's `flutter-view`, in the view's document and not in the other. It ends by the way out, by the browser, as the focus leaves and
    as the window closes. In Chrome and Edge the motions told are the driver's to the pixel. In Firefox motions are told, but not how far was checked: the driver moves to
    places, and Firefox recentres a locked pointer between them. Chromium refused a new lock right after an Escape; after 1.5 s it gave one.
  - **Picture**: the CSS cursor of the view's `flutter-view` is the picture, with its hot spot, density and one pixel's colour and transparency; one larger than 128 logical pixels hides
    the pointer. What the screen then shows was not seen.
- The keys are the driver's, given to the browser and never to an operating system. Not seen: Alt+Tab or the Windows key kept from a system, the browser's own notices about full screen and
  the pointer, Escape held, a person's mouse, Safari, browsers on macOS and Linux.

## Whether the person is there

- `tool/browser_test/person_here.mjs` (the test app opened with `?person`), headless on Windows 11 (Arm64): Chrome 159, Edge 159 and Firefox 162, 12 cases each, none failed. In the page and in a window of the
  app the time grows and a motion, a press and a key end it; a pointer that rests and a key event of a script do not. Away is told once after its time, a page behind another tab included, and back at a
  touch. With the page's clock put forward an hour the first touch tells it before the timer does. In all three a pointer locked with `requestPointerLock`
  kept its `screenX` and `screenY` while `movementX` and `movementY` told the motion, and was heard.
- Not measured: Safari, a phone, a computer that slept under an open page, a page the browser froze.

## Notices when no window is looked at

- Measured with `tool/browser_test/notify.mjs` (the test app opened with `?notify`; 17 cases) in Chrome 159, Edge 159 and Firefox 162.0,
  headless, each in a profile of the run's own with the permission set through the browser's driver: nothing before first use; a second tab of the app that is looked at counts, and one that is closed does not; the
  question put in the click and not outside one; refused, not asked and given; a real `Notification` with the words, the tag and
  `silent`; shown only while the page is behind another tab and withdrawn when it is in front; an undocked window in front counts; the
  click; replacing and withdrawing; dispose; the permission changed in the settings while the page is open; a frame, a page that is not
  secure (served by a made-up name that only the test's browser knows), no `Notification` and a throwing constructor. The click on a notice is an event the test
  makes on the real object (a click on a toast needs the operating system), and so is the `close` of a replaced one; every other call
  is the page's own. A headless browser keeps a window it opened focused behind another tab, so that case ends the window by closing it.
  Not measured: what is drawn on a desktop (headless shows nothing), Safari, a browser on a phone, a real person's prompt.

## Playback

- **An hour of it.** An H.264 and AAC film in 6 s segments, fed through Media Source, its size changing each minute, with its captured
  stream in a muted `<video>` of a pop-up (a page of plain JavaScript, not caney's widgets): over 63 minutes in headless Chrome 159 and
  Edge 159 the pop-up's picture was behind the sound by 3 to 49 ms (each minute's median), no more at the end than at the start, with no
  frame dropped and no pause.
- Measured with `tool/browser_test/playback.mjs` (the test app opened with `?playback`; 15 cases) in Chrome 159, Edge 159 and Firefox 162.0,
  headless, twice each, all passing: the element plays in the page's surface; goes on in the holder with no surface; is shown in a pop-up
  while it plays on (two pixels of the window's own `<video>`, 400 ms apart, are the film's saturated colours and differ; the copy is muted,
  or the element itself in Firefox) while the page's surface shows its placeholder; comes back to the page's surface, clock gone on and
  not paused, when the app closes the window and when the driver does; a paused film stays paused, clock unmoved, through all of that; two
  surfaces in one page; the shell's panel out to a window and back by its own buttons, with the picture shown there and back; a source
  changed from Media Source to a file while the window shows it; sources changed again and again with no captured stream but the one shown
  left live, and none after `dispose`; Media Source in `sequence` mode, fed pieces of about a second (Firefox
  162 buffered only the first second or two of a whole 6 s recording appended at once), as well as a file; a file from a second local
  server without CORS: `restarts` and `resume` once a move (into the window and back) with the place and playing, and never the place of a film the app replaced meanwhile, in Chromium, and
  `continuous` with no `resume` in Firefox; a tap on a Flutter button over the picture in the page and in the window, a tap around the
  surface, and no pointer for the element unless `takesPointer`; `dispose` giving back the style and the place; no console error. The film is
  recorded in the page (a canvas and a tone through `MediaRecorder`); clicks are the browser's own pointer input; the window is opened and
  closed by the page's code from a user gesture of the driver, or by the driver; the pixels are drawn on a canvas of the window. With the
  probe planted to answer "no reload" in Chrome, 10 of the first 14 fail. Not measured: Safari (it has no `captureStream`, so its element would
  move, as Firefox's), protected content, a real screen and its frame rate, a player package's own HLS, `resume` left out (the default seek and play), and a person's click.

## Now playing

- Measured with `tool/browser_test/now_playing.mjs` (the test app opened with `?playback`; 7 cases) in Chrome 159, Edge 159 and Firefox
  162.0, headless, all passing: the words, a picture of bytes (a `blob:` address) and a handler for each of the eight actions on the page's
  `navigator.mediaSession`, each reaching the app; keys left out or taken off; positions a browser refuses (no length, zero, a place past the
  end or before the start, a rate of 0, NaN or infinite) given as ones it takes; a blob address kept while its bytes are shown and unreadable
  once replaced or cleared; an element moved to a pop-up taking the session into the pop-up's `mediaSession` and back (Firefox), and staying
  with the page where the pop-up shows a copy (Chrome, Edge); `clear`; no console error and no ticket of an address in the console. A
  script cannot read a handler back, so each window's `setActionHandler` and `setPositionState` are noted on their way to the browser, and a
  key is its handler called.
- What a browser refuses, tried in the same three: `setPositionState` throws for a length or place below zero or NaN, a place past the
  length and a rate of 0; Firefox also for an infinite length, which Chrome and Edge take. `setActionHandler` throws for an action it does not
  know, and `new MediaMetadata` for a picture's address that is no URL.
- Not measured: a media key on a keyboard or a headset, what a system shows (a media overlay, a lock screen), whether Firefox gives the
  keys to a pop-up's session while the element is there, Safari, Android and iOS browsers.

## Keeping the screen on

- Measured with `tool/browser_test/keep_awake.mjs` (the test app opened with `?playback`; 7 cases) in Chrome 159, Edge 159 and Firefox
  162.0, headless, all passing: a hold has a `screen` wake lock of the page's; several holds share it; one released before the answer
  holds nothing; the lock goes as the page hides (its window minimised) and another is taken as it shows; with a pop-up of the app in front
  of the hidden page the pop-up's document holds a lock of its own; a refusal (the test's) is not active; no console error.
- Whose document has to ask: with the page hidden, a request of the page's `navigator.wakeLock` was refused (`NotAllowedError`) and one of
  a visible pop-up's was given, in all three. The page's own `document.visibilityState` reads `visible` while a window of the app shows
  (caney's shim), so the page's request is made and refused then.
- On Windows 11 (Arm64), by `test/keep_awake_test.dart`: `PowerCreateRequest` and both `PowerSetRequest` succeed, and the system's execution
  state (`CallNtPowerInformation`, which needs no administrator) has `ES_SYSTEM_REQUIRED` and `ES_DISPLAY_REQUIRED` while held.
  `powercfg /requests`, which wants an administrator, was not read. `PowerCreateRequest` refuses an empty reason, and one of 44000 code
  units: caney takes no empty one and cuts at 32766.
- Not measured: that a screen stays on past its timeout; a battery saver; Safari; macOS and Linux, where nothing of it has run.

## A link between two instances

- Measured with `tool/browser_test/instance_link.mjs` (the test app opened with `?link`; 9 cases) in Chrome 159, Edge 159 and Firefox 162.0,
  headless, twice each, all passing: two tabs linked, told who the other is; a call each way; state followed; a hand-over taken with its start
  run once and its fate `taken`; a third tab refused while the two stay linked; a tab gone to another address ends the link at the other end,
  and back (loaded again, and from the back/forward cache) links again with calls both ways; the receiving tab closed while `start` runs
  gives the sender `HandOverUnknown`; the sending tab closed then leaves the receiver with it taken. The tabs, their closing, navigation and
  history are the browser's; calls and hand-overs are the page's code asked by the script, with no click. Not measured: Safari, a crashed
  page (the heartbeat's 2 minutes), a page frozen by the browser.
- Also measured there, not passed or failed: a page of `localhost` framed in a page of `127.0.0.1` (another site) does not reach a tab of its
  own origin over `BroadcastChannel` in any of the three, where the same page framed in a page of its own site does. In headless Chrome 159, with
  an unpacked extension of the test's own (`Extensions.loadUnpacked` over `--remote-debugging-pipe` with
  `--enable-unsafe-extension-debugging`; Chrome 159 loads none from `--load-extension`), a full page of the extension reaches its side panel's
  page (`chrome.sidePanel.open`), its popup page (`chrome.action.openPopup`) and that page opened as a tab. In headless the panel and the popup
  are targets of type `page`; whether they are drawn as a side panel and a popup was not seen.

## Two tabs of a new app

- Measured with `tool/browser_test/new_app_tabs.mjs` (the page of an app `caney create` made; 5 cases) in Chrome 159, Edge 159 and Firefox 162, headless on Windows: a theme and a switch chosen in
  one tab are chosen in the other 102 to 314 ms after the click, in windows of their own, and what is kept has both; a third tab, and one that comes back from another address (in Chrome and Edge from the
  back/forward cache, in Firefox loaded again), have what was chosen meanwhile. With the `storage`, `pageshow` and `visibilitychange` events kept from the page in Chrome, the four about tabs fail.
  A tab behind another draws nothing until it is looked at. Not measured: Safari, a tab the browser froze, a browser that refuses storage.

## The web

- Measured with `tool/browser_test` (Chromium and Firefox headless, Safari headed):
  - Chrome, Edge and Firefox are started muted (`--mute-audio`, `media.volume_scale`), as a headless browser plays through the speakers:
    their sound stream measured 0 while the page's own analyser and media ran as before. Safari has no such setting.
  - Chromium: Chrome 159 and Edge 159 on Windows (`cdp.mjs`: `popup_view.mjs` 41 of 41 measurable (2 need windows that lose and gain the focus, which headless Chromium's do not), `views_reason.mjs` 10 of 10, `first_paint.mjs`
    6 of 6; Chromium 156 on Linux was 37, 6 and 6).
  - Gecko: Firefox 162.0.2 on Windows (`bidi.mjs` over WebDriver BiDi: `popup_view.mjs` 43 of 43; `views_reason.mjs` 10 of 10; `first_paint.mjs`
    6 of 6). WebDriver BiDi has no composition command, so the driver makes one with Firefox's own `nsITextInputProcessor` in the browser
    window (its `Process` keys, then trusted `composition` and `input` events): the text and the composing range show in the pop-up's field,
    then the commit, whose Enter is no submit. An input method of the system was not tried.
    A field of one line that gets the focus back after the person was in the other window may have its whole text selected there, so the
    next key replaces it: Flutter's own rule for such a field on the web and the desktop (`EditableText.selectAllOnFocus`), never for a
    field of several lines.
  - WebKit: Safari 18.6 on macOS 15.7 (x86_64, a virtual machine with no Metal), headed, driven through `safaridriver` from a script
    run on the Mac itself (`webdriver.mjs`, `CANEY_DRIVER=webdriver`): `popup_view.mjs` 27 of 27 measurable cases pass, 16 are not
    measurable (3 input method composition, which WebDriver classic has no command for: an Option+E key reaches the page as the plain
    character "´" with no composition event; 12 another device pixel ratio, which cannot be emulated; 1 a pop-up with no click behind
    it, since `window.open` opens a window under automation, on a page with no caney as well); `views_reason.mjs` 8 of 8 measurable
    (2 need a console stream); `first_paint.mjs` 1 of 1 measurable (5 need a preload script or request interception). With one shim left
    out at a time, a case fails without: `keys` (Ctrl+K, Tab, and a copy key the framework handles), `types` (Enter), `selection`
    (the caret after Left), `focus` (typing in a window after the other was used), `visibility` or `frames` (the app's frames with
    the opener minimized: each alone stops them), `lifecycle` (typing in a window with no click after the person was in the other
    window). Without `clipboard` 25 of 25 still pass: Safari does not need that shim. With all left out 16 pass and 9 fail.
    `writeText` works in Safari inside a click; a script's `readText` of text another document wrote waits on a prompt of Safari's own
    that no driver answers (paste keys worked, with text from another program too). Not measured: a real second screen, an
    input method, and Safari outside automation (its own setting for pop-ups).
  - iOS and iPadOS: Safari 18.5 in the simulators of an iPhone 16 and an 11-inch iPad Pro (M4) with iOS 18.5, on a Mac with no Metal
    (`ios_views.mjs` over `safaridriver`). The iPad's Safari calls itself `Macintosh` and `MacIntel`, and both have `TouchEvent`, 5 touch
    points, a `GestureEvent` and no `safari` object, so the bootstrap does not take either for Safari on a Mac: `caneyViewsReason` and
    `AppWindows.webFallback` are `engine`. The page of one view draws, takes a tap and text, and `open` is refused as `unavailable` with no tab opened.
    With `?caney_windows=views` a window opened from a tap is a tab in front of the page. In it the view draws at the tab's size, frames go on, a tap, text, a
    deletion and Enter reach it, the page's own view goes on working, and a tab closed by the person, by the app or by the page's leaving is gone at the other end too. What does not:
    back in the tab after the other was used, its field needs a tap before it takes text again; and on the iPhone the tab is laid out 980 wide where the
    screen is 393, since the document of a window has no `viewport` element. With `BrowserViewWindows` not following the frames asked for
    ahead of the first window, the tab stays blank until the person goes to the page and back (the iPad).
    Weaker than a device: text is put in by the browser's editing command (`execCommand`), since the driver's keys type nothing in a plain page's field there
    either; every WebGL context is lost there, in a plain page too, and the app drew about 3 frames a second. Not measured: a real iPhone or iPad, the software
    keyboard and an input method, two pages side by side on an iPad, another browser there, a page iOS has put to sleep.
  - Again on 2026-12-28 with the page built on Flutter 3.52.0-1.0.pre-438 (`--no-web-resources-cdn`), Safari 18.6 and the simulators' 18.5: none failed. `popup_view.mjs` 29 of 29 measurable (16 not), `views_reason.mjs` 8 of 8 (2), `first_paint.mjs` 1 of 1 (5),
    `chosen_mode.mjs` 49, `mac_paste.mjs` 12, and `ios_views.mjs` on the iPhone and the iPad with the same answers as above.
  - The first window as a tab, which hides the page (`popup_view.mjs`, `?tab`): the app goes on drawing in Chrome 159, Edge 159 and Firefox 162 on Windows,
    headless, and in Chrome, Firefox and Safari on the Mac with windows. In these but Edge, where it was not tried, it does so too with the frames ahead of the first window not followed; `test/shims_web_test.dart` holds that case.
  - Calls from a click in a view (`tool/browser_test/window_calls.mjs`; Chrome 159, Edge 159 and Firefox 162.0.2, each started with its
    pop-up blocker on: a `window.open` with no click behind it returns null, one in a click on the same document opens a window).
    The three browsers gave the same table. A `window.open`, a link with `target="_blank" rel="noopener"`, a download of a blob link and an
    `<input type="file">` clicked, each made on the page's own window or document and on those of the clicked view's own window:

    | click in a view of | `window.open`: page's / view's | link: page's / view's | download: page's / view's | file chooser: page's / view's |
    | ------------------ | ------------------------------ | --------------------- | ------------------------- | ----------------------------- |
    | the page           | opens / opens                  | opens / opens         | begins / begins           | opens / opens                 |
    | a pop-up           | null / opens                   | nothing / opens       | begins / begins           | does not open / opens         |

    A call that needs a click is the click's document's: the click in a pop-up's view gives its own window the activation, not the
    page's, so `window.open`, a `target="_blank"` link or a file chooser made on the page's own window or document from there is refused.
    Downloads begin either way. Not measured: a real person's blocker settings, a second download in a row (a browser may ask), WebKit.
  A headless Chromium or Firefox reports every window focused and fires no focus event on `bringToFront`, so the focus cases do not show
  whether those need the focus and lifecycle shims, and the tests press the pointer in a window to make it the one in use (Safari ran
  headed: its windows were really activated and deactivated). Reading text copied
  on another site from a pop-up in Firefox: see "The clipboard of every kind". Not measured: a headed run of Chromium or Firefox (`document.hasFocus`), IME composition in Safari, an input method of the system in any browser, a real screen of another scale
  (the scale is emulated).
