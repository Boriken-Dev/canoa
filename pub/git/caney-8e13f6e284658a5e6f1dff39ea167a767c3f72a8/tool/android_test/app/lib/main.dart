// The app `caney create` makes, with a picture section, a panel and the commands the measuring script sends.
import 'dart:async';

import 'package:caney/caney.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'address.dart';
import 'first.dart';
import 'frame.dart';
import 'look.dart';
import 'parts.dart';
import 'picture.dart';
import 'remote.dart';
import 'settings.dart';
import 'store.dart';
import 'tasks.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  if (startedAtChannel()) return WindowsHost.run(const AddressApp());
  final FutureOr<OpenStore> stores = openStores();
  final open = stores is Future<OpenStore> ? await stores : stores;
  logKeys();
  logFocus();
  WindowsHost.run(App(open: open));
}

/// Built with `--dart-define=TELEVISION=true`: arrows and OK alone, as on a television. The command `reach:` changes
/// the steering of a running app.
const _television = bool.fromEnvironment('TELEVISION');

class App extends StatefulWidget {
  const App({super.key, required this.open});

  final OpenStore open;

  @override
  State<App> createState() => _AppState();
}

class _AppState extends State<App> {
  static const _channel = MethodChannel('lab');

  late final _settings = Settings(widget.open('settings'));
  late final _appearance = Appearance(
    looks: looks,
    brand: brand,
    words: words,
    choice: _settings.appearance,
    onChanged: _settings.keepAppearance,
  );
  final _reach = ValueNotifier(
    _television ? const ShellReach.television() : const ShellReach(),
  );
  final _layout = ShellLayout(store: MemoryLayoutStore());
  final _frame = ShellFrameController();
  late final ShellRoutes _routes = ShellRoutes(home: (context) => _shell());

  /// A context under the frame's section, for what is asked of a `BuildContext`.
  BuildContext? _inside;

  @override
  void initState() {
    super.initState();
    _channel.setMethodCallHandler((call) async {
      if (call.method == 'cmd') _do(call.arguments as String);
    });
  }

  KeepAwake? _awake;

  void _tellAwake() => debugPrint('lab awake: ${_awake?.active.value}');

  void _do(String command) {
    final [name, ...rest] = command.split(':');
    final value = rest.join(':');
    final context = _inside!;
    debugPrint('lab command: $command');
    switch (name) {
      case 'reach':
        _reach.value = switch (value) {
          'television' => const ShellReach.television(),
          'desk' => const ShellReach(),
          _ => _reach.value.copyWith(steering: Steering.values.byName(value)),
        };
      case 'remote':
        remoteHome(context);
      case 'first':
        firstPage(context, value);
      case 'frame':
        framePage(context);
      case 'list':
        frameList(value);
      case 'escape':
        escapePage(context);
      case 'notice':
        remoteNotices.show('Notice $value', replace: value != 'first');
      case 'short':
        shortRows(context);
      case 'rows':
        logRows(context);
      case 'tray':
        unawaited(tray());
      case 'login':
        unawaited(login());
      case 'composition':
        lab.use(Composition.values.byName(value));
      case 'second':
        lab.change(() => lab.second = value == 'on');
      case 'moved':
        lab.change(() => lab.moved = value == 'on');
      case 'takes':
        lab.change(() => lab.takes = value == 'on');
      case 'layout':
        lab.change(() => lab.layout = value);
      case 'replace':
        lab.change(() => lab.which++);
      case 'fit':
        lab.change(() => lab.fit = BoxFit.values.byName(value));
      case 'scroll':
        lab.scroll.jumpTo(double.parse(value));
      case 'section':
        _go(value);
      case 'panel':
        _layout.setPanelOpen(PanelSlot.right, value == 'open');
      case 'bottom':
        _layout.setPanelOpen(PanelSlot.bottom, value == 'open');
      case 'counts':
        unawaited(report('counts', () => _channel.invokeMethod('counts')));
      case 'dialog':
        dialog(context);
      case 'push':
        pushPage(context);
      case 'asking':
        askingPage(context);
      case 'palette':
        palette(context);
      case 'signin':
        signIn(context);
      case 'input':
        unawaited(
          Navigator.of(
            context,
            rootNavigator: true,
          ).push(MaterialPageRoute<void>(builder: (_) => const InputPage())),
        );
      case 'notify':
        unawaited(notify(context));
      case 'person':
        unawaited(person());
      case 'pick':
        unawaited(pick(context));
      case 'save':
        unawaited(save(context));
      case 'link':
        unawaited(link(context));
      case 'windows':
        unawaited(windows(context));
      case 'copy':
        unawaited(copy(context));
      case 'playing':
        if (value == 'off') {
          NowPlaying.clear();
        } else {
          unawaited(playing(live: value == 'live'));
        }
      case 'awake':
        _awake?.release();
        _awake?.active.removeListener(_tellAwake);
        _awake = value == 'on' ? KeepAwake.hold(why: 'a film') : null;
        _awake?.active.addListener(_tellAwake);
        _tellAwake();
    }
  }

  void _go(String id) {
    _layout.select(id);
    _routes.go(id);
  }

  AppSection _section(String id, IconData icon, Widget child) => AppSection(
    id: id,
    label: id[0].toUpperCase() + id.substring(1),
    icon: icon,
    main: (context) => Builder(
      builder: (context) {
        _inside = context;
        return child;
      },
    ),
  );

  late final _sections = [
    _section('picture', Icons.movie_outlined, const PicturePage()),
    _section(
      'tasks',
      Icons.task_alt,
      TasksPage(layout: _layout, routes: _routes),
    ),
    _section('fields', Icons.edit_outlined, const FieldsPage()),
    _section(
      'settings',
      Icons.settings_outlined,
      SettingsPage(_settings, _appearance),
    ),
  ];

  @override
  Widget build(BuildContext context) => AppearanceBuilder(
    appearance: _appearance,
    builder: (context, look) => MaterialApp.router(
      debugShowCheckedModeBanner: false,
      theme: look.theme,
      darkTheme: look.darkTheme,
      themeMode: look.themeMode,
      locale: look.locale,
      supportedLocales: look.supportedLocales,
      localizationsDelegates: look.localizationsDelegates,
      routerConfig: _routes.config,
      builder: (context, child) => ValueListenableBuilder(
        valueListenable: _reach,
        builder: (context, reach, _) =>
            ShellReachScope(reach: reach, child: look.builder(context, child)),
      ),
    ),
  );

  Widget _shell() => ListenableBuilder(
    listenable: _routes,
    builder: (context, _) => ShellFrame(
      controller: _frame,
      layout: _layout,
      sections: _sections,
      section: _sections.any((each) => each.id == _routes.section)
          ? _routes.section!
          : _sections.first.id,
      onSection: _go,
      breakpoints: const ShellBreakpoints(),
      topBar: Builder(
        builder: (context) => Material(
          color: ShellLook.of(context).bar,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 4),
            child: Row(
              children: [
                if (ShellFrame.of(context).hasNavigation)
                  ToolButton(
                    icon: Icons.menu,
                    tooltip: 'Sections',
                    onPressed: ShellFrame.of(context).openNavigation,
                  ),
                const Expanded(child: Text('Caney check')),
                ToolButton(
                  icon: Icons.search,
                  tooltip: 'Find a command',
                  onPressed: () => palette(context),
                ),
              ],
            ),
          ),
        ),
      ),
      right: ShellPanel(title: 'Panel', body: (_) => const PicturePanel()),
      bottom: ShellPanel(
        title: 'Below',
        size: 220,
        body: (_) => const Center(child: Text('A panel at the bottom')),
      ),
    ),
  );
}
