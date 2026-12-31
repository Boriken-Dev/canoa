// The page `tool/browser_test/screens.mjs` drives: an app of pages over `PageStack`, or one of a screen over
// `ScreenAddress` whose channels are passed. The server of `screens.mjs` turns it on by setting `window.caneyScreens`
// before `caneyStart()`, so it outlives every address the app writes. What the app shows is read back through
// `window.probeScreens()`, and `window.screensDo('push /item/1')` does what a person's choice in the app would.
import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:caney/caney.dart';
import 'package:flutter_web_plugins/url_strategy.dart';
import 'package:material_ui/material_ui.dart';

/// `{"mode": "stack" or "screen", "path": bool, "leaves": bool, "nested": bool, "late": "said" or "unshown"}`, or null
/// when the page is not this one. With `leaves` a channel of the screen's app has a `BackHandler` that goes home. With
/// `nested` the app is in a `Navigator` of its own, with a step the address says nothing of. With `late` an item's content,
/// its `BackHandler` with it, comes after the address: `said` says it has an entry, `unshown` shows null until then.
final Map<String, Object?>? screensMode =
    switch (globalContext['caneyScreens']) {
      final JSString mode => jsonDecode(mode.toDart) as Map<String, Object?>,
      _ => null,
    };

/// Sets the app's URL strategy before the app starts.
void startScreensMode() {
  if (screensMode?['path'] == true) usePathUrlStrategy();
}

/// The page's app.
Widget screensPage() =>
    screensMode!['mode'] == 'stack' ? _stackApp() : _screenApp();

/// The addresses the app was asked to show, in order.
final _asked = <String>[];
Map<String, Object?> Function() _shows = () => const {};
void Function(String command, String address) _does = (_, _) {};

void _probes() {
  globalContext['probeScreens'] = (() => jsonEncode({
    'asked': _asked,
    ..._shows(),
  }).toJS).toJS;
  globalContext['screensDo'] = ((JSString said) {
    final [command, ...address] = said.toDart.split(' ');
    _does(command, address.join(' '));
  }).toJS;
}

/// `/old/3` is `/item/3` written another way; `/no/...` names nothing.
String? _read(Uri address) {
  _asked.add('$address');
  final path = address.path.replaceFirst('/old/', '/item/');
  if (path.startsWith('/no/')) return null;
  return address.hasQuery ? '$path?${address.query}' : path;
}

Map<String, Object?>? _rect(GlobalKey? key) {
  final box = key?.currentContext?.findRenderObject();
  if (box is! RenderBox || !box.attached || !box.hasSize) return null;
  final at = box.localToGlobal(Offset.zero);
  return {'x': at.dx, 'y': at.dy, 'w': box.size.width, 'h': box.size.height};
}

// The stack.

final _pages = GlobalKey<NavigatorState>();

/// How often the page `/keep`, which refuses to be left, was asked to.
var _refused = 0;

/// The way out of each page, by its key: its back button, or a dialog's close.
final _ways = <LocalKey, GlobalKey>{};

final _stack = PageStack<String>(
  foot: '/',
  address: Uri.parse,
  read: _read,
  under: (page) => switch (Uri.parse(page).pathSegments) {
    [] || ['films'] => const [],
    ['item', final id, 'play'] => ['/', '/item/$id'],
    _ => const ['/'],
  },
);

Widget _stackApp() {
  _shows = () => {
    'pages': [for (final each in _stack.pages) each.page],
    'way': _rect(_ways[_stack.top.key]),
    'refused': _refused,
  };
  _does = (command, address) {
    switch (command) {
      case 'push':
        unawaited(_stack.push(address, held: 'held-in-memory'));
      case 'foot':
        _stack.showFoot(address);
      case 'replace':
        _stack.replace(address);
      case 'popAll':
        _pages.currentState!.popUntil((route) => route.isFirst);
      case 'popTwo':
        _pages.currentState!
          ..pop()
          ..pop();
    }
  };
  _probes();
  return const _StackApp();
}

class _StackApp extends StatefulWidget {
  const _StackApp();

  @override
  State<_StackApp> createState() => _StackAppState();
}

class _StackAppState extends State<_StackApp> {
  late final _config = _stack.config(
    home: (context) => Navigator(
      key: _pages,
      pages: [
        for (final (index, each) in _stack.pages.indexed)
          if (each.page == '/settings')
            _DialogPage(
              key: each.key,
              way: _ways.putIfAbsent(each.key, GlobalKey.new),
            )
          else
            MaterialPage<void>(
              key: each.key,
              child: PopScope(
                canPop: each.page != '/keep',
                onPopInvokedWithResult: (popped, _) {
                  if (!popped) _refused++;
                },
                child: Scaffold(
                  appBar: AppBar(
                    leading: index == 0
                        ? null
                        : BackButton(
                            key: _ways.putIfAbsent(each.key, GlobalKey.new),
                          ),
                    title: Text(each.page),
                  ),
                  body: Text(each.page),
                ),
              ),
            ),
      ],
      onDidRemovePage: (page) => _stack.removed(page.key!),
    ),
  );

  @override
  Widget build(BuildContext context) => MaterialApp.router(
    debugShowCheckedModeBanner: false,
    routerConfig: _config,
  );
}

/// A page with an address, drawn as a dialog over the one under it.
class _DialogPage extends Page<void> {
  const _DialogPage({required super.key, required this.way});

  final GlobalKey way;

  @override
  Route<void> createRoute(BuildContext context) => DialogRoute<void>(
    context: context,
    settings: this,
    builder: (context) => AlertDialog(
      title: const Text('Settings'),
      actions: [
        TextButton(
          key: way,
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Close'),
        ),
      ],
    ),
  );
}

// The screen.

/// What the screen shows: a channel, the settings in a dialog, or home.
final _screen = ValueNotifier<Uri>(Uri(path: '/'));

AddressStep _channels(Uri from, Uri to) {
  if (from.path == to.path) return AddressStep.replace;
  if (to.path == '/') return AddressStep.back;
  return to.path.startsWith('/channel/') ? AddressStep.pass : AddressStep.enter;
}

Widget _screenApp() {
  _shows = () => {
    'screen': '${_screen.value}',
    'dialog': _dialog,
    'way': _rect(_close),
    'over': _open,
    'step': _step.value,
    'loaded': '${_loaded.value}',
  };
  _does = (command, address) {
    if (command == 'go') _screen.value = Uri.parse(address);
    if (command == 'ask') unawaited(_ask(address));
    if (command == 'step') _step.value = true;
    // A dialog and, before any frame, the address that stands for it.
    if (command == 'askAt') {
      final [kind, at] = address.split(' ');
      unawaited(_ask(kind));
      _screen.value = Uri.parse(at);
    }
  };
  _probes();
  return const _ScreenApp();
}

bool _dialog = false;
final _close = GlobalKey();
BuildContext? _home;

/// The dialogs without an address that are open, the oldest first.
final _open = <String>[];

/// Whether the step of the app's own navigator is taken.
final _step = ValueNotifier(false);

/// The address whose content has come.
final _loaded = ValueNotifier<Uri?>(null);

/// Whether what is shown waits for its content.
bool get _late =>
    screensMode!['late'] != null && _screen.value.path.startsWith('/item/');

void _load() {
  final at = _screen.value;
  if (_late) Timer(const Duration(milliseconds: 300), () => _loaded.value = at);
}

void _goHome() => _screen.value = Uri(path: '/');

/// What the screen's app draws at [screen].
Widget _content(Uri screen) {
  if (screen.path == '/mail') {
    return Center(
      child: SizedBox(
        width: 400,
        height: 400,
        child: ListDetail(
          list: const Text('the list'),
          detail: screen.hasQuery ? const Text('the mail') : null,
          onClose: () => _screen.value = Uri(path: '/mail'),
        ),
      ),
    );
  }
  if (screensMode!['late'] != null && screen.path.startsWith('/item/')) {
    return ValueListenableBuilder(
      valueListenable: _loaded,
      builder: (context, loaded, _) => loaded != screen
          ? const Text('loading')
          : BackHandler(
              key: ValueKey(screen),
              hasEntry: screensMode!['late'] == 'said' ? true : null,
              onBack: _goHome,
              child: Text('shows $screen'),
            ),
    );
  }
  return Text('shows $screen');
}

/// A navigator of the app's own, with a step the address says nothing of.
Widget _nested() => Navigator(
  onGenerateRoute: (_) => MaterialPageRoute<void>(
    builder: (_) => ValueListenableBuilder(
      valueListenable: _step,
      builder: (context, step, _) => BackHandler(
        onBack: step ? () => _step.value = false : null,
        child: Scaffold(body: Text('step $step')),
      ),
    ),
  ),
);

/// A dialog of [kind]: `plain` (Flutter's), `shell` (a `ShellDialog`) or `held` (one that lets nothing dismiss it).
Future<void> _ask(String kind) async {
  _open.add(kind);
  if (kind == 'plain') {
    await showDialog<void>(
      context: _home!,
      builder: (_) => const AlertDialog(title: Text('Asks')),
    );
  } else {
    await showShellDialog<void>(
      _home!,
      builder: (_) => const ShellDialog(title: 'Asks', body: Text('body')),
      dismissible: kind == 'held' ? (_) => false : null,
    );
  }
  _open.remove(kind);
}

class _ScreenApp extends StatefulWidget {
  const _ScreenApp();

  @override
  State<_ScreenApp> createState() => _ScreenAppState();
}

class _ScreenAppState extends State<_ScreenApp> {
  late final _address = ScreenAddress(
    changes: Listenable.merge([_screen, _loaded]),
    shown: () =>
        screensMode!['late'] == 'unshown' &&
            _late &&
            _loaded.value != _screen.value
        ? null
        : _screen.value,
    show: (address) {
      final read = _read(address);
      if (read != null) _screen.value = Uri.parse(read);
    },
    step: _channels,
    passing: const Duration(seconds: 3),
    home: (context) {
      _home = context;
      if (screensMode!['nested'] == true) return _nested();
      return Scaffold(
        body: ValueListenableBuilder(
          valueListenable: _screen,
          // A channel's own Back goes home.
          builder: (context, screen, _) => BackHandler(
            onBack:
                screensMode!['leaves'] == true &&
                    screen.path.startsWith('/channel/')
                ? _goHome
                : null,
            child: _content(screen),
          ),
        ),
      );
    },
  );

  /// The screen before the settings were opened, for their close.
  Uri _before = Uri(path: '/');
  Uri _last = Uri(path: '/');

  @override
  void initState() {
    super.initState();
    _screen.addListener(_changed);
    _screen.addListener(_load);
  }

  /// The settings are a dialog with an address: it is open while the screen says so.
  void _changed() {
    final screen = _screen.value;
    final wanted = screen.path == '/settings';
    if (screen.path != '/settings') _last = screen;
    if (wanted && !_dialog) {
      _before = _last;
      _dialog = true;
      unawaited(
        showDialog<void>(
          context: _home!,
          builder: (context) => AlertDialog(
            title: const Text('Settings'),
            actions: [
              TextButton(
                key: _close,
                onPressed: () => Navigator.of(context).pop(),
                child: const Text('Close'),
              ),
            ],
          ),
        ).then((_) {
          _dialog = false;
          if (_screen.value.path == '/settings') _screen.value = _before;
        }),
      );
    } else if (!wanted && _dialog) {
      _dialog = false;
      Navigator.of(_home!, rootNavigator: true).pop();
    }
  }

  @override
  void dispose() {
    _screen.removeListener(_changed);
    _screen.removeListener(_load);
    _address.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => MaterialApp.router(
    debugShowCheckedModeBanner: false,
    routerConfig: _address.config,
  );
}
