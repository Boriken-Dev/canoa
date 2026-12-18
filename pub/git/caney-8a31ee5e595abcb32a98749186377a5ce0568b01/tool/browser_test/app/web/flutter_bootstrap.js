{{flutter_js}}
{{flutter_build_config}}

// Starts the engine in multi-view mode, so that a window the app opens in the browser is another view of the one running app
// (caney's WindowsHost.run reads what this leaves in `window`). Copy this file to the app's `web/` folder; an app with a
// bootstrap of its own adds the `startsViews` check and the lines that set `caneyMultiView`, `caneyMainView` and `caneyApp`.
//
// Not where this page is itself a second copy of the app (`caney_window`, the fallback), nor in a frame, nor in a browser whose
// navigator has no `userAgentData`: the shims a pop-up view needs lean on the engine's use of the opener's window and document,
// which was measured in Chromium only. `?caney_windows=copies` asks for a second copy of the app in each window instead, and
// `?caney_windows=views` for views in a browser that is not measured.
function startsViews() {
  const query = new URLSearchParams(location.search);
  if (query.has("caney_window") || window.top !== window || typeof window.open !== "function") return false;
  const asked = query.get("caney_windows");
  if (asked === "copies") return false;
  return asked === "views" || navigator.userAgentData !== undefined;
}

_flutter.loader.load({
  onEntrypointLoaded: async (initializer) => {
    const views = startsViews();
    const engine = await initializer.initializeEngine({ multiViewEnabled: views });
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
