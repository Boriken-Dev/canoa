import 'app_base_io.dart' if (dart.library.js_interop) 'app_base_web.dart' as platform;

/// Where the app's own files are: the page's `<base href>`, which is the site's root even when the page is a route under it (an
/// Office task pane frames the app at `/office/app/`). Beside it are the host's list (`Brand.configFile`) and the sign-in's pages. Elsewhere, the address
/// the app was started at.
Uri appBase() => platform.appBase();

/// Where a page of [base] goes once its sign-in is done: [asked], the address the person came for, when it is of [base]'s own origin
/// and under its path but not one of the portal's own pages (the sign-in's own address would only ask again); else [base]. An address
/// of another origin is never opened from here. Without its fragment: Flutter writes `#/` behind every address, and a browser asked for the
/// address it is at with a fragment stays on the page it has.
Uri landingAfterSignIn(Uri base, Uri asked) {
  if (!_sameOrigin(base, asked)) return base;
  final own = '${base.path.endsWith('/') ? base.path : '${base.path}/'}portal/';
  if (!asked.path.startsWith(base.path) || asked.path.startsWith(own)) return base;
  return asked.removeFragment();
}

/// [to], which the portal named relative to [base] (an Office dialog's address), when it stays on [base]'s origin; else [base].
Uri handoffAddress(Uri base, String to) {
  final address = base.resolve(to);
  return _sameOrigin(base, address) ? address : base;
}

bool _sameOrigin(Uri a, Uri b) => a.scheme == b.scheme && a.host == b.host && a.port == b.port;
