import 'dart:async';

import 'package:caney/shell.dart' show KeptAlive, PanelSlot;
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show ChatLookOf;
import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';
import '../session_store.dart';
import '../theme/look.dart';
import 'canoa_layout.dart';
import 'surface.dart';

/// The bar of a panel of surfaces: a tab for each surface open in it, a + menu that opens another, the panel's own menu (the
/// surface's actions, a move to the other panel) and the frame's [controls]; [onBack] first where the panel covers the window.
class WorkPanelBar extends StatelessWidget {
  const WorkPanelBar({
    super.key,
    required this.slot,
    required this.session,
    required this.surfaces,
    required this.offered,
    required this.layout,
    this.controls,
    this.onBack,
  });

  final SurfaceSlot slot;
  final ChatSession session;
  final SessionSurfaces surfaces;

  /// What the panel could open for this session.
  final List<WorkSurface> offered;
  final CanoaLayout layout;

  /// The frame's buttons for the panel: a window, its placement, fill the work area, close.
  final Widget? controls;

  /// Back to the conversation, where the panel covers it.
  final VoidCallback? onBack;

  bool get _right => slot == SurfaceSlot.right;

  Widget _bar(BuildContext context, List<OpenSurface> here, OpenSurface? active) {
    final other = _right ? SurfaceSlot.bottom : SurfaceSlot.right;
    final canMove = active != null && active.surface.placements.contains(other);
    // Read when the menu opens, so what depends on a selection is as it is then.
    List<SurfaceAction> actionsNow() => active == null ? const <SurfaceAction>[] : active.surface.actions(context, session, active.controller);
    return Material(
      color: context.shellLook.bar,
      child: SizedBox(
        height: 44,
        child: Row(children: [
          if (onBack case final back?)
            IconButton(
              key: const ValueKey('panel-back'),
              tooltip: context.t('panel.back'),
              icon: const Icon(Icons.arrow_back),
              onPressed: back,
            ),
          Expanded(
            child: ListView(
              scrollDirection: Axis.horizontal,
              padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 6),
              children: [
                for (final each in here)
                  if (each.surface.tabs(session, each.controller) case final inside when inside.isNotEmpty)
                    for (final tab in inside)
                      Padding(
                        padding: const EdgeInsetsDirectional.only(end: 4),
                        child: _Tab(
                          key: ValueKey('tab ${each.surface.id}:${tab.id}'),
                          title: tab.title,
                          icon: each.surface.icon,
                          badge: tab.badge,
                          closeKey: ValueKey('close ${each.surface.id}:${tab.id}'),
                          selected: identical(each, active) && tab.selected,
                          onSelect: () {
                            tab.select();
                            surfaces.activate(each.surface.id);
                          },
                          onClose: tab.close ?? () => surfaces.close(each.surface.id),
                        ),
                      )
                  else
                    Padding(
                      padding: const EdgeInsetsDirectional.only(end: 4),
                      child: _Tab(
                        key: ValueKey('tab ${each.surface.id}'),
                        title: each.title,
                        icon: each.surface.icon,
                        badge: each.surface.badge(session, each.controller),
                        closeKey: ValueKey('close ${each.surface.id}'),
                        selected: identical(each, active),
                        onSelect: () => surfaces.activate(each.surface.id),
                        onClose: () => surfaces.close(each.surface.id),
                      ),
                    ),
              ],
            ),
          ),
          if (here.isNotEmpty)
            Builder(
              builder: (button) => IconButton(
                key: const ValueKey('panel-add'),
                tooltip: context.t('panel.new_tab'),
                icon: const Icon(Icons.add, size: 20),
                padding: EdgeInsets.zero,
                onPressed: () => unawaited(_chooseNew(button)),
              ),
            ),
          if (actionsNow().isNotEmpty || canMove)
            PopupMenuButton<String>(
              key: const ValueKey('panel-more'),
              tooltip: context.t('panel.actions'),
              icon: const Icon(Icons.more_horiz, size: 20),
              padding: EdgeInsets.zero,
              onSelected: (value) {
                if (value.startsWith('action:')) {
                  for (final each in actionsNow()) {
                    if (value == 'action:${each.id}') each.run(context);
                  }
                  return;
                }
                if (value == 'move') {
                  surfaces.move(active!.surface.id, other);
                  // The panel it went to is the one to see it in.
                  layout.showPanel(_right ? PanelSlot.bottom : PanelSlot.right);
                }
              },
              itemBuilder: (_) => [
                for (final each in actionsNow())
                  PopupMenuItem(key: ValueKey('action ${active!.surface.id} ${each.id}'), value: 'action:${each.id}', enabled: each.enabled, child: Text(each.label)),
                if (actionsNow().isNotEmpty && canMove) const PopupMenuDivider(),
                if (canMove) PopupMenuItem(value: 'move', child: Text(context.t(_right ? 'panel.move_bottom' : 'panel.move_right'))),
              ],
            ),
          ?controls,
        ]),
      ),
    );
  }

  /// The kinds of tab the + menu offers (each surface says its own), asked when it is opened so that what a host lists since shows.
  Future<void> _chooseNew(BuildContext button) async {
    final box = button.findRenderObject()! as RenderBox;
    final overlay = Overlay.of(button).context.findRenderObject()! as RenderBox;
    final corner = RelativeRect.fromRect(
      Rect.fromPoints(box.localToGlobal(Offset.zero, ancestor: overlay), box.localToGlobal(box.size.bottomRight(Offset.zero), ancestor: overlay)),
      Offset.zero & overlay.size,
    );
    final entries = [for (final each in await Future.wait([for (final surface in offered) surface.newTabs(session, surfaces)])) ...each];
    if (entries.isEmpty || !button.mounted) return;
    final chosen = await showMenu<NewTab>(
      context: button,
      position: corner,
      items: [
        for (final each in entries)
          PopupMenuItem(
            key: ValueKey(each.key),
            value: each,
            enabled: each.enabled,
            child: Text.rich(TextSpan(children: [WidgetSpan(alignment: PlaceholderAlignment.middle, child: Icon(each.icon, size: 18)), TextSpan(text: '  ${each.label}')])),
          ),
      ],
    );
    if (chosen == null) return;
    chosen.open(slot);
    final show = chosen.openWindow;
    if (show == null || !button.mounted) return;
    final windows = SurfaceEnvironment.maybeOf(button)?.windows;
    if (windows != null && windows.available && windows.openInNewWindows) unawaited(show(button));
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

class _Tab extends StatelessWidget {
  const _Tab({super.key, required this.title, required this.icon, this.badge, required this.closeKey, required this.selected, required this.onSelect, required this.onClose});

  final String title;
  final IconData icon;
  final String? badge;
  final Key closeKey;
  final bool selected;
  final VoidCallback onSelect, onClose;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Semantics(
      button: true,
      selected: selected,
      label: badge == null ? title : '$title ($badge)',
      child: Material(
        color: selected ? context.shellLook.selected : Colors.transparent,
        borderRadius: BorderRadius.circular(8),
        child: InkWell(
          borderRadius: BorderRadius.circular(8),
          onTap: onSelect,
          child: Padding(
            padding: const EdgeInsets.only(left: 10),
            child: Row(mainAxisSize: MainAxisSize.min, children: [
              Icon(icon, size: 16, color: selected ? scheme.primary : scheme.onSurfaceVariant),
              const SizedBox(width: 6),
              Text(title, style: TextStyle(fontSize: 13, fontWeight: selected ? FontWeight.w600 : FontWeight.w400)),
              if (badge != null) ...[
                const SizedBox(width: 6),
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
                  decoration: BoxDecoration(
                    color: scheme.primary.withValues(alpha: 0.16),
                    borderRadius: BorderRadius.circular(9),
                  ),
                  child: Text(
                    badge!,
                    style: TextStyle(fontSize: 11, fontWeight: FontWeight.w600, color: scheme.primary),
                  ),
                ),
              ],
              if (selected)
                IconButton(
                  key: closeKey,
                  tooltip: context.t('panel.close_tab', {'title': title}),
                  visualDensity: VisualDensity.compact,
                  iconSize: 14,
                  icon: const Icon(Icons.close),
                  onPressed: onClose,
                )
              else
                const SizedBox(width: 10),
            ]),
          ),
        ),
      ),
    );
  }
}
