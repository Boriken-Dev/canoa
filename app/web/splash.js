// Takes the loading screen away when Flutter has painted its first frame, and drops a service worker an earlier build
// registered (this one has none), which Flutter's loader would otherwise register again and wait up to 4 seconds for.
(function () {
  if (navigator.serviceWorker) {
    navigator.serviceWorker.getRegistrations().then(function (all) {
      all.forEach(function (registration) {
        registration.unregister();
      });
    }, function () {});
  }
  // A host that proves itself with Noise has the page load the Noise module and its WebAssembly once the engine runs and has read
  // the host's list, a document in the configuration file's format that the page names in `<meta name="host-index">` (the
  // brand's configuration file): ask for both now, so that they are here when it does. Where there is no list (a dev server) or
  // the host proves itself another way, nothing is asked for.
  var named = document.querySelector('meta[name="host-index"]');
  var listName = named && named.getAttribute("content");
  if (window.fetch && listName) {
    fetch(listName, { cache: "no-store" })
      .then(function (answer) {
        return answer.ok ? answer.text() : "";
      })
      .then(function (text) {
        // The values come before the first table: `method` is one of them.
        var start = text.search(/^\s*\[/m);
        var values = start < 0 ? text : text.slice(0, start);
        var method = /^\s*method\s*=\s*"([^"]*)"/m.exec(values);
        if (!method || method[1] !== "noise") return;
        [
          ["modulepreload", "noise/canoa_noise.js", null],
          ["preload", "noise/canoa_noise_bg.wasm", "fetch"],
        ].forEach(function (each) {
          var link = document.createElement("link");
          link.rel = each[0];
          link.href = each[1];
          if (each[2]) {
            link.as = each[2];
            link.crossOrigin = "";
          }
          document.head.appendChild(link);
        });
      })
      .catch(function () {});
  }
  var splash = document.getElementById("splash");
  if (!splash) return;
  function remove() {
    splash.classList.add("done");
    // The fade lasts as long as splash.css says, and nothing waits for the splash to go.
    setTimeout(function () {
      splash.remove();
    }, 150);
  }
  // Captured on the window, since the engine dispatches the event on an element that need not bubble it.
  window.addEventListener("flutter-first-frame", remove, { capture: true, once: true });
})();
