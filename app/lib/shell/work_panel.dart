import 'dart:async';

import 'package:caney/shell.dart' show KeptAlive, PanelSlot, ShellMenuItem, ShellTab, TabStrip, ToolButton;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show ChatLookOf;
import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';
import '../session_store.dart';
import '../theme/look.dart';
import 'canoa_layout.dart';
import 'surface.dart';

/// The bar of a panel of surfaces: caney's tab strip with a tab for each surface open in it (each of a surface's own tabs, a
/// terminal's shells, where it has them), a + menu that opens another, and the frame's [controls] at its end; [onBack] first where
/// the panel covers the window. The surface's actions and the move to the other panel are the panel's menu: [workPanelMenu].
class WorkPanelBar extends StatelessWidget {
  const WorkPanelBar({
    super.key,
    required this.slot,
    required this.session,
    required this.surfaces,
    required this.offered,
    this.controls,
    this.onBack,
  });

  final SurfaceSlot slot;
  final ChatSession session;
  final SessionSurfaces surfaces;

  /// What the panel could open for this session.
  final List<WorkSurface> offered;

  /// The frame's buttons for the panel: its menu, fill the work area, close.
  final Widget? controls;

  /// Back to the conversation, where the panel covers it.
  final VoidCallback? onBack;

  Widget _bar(BuildContext context, List<OpenSurface> here, OpenSurface? active) {
    // What each tab is, by the id the strip knows it by: a surface's own tabs where it has them, else the surface.
    final tabs = <ShellTab>[];
    final of = <String, (OpenSurface, SurfaceTab?)>{};
    String? selected;
    for (final each in here) {
      final inside = each.surface.tabs(session, each.controller);
      if (inside.isEmpty) {
        final id = each.surface.id;
        of[id] = (each, null);
        tabs.add(_tab(id, each.title, each.surface.icon, each.surface.badge(session, each.controller)));
        if (identical(each, active)) selected = id;
        continue;
      }
      for (final tab in inside) {
        final id = '${each.surface.id}:${tab.id}';
        of[id] = (each, tab);
        tabs.add(_tab(id, tab.title, each.surface.icon, tab.badge));
        if (identical(each, active) && tab.selected) selected = id;
      }
    }
    // A drag across the bar, from the text beside it, selects no tab's words.
    return SelectionContainer.disabled(
      child: TabStrip(
      key: ValueKey('panel-tabs ${slot.name}'),
      label: context.t('panel.tabs'),
      tabs: tabs,
      selected: selected,
      onSelect: (id) {
        final (surface, tab) = of[id]!;
        tab?.select();
        surfaces.activate(surface.surface.id);
      },
      onClose: (id) {
        final (surface, tab) = of[id]!;
        (tab?.close ?? () => surfaces.close(surface.surface.id))();
      },
      onRename: of.values.any((each) => each.$2?.rename != null)
          ? (id, name) => of[id]?.$2?.rename?.call(name)
          : null,
      addItems: here.isEmpty ? null : () => _newTabs(context),
      addTooltip: context.t('panel.new_tab'),
      leading: onBack == null
          ? null
          : ToolButton(key: const ValueKey('panel-back'), icon: Icons.arrow_back, tooltip: context.t('panel.back'), onPressed: onBack),
      trailing: [?controls],
    ));
  }

  /// A count the surface gives as words, which is a number of things.
  ShellTab _tab(String id, String title, IconData icon, String? count) => ShellTab(id: id, label: title, icon: icon, badge: int.tryParse(count ?? '') ?? 0);

  /// The kinds of tab the + menu offers (each surface says its own), asked when it is opened so that what a host lists since shows.
  /// An entry runs in the press itself, so one that opens a window is still the person's click.
  Future<List<ShellMenuItem>> _newTabs(BuildContext context) async {
    final entries = [for (final each in await Future.wait([for (final surface in offered) surface.newTabs(session, surfaces)])) ...each];
    return [
      for (final each in entries)
        ShellMenuItem(
          label: each.label,
          icon: each.icon,
          onPressed: !each.enabled
              ? null
              : () {
                  each.open(slot);
                  final show = each.openWindow;
                  if (show == null || !context.mounted) return;
                  final windows = SurfaceEnvironment.maybeOf(context)?.windows;
                  if (windows != null && windows.available && windows.openInNewWindows) unawaited(show(context));
                },
        ),
    ];
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      surfaces,
      for (final each in surfaces.inSlot(slot)) ...[
        ?each.surface.tabsChanged(session, each.controller),
        ?each.surface.badgeChanged(session, each.controller),
      ],
    ]),
    builder: (context, _) => _bar(context, surfaces.inSlot(slot), surfaces.activeIn(slot)),
  );
}

/// The entries of the panel [slot]'s menu for [session]: what the chosen surface does for its chosen tab, then a move to the other
/// panel. Read at each press, so what depends on a selection is as it is then.
List<ShellMenuItem> workPanelMenu(BuildContext context, {required SurfaceSlot slot, required ChatSession session, required SessionSurfaces surfaces, required CanoaLayout layout}) {
  final right = slot == SurfaceSlot.right;
  final other = right ? SurfaceSlot.bottom : SurfaceSlot.right;
  final active = surfaces.activeIn(slot);
  if (active == null) return const [];
  final actions = active.surface.actions(context, session, active.controller);
  final canMove = active.surface.placements.contains(other);
  return [
    for (final each in actions) ShellMenuItem(label: each.label, onPressed: each.enabled ? () => each.run(context) : null),
    if (canMove)
      ShellMenuItem(
        label: context.t(right ? 'panel.move_bottom' : 'panel.move_right'),
        onPressed: () {
          surfaces.move(active.surface.id, other);
          // The panel it went to is the one to see it in.
          layout.showPanel(right ? PanelSlot.bottom : PanelSlot.right);
        },
      ),
  ];
}

/// What a panel of surfaces shows: the chosen surface, or a launcher while none is open. Every open surface stays built while
/// another is chosen, so none starts over.
class WorkPanelBody extends StatelessWidget {
  const WorkPanelBody({super.key, required this.slot, required this.session, required this.surfaces, required this.offered});

  final SurfaceSlot slot;
  final ChatSession session;
  final SessionSurfaces surfaces;

  /// What the panel could open for this session.
  final List<WorkSurface> offered;

  Widget _launcher(BuildContext context) {
    final look = context.chatLook;
    return Center(
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(24),
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          Text(context.t('panel.launcher'), textAlign: TextAlign.center, style: Theme.of(context).textTheme.titleMedium),
          const SizedBox(height: 4),
          Text(context.t('panel.launcher_hint'),
              textAlign: TextAlign.center, style: TextStyle(color: look.muted, fontSize: 12)),
          const SizedBox(height: 12),
          if (offered.isEmpty) Text(context.t('panel.launcher_empty'), textAlign: TextAlign.center, style: TextStyle(color: look.muted)),
          for (final each in offered)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 2),
              child: OutlinedButton.icon(
                key: ValueKey('launch ${each.id}'),
                onPressed: () => surfaces.openSurface(each, slot),
                icon: Icon(each.icon, size: 18),
                label: Text(each.title),
              ),
            ),
        ]),
      ),
    );
  }

  Widget _body(BuildContext context, List<OpenSurface> here, OpenSurface? active) {
    if (here.isEmpty) return _launcher(context);
    return Stack(fit: StackFit.expand, children: [
      for (final each in here)
        KeptAlive(
          key: ValueKey('surface ${each.surface.id}'),
          shown: identical(each, active),
          child: KeyedSubtree(key: each.key, child: _built(context, each)),
        ),
    ]);
  }

  /// A surface that fails to build says so in its place: the conversation and the other surfaces go on.
  Widget _built(BuildContext context, OpenSurface each) {
    try {
      return each.surface.build(context, session, each.controller);
    } on Object catch (error) {
      return Center(child: Padding(padding: const EdgeInsets.all(16), child: Text(context.t('panel.failed', {'title': each.title, 'why': '$error'}), textAlign: TextAlign.center)));
    }
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: surfaces,
    builder: (context, _) => Material(
      color: context.shellLook.rail,
      child: _body(context, surfaces.inSlot(slot), surfaces.activeIn(slot)),
    ),
  );
}
