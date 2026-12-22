{{flutter_js}}
{{flutter_build_config}}

// Starts the engine for a page built with caney. Copy this file, caney_splash.css, caney_splash.js and the splash block of
// index.html to the app's `web/` folder.
//
// The engine's own files come from the build: CanvasKit from `canvaskit/` and the fonts for glyphs the app's fonts lack from
// `assets/fonts/fallback/`, both beside the page (below its `<base href>`), so a network that reaches nothing but the page's server
// still paints. A page that wants Flutter's defaults, Google's CDNs, says so: `<meta name="caney-engine-source" content="cdn">`.
function engineSettings() {
  const source = document.querySelector('meta[name="caney-engine-source"]')?.getAttribute("content");
  if (source === "cdn") return {};
  return {
    canvasKitBaseUrl: new URL("canvaskit/", document.baseURI).href,
    fontFallbackBaseUrl: new URL("assets/fonts/fallback/", document.baseURI).href,
  };
}

// Where the start has got to, for the splash (caney_splash.js): "script" (the app's script has arrived), "engine" (the engine
// runs) and "app" (the app's main() has run).
function reached(stage) {
  window.dispatchEvent(new CustomEvent("caney-load", { detail: stage }));
}

// Starts the engine in multi-view mode, so that a window the app opens in the browser is another view of the running app
// (caney's WindowsHost.run reads what this leaves in `window`). An app with a bootstrap of its own adds the `viewsReason` check
// and the lines that set `caneyMultiView`, `caneyViewsReason`, `caneyMainView` and `caneyApp`.
//
// The shims a pop-up view needs were measured in Chromium (Chrome, Edge) and Gecko (Firefox): `measuredEngines` names the
// engines measured. Chromium reports "Chromium" through `navigator.userAgentData`; Gecko has no `userAgentData` and is recognised
// by its own `window.mozInnerScreenX` getter and `-moz-orient` CSS property. A page may set `window.caneyViewEngines` before this
// script to name others or drop one; `?caney_windows=views` asks for views in a browser that is not on the list.
const measuredEngines = ["Chromium", "Gecko"];

// Why this page starts no views, or null when it does. `caneyViewsReason` leaves it for the app (caney's WebWindowFallback):
// "frame", "engine" (not on the list, or no `window.open`), else "views".
function viewsReason() {
  if (window.top !== window) return "frame";
  if (typeof window.open !== "function") return "engine";
  const asked = new URLSearchParams(location.search).get("caney_windows");
  if (asked === "views") return null;
  const engines = Array.isArray(window.caneyViewEngines) ? window.caneyViewEngines : measuredEngines;
  const brands = (navigator.userAgentData?.brands ?? []).map((each) => each.brand);
  if (typeof window.mozInnerScreenX === "number" && CSS?.supports?.("-moz-orient", "vertical")) {
    brands.push("Gecko");
  }
  return brands.some((each) => engines.includes(each)) ? null : "engine";
}

const settings = engineSettings();

_flutter.loader.load({
  config: settings,
  onEntrypointLoaded: async (initializer) => {
    reached("script");
    const reason = viewsReason();
    const views = reason === null;
    window.caneyViewsReason = reason ?? "views";
    const engine = await initializer.initializeEngine({ ...settings, multiViewEnabled: views });
    reached("engine");
    // The app's main() runs inside runApp() and reads this; the engine's handle exists only once it returns.
    window.caneyMultiView = views;
    const app = await engine.runApp();
    reached("app");
    if (!views) return;
    // The page's own view fills the window; the app's windows are views added to the documents of the browser windows it opens.
    const host = document.createElement("div");
    host.style.cssText = "position:fixed;inset:0";
    document.body.append(host);
    window.caneyMainView = app.addView({ hostElement: host });
    window.caneyApp = app;
  },
});
