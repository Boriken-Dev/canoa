# What was measured of playback in browsers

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
