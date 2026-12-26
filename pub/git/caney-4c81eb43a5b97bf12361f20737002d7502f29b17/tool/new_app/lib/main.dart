import 'dart:async';

import 'package:caney/caney.dart';
import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import 'look.dart';
import 'settings.dart';
import 'shell.dart';
import 'sign_in.dart';
import 'store.dart' if (dart.library.js_interop) 'store_web.dart';
import 'tabs.dart' if (dart.library.js_interop) 'tabs_web.dart';

/// `true`: people sign in first, through the backend in `sign_in.dart`.
const signInFirst = false;

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  // Awaited only where it has to be: a browser adds the page's view as soon as this function waits.
  final FutureOr<OpenStore> stores = openStores();
  final open = stores is Future<OpenStore> ? await stores : stores;
  WindowsHost.run(
    App(open: open),
    // The macOS runner makes no window, so that the app can open more than one.
    mainWindow: defaultTargetPlatform == TargetPlatform.macOS
        ? const MainWindow(size: Size(1280, 800), title: 'New app')
        : null,
  );
}

class App extends StatefulWidget {
  const App({super.key, required this.open, this.signIn = signInFirst});

  final OpenStore open;
  final bool signIn;

  @override
  State<App> createState() => _AppState();
}

class _AppState extends State<App> {
  late final _settings = Settings(widget.open('settings'));
  late final _layout = ShellLayout(store: widget.open('layout'));
  late final _signedIn = ValueNotifier(!widget.signIn);
  late final ShellRoutes _routes = ShellRoutes(
    home: (context) => ValueListenableBuilder(
      valueListenable: _signedIn,
      builder: (context, signedIn, _) => signedIn
          ? Shell(settings: _settings, layout: _layout, routes: _routes)
          : SignInFlow(
              backend: Backend(),
              brand: const SignInBrand(name: 'New app'),
              onSignedIn: () => _signedIn.value = true,
            ),
    ),
  );

  @override
  void initState() {
    super.initState();
    followTabs(_settings);
  }

  @override
  void dispose() {
    _routes.dispose();
    _signedIn.dispose();
    _layout.dispose();
    _settings.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _settings,
    builder: (context, _) => MaterialApp.router(
      title: 'New app',
      theme: lookOf(Brightness.light),
      darkTheme: lookOf(Brightness.dark),
      themeMode: _settings.theme,
      routerConfig: _routes.config,
    ),
  );
}
