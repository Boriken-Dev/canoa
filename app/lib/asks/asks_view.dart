/// The list of what agents left for the person: all of it, or one conversation's, filtered by where each stands and by workspace.
/// One widget, in the section of the rail and in the side panel, at any width.
///
/// A card stays in the list it was answered in, saying what became of the answer, until another list is chosen.
library;

import 'package:canoa_client/asks/ask.dart';
import 'package:coqui_acp_chat_ui/coqui_acp_chat_ui.dart' show ChatLookOf;
import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';
import '../listenable.dart';
import '../theme/look.dart';
import 'ask_card.dart';
import 'asks_feature.dart';

class AsksView extends StatefulWidget {
  const AsksView({super.key, required this.feature, this.session});

  final AsksFeature feature;

  /// Only the asks of this conversation; null for every one, with a heading and the choice of a workspace.
  final String? session;

  /// The widest the cards are drawn.
  static const double width = 760;

  @override
  State<AsksView> createState() => _AsksViewState();
}

class _AsksViewState extends State<AsksView> {
  AskGroup _group = AskGroup.open;
  String? _workspace;

  /// The cards of the list shown, in the order they came into it.
  final _order = <String>[];

  /// Which cards are open, once decided.
  final _expanded = <String, bool>{};

  /// An ask brought up on purpose, which stays on top.
  String? _pinned;
  final _scroll = ScrollController();

  @override
  void initState() {
    super.initState();
    if (widget.session == null) {
      widget.feature.revealed.addListener(_reveal);
      _reveal();
    }
  }

  @override
  void didUpdateWidget(AsksView old) {
    super.didUpdateWidget(old);
    if (old.session != widget.session) _order.clear();
  }

  @override
  void dispose() {
    widget.feature.revealed.removeListener(_reveal);
    _scroll.dispose();
    super.dispose();
  }

  /// Brings up the ask the app was told to show: its list, on top, open.
  void _reveal() {
    final id = widget.feature.revealed.value;
    final ask = id == null ? null : widget.feature.model[id];
    if (ask == null) return;
    setState(() {
      _group = ask.group;
      _workspace = null;
      _order
        ..clear()
        ..add(ask.id);
      _expanded[ask.id] = true;
      _pinned = ask.id;
    });
    if (_scroll.hasClients) _scroll.jumpTo(0);
  }

  void _choose(AskGroup group, String? workspace) => setState(() {
    _group = group;
    _workspace = workspace;
    _order.clear();
    _pinned = null;
  });

  List<String> _listed() {
    final model = widget.feature.model;
    final matching = model.shown(_group, workspace: _workspace, session: widget.session);
    final held = _order.toSet();
    // What is new goes on top; what is already there keeps its place, whatever became of it.
    final fresh = [for (final ask in matching) if (!held.contains(ask.id)) ask.id];
    _order.insertAll(_pinned != null && _order.firstOrNull == _pinned ? 1 : 0, fresh);
    return _order;
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.feature.model.listenable,
    builder: (context, _) {
      final model = widget.feature.model;
      final ids = _listed();
      return Material(
        color: widget.session == null ? Theme.of(context).scaffoldBackgroundColor : context.shellLook.rail,
        child: FocusTraversalGroup(
          child: Center(
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: AsksView.width),
              child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                _filters(context),
                if (model.error case final why?)
                  Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 16),
                    child: Wrap(spacing: 8, crossAxisAlignment: WrapCrossAlignment.center, children: [
                      Semantics(liveRegion: true, child: Text(context.t('asks.failed', {'why': why}), key: const Key('asks-failed'))),
                      TextButton(key: const Key('asks-retry'), onPressed: model.refresh, child: Text(context.t('asks.retry'))),
                    ]),
                  ),
                Expanded(
                  child: ids.isEmpty
                      ? _empty(context)
                      : ListView.builder(
                          key: const Key('asks-list'),
                          controller: _scroll,
                          padding: const EdgeInsets.only(bottom: 24),
                          itemCount: ids.length,
                          findChildIndexCallback: (key) {
                            final at = ids.indexOf((key as ValueKey<String>).value);
                            return at < 0 ? null : at;
                          },
                          itemBuilder: (context, index) {
                            final id = ids[index];
                            // Decided once, so that a card does not close under the person when their answer moves it on.
                            final expanded = _expanded.putIfAbsent(id, () => index == 0 && _group == AskGroup.open);
                            return AskCard(
                              key: ValueKey(id),
                              feature: widget.feature,
                              id: id,
                              expanded: expanded,
                              onExpanded: (open) => setState(() => _expanded[id] = open),
                            );
                          },
                        ),
                ),
              ]),
            ),
          ),
        ),
      );
    },
  );

  Widget _filters(BuildContext context) {
    final model = widget.feature.model;
    final look = context.chatLook;
    final workspaces = model.workspaces;
    int count(AskGroup group) => group == AskGroup.open
        ? model.shown(group, workspace: _workspace, session: widget.session).where((ask) => !ask.later(model.now)).length
        : model.shown(group, workspace: _workspace, session: widget.session).length;
    return Padding(
      padding: const EdgeInsets.fromLTRB(12, 8, 12, 4),
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        if (widget.session == null)
          Padding(
            padding: const EdgeInsets.fromLTRB(4, 4, 4, 8),
            child: Semantics(header: true, child: Text(context.t('asks.title'), style: TextStyle(color: look.text, fontSize: 20, fontWeight: FontWeight.w600))),
          ),
        Wrap(spacing: 8, runSpacing: 6, crossAxisAlignment: WrapCrossAlignment.center, children: [
          for (final group in AskGroup.values)
            ChoiceChip(
              key: Key('asks-filter-${group.name}'),
              selected: _group == group,
              onSelected: (_) => _choose(group, _workspace),
              label: Text([context.t('asks.${group.name}'), if (group != AskGroup.settled && count(group) > 0) '${count(group)}'].join(' ')),
            ),
          if (widget.session == null && workspaces.length > 1)
            // Bounded, so that a long name is cut rather than pushed past the edge; wider with larger text.
            ConstrainedBox(
              constraints: BoxConstraints(maxWidth: MediaQuery.textScalerOf(context).scale(220)),
              child: DropdownButton<String>(
                key: const Key('asks-workspace'),
                isExpanded: true,
                value: workspaces.contains(_workspace) ? _workspace : '',
                onChanged: (value) => _choose(_group, value == null || value.isEmpty ? null : value),
                items: [
                  DropdownMenuItem(value: '', child: Text(context.t('asks.all_workspaces'), overflow: TextOverflow.ellipsis)),
                  for (final workspace in workspaces)
                    DropdownMenuItem(
                      value: workspace,
                      child: Tooltip(
                        message: workspace,
                        child: Text(widget.feature.actions.workspaceName?.call(workspace) ?? folderName(workspace), overflow: TextOverflow.ellipsis),
                      ),
                    ),
                ],
              ),
            ),
        ]),
      ]),
    );
  }

  Widget _empty(BuildContext context) {
    final model = widget.feature.model;
    if (!model.loaded) {
      return model.error != null ? const SizedBox.shrink() : Center(child: CircularProgressIndicator(semanticsLabel: context.t('asks.loading')));
    }
    final name = widget.session != null && _group == AskGroup.open ? 'open_here' : _group.name;
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(24),
        child: Text(context.t('asks.empty.$name'), key: const Key('asks-empty'), textAlign: TextAlign.center, style: TextStyle(color: context.chatLook.muted)),
      ),
    );
  }
}
