{{flutter_js}}
{{flutter_build_config}}

// No service worker: the host revalidates every file by its ETag, and a worker would only be one more thing to wait
// for. Glyphs the bundled Roboto lacks are looked for beside the page, never at Google's font host: the host's
// Content-Security-Policy allows the site's own origin alone, and the build puts the fonts there.
const config = { fontFallbackBaseUrl: "assets/fonts/fallback/", canvasKitBaseUrl: "canvaskit" };

// Whether this page starts the engine in multi-view mode, so that a browser window the app opens is another view of the one
// running app (caney's WindowsHost reads what this leaves in `window`). Not where the page is itself a second copy of the app
// (`caney_window`), the chat alone in a frame or the extension's panel (`mode=chat`, the extension's bridge, a framing page), nor in
// a browser whose navigator has no `userAgentData`: the shims that view needs lean on the engine's use of the opener's window and
// document, which was measured in Chromium only. `?caney_windows=copies` asks for a second copy of the app in each window instead,
// and `?caney_windows=views` for the views in a browser that is not measured.
function startsViews() {
  const query = new URLSearchParams(location.search);
  if (query.has("caney_window") || query.get("mode") === "chat" || window.canoaBridge || window.top !== window) return false;
  if (typeof window.open !== "function") return false;
  const asked = query.get("caney_windows");
  if (asked === "copies") return false;
  return asked === "views" || navigator.userAgentData !== undefined;
}

_flutter.loader.load({
  config,
  onEntrypointLoaded: async (initializer) => {
    const views = startsViews();
    const engine = await initializer.initializeEngine({ ...config, multiViewEnabled: views });
    // The app's main() runs inside runApp() and reads this; the engine's handle exists only once it returns.
    window.caneyMultiView = views;
    const app = await engine.runApp();
    if (!views) return;
    // The page's own view fills the window; the app's windows are views added to the documents of the browser windows it opens.
    const host = document.createElement("div");
    host.style.cssText = "position:fixed;inset:0";
    document.body.append(host);
    window.caneyMainView = app.addView({ hostElement: host });
    window.caneyApp = app;
  },
});
