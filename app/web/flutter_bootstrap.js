{{flutter_js}}
{{flutter_build_config}}

// No service worker: the host revalidates every file by its ETag, and a worker would only be one more thing to wait
// for. Glyphs the bundled Roboto lacks are looked for beside the page, never at Google's font host: the host's
// Content-Security-Policy allows the site's own origin alone, and the build puts the fonts there.
const config = { fontFallbackBaseUrl: "assets/fonts/fallback/", canvasKitBaseUrl: "canvaskit" };

// The splash speaks the browser's first language when the page carries it: each `data-es-*` word replaces its English one.
(function () {
  const splash = document.getElementById("caney-splash");
  const language = (navigator.languages && navigator.languages[0]) || navigator.language || "";
  if (!splash || !/^es\b/i.test(language)) return;
  for (const attribute of Array.from(splash.attributes)) {
    if (attribute.name.startsWith("data-es-text-")) {
      splash.setAttribute(`data-text-${attribute.name.slice("data-es-text-".length)}`, attribute.value);
    }
  }
  const text = splash.querySelector(".caney-splash-text");
  const loading = splash.getAttribute("data-es-text");
  if (text && loading) text.textContent = loading;
  document.documentElement.lang = "es";
})();

// The engine sets `touch-action: none` on the body, so a page the browser zoomed (Chrome's "Desktop site" ignores the
// viewport meta) could not be moved or zoomed back by a finger: while a part of it is out of view, touches are the browser's.
(function () {
  const view = window.visualViewport;
  if (!view) return;
  let zoomed = false;
  view.addEventListener("resize", () => {
    const now = view.width < document.documentElement.clientWidth - 1;
    if (now || zoomed) document.body.style.touchAction = now ? "auto" : "none";
    zoomed = now;
  });
})();

// Drops a service worker an earlier build registered (this one has none), which Flutter's loader would otherwise register again
// and wait up to 4 seconds for.
if (navigator.serviceWorker) {
  navigator.serviceWorker.getRegistrations().then(
    (all) => all.forEach((registration) => registration.unregister()),
    () => {},
  );
}

// A host that proves itself with Noise has the page load the Noise module and its WebAssembly once the engine runs and has read
// the host's list, a document in the configuration file's format that the page names in `<meta name="host-index">` (the
// brand's configuration file): ask for both now, so that they are here when it does. Where there is no list (a dev server) or
// the host proves itself another way, nothing is asked for.
(function () {
  const named = document.querySelector('meta[name="host-index"]');
  const listName = named && named.getAttribute("content");
  if (!window.fetch || !listName) return;
  fetch(listName, { cache: "no-store" })
    .then((answer) => (answer.ok ? answer.text() : ""))
    .then((text) => {
      // The values come before the first table: `method` is one of them.
      const start = text.search(/^\s*\[/m);
      const values = start < 0 ? text : text.slice(0, start);
      const method = /^\s*method\s*=\s*"([^"]*)"/m.exec(values);
      if (!method || method[1] !== "noise") return;
      for (const [rel, href, as] of [
        ["modulepreload", "noise/canoa_noise.js", null],
        ["preload", "noise/canoa_noise_bg.wasm", "fetch"],
      ]) {
        const link = document.createElement("link");
        link.rel = rel;
        link.href = href;
        if (as) {
          link.as = as;
          link.crossOrigin = "";
        }
        document.head.appendChild(link);
      }
    })
    .catch(() => {});
})();

// Starts the engine with caney's bootstrap (caney_bootstrap.js, before this file), multi-view where caney measured windows to work.
// Two pages of Canoa start no views: the chat alone (`mode=chat`, also the extension's side panel) is a frame, and the extension's
// full page (its bridge) opens nothing of its own.
caneyStart({
  config,
  viewsReason: () => {
    if (new URLSearchParams(location.search).get("mode") === "chat") return "frame";
    return window.canoaBridge ? "app" : null;
  },
  // The build puts the app's own fixed-width font there (app/tool/web_files.py, monospace_face).
  monospace: true,
});
