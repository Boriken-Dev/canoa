import 'dart:async';


import 'package:caney/shell.dart' show openAddress;
import 'package:material_ui/material_ui.dart';

import '../desktop/control_client.dart' show hostWords;
import '../l10n/app_text.dart';
import '../session_store.dart';
import '../surfaces/a2ui/model.dart';
import '../surfaces/a2ui/view.dart';
import '../surfaces/files_surface.dart';
import 'panel_tabs.dart';
import 'surface.dart';

/// An A2UI tab whose messages and button events belong to a host provider.
class ProviderPanelSurface extends WorkSurface {
  const ProviderPanelSurface(this.kind, this.kinds);

  final PanelTabKind kind;
  final PanelTabKinds kinds;

  @override
  String get id => 'surface:${kind.id}';
  @override
  String get title => kind.title;
  @override
  IconData get icon => kind.iconData;
  @override
  List<SurfaceSlot> get placements => [kind.place];

  @override
  bool available(ChatSession session) => true;

  @override
  Widget build(BuildContext context, ChatSession session, SurfaceController controller) {
    final folder = FilesSurface.workspaceOf(session);
    return _ProviderPanelView(
      key: ValueKey((session.id, folder, kind.id, kinds)),
      kind: kind,
      kinds: kinds,
      folder: folder,
    );
  }
}

class _ProviderPanelView extends StatefulWidget {
  const _ProviderPanelView({super.key, required this.kind, required this.kinds, required this.folder});

  final PanelTabKind kind;
  final PanelTabKinds kinds;
  final String? folder;

  @override
  State<_ProviderPanelView> createState() => _ProviderPanelViewState();
}

class _ProviderPanelViewState extends State<_ProviderPanelView> {
  A2uiProcessor _view = A2uiProcessor();
  final _actionProblems = <Object>[];
  Object? _renderProblem;
  Timer? _timer;
  bool _busy = false;

  @override
  void initState() {
    super.initState();
    unawaited(_refresh());
    final interval = widget.kind.refreshSeconds;
    if (interval > 0) {
      _timer = Timer.periodic(Duration(seconds: interval), (_) => unawaited(_refresh()));
    }
  }

  @override
  void dispose() {
    _timer?.cancel();
    _view.dispose();
    super.dispose();
  }

  Future<void> _refresh({Map<String, Object?>? action, bool manual = false}) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      if (manual || action != null) _actionProblems.clear();
    });
    if (action != null) {
      try {
        final messages = await widget.kinds.act(widget.kind.id, action);
        if (!mounted) return;
        _view.problems.clear();
        _view.receive(messages);
        _actionProblems.addAll(_view.problems.map((problem) => problem.message));
        setState(() {});
      } on Object catch (error) {
        if (!mounted) return;
        setState(() => _actionProblems.add(error));
      }
    }
    try {
      final messages = await widget.kinds.render(widget.kind.id, widget.folder, {
        for (final entry in _view.surfaces.entries) entry.key: entry.value.data,
      });
      if (!mounted) return;
      final next = A2uiProcessor()..receive(messages);
      _view.dispose();
      _view = next;
      _renderProblem = null;
    } on Object catch (error) {
      if (!mounted) return;
      _renderProblem = error;
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final words = A2uiWords(
      problems: context.t('a2ui.problems'),
      waiting: context.t('a2ui.waiting'),
      moreRows: (n) => context.t('a2ui.more_rows', {'n': n}),
    );
    final problems = {
      for (final error in [..._actionProblems, ?_renderProblem])
        if (error is FormatException) context.t('panel.surface_bad_reply') else hostWords(error),
      for (final problem in _view.problems)
        if (!(_view.surfaces[problem.surfaceId]?.problems.contains(problem) ?? false)) problem.message,
    };
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Align(
          alignment: Alignment.centerRight,
          child: IconButton(
            tooltip: context.t('panel.surface_refresh'),
            onPressed: _busy ? null : () => unawaited(_refresh(manual: true)),
            icon: const Icon(Icons.refresh),
          ),
        ),
        if (problems.isNotEmpty)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12),
            child: Text(
              context.t('panel.surface_failed', {'error': problems.take(5).join('\n')}),
              maxLines: 5,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(color: Theme.of(context).colorScheme.error),
            ),
          ),
        if (_view.surfaces.isEmpty)
          if (_busy) const Expanded(child: Center(child: CircularProgressIndicator())) else
          if (problems.isEmpty) Expanded(child: Center(child: Text(context.t('panel.surface_empty')))),
        for (final surface in _view.surfaces.values)
          Expanded(
            child: A2uiSurfaceView(
              key: ValueKey(surface.id),
              surface: surface,
              words: words,
              onAction: _busy ? null : (message) {
                final action = message['action'];
                if (action is Map<String, Object?>) unawaited(_refresh(action: action));
              },
              onOpenUrl: (url) => openAddress(context, url).then((_) {}),
            ),
          ),
      ],
    );
  }
}
