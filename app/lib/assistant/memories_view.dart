import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../desktop/control_client.dart' show hostWords;
import '../l10n/app_text.dart';
import 'memories.dart';

/// Turns a Unix time in milliseconds into the date shown beside a memory.
typedef MemoryClock = DateTime Function(int milliseconds);

DateTime _local(int milliseconds) => DateTime.fromMillisecondsSinceEpoch(milliseconds);

String _two(int n) => n.toString().padLeft(2, '0');

String _when(DateTime at) => '${at.year}-${_two(at.month)}-${_two(at.day)} ${_two(at.hour)}:${_two(at.minute)}';

/// The assistant's memories: each with its text, when it was written and, when it carries the exposure mark, what it was exposed to
/// and that it stays out of the assistant's context until cleared. A memory can be opened with its earlier revisions, forgotten after
/// a confirmation and, when marked, cleared.
class MemoriesView extends StatefulWidget {
  const MemoriesView({super.key, required this.client, this.clock = _local});

  final MemoryClient client;
  final MemoryClock clock;

  @override
  State<MemoriesView> createState() => _MemoriesViewState();
}

class _MemoriesViewState extends State<MemoriesView> {
  List<MemoryRecord>? _memories;
  String? _problem, _actionProblem;
  bool _loading = true;
  StreamSubscription<void>? _reconnects;

  @override
  void initState() {
    super.initState();
    _reconnects = widget.client.reconnected?.listen((_) => unawaited(_load()));
    unawaited(_load());
  }

  @override
  void dispose() {
    unawaited(_reconnects?.cancel());
    super.dispose();
  }

  Future<void> _load() async {
    setState(() {
      _loading = true;
      _problem = null;
    });
    try {
      final list = await widget.client.list();
      if (!mounted) return;
      setState(() {
        _memories = list.memories;
        _loading = false;
      });
    } on Object catch (error) {
      if (!mounted) return;
      setState(() {
        _problem = hostWords(error);
        _loading = false;
      });
    }
  }

  Future<void> _act(Future<MemoryOutcome> Function() change) async {
    setState(() => _actionProblem = null);
    try {
      await change();
    } on Object catch (error) {
      if (mounted) setState(() => _actionProblem = hostWords(error));
    }
    if (mounted) await _load();
  }

  Future<void> _forget(MemoryRecord memory) async {
    final sure = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        key: const Key('memory-forget-dialog'),
        title: Text(context.t('memories.forget_title')),
        content: Text(context.t('memories.forget_body', {'title': memory.heading})),
        actions: [
          TextButton(key: const Key('memory-forget-cancel'), onPressed: () => Navigator.pop(context, false), child: Text(context.t('memories.cancel'))),
          FilledButton(key: const Key('memory-forget-confirm'), onPressed: () => Navigator.pop(context, true), child: Text(context.t('memories.forget'))),
        ],
      ),
    );
    if (sure == true) await _act(() => widget.client.forget(memory.id, memory.revision));
  }

  Future<void> _open(MemoryRecord memory) => showDialog<void>(
    context: context,
    builder: (_) => _MemoryDialog(client: widget.client, id: memory.id, clock: widget.clock),
  );

  @override
  Widget build(BuildContext context) {
    final memories = _memories;
    if (_problem case final why?) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            Text(context.t('memories.failed', {'why': why}), key: const Key('memories-error'), textAlign: TextAlign.center),
            const SizedBox(height: 12),
            FilledButton(key: const Key('memories-retry'), onPressed: _load, child: Text(context.t('assistant.retry'))),
          ]),
        ),
      );
    }
    if (memories == null || _loading && memories.isEmpty) {
      return const Center(child: CircularProgressIndicator());
    }
    if (memories.isEmpty) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: Text(context.t('memories.empty'), key: const Key('memories-empty'), textAlign: TextAlign.center),
        ),
      );
    }
    return Column(children: [
      if (_actionProblem case final why?)
        MaterialBanner(
          key: const Key('memories-action-error'),
          content: Text(context.t('memories.action_failed', {'why': why})),
          actions: [TextButton(onPressed: () => setState(() => _actionProblem = null), child: Text(context.t('memories.dismiss')))],
        ),
      Expanded(
        child: ListView.builder(
          key: const Key('memories-list'),
          padding: const EdgeInsets.all(12),
          itemCount: memories.length,
          itemBuilder: (context, index) => _MemoryCard(
            memory: memories[index],
            clock: widget.clock,
            onOpen: () => unawaited(_open(memories[index])),
            onForget: () => unawaited(_forget(memories[index])),
            onClear: () => unawaited(_act(() => widget.client.clear(memories[index].id, memories[index].revision))),
          ),
        ),
      ),
    ]);
  }
}

class _MemoryCard extends StatelessWidget {
  const _MemoryCard({required this.memory, required this.clock, required this.onOpen, required this.onForget, required this.onClear});

  final MemoryRecord memory;
  final MemoryClock clock;
  final VoidCallback onOpen, onForget, onClear;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final body = memory.summary ?? memory.text;
    return Card(
      key: Key('memory-${memory.id}'),
      margin: const EdgeInsets.only(bottom: 10),
      child: InkWell(
        key: Key('memory-open-${memory.id}'),
        onTap: onOpen,
        child: Padding(
          padding: const EdgeInsets.all(12),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text(memory.heading, style: const TextStyle(fontSize: 15, fontWeight: FontWeight.w600), maxLines: 2, overflow: TextOverflow.ellipsis),
            if (body.trim().isNotEmpty && body.trim() != memory.heading) ...[
              const SizedBox(height: 4),
              Text(body.trim(), maxLines: 3, overflow: TextOverflow.ellipsis),
            ],
            const SizedBox(height: 6),
            Text(context.t('memories.written', {'when': _when(clock(memory.updatedMs))}), key: Key('memory-when-${memory.id}'), style: theme.textTheme.bodySmall),
            if (memory.exposed) ...[
              const SizedBox(height: 8),
              _Mark(memory: memory),
            ],
            const SizedBox(height: 4),
            Wrap(alignment: WrapAlignment.end, children: [
              if (memory.exposed)
                TextButton.icon(
                  key: Key('memory-clear-${memory.id}'),
                  onPressed: onClear,
                  icon: const Icon(Icons.verified_outlined, size: 18),
                  label: Text(context.t('memories.clear')),
                ),
              TextButton.icon(
                key: Key('memory-forget-${memory.id}'),
                onPressed: onForget,
                icon: const Icon(Icons.delete_outline, size: 18),
                label: Text(context.t('memories.forget')),
              ),
            ]),
          ]),
        ),
      ),
    );
  }
}

/// The exposure mark: what the memory's writer was exposed to, and what that does to it.
class _Mark extends StatelessWidget {
  const _Mark({required this.memory});

  final MemoryRecord memory;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Container(
      key: Key('memory-mark-${memory.id}'),
      width: double.infinity,
      padding: const EdgeInsets.all(8),
      decoration: BoxDecoration(color: scheme.tertiaryContainer, borderRadius: BorderRadius.circular(6)),
      child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Icon(Icons.warning_amber_rounded, size: 18, color: scheme.onTertiaryContainer),
        const SizedBox(width: 8),
        Expanded(
          child: DefaultTextStyle.merge(
            style: TextStyle(color: scheme.onTertiaryContainer, fontSize: 13),
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text(context.t('memories.exposed_to', {'what': memory.exposures.join(', ')})),
              const SizedBox(height: 2),
              Text(context.t('memories.kept_out')),
            ]),
          ),
        ),
      ]),
    );
  }
}

/// One memory opened: its whole text and topics, and the revisions kept before it.
class _MemoryDialog extends StatefulWidget {
  const _MemoryDialog({required this.client, required this.id, required this.clock});

  final MemoryClient client;
  final String id;
  final MemoryClock clock;

  @override
  State<_MemoryDialog> createState() => _MemoryDialogState();
}

class _MemoryDialogState extends State<_MemoryDialog> {
  MemoryRecord? _memory;
  List<MemoryVersion> _versions = const [];
  String? _problem;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    try {
      final memory = await widget.client.read(widget.id);
      final versions = await widget.client.versions(widget.id);
      if (mounted) {
        setState(() {
          _memory = memory;
          _versions = versions.versions;
        });
      }
    } on Object catch (error) {
      if (mounted) setState(() => _problem = hostWords(error));
    }
  }

  @override
  Widget build(BuildContext context) {
    final memory = _memory;
    final theme = Theme.of(context);
    return AlertDialog(
      key: const Key('memory-dialog'),
      title: Text(memory?.heading ?? widget.id),
      content: SizedBox(
        width: 420,
        child: _problem != null
            ? Text(context.t('memories.failed', {'why': _problem}), key: const Key('memory-dialog-error'))
            : memory == null
            ? const Center(heightFactor: 2, child: CircularProgressIndicator())
            : SingleChildScrollView(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
                  SelectableText(memory.text, key: const Key('memory-dialog-text')),
                  if (memory.topics.isNotEmpty) ...[
                    const SizedBox(height: 8),
                    Wrap(spacing: 6, runSpacing: 4, children: [for (final topic in memory.topics) Chip(label: Text(topic), visualDensity: VisualDensity.compact)]),
                  ],
                  const SizedBox(height: 8),
                  Text(context.t('memories.written', {'when': _when(widget.clock(memory.updatedMs))}), style: theme.textTheme.bodySmall),
                  if (memory.exposed) ...[const SizedBox(height: 8), _Mark(memory: memory)],
                  const SizedBox(height: 12),
                  Text(context.t('memories.versions'), style: theme.textTheme.titleSmall),
                  if (_versions.isEmpty)
                    Padding(padding: const EdgeInsets.only(top: 4), child: Text(context.t('memories.no_versions'), key: const Key('memory-no-versions')))
                  else
                    for (final version in _versions)
                      Padding(
                        key: Key('memory-version-${version.revision}'),
                        padding: const EdgeInsets.only(top: 6),
                        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                          Text(
                            context.t('memories.revision', {'revision': '${version.revision}', 'when': _when(widget.clock(version.updatedMs))}),
                            style: theme.textTheme.bodySmall,
                          ),
                          Text(version.text, maxLines: 4, overflow: TextOverflow.ellipsis),
                        ]),
                      ),
                ]),
              ),
      ),
      actions: [TextButton(key: const Key('memory-dialog-close'), onPressed: () => Navigator.pop(context), child: Text(context.t('memories.close')))],
    );
  }
}
