import 'package:caney/shell.dart' show KeptAlive, ShellWords, SplitPane, chord;
import 'package:flutter/foundation.dart' show TargetPlatform, defaultTargetPlatform;
import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';

import '../assistant/assistant.dart';
import '../l10n/app_text.dart';
import '../store/store_jobs.dart';
import '../theme/look.dart';
import 'layout_controls.dart';
import 'canoa_layout.dart';
import 'section_rail.dart';
import 'sections.dart';

/// A shortcut as the person reads it on this platform: "Ctrl+B", or "⌘B" on a Mac.
String shortcutLabel(String key) => defaultTargetPlatform == TargetPlatform.macOS ? '⌘$key' : 'Ctrl+$key';

/// What a section's main view can ask of the shell it sits in.
class ShellScope extends InheritedWidget {
  const ShellScope({super.key, required this.narrow, required this.openNavigation, required this.layout, this.tasks, required super.child});

  /// Whether the selector and the index are in a drawer.
  final bool narrow;

  /// Opens the drawer; only meaningful when [narrow].
  final VoidCallback openNavigation;
  final CanoaLayout layout;

  /// The Store's tasks holder, when the shell shows a tasks area.
  final StoreJobs? tasks;

  static ShellScope? maybeOf(BuildContext context) => context.dependOnInheritedWidgetOfExactType<ShellScope>();

  /// The button that opens the drawer on a narrow window, for a page's own app bar; null on a wide one.
  static Widget? menuButton(BuildContext context) {
    final scope = maybeOf(context);
    if (scope == null || !scope.narrow) return null;
    return IconButton(key: const ValueKey('open-navigation'), tooltip: context.t('shell.sections'), icon: const Icon(Icons.menu), onPressed: scope.openNavigation);
  }

  @override
  bool updateShouldNotify(ShellScope oldWidget) => narrow != oldWidget.narrow || layout != oldWidget.layout || tasks != oldWidget.tasks;
}

/// The three areas: the section selector, the selected section's index, and its main view. A narrow window puts the selector and
/// the index in a drawer. A section's main view is built when first shown and kept while another is, so its state stays.
class AppShell extends StatefulWidget {
  const AppShell({
    super.key,
    required this.layout,
    required this.sections,
    required this.narrow,
    this.account,
    this.accountDetail,
    this.onSignOut,
    this.onSwitchUser,
    this.indexWidth = 260,
    this.banner,
    this.selector = true,
    this.tasks,
    this.assistant,
    this.assistantKeys,
  });

  /// The assistant, whose button the selector shows while the host has one, and the keys that open it as the person has them set.
  final AssistantController? assistant;
  final String? assistantKeys;

  /// The host's installs, updates and removals, for the button at the foot of the selector.
  final StoreJobs? tasks;

  /// Whether the section selector shows. The chat-only app has one section, so it has none.
  final bool selector;

  final CanoaLayout layout;
  final List<AppSection> sections;
  final bool narrow;
  final String? account;
  final String? accountDetail;
  final Future<void> Function()? onSignOut;
  final VoidCallback? onSwitchUser;

  /// The index's width until the person changes it.
  final double indexWidth;

  /// A notice across the top of the window, above the selector, the index and the main view.
  final Widget? banner;

  /// Whether a window of this width is narrow.
  static bool isNarrow(double width) => width < 730;

  @override
  State<AppShell> createState() => _AppShellState();
}

class _AppShellState extends State<AppShell> {
  final _scaffold = GlobalKey<ScaffoldState>();
  final Set<String> _shown = {};

  /// Keeps the sections' views alive when the index appears and goes, which moves them in the tree.
  final _mainKey = GlobalKey();

  AppSection get _current => widget.sections.firstWhere(
    (section) => section.id == widget.layout.section,
    orElse: () => widget.sections.first,
  );

  void _select(String id) {
    widget.layout.select(id);
    if (widget.narrow && widget.sections.firstWhere((section) => section.id == id).index == null) {
      _scaffold.currentState?.closeDrawer();
    }
  }

  Widget _selector(AppSection current) => SectionRail(
    sections: widget.sections,
    selected: current.id,
    onSelect: _select,
    account: widget.account,
    accountDetail: widget.accountDetail,
    onSignOut: widget.onSignOut,
    onSwitchUser: widget.onSwitchUser,
    tasks: widget.tasks,
    assistant: widget.assistant,
    assistantKeys: widget.assistantKeys,
  );

  Widget _stack(AppSection current) {
    _shown.add(current.id);
    return Stack(fit: StackFit.expand, children: [
      for (final section in widget.sections)
        if (_shown.contains(section.id))
          KeptAlive(key: ValueKey('main ${section.id}'), shown: section.id == current.id, child: section.main),
    ]);
  }

  /// Hides or shows the index of the section shown; on a narrow window it opens the drawer, where the index is.
  void _toggleIndex() {
    final current = _current;
    if (widget.narrow) {
      _scaffold.currentState?.openDrawer();
    } else if (current.index != null) {
      widget.layout.toggleSide(current.id);
    }
  }

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {chord(LogicalKeyboardKey.keyB): _toggleIndex},
    child: Focus(autofocus: true, skipTraversal: true, child: _build(context)),
  );

  Widget _under(Widget child) => widget.banner == null
      ? child
      : Column(children: [widget.banner!, Expanded(child: child)]);

  Widget _build(BuildContext context) => ListenableBuilder(
    listenable: widget.layout,
    builder: (context, _) {
      final current = _current;
      final layout = widget.layout;
      final main = ShellScope(
        key: _mainKey,
        narrow: widget.narrow,
        layout: layout,
        tasks: widget.tasks,
        openNavigation: () => _scaffold.currentState?.openDrawer(),
        child: Stack(fit: StackFit.expand, children: [
          _stack(current),
          if (!widget.narrow && current.index != null && !current.ownsLayoutControls)
            Positioned(
              top: 6,
              right: 8,
              child: LayoutControls(layout: layout, section: current.id, hasIndex: true, hasRight: false, hasBottom: false, menu: false),
            )
          else
            const SizedBox.shrink(),
        ]),
      );
      if (widget.narrow) {
        return Scaffold(
          key: _scaffold,
          drawer: Drawer(
            width: (widget.selector ? context.shellLook.iconRailWidth : 0) + 304,
            child: SafeArea(
              child: Row(children: [
                if (widget.selector) _selector(current),
                Expanded(child: current.index ?? ColoredBox(color: context.shellLook.rail, child: const SizedBox.expand())),
              ]),
            ),
          ),
          body: SafeArea(child: _under(main)),
        );
      }
      final hidden = layout.sideCollapsed(current.id);
      return Scaffold(
        key: _scaffold,
        body: SafeArea(
          child: _under(Row(children: [
            if (widget.selector) ...[_selector(current), const VerticalDivider(width: 1)],
            Expanded(
              child: current.index == null || hidden
                  ? main
                  : SplitPane(
                      first: current.index!,
                      second: main,
                      size: layout.indexWidth(current.id, widget.indexWidth),
                      defaultSize: widget.indexWidth,
                      minSize: CanoaLayout.minIndex,
                      maxSize: CanoaLayout.maxIndex,
                      otherMin: 0,
                      label: ShellWords.of(context).resizeSide,
                      onChanged: (width) => layout.setSideWidth(current.id, width),
                      // Home or a double click puts the index back at the look's own width, which follows a change of look.
                      onEnd: (width) => width == widget.indexWidth
                          ? layout.setSideWidth(current.id, null)
                          : layout.setSideWidth(current.id, width, keep: true),
                    ),
            ),
          ])),
        ),
      );
    },
  );
}
