/// What an app needs to know of the page it runs in.
///
/// [servedBase] is the address the app is served from, which a `<base href>` moves below a path.
library;

export 'src/web/served_base_io.dart'
    if (dart.library.js_interop) 'src/web/served_base_web.dart'
    show servedBase;
