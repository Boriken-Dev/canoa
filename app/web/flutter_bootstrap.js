{{flutter_js}}
{{flutter_build_config}}

// No service worker: the host revalidates every file by its ETag, and a worker would only be one more thing to wait
// for. Glyphs the bundled Roboto lacks are looked for beside the page, never at Google's font host: the host's
// Content-Security-Policy allows the site's own origin alone, and the build puts the fonts there.
const config = { fontFallbackBaseUrl: "assets/fonts/fallback/", canvasKitBaseUrl: "canvaskit" };

// Starts the engine in multi-view mode, so that a browser window the app opens is another view of the one running app (caney's
// WindowsHost reads what this leaves in `window`). This is caney's bootstrap (`tool/web/flutter_bootstrap.js`: its `viewsReason`
// and its list of engines) with the two pages of Canoa that have no views added: the chat alone and the extension's panel.
//
// The shims a pop-up view needs were measured in Chromium (Chrome, Edge) and Gecko (Firefox): `measuredEngines` names the
// engines measured. Chromium reports "Chromium" through `navigator.userAgentData`; Gecko has no `userAgentData` and is recognised
// by its own `window.mozInnerScreenX` getter and `-moz-orient` CSS property. A page may set `window.caneyViewEngines` before this
// script to name others or drop one; `?caney_windows=views` asks for views in a browser that is not on the list.
const measuredEngines = ["Chromium", "Gecko"];

// Why this page starts no views, or null when it does: "frame" (in a frame, as the chat alone `mode=chat`, the extension's bridge
// and a framing page are), "engine" (not on the list, or no `window.open`). The app reads it from `window.caneyViewsReason`.
function viewsReason() {
  const query = new URLSearchParams(location.search);
  if (query.get("mode") === "chat" || window.canoaBridge) return "frame";
  if (window.top !== window) return "frame";
  if (typeof window.open !== "function") return "engine";
  if (query.get("caney_windows") === "views") return null;
  const engines = Array.isArray(window.caneyViewEngines) ? window.caneyViewEngines : measuredEngines;
  const brands = (navigator.userAgentData?.brands ?? []).map((each) => each.brand);
  if (typeof window.mozInnerScreenX === "number" && CSS?.supports?.("-moz-orient", "vertical")) {
    brands.push("Gecko");
  }
  return brands.some((each) => engines.includes(each)) ? null : "engine";
}

_flutter.loader.load({
  config,
  onEntrypointLoaded: async (initializer) => {
    const reason = viewsReason();
    const views = reason === null;
    window.caneyViewsReason = reason;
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
