import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../l10n/app_text.dart';
import '../selectable.dart';
import 'job_question.dart';
import 'split_action.dart';
import 'store_jobs.dart';
import 'store_update_all.dart';

/// Updates [candidates] at once: each is planned and applied as one step, the next planned while the one before works, with the
/// count and each item's progress, and a summary that names each failure and offers to run only those again. With [review] the
/// plans are made and shown first, and nothing is applied until the person confirms them. The screen may be closed while it runs:
/// the run goes on, in the tasks area when the page has one, and the tasks panel opens it again.
Future<UpdateAllRun> showUpdateAll(
  BuildContext context,
  List<UpdateCandidate> candidates, {
  StoreJobs? jobs,
  Future<List<UpdateCandidate>> Function()? moreUpdates,
  VoidCallback? onEnded,
  bool review = false,
}) async {
  jobs?.start();
  final run = UpdateAllRun(candidates, jobs: jobs, moreUpdates: moreUpdates, text: AppText.of(context));
  if (onEnded != null) {
    var notEnded = true;
    void watch() {
      if (notEnded && run.phase == UpdatePhase.ended) {
        notEnded = false;
        run.removeListener(watch);
        onEnded();
      }
    }
    run.addListener(watch);
  }
  // The press is the yes: the run starts now, and its list is on screen as it does. Only the menu's entry plans first and waits.
  unawaited(review ? run.plan() : run.go());
  await openUpdateAll(context, run, jobs);
  return run;
}

/// Shows [run] and, when it is minimized while it still works, keeps it in [jobs] for the tasks panel to open again; otherwise
/// the run is finished with when the screen closes.
Future<void> openUpdateAll(BuildContext context, UpdateAllRun run, StoreJobs? jobs) async {
  jobs?.releaseUpdateAll(run);
  await showSelectableDialog<void>(
    context: context,
    // Closing the screen while the run works leaves the run going; before the plans are confirmed it ends them.
    barrierDismissible: true,
    builder: (dialog) => UpdateAllDialog(run: run, onMinimize: () => Navigator.pop(dialog)),
  );
  if (run.phase == UpdatePhase.running) {
    if (jobs != null) {
      jobs.minimizeUpdateAll(run);
    } else {
      void finish() {
        if (run.phase != UpdatePhase.ended) return;
        run.removeListener(finish);
        scheduleMicrotask(run.dispose);
      }
      run.addListener(finish);
    }
    return;
  }
  run.dispose();
}

/// The Update all button of a Store page, the same on every page: enabled with how many items hold an update, and otherwise
/// disabled with the reason in its tooltip and for a screen reader ([reason] says why, [count] zero). [busy] holds it while the
/// page is still reading.
class UpdateAllButton extends StatelessWidget {
  const UpdateAllButton({super.key, required this.count, required this.onPressed, this.onReview, this.reason});

  final int count;
  final VoidCallback onPressed;

  /// Shows every plan first, from the menu beside the button; null leaves the menu out.
  final VoidCallback? onReview;

  /// Why nothing can be updated now; null when the button works.
  final String? reason;

  @override
  Widget build(BuildContext context) {
    final enabled = reason == null && count > 0;
    final button = SplitButton(
      key: const Key('store-update-all-split'),
      buttonKey: const Key('store-update-all'),
      name: context.t('store.update_all'),
      tonal: true,
      onPressed: enabled ? onPressed : null,
      onReview: onReview,
      icon: const Icon(Icons.arrow_circle_up, size: 18),
      label: Text(context.t(count > 0 ? 'store.update_all_count' : 'store.update_all', {'count': count})),
    );
    if (enabled) return button;
    final why = reason ?? context.t('store.update_all_none');
    return Tooltip(key: const Key('store-update-all-reason'), message: why, child: Semantics(hint: why, child: button));
  }
}

/// The dialog of one [UpdateAllRun], through its four phases: planning, the combined plan, running and the summary.
class UpdateAllDialog extends StatelessWidget {
  const UpdateAllDialog({super.key, required this.run, this.onMinimize});

  final UpdateAllRun run;

  /// Puts the screen away while the run goes on; null where there is no tasks area to open it from.
  final VoidCallback? onMinimize;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: run,
    builder: (context, _) {
      final text = AppText.of(context);
      final phase = run.phase;
      return AlertDialog(
        key: const Key('update-all'),
        title: Text(text('store.update_all')),
        content: SizedBox(
          width: 520,
          child: SingleChildScrollView(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
              ..._head(context, text),
              for (final (at, entry) in run.entries.indexed) ...[
                if (_groupStarts(at)) Padding(
                  padding: const EdgeInsets.only(top: 12, bottom: 4),
                  child: Text(entry.candidate.group!, style: Theme.of(context).textTheme.titleSmall),
                ),
                _EntryRow(run: run, entry: entry, phase: phase),
              ],
              if (phase == UpdatePhase.running) _CurrentProgress(run: run),
            ]),
          ),
        ),
        actions: _actions(context, text),
      );
    },
  );

  bool _groupStarts(int at) {
    final group = run.entries[at].candidate.group;
    if (group == null) return false;
    if (run.entries.every((each) => each.candidate.group == group)) return false;
    return at == 0 || run.entries[at - 1].candidate.group != group;
  }

  List<Widget> _head(BuildContext context, AppText text) {
    final style = Theme.of(context).textTheme.bodyMedium;
    switch (run.phase) {
      case UpdatePhase.planning:
        return [
          const LinearProgressIndicator(key: Key('update-all-planning')),
          const SizedBox(height: 8),
          Text(text('store.update_all_planning'), style: style),
        ];
      case UpdatePhase.review:
        return [Text(text('store.update_all_review', {'count': run.ready.length}), key: const Key('update-all-review'), style: style)];
      case UpdatePhase.running:
        final value = run.total == 0 ? null : run.finished / run.total;
        return [
          LinearProgressIndicator(key: const Key('update-all-bar'), value: value),
          const SizedBox(height: 8),
          Text(
            run.stopping
                ? text('store.update_all_stopping')
                : text('store.update_all_running', {'done': (run.finished + 1).clamp(1, run.total), 'total': run.total}),
            key: const Key('update-all-count'),
            style: style,
          ),
        ];
      case UpdatePhase.ended:
        final failed = run.failed.length;
        final done = run.updated;
        return [
          Text(
            failed == 0 && run.notRun == 0
                ? text('store.update_all_summary_ok', {'done': done})
                : text('store.update_all_summary', {'done': done, 'failed': failed, 'skipped': run.notRun}),
            key: const Key('update-all-summary'),
            style: style,
          ),
        ];
    }
  }

  List<Widget> _actions(BuildContext context, AppText text) {
    switch (run.phase) {
      case UpdatePhase.planning:
        return [TextButton(key: const Key('update-all-cancel'), onPressed: () => Navigator.pop(context), child: Text(text('store.update_all_cancel')))];
      case UpdatePhase.review:
        return [
          TextButton(key: const Key('update-all-cancel'), onPressed: () => Navigator.pop(context), child: Text(text('store.update_all_cancel'))),
          FilledButton(
            key: const Key('update-all-confirm'),
            onPressed: run.ready.isEmpty ? null : () => unawaited(run.start()),
            child: Text(text('store.update_all_count', {'count': run.ready.length})),
          ),
        ];
      case UpdatePhase.running:
        return [
          if (onMinimize != null)
            TextButton(key: const Key('update-all-minimize'), onPressed: onMinimize, child: Text(text('store.job_minimize'))),
          TextButton(
            key: const Key('update-all-stop'),
            onPressed: run.stopping ? null : run.stop,
            child: Text(text('store.update_all_stop')),
          ),
        ];
      case UpdatePhase.ended:
        return [
          if (run.failed.isNotEmpty)
            OutlinedButton(
              key: const Key('update-all-retry'),
              onPressed: () => unawaited(run.retry()),
              child: Text(text('store.update_all_retry', {'count': run.failed.length})),
            ),
          FilledButton(key: const Key('update-all-close'), onPressed: () => Navigator.pop(context), child: Text(text('store.update_all_close'))),
        ];
    }
  }
}

/// One item: its name and versions, what its plan changes, what needs the person's eye, and where it stands once it runs.
class _EntryRow extends StatelessWidget {
  const _EntryRow({required this.run, required this.entry, required this.phase});

  final UpdateAllRun run;
  final UpdateEntry entry;
  final UpdatePhase phase;

  @override
  Widget build(BuildContext context) {
    final text = AppText.of(context);
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final id = entry.candidate.id;
    final item = entry.item;
    final from = entry.from, to = entry.to;
    final versions = to == null ? null : from == null ? '→ $to' : text('store.update_all_versions', {'from': from, 'to': to});
    final small = theme.textTheme.bodySmall;
    final planned = phase == UpdatePhase.review || phase == UpdatePhase.planning;
    final state = _stateLine(run, text, entry, phase);
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 6),
      child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
        SizedBox(width: 24, child: _Mark(key: Key('update-all-status-$id'), entry: entry)),
        const SizedBox(width: 8),
        Expanded(
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text(entry.candidate.title, key: Key('update-all-title-$id'), style: theme.textTheme.titleSmall),
            if (versions != null) Text(versions, key: Key('update-all-versions-$id'), style: small),
            if (state != null) Text(state, key: Key('update-all-state-$id'), style: small),
            if (item != null) ...[
              for (final (at, line) in item.changes.indexed) Text(line, key: Key('update-all-change-$id-$at'), style: small),
              for (final (at, line) in item.attention.indexed)
                Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  Icon(Icons.warning_amber_rounded, size: 14, color: scheme.error),
                  const SizedBox(width: 4),
                  Expanded(child: Text(line, key: Key('update-all-attention-$id-$at'), style: small?.copyWith(color: scheme.error))),
                ]),
              if (item.details.isNotEmpty && (planned || phase == UpdatePhase.ended))
                Theme(
                  data: theme.copyWith(dividerColor: Colors.transparent),
                  child: ExpansionTile(
                    key: Key('update-all-details-$id'),
                    tilePadding: EdgeInsets.zero,
                    dense: true,
                    title: Text(text('store.update_all_details', {'count': item.details.length}), style: small),
                    expandedCrossAxisAlignment: CrossAxisAlignment.start,
                    children: [for (final line in item.details) Align(alignment: Alignment.centerLeft, child: Text(line, style: small?.copyWith(fontFamily: 'monospace')))],
                  ),
                ),
            ],
            if (entry.status == UpdateStatus.failed && entry.reason != null)
              Text(
                phase == UpdatePhase.review ? text('store.update_all_cannot_plan', {'why': entry.reason}) : entry.reason!,
                key: Key('update-all-reason-$id'),
                style: small?.copyWith(color: scheme.error),
              ),
            if (entry.status == UpdateStatus.notRun) Text(text('store.update_all_not_run'), key: Key('update-all-not-run-$id'), style: small),
          ]),
        ),
      ]),
    );
  }
}

/// Where the item stands in a run that started at the press: waiting its turn, or updating (planned and applied as one step).
String? _stateLine(UpdateAllRun run, AppText text, UpdateEntry entry, UpdatePhase phase) {
  if (phase != UpdatePhase.running) return null;
  return switch (entry.status) {
    UpdateStatus.pending => text('store.update_all_waiting'),
    UpdateStatus.running when entry.job?.queued == true || (entry.job == null && !entry.planning && !identical(run.current, entry)) => text('store.update_all_waiting'),
    UpdateStatus.running => text('store.update_all_updating', {'name': entry.candidate.title}),
    _ => null,
  };
}

class _Mark extends StatelessWidget {
  const _Mark({super.key, required this.entry});

  final UpdateEntry entry;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    if (entry.planning || entry.status == UpdateStatus.running) {
      return const Padding(padding: EdgeInsets.all(3), child: SizedBox(width: 16, height: 16, child: CircularProgressIndicator(strokeWidth: 2)));
    }
    return switch (entry.status) {
      UpdateStatus.done => Icon(Icons.check_circle, size: 20, color: scheme.primary),
      UpdateStatus.failed => Icon(Icons.error, size: 20, color: scheme.error),
      UpdateStatus.notRun => Icon(Icons.remove_circle_outline, size: 20, color: scheme.onSurfaceVariant),
      _ => Icon(Icons.radio_button_unchecked, size: 20, color: scheme.onSurfaceVariant),
    };
  }
}

/// What the item being applied says, its bar when its job gives a fraction, and the question it waits at.
class _CurrentProgress extends StatelessWidget {
  const _CurrentProgress({required this.run});

  final UpdateAllRun run;

  @override
  Widget build(BuildContext context) {
    final entry = run.current;
    if (entry == null) return const SizedBox.shrink();
    final small = Theme.of(context).textTheme.bodySmall;
    final job = entry.job;
    final question = job?.question;
    return Padding(
      padding: const EdgeInsets.only(top: 8),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        if (job?.fraction case final fraction?) LinearProgressIndicator(key: const Key('update-all-item-bar'), value: fraction),
        if (job?.progress case final progress?) Padding(padding: const EdgeInsets.only(top: 4), child: Text(progress, key: const Key('update-all-item-progress'), style: small)),
        ConstrainedBox(
          constraints: const BoxConstraints(maxHeight: 120),
          child: ListView(
            key: const Key('update-all-lines'),
            shrinkWrap: true,
            reverse: true,
            children: [for (final line in entry.lines.reversed) Text(line, style: small?.copyWith(fontFamily: 'monospace'))],
          ),
        ),
        if (question != null)
          Padding(
            padding: const EdgeInsets.only(top: 8),
            child: JobQuestion(key: ValueKey('update-all-ask ${entry.jobId}'), question: question, onAnswer: (answer) => run.answer(entry, answer), secrets: run.jobs!.secrets, agent: entry.candidate.title),
          ),
      ]),
    );
  }
}
