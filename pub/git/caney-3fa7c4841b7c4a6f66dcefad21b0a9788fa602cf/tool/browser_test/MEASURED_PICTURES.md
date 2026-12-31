# What was measured of pictures in browsers

`tool/browser_test/picture.mjs` (17 checks) in Chrome 159.0.8154.113, Edge 159.0.4402.78 and Firefox 162.0.2, headless on Windows 11 (Arm64), against two
local servers: the page's own, and another that records what it got. The app is `tool/browser_test/app` with `?picture`. All 17 pass in all three. The latest run, after changes to
fetching and decoding, was in Chrome alone: all 17 pass.

## Another server's picture, in the page and in a window

- With `Access-Control-Allow-Origin` the engine draws it; without, `AppPicture` fails with `corsBlocked`.
- The `<img>` element of `elementFallback` and of Flutter's own `WebHtmlElementStrategy.fallback` show it in both places. A tap on caney's element
  reaches Flutter, its picture over the limits is refused, and the page's element stays after the window is closed.

## What the other server got

- A picture that never finishes (a byte every 200 ms) is hung up on as its widget is taken away, and at `maxFetchTime`, which fails the picture.
- A 1x1 GIF whose 400x400 frame comes after 70,000 empty blocks is `unreadable`.
- No request of `AppPicture`, its fetch or its `<img>`, carried a `Referer`. Flutter's own fallback was not held to this.

With the code of before these rules (Chrome), the last four checks fail: both fetches go on, the GIF is refused only by the engine's size
(`tooLarge, 400x400`), and 15 of 16 requests carried the page's address.

Not measured: Safari, a phone's browser, which cookies an `<img>` sends, the limit of 6 requests at once in a browser, a server silent for 30 seconds
in a browser.
