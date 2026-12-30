import 'package:caney/caney.dart';
import 'package:material_ui/material_ui.dart';

import 'look.dart';
import 'settings.dart';
import 'tasks.dart';

/// The app's window: its sections, the bar over them, the shortcuts and the command palette.
class Shell extends StatefulWidget {
  const Shell({
    super.key,
    required this.settings,
    required this.appearance,
    required this.layout,
    required this.routes,
  });

  final Settings settings;
  final Appearance appearance;
  final ShellLayout layout;
  final ShellRoutes routes;

  @override
  State<Shell> createState() => _ShellState();
}

class _ShellState extends State<Shell> {
  final _frame = ShellFrameController();

  /// The sections, their names in the language in force.
  List<AppSection> get _sections => [
    AppSection(
      id: 'tasks',
      label: widget.appearance.words('app.tasks'),
      icon: Icons.task_alt,
      main: (_) => TasksPage(layout: widget.layout, routes: widget.routes),
    ),
    AppSection(
      id: 'reports',
      label: widget.appearance.words('app.reports'),
      icon: Icons.insights,
      main: (_) => EmptyState(
        icon: Icons.insights,
        title: 'No reports yet',
        body: 'This section waits for something to show.',
        actions: [
          FilledButton(
            onPressed: () => _go('tasks'),
            child: const Text('Go to the tasks'),
          ),
        ],
      ),
    ),
    AppSection(
      id: 'settings',
      label: widget.appearance.words('app.settings'),
      icon: Icons.settings_outlined,
      atFoot: true,
      main: (_) => SettingsPage(widget.settings, widget.appearance),
    ),
  ];

  /// The section in the address, else the one shown last.
  String get _section {
    final id = widget.routes.section ?? widget.layout.section;
    return _sections.any((each) => each.id == id) ? id! : _sections.first.id;
  }

  void _go(String id) {
    widget.layout.select(id);
    widget.routes.go(id);
  }

  void _find() => showCommandPalette(
    context,
    items: [
      for (final each in _sections)
        CommandItem(
          label: each.label,
          icon: each.icon,
          run: () => _go(each.id),
        ),
    ],
  );

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      widget.routes,
      widget.settings,
      widget.appearance,
    ]),
    builder: (context, _) {
      final shortcuts = widget.settings.shortcuts;
      return CallbackShortcuts(
        bindings: shortcuts.bindings({
          'find': _find,
          'rail': () => _frame.frame?.toggleRail(),
          'settings': () => _go('settings'),
        }),
        child: ShellFrame(
          controller: _frame,
          layout: widget.layout,
          // The phone's bar gives way to the narrow rail: a drawer would need a button in the bar below.
          breakpoints: const ShellBreakpoints(compact: 600),
          railNames: widget.settings.names,
          sections: _sections,
          section: _section,
          onSection: _go,
          topBar: Material(
            color: ShellLook.of(context).bar,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 4),
              child: Row(
                children: [
                  Expanded(child: Text(brand.name)),
                  AppearanceButton(appearance: widget.appearance),
                  ToolButton(
                    icon: Icons.search,
                    tooltip: 'Find a command',
                    keys: shortcuts.keys('find'),
                    onPressed: _find,
                  ),
                ],
              ),
            ),
          ),
        ),
      );
    },
  );
}
