import 'package:caney/shell.dart'
    show AppSection, BackHandler, DeferredPart, DeferredView, ShellBreakpoints, ShellFrame, ShellFrameController, ShellNotices, ShellPanel;
import 'package:flutter/foundation.dart' show TargetPlatform, ValueListenable, defaultTargetPlatform;
import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';
import '../selectable.dart';
import '../theme/interface_zoom.dart';
import '../store/store_jobs.dart';
import '../theme/look.dart';
import 'canoa_layout.dart';
import 'layout_controls.dart';
import 'package:caney/appearance.dart' show AppWordsScope;

/// A shortcut as the person reads it on this platform: "Ctrl+B", or "⌘B" on a Mac.
String shortcutLabel(String key) => defaultTargetPlatform == TargetPlatform.macOS ? '⌘$key' : 'Ctrl+$key';

/// Where the frame changes form: the icon rail from 730 logical pixels, the drawer below; never labels beside the icons and never a
/// phone bar. Panels lie beside the main view from the same width and fill the window below it. `short` is 0: the rail is the icon
/// rail at every height, as there is no labelled one to narrow.
const canoaBreakpoints = ShellBreakpoints(phone: 0, compact: 730, wide: double.infinity, short: 0, panelBeside: 730);

/// The extension's side panel, which is narrow whatever its width or height: `short` is 0, a low panel is no phone on its side.
const panelViewBreakpoints = ShellBreakpoints(
  phone: 0,
  compact: double.infinity,
  wide: double.infinity,
  short: 0,
  panelBeside: double.infinity,
  panelSheet: double.infinity,
);

/// A section of Canoa's: its index between 200 and 480 pixels wide, and, when [main] has no header of its own to hold it, the
/// toggle of the index at the main view's top end.
///
/// On a narrow window the frame puts a header with the button that opens the navigation over [main]. A page that draws
/// [ShellScope.menuButton] in a bar of its own says so with [ownsMenuButton]; the frame's header then stands only while a
/// [DeferredView] given as [main] has not loaded the page.
AppSection canoaSection({
  required String id,
  required String label,
  IconData? icon,
  String? symbol,
  String? tooltip,
  bool atFoot = false,
  Widget? index,
  required Widget main,
  bool ownsLayoutToggles = false,
  bool ownsMenuButton = false,
  ShellPanel? right,
  ShellPanel? bottom,
  ValueListenable<int>? badge,
}) => AppSection(
  id: id,
  label: label,
  tooltip: tooltip,
  icon: icon,
  badge: badge,
  symbol: _RailMark(id: id, icon: icon, symbol: symbol),
  atFoot: atFoot,
  sideMin: CanoaLayout.minIndex,
  sideMax: CanoaLayout.maxIndex,
  side: index == null ? null : (_) => index,
  right: right,
  bottom: bottom,
  main: (_) => _SectionFrame(
    section: id,
    indexToggle: index != null && !ownsLayoutToggles,
    ownsMenuButton: ownsMenuButton,
    loading: main is DeferredView ? main.part : null,
    child: main,
  ),
);

/// caney's frame as Canoa draws it: icons alone in the rail, the rail beside the index in the drawer, each index at the look's width
/// until the person drags it, and [ShellScope] for the sections. While it is drawn, [layout] reaches the frame and [offers].
class CanoaFrame extends StatefulWidget {
  const CanoaFrame({
    super.key,
    required this.layout,
    required this.sections,
    this.breakpoints = canoaBreakpoints,
    this.tasks,
    this.controller,
    this.offers,
    this.strips = const [],
    this.railFoot,
  });

  final CanoaLayout layout;
  final List<AppSection> sections;
  final ShellBreakpoints breakpoints;
  final StoreJobs? tasks;
  final ShellFrameController? controller;

  /// Says whether each panel has anything to show.
  final PanelOffers? offers;

  /// Notices across the top of the window, above the rail, the index and the main view.
  final List<Widget> strips;

  /// Under the rail's entries: the assistant, the tasks and the account.
  final Widget? railFoot;

  @override
  State<CanoaFrame> createState() => _CanoaFrameState();
}

class _CanoaFrameState extends State<CanoaFrame> {
  ShellFrameController? _own;

  /// The sections gone through since Conversations, the one shown last: where Back goes.
  final _trail = <String>[];

  void _follow() {
    final shown = widget.layout.section;
    final at = _trail.indexOf(shown);
    if (shown == CanoaLayout.conversations) {
      _trail.clear();
    } else if (at < 0) {
      _trail.add(shown);
    } else {
      _trail.removeRange(at + 1, _trail.length);
    }
  }

  void _back() => _controller.frame?.select(_trail.length > 1 ? _trail[_trail.length - 2] : CanoaLayout.conversations);

  ShellFrameController get _controller => widget.controller ?? (_own ??= ShellFrameController());

  void _link() {
    widget.layout
      ..frame = _controller
      ..offerPanels(widget.offers);
  }

  void _unlink(CanoaLayout layout) {
    if (!identical(layout.frame, _controller)) return;
    layout
      ..frame = null
      ..offerPanels(null);
  }

  @override
  void initState() {
    super.initState();
    widget.layout.addListener(_follow);
    _follow();
    _link();
  }

  @override
  void didUpdateWidget(CanoaFrame old) {
    super.didUpdateWidget(old);
    if (!identical(old.layout, widget.layout)) {
      old.layout.removeListener(_follow);
      widget.layout.addListener(_follow);
      _trail.clear();
      _follow();
    }
    if (!identical(old.layout, widget.layout) || !identical(old.controller, widget.controller) || old.offers != widget.offers) {
      _unlink(old.layout);
      _link();
    }
  }

  @override
  void dispose() {
    widget.layout.removeListener(_follow);
    _unlink(widget.layout);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ShellScope(
    layout: widget.layout,
    tasks: widget.tasks,
    back: _back,
    child: ShellFrame(
      controller: _controller,
      layout: widget.layout,
      breakpoints: widget.breakpoints,
      drawerIcons: true,
      sideWidth: context.shellLook.railWidth,
      strips: widget.strips,
      railFoot: widget.railFoot,
      sections: widget.sections,
      wrapWindow: _wrapWindow,
      // The app's queue, above its navigator; a frame drawn alone makes its own.
      notices: ShellNotices.maybeOf(context),
    ),
  );
}

/// A panel in a window of its own as the app draws it: its words, zoom and selection, and [PanelInWindow] for its surfaces. Its
/// notices are the window's, which the frame gives it.
Widget _wrapWindow(BuildContext app, Widget child) => AppWordsScope(
  words: AppText.of(app),
  child: PanelInWindow(
    child: InterfaceZoom(
      factor: app.findAncestorWidgetOfExactType<InterfaceZoom>()?.factor ?? 1,
      child: Selectable(child: child),
    ),
  ),
);

/// Marks a panel drawn in a window of its own: a terminal or a file in it is already in a window, so it offers none of its own,
/// and nothing in it reaches the frame.
class PanelInWindow extends InheritedWidget {
  const PanelInWindow({super.key, required super.child});

  static bool of(BuildContext context) => context.dependOnInheritedWidgetOfExactType<PanelInWindow>() != null;

  @override
  bool updateShouldNotify(PanelInWindow oldWidget) => false;
}

/// A section's mark in the rail, in the accent while the section shows; the look's `onSelected` stays the text colour that the
/// index rows and the palette draw a chosen row in.
class _RailMark extends StatelessWidget {
  const _RailMark({required this.id, this.icon, this.symbol});

  final String id;
  final IconData? icon;
  final String? symbol;

  @override
  Widget build(BuildContext context) {
    final on = ShellScope.maybeOf(context) != null && ShellFrame.of(context).section == id;
    final color = on ? Theme.of(context).colorScheme.primary : null;
    return symbol == null ? Icon(icon, color: color) : SymbolIcon(symbol!, color: color);
  }
}

/// What Canoa's sections can ask of the shell they sit in, beside caney's frame.
class ShellScope extends InheritedWidget {
  const ShellScope({super.key, required this.layout, this.tasks, this.back, required super.child});

  final CanoaLayout layout;

  /// Goes to the section shown before this one.
  final VoidCallback? back;

  /// The Store's tasks holder, when the shell shows a tasks area.
  final StoreJobs? tasks;

  static ShellScope? maybeOf(BuildContext context) => context.dependOnInheritedWidgetOfExactType<ShellScope>();

  /// Whether the rail and the section's index are in a drawer; false outside the shell.
  static bool narrow(BuildContext context) => maybeOf(context) != null && ShellFrame.of(context).hasNavigation;

  /// The button that opens the drawer on a narrow window, for a page's own app bar; null on a wide one.
  static Widget? menuButton(BuildContext context) {
    if (!narrow(context)) return null;
    return IconButton(
      key: const ValueKey('open-navigation'),
      tooltip: context.t('shell.sections'),
      icon: const Icon(Icons.menu),
      onPressed: ShellFrame.of(context).openNavigation,
    );
  }

  /// [menuButton] in a header of its own, for a page or a state of one with no bar; null on a wide window.
  static Widget? menuHeader(BuildContext context) {
    final button = menuButton(context);
    if (button == null) return null;
    return SafeArea(
      bottom: false,
      child: Align(
        alignment: AlignmentDirectional.centerStart,
        child: Padding(padding: const EdgeInsetsDirectional.only(start: 4), child: Material(type: MaterialType.transparency, child: button)),
      ),
    );
  }

  @override
  bool updateShouldNotify(ShellScope oldWidget) => layout != oldWidget.layout || tasks != oldWidget.tasks;
}

/// A section's main view. On a narrow window it has the header with the button that opens the navigation, where the page
/// has none of its own; on a wide one the toggle of its index at the top end, where [indexToggle]. Back from any section
/// but Conversations goes to the one shown before.
class _SectionFrame extends StatelessWidget {
  const _SectionFrame({required this.section, required this.indexToggle, required this.ownsMenuButton, this.loading, required this.child});

  final String section;
  final bool indexToggle, ownsMenuButton;

  /// The page's code, while it may not be here to draw its own button.
  final DeferredPart? loading;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final scope = ShellScope.maybeOf(context);
    final narrow = ShellScope.narrow(context);
    return BackHandler(
      onBack: section == CanoaLayout.conversations ? null : scope?.back,
      child: ListenableBuilder(
        listenable: loading ?? const AlwaysStoppedAnimation(0),
        child: child,
        builder: (context, child) {
          final header = ownsMenuButton && (loading?.isReady ?? true) ? null : ShellScope.menuHeader(context);
          return Stack(fit: StackFit.expand, children: [
            Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
              header ?? const SizedBox.shrink(),
              Expanded(child: MediaQuery.removePadding(context: context, removeTop: header != null, child: child!)),
            ]),
            if (indexToggle && scope != null && !narrow)
              PositionedDirectional(
                top: 6,
                end: 8,
                child: LayoutToggles(layout: scope.layout, section: section, hasIndex: true, hasRight: false, hasBottom: false, menu: false),
              ),
          ]);
        },
      ),
    );
  }
}
