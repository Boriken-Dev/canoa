import 'dart:async';

import 'package:caney/shell.dart' show NoticeKind, ShellNotices;
import 'package:material_ui/material_ui.dart';

import '../desktop/control_client.dart' show hostWords;
import '../l10n/app_text.dart';
import '../selectable.dart';
import 'job_question.dart';
import 'programs_view.dart' show ProgressDialog, jobWaitingText;
import 'store_jobs.dart';
import 'store_update_all.dart' show UpdateAllRun, UpdatePhase;
import 'store_update_all_view.dart' show openUpdateAll;

// Where an install, update or removal goes once its dialog is minimized: a button at the foot of the section rail that counts what is
// running or waiting, and the panel it opens, listing the host's jobs with their progress, a way back into each and Stop or Cancel.
// The host keeps the jobs, so the panel shows those another client started and those that ran while the app was closed.

/// The job's name for people: the action and the program.
String jobTitle(BuildContext context, StoreJob job) =>
    context.t(switch (job.action) { 'update' => 'tasks.update', 'uninstall' => 'tasks.uninstall', _ => 'tasks.install' }, {'name': job.title});

String _stateWord(BuildContext context, StoreJob job) =>
    job.queued && job.waitingFor != null ? jobWaitingText(context, job.waitingFor) : context.t('tasks.${job.state}');

/// The button at the rail's foot: nothing while the host has no job to show, else a count of what runs or waits and a thin bar for the
/// one running. Opens [showTasks].
class TasksButton extends StatefulWidget {
  const TasksButton({super.key, required this.jobs});

  final StoreJobs jobs;

  @override
  State<TasksButton> createState() => _TasksButtonState();
}

class _TasksButtonState extends State<TasksButton> {
  StoreJobs get jobs => widget.jobs;

  @override
  void initState() {
    super.initState();
    // The host is asked once the window is up, and listened to from then on.
    jobs.start();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: jobs,
    builder: (context, _) {
      final updateAll = jobs.minimizedUpdateAll;
      if (jobs.jobs.isEmpty && updateAll == null) return const SizedBox.shrink();
      final active = jobs.active;
      final updateAllActive = updateAll != null && updateAll.phase != UpdatePhase.ended;
      final running = active.where((job) => job.running).firstOrNull;
      final asking = active.any((job) => job.waiting);
      final activeCount = active.isNotEmpty
          ? active.length
          : updateAllActive
              ? (updateAll.total - updateAll.finished).clamp(1, updateAll.total == 0 ? 1 : updateAll.total)
              : 0;
      final double? barValue = running != null
          ? running.fraction
          : updateAllActive && updateAll.total > 0
              ? updateAll.finished / updateAll.total
              : null;
      final scheme = Theme.of(context).colorScheme;
      return Tooltip(
        message: activeCount == 0 ? context.t('tasks.tooltip_idle') : context.t('tasks.tooltip', {'count': activeCount}),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            IconButton(
              key: const Key('tasks-button'),
              onPressed: () => unawaited(showTasks(context, jobs)),
              icon: Badge(
                key: const Key('tasks-count'),
                // A job that waits for an answer says so in the attention colour.
                backgroundColor: asking ? scheme.error : null,
                textColor: asking ? scheme.onError : null,
                isLabelVisible: activeCount > 0,
                label: Text('$activeCount'),
                child: Icon(activeCount == 0 ? Icons.download_done_outlined : Icons.downloading_outlined, size: 22, color: scheme.onSurfaceVariant),
              ),
            ),
            if (running != null || updateAllActive)
              SizedBox(width: 32, child: LinearProgressIndicator(key: const Key('tasks-bar'), value: barValue)),
          ]),
        ),
      );
    },
  );
}

/// The panel of the host's jobs.
Future<void> showTasks(BuildContext context, StoreJobs jobs) => showSelectableDialog<void>(
  context: context,
  builder: (dialog) => _TasksPanel(jobs: jobs, outer: context),
);

class _TasksPanel extends StatelessWidget {
  const _TasksPanel({required this.jobs, required this.outer});

  final StoreJobs jobs;

  /// Where a job's own dialog is shown from, since this panel gives way to it.
  final BuildContext outer;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: jobs,
    builder: (context, _) {
      final shown = [...jobs.active, ...jobs.ended];
      final updateAll = jobs.minimizedUpdateAll;
      return AlertDialog(
        key: const Key('tasks-panel'),
        title: Text(context.t('tasks.title')),
        content: SizedBox(
          width: 460,
          child: shown.isEmpty && updateAll == null
              ? Text(context.t('tasks.empty'), key: const Key('tasks-empty'))
              : SingleChildScrollView(
                  child: Column(mainAxisSize: MainAxisSize.min, children: [
                    if (updateAll != null) _UpdateAllRow(jobs: jobs, run: updateAll, outer: outer),
                    for (final job in shown) _TaskRow(jobs: jobs, job: job, outer: outer),
                  ]),
                ),
        ),
        actions: [
          if (jobs.ended.isNotEmpty) TextButton(key: const Key('tasks-clear'), onPressed: jobs.dismissEnded, child: Text(context.t('tasks.dismiss_all'))),
          TextButton(key: const Key('tasks-close'), onPressed: () => Navigator.pop(context), child: Text(context.t('tasks.close'))),
        ],
      );
    },
  );
}

/// The Update all whose screen was minimized: how far it is, and a way back to it.
class _UpdateAllRow extends StatelessWidget {
  const _UpdateAllRow({required this.jobs, required this.run, required this.outer});

  final StoreJobs jobs;
  final UpdateAllRun run;
  final BuildContext outer;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: run,
    builder: (context, _) {
      final ended = run.phase == UpdatePhase.ended;
      return Padding(
        key: const Key('task-update-all'),
        padding: const EdgeInsets.symmetric(vertical: 6),
        child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text(context.t('store.update_all'), style: Theme.of(context).textTheme.titleSmall),
              Text(
                ended
                    ? (run.failed.isEmpty && run.notRun == 0
                        ? context.t('store.update_all_summary_ok', {'done': run.updated})
                        : context.t('store.update_all_summary', {'done': run.updated, 'failed': run.failed.length, 'skipped': run.notRun}))
                    : context.t('store.update_all_running', {'done': (run.finished + 1).clamp(1, run.total), 'total': run.total}),
                key: const Key('task-update-all-state'),
                style: Theme.of(context).textTheme.bodySmall,
              ),
              if (!ended) const Padding(padding: EdgeInsets.only(top: 4), child: LinearProgressIndicator()),
            ]),
          ),
          TextButton(
            key: const Key('task-update-all-open'),
            onPressed: () {
              Navigator.pop(context);
              unawaited(openUpdateAll(outer, run, jobs));
            },
            child: Text(context.t('tasks.open')),
          ),
          if (ended)
            IconButton(
              key: const Key('task-update-all-dismiss'),
              tooltip: context.t('tasks.dismiss'),
              icon: const Icon(Icons.close, size: 18),
              onPressed: () {
                jobs.releaseUpdateAll(run);
                run.dispose();
              },
            ),
        ]),
      );
    },
  );
}

class _TaskRow extends StatelessWidget {
  const _TaskRow({required this.jobs, required this.job, required this.outer});

  final StoreJobs jobs;
  final StoreJob job;
  final BuildContext outer;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final failed = job.state == 'failed';
    return Padding(
      key: Key('task-${job.id}'),
      padding: const EdgeInsets.symmetric(vertical: 6),
      child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Expanded(
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text(jobTitle(context, job), style: Theme.of(context).textTheme.titleSmall),
            Text(
              [_stateWord(context, job), if (job.running && job.progress != null) job.progress!].join(' · '),
              key: Key('task-state-${job.id}'),
              style: Theme.of(context).textTheme.bodySmall?.copyWith(color: failed || job.waiting ? scheme.error : null),
            ),
            if (job.running || job.waiting)
              Padding(
                padding: const EdgeInsets.only(top: 4),
                child: LinearProgressIndicator(key: Key('task-bar-${job.id}'), value: job.waiting ? 0 : job.fraction),
              ),
            if (failed && job.error != null) Text(job.error!, key: Key('task-error-${job.id}'), style: Theme.of(context).textTheme.bodySmall?.copyWith(color: scheme.error)),
          ]),
        ),
        TextButton(
          key: Key('task-open-${job.id}'),
          onPressed: () {
            Navigator.pop(context);
            unawaited(showJobDialog(outer, jobs, job));
          },
          child: Text(context.t('tasks.open')),
        ),
        if (job.active)
          TextButton(
            key: Key('task-stop-${job.id}'),
            onPressed: () => unawaited(_stop(context)),
            child: Text(context.t(job.queued ? 'store.job_cancel' : 'store.job_stop')),
          )
        else
          IconButton(
            key: Key('task-dismiss-${job.id}'),
            tooltip: context.t('tasks.dismiss'),
            icon: const Icon(Icons.close, size: 18),
            onPressed: () => jobs.dismiss(job.id),
          ),
      ]),
    );
  }

  Future<void> _stop(BuildContext context) async {
    try {
      final run = jobs.runOf(job.id);
      if (run != null) {
        await run.cancel();
      } else {
        await jobs.cancel(job.id);
      }
    } on Object catch (error) {
      if (context.mounted) ShellNotices.maybeOf(context)?.show(hostWords(error), kind: NoticeKind.error);
    }
  }
}

/// Opens [job] back into a dialog: the install this app follows with its question and bar when it is one, else what the host says of
/// the job, which another client may have started.
Future<void> showJobDialog(BuildContext context, StoreJobs jobs, StoreJob job) {
  final run = jobs.runOf(job.id);
  if (run != null && !run.finished) {
    return showSelectableDialog<void>(
      context: context,
      barrierDismissible: false,
      builder: (_) => ProgressDialog(run: run, title: jobTitle(context, job)),
    );
  }
  return showSelectableDialog<void>(context: context, builder: (_) => JobDialog(jobs: jobs, id: job.id, title: jobTitle(context, job)));
}

/// What the host says of a job this app does not follow: its state, bar and lines, how it ended, and Stop or Cancel.
class JobDialog extends StatefulWidget {
  const JobDialog({super.key, required this.jobs, required this.id, required this.title});

  final StoreJobs jobs;
  final String id;
  final String title;

  @override
  State<JobDialog> createState() => _JobDialogState();
}

class _JobDialogState extends State<JobDialog> {
  final _scroll = ScrollController();

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.jobs,
    builder: (context, _) {
      final job = widget.jobs.job(widget.id);
      final text = Theme.of(context).textTheme;
      if (job == null) {
        return AlertDialog(
          key: const Key('job-dialog'),
          title: Text(widget.title),
          actions: [TextButton(onPressed: () => Navigator.pop(context), child: Text(context.t('tasks.close')))],
        );
      }
      final result = job.result;
      return AlertDialog(
        key: const Key('job-dialog'),
        title: Text(widget.title),
        content: SizedBox(
          width: 480,
          child: SingleChildScrollView(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: [
              Text(_stateWord(context, job), key: const Key('job-state')),
              if (job.queued && job.waitingFor == null)
                Padding(padding: const EdgeInsets.only(top: 8), child: Text(jobWaitingText(context, null), key: const Key('job-queued'))),
              if (job.active) Padding(padding: const EdgeInsets.only(top: 8), child: LinearProgressIndicator(key: const Key('job-bar'), value: job.queued ? 0 : job.fraction)),
              const SizedBox(height: 8),
              ConstrainedBox(
                constraints: const BoxConstraints(maxHeight: 220),
                child: ListView(
                  key: const Key('job-lines'),
                  controller: _scroll,
                  shrinkWrap: true,
                  children: [for (final line in [...widget.jobs.notes(job.id), ...job.lines]) Text(line, style: text.bodySmall?.copyWith(fontFamily: 'monospace'))],
                ),
              ),
              if (job.question case final question?)
                Padding(
                  padding: const EdgeInsets.only(top: 8),
                  child: JobQuestion(key: ValueKey('job-ask ${job.id} ${question.title}'), question: question, onAnswer: (answer) => widget.jobs.answer(job.id, answer), secrets: widget.jobs.secrets, agent: job.title),
                ),
              if (job.state == 'done' && result != null)
                Padding(
                  padding: const EdgeInsets.only(top: 8),
                  child: Text(
                    result['applied'] == false
                        ? context.t('tasks.result_nothing')
                        : result['version'] is String
                            ? context.t('tasks.result_applied', {'version': result['version']})
                            : context.t('tasks.result_done'),
                    key: const Key('job-done'),
                  ),
                ),
              if (job.state == 'cancelled') Padding(padding: const EdgeInsets.only(top: 8), child: Text(context.t('tasks.cancelled_note'), key: const Key('job-cancelled'))),
              if (job.state == 'failed' && job.error != null)
                Padding(
                  padding: const EdgeInsets.only(top: 8),
                  child: Text(job.error!, key: const Key('job-error'), style: TextStyle(color: Theme.of(context).colorScheme.error)),
                ),
            ]),
          ),
        ),
        actions: [
          if (job.active)
            TextButton(
              key: const Key('job-stop'),
              onPressed: () => unawaited(widget.jobs.cancel(job.id).catchError((Object _) {})),
              child: Text(context.t(job.queued ? 'store.job_cancel' : 'store.job_stop')),
            ),
          TextButton(
            key: const Key('job-close'),
            onPressed: () => Navigator.pop(context),
            child: Text(context.t(job.active ? 'store.job_minimize' : 'tasks.close')),
          ),
        ],
      );
    },
  );
}
