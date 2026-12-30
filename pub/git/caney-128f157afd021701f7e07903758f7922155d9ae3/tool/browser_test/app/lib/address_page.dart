// The page `tool/browser_test/address.mjs` drives: an app with a real `Router` over `pageRouteInformationProvider()`. It draws the
// route, and buttons that navigate to the next order, replace the route, keep a mark in the router's state and open a window whose own
// button navigates. What the router was given is read back through `window.probeAddress()`. The server of `address.mjs` turns it
// on by setting `window.caneyAddressMode` (`hash` or `path`) before `caneyStart()`, so the mode outlives every address the app writes.
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_web_plugins/url_strategy.dart';

/// `hash`, `path`, or null when the page is not the address page.
final String? addressMode = switch (globalContext['caneyAddressMode']) {
  final JSString mode => mode.toDart,
  _ => null,
};

/// Sets the app's URL strategy before the app starts.
void startAddressMode() {
  if (addressMode == 'path') usePathUrlStrategy();
}

typedef _Route = ({String route, Object? state});

final _given = <Map<String, Object?>>[];
final _delegate = _Delegate();
late final PlatformRouteInformationProvider _provider;
final _keys = <int, Map<String, GlobalKey>>{};

/// The page's app.
Widget addressPage() {
  _provider = pageRouteInformationProvider();
  globalContext['probeAddress'] = (() => _state().toJS).toJS;
  return WidgetsApp.router(
    color: const Color(0xFF204060),
    debugShowCheckedModeBanner: false,
    routerConfig: RouterConfig(
      routeInformationProvider: _provider,
      routeInformationParser: _Parser(),
      routerDelegate: _delegate,
    ),
  );
}

final class _Parser extends RouteInformationParser<_Route> {
  @override
  Future<_Route> parseRouteInformation(RouteInformation info) =>
      SynchronousFuture((route: info.uri.toString(), state: info.state));

  @override
  RouteInformation restoreRouteInformation(_Route configuration) =>
      RouteInformation(
        uri: Uri.parse(configuration.route),
        state: configuration.state,
      );
}

final class _Delegate extends RouterDelegate<_Route> with ChangeNotifier {
  _Route _shown = (route: '/', state: null);

  @override
  _Route get currentConfiguration => _shown;

  @override
  Future<void> setNewRoutePath(_Route configuration) {
    _given.add({'route': configuration.route, 'state': configuration.state});
    _shown = configuration;
    notifyListeners();
    return SynchronousFuture(null);
  }

  @override
  Future<bool> popRoute() => SynchronousFuture(false);

  void show(String route, {Object? state}) {
    _shown = (route: route, state: state);
    notifyListeners();
  }

  /// The order the route names, 0 for none.
  int get order =>
      int.tryParse(Uri.parse(_shown.route).pathSegments.lastOrNull ?? '') ?? 0;

  @override
  Widget build(BuildContext context) => _Page(route: _shown);
}

class _Page extends StatelessWidget {
  const _Page({required this.route});

  final _Route route;

  @override
  Widget build(BuildContext context) {
    final view = View.of(context).viewId;
    final keys = _keys.putIfAbsent(view, () => {});
    Widget button(String name, VoidCallback onTap) => GestureDetector(
      key: keys.putIfAbsent(name, GlobalKey.new),
      onTap: onTap,
      child: Container(
        padding: const EdgeInsets.all(8),
        color: const Color(0xFFDDDDDD),
        child: Text(name),
      ),
    );
    final buttons = [
      button('next', () => _delegate.show('/orders/${_delegate.order + 1}')),
      button(
        'replace',
        () => Router.neglect(
          context,
          () => _delegate.show('/orders/${_delegate.order}?replaced'),
        ),
      ),
      button(
        'mark',
        () => _delegate.show(route.route, state: {'mark': _delegate.order}),
      ),
      button('open', () => _open(context)),
    ];
    return ColoredBox(
      color: const Color(0xFFFFFFFF),
      child: DefaultTextStyle(
        style: const TextStyle(fontSize: 16, color: Color(0xFF000000)),
        child: Padding(
          padding: const EdgeInsets.all(16),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text('route ${route.route}'),
              const SizedBox(height: 12),
              Wrap(spacing: 8, children: buttons),
            ],
          ),
        ),
      ),
    );
  }
}

void _open(BuildContext context) {
  AppWindows.of(context).open(
    WindowRequest(
      kind: 'address',
      title: 'caney address window',
      size: const Size(480, 320),
      builder: (context) => const _Window(),
    ),
  );
}

/// A window of the app: its button navigates the app's router.
class _Window extends StatelessWidget {
  const _Window();

  @override
  Widget build(BuildContext context) {
    final keys = _keys.putIfAbsent(View.of(context).viewId, () => {});
    return Directionality(
      textDirection: TextDirection.ltr,
      child: ColoredBox(
        color: const Color(0xFFFFFFFF),
        child: Align(
          alignment: Alignment.topLeft,
          child: GestureDetector(
            key: keys.putIfAbsent('go', GlobalKey.new),
            onTap: () => _delegate.show('/from-window'),
            child: Container(
              padding: const EdgeInsets.all(16),
              color: const Color(0xFFDDDDDD),
              child: const Text(
                'go',
                style: TextStyle(fontSize: 16, color: Color(0xFF000000)),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

Map<String, Object?>? _rect(GlobalKey key) {
  final box = key.currentContext?.findRenderObject();
  if (box is! RenderBox || !box.attached || !box.hasSize) return null;
  final at = box.localToGlobal(Offset.zero);
  return {'x': at.dx, 'y': at.dy, 'w': box.size.width, 'h': box.size.height};
}

String _state() => jsonEncode({
  'mode': addressMode,
  // Flutter's own, or caney's that keeps the address itself.
  'provider': _provider.runtimeType == PlatformRouteInformationProvider
      ? 'flutter'
      : 'caney',
  'route': _delegate._shown.route,
  'state': _delegate._shown.state,
  'given': _given,
  'buttons': {
    for (final MapEntry(key: view, value: keys) in _keys.entries)
      if (WidgetsBinding.instance.platformDispatcher.view(id: view) != null)
        '$view': {
          for (final MapEntry(key: name, value: key) in keys.entries)
            name: _rect(key),
        },
  },
});
