import 'dart:async';

import 'package:flutter/foundation.dart';

import '../desktop/control_client.dart' show hostWords, linkEnded;
import '../l10n/app_text.dart';
import '../profile/overlays.dart' show OverlayException, isPlanGoneMessage;
import 'store_jobs.dart';

// "Update all" without the screen: what one update is, planned and run through the same per-item paths the Store's single Update
// buttons take. The host has no batch method, and none is needed: the press is the yes, so each item is planned and applied as one
// step, the next one planned while the one before works. A program's update is queued with the host the moment its plan is there; the
// host keeps one job for each and runs them one after another whether or not this dialog stays; any other item runs here, in order.
// A run that shows the plans first (the menu beside the button) plans all of them, waits for the person, and then applies.

/// What one planned update does, in the words the plan dialog shows: nothing here has been applied.
final class UpdateItem {
  const UpdateItem({this.run, this.queue, this.settle, this.from, this.to, this.target, this.changes = const [], this.details = const [], this.attention = const []});

  /// The version or commit it leaves and the one it goes to, as the item's own page words them.
  final String? from, to;

  /// The exact target version/digest identity confirmed by the person, compared when re-planning; [to] is used when null.
  final String? target;

  /// What it changes, one line each, always shown.
  final List<String> changes;

  /// Longer lists (the files an overlay adds, changes and removes), shown when the row is opened.
  final List<String> details;

  /// What needs the person's eye before they say yes: a download nothing checks, a notice of the publisher, a manifest that changes.
  final List<String> attention;

  /// Carries it out here. It reports through [UpdateAllRun.say], and throws what the single update would show.
  final Future<void> Function(UpdateAllRun run)? run;

  /// Puts it on the host's queue as a job of its own and answers the job's id: the host runs the ones queued one after another, and
  /// asks the person at its own question. An item that has it is not run here.
  final Future<String> Function()? queue;

  /// Judges a queued item whose job the host no longer lists, as when it restarted before the job ended: null when the item is
  /// where the update takes it, else why it is not.
  final Future<String?> Function()? settle;
}

/// Something that holds an update: its name, and how to plan it. Planning writes nothing.
final class UpdateCandidate {
  const UpdateCandidate({required this.id, required this.title, required this.plan, this.group, this.from, this.to});

  /// A name for keys, unique among the candidates.
  final String id, title;

  /// What the Store type it belongs to is called, which the plan dialog groups by when it holds more than one.
  final String? group;

  /// What the page already knows of the versions, shown until the plan says them.
  final String? from, to;

  /// Asks the host (or the source) what updating would do.
  final Future<UpdateItem> Function() plan;

  UpdateCandidate inGroup(String name) => UpdateCandidate(id: '$name/$id', title: title, plan: plan, group: name, from: from, to: to);
}

/// Where one item stands.
enum UpdateStatus { pending, running, done, failed, notRun }

/// One candidate in a run: its plan once made, where it stands and, when it failed, why.
final class UpdateEntry {
  UpdateEntry(this.candidate);

  final UpdateCandidate candidate;
  UpdateItem? item;
  UpdateStatus status = UpdateStatus.pending;

  /// Why it failed, in the host's words.
  String? reason;

  /// Whether it is being planned.
  bool planning = false;

  /// What it said while it ran, and the host's job when it is one.
  List<String> lines = [];
  String? jobId;
  StoreJob? job;

  /// Whether the host stopped listing its job, which it does when it restarts.
  bool lost = false;

  /// Whether the person confirmed this plan before it ran (the run that shows the plans first), so a plan the host dropped is made
  /// again only when it still leads to the same version. A run that starts at the press has nothing confirmed.
  bool confirmed = false;

  String? get from => item?.from ?? candidate.from;
  String? get to => item?.to ?? candidate.to;
}

/// Where a run is.
enum UpdatePhase { planning, review, running, ended }

/// A run of updates: planned together, confirmed once, then applied one at a time. One failing item does not stop the others, it is
/// recorded with its reason; [stop] ends the run after the item being applied; [retry] runs only the failed ones again.
class UpdateAllRun extends ChangeNotifier {
  UpdateAllRun(
    Iterable<UpdateCandidate> candidates, {
    this.jobs,
    this.moreUpdates,
    this.text,
    this.batchSize = defaultBatchSize,
    this.maxFollowUpPasses = 5,
    this.linkWait = const Duration(seconds: 90),
    this.linkPause = const Duration(seconds: 1),
  }) : entries = [for (final each in candidates) UpdateEntry(each)];

  /// Default batch size matching the host's default overlay plan limit.
  static const defaultBatchSize = 16;

  final List<UpdateEntry> entries;

  /// The host's jobs, which the items it queues are followed in.
  final StoreJobs? jobs;

  /// Asks after each pass whether applying updates made any new updates available.
  final Future<List<UpdateCandidate>> Function()? moreUpdates;

  /// Localized text provider for messages built during the run; falls back to [AppText.current].
  final AppText? text;

  /// Maximum number of non-queued items applied before re-planning the next batch, and maximum follow-up passes.
  final int batchSize, maxFollowUpPasses;

  /// How long a request is tried again while the link to the host is down, and the pause between tries.
  final Duration linkWait, linkPause;
  final _ending = <String, Completer<void>>{};

  UpdatePhase _phase = UpdatePhase.planning;
  UpdatePhase get phase => _phase;

  /// The local item being applied now (one the host does not queue).
  UpdateEntry? _saying;

  /// The item being applied now: the local one, else the first whose job the host runs.
  UpdateEntry? get current {
    if (_saying != null) return _saying;
    for (final entry in entries) {
      final job = entry.job;
      if (entry.status == UpdateStatus.running && job != null && (job.running || job.waiting)) return entry;
    }
    return null;
  }

  bool _stop = false;
  int _passTotal = 0, _passDone = 0;
  bool _disposed = false;

  /// Whether [stop] was asked and the run has not ended yet.
  bool get stopping => _stop && _phase == UpdatePhase.running;

  /// How many items this pass applies, and how many of them have ended.
  int get total => _passTotal;
  int get finished => _passDone;

  List<UpdateEntry> get ready => [for (final each in entries) if (each.status == UpdateStatus.pending && each.item != null) each];
  List<UpdateEntry> get failed => [for (final each in entries) if (each.status == UpdateStatus.failed) each];
  int get updated => entries.where((each) => each.status == UpdateStatus.done).length;
  int get notRun => entries.where((each) => each.status == UpdateStatus.notRun).length;

  /// Plans every candidate and applies each one as its plan is there, with nothing asked and nothing shown first: the press that
  /// started it is the yes. The next item is planned while the one before it downloads. Ends when every item has.
  Future<void> go() => _pass(entries);

  /// For the run that shows the plans first: plans every candidate, one after another; one that cannot be planned is marked failed
  /// with the reason and the rest go on. [start] applies what was planned once the person says so.
  Future<void> plan() async {
    for (final entry in entries) {
      if (_disposed) return;
      entry.planning = true;
      notifyListeners();
      try {
        entry.item = await _whileLinked(entry.candidate.plan);
        entry.confirmed = true;
      } on Object catch (error) {
        entry.status = UpdateStatus.failed;
        entry.reason = hostWords(error);
      }
      entry.planning = false;
    }
    _phase = UpdatePhase.review;
    notifyListeners();
  }

  /// Applies what was planned, in order. Ends when every item has.
  Future<void> start() => _pass(ready);

  /// Plans again, where it was never planned, and applies only the items that failed.
  Future<void> retry() {
    final again = failed;
    for (final entry in again) {
      entry.status = UpdateStatus.pending;
      entry.reason = null;
      entry.lines = [];
      // The host took the plan of a queued item when it queued it, and a plan made before is not the newest: every one is made again.
      entry.item = null;
      entry.confirmed = false;
      entry.jobId = null;
      entry.job = null;
      entry.lost = false;
    }
    return _pass(again);
  }

  /// Stops after the item being applied: the ones not yet started are left as they were, and the ones queued with the host are
  /// taken off its queue.
  void stop() {
    if (_phase != UpdatePhase.running || _stop) return;
    _stop = true;
    for (final entry in entries) {
      final job = entry.job;
      final started = job != null && (job.running || job.waiting);
      if (!started && entry != _saying && entry.jobId != null && (entry.status == UpdateStatus.pending || entry.status == UpdateStatus.running)) {
        unawaited(_stopJob(entry));
      }
    }
    notifyListeners();
  }

  /// Runs [ask], again while the link to the host is down for up to [linkWait]: a restart ends the link and the host comes back,
  /// which says nothing of what was asked. Any other error is the caller's.
  Future<T> _whileLinked<T>(Future<T> Function() ask) async {
    final until = DateTime.now().add(linkWait);
    while (true) {
      try {
        return await ask();
      } on Object catch (error) {
        if (!linkEnded(error) || _disposed || !DateTime.now().isBefore(until)) rethrow;
        await Future<void>.delayed(linkPause);
      }
    }
  }

  static bool _isPlanGone(Object error) =>
      (error is OverlayException && error.planGone) || isPlanGoneMessage(hostWords(error));

  static bool _sameUpdate(UpdateItem confirmed, UpdateItem fresh) {
    if (confirmed.target != null || fresh.target != null) {
      return confirmed.target == fresh.target;
    }
    return confirmed.to == fresh.to;
  }

  String _changedReason(UpdateItem confirmed, UpdateItem fresh) {
    final t = text ?? AppText.current;
    final was = confirmed.to, now = fresh.to;
    if (was != null && now != null) {
      return t('store.update_all_changed', {'confirmed': was, 'now': now});
    }
    return t('store.update_all_changed_plain');
  }

  Future<void> _pass(List<UpdateEntry> initial) async {
    _stop = false;
    _passTotal = initial.length;
    _passDone = 0;
    _phase = UpdatePhase.running;
    notifyListeners();
    // What the host queues is handed over as its plan is there, in order, so that it has every one and runs them one after another on its own.
    jobs?.addListener(_jobsChanged);
    // The host is not to restart for what an item changed until every one is done: it would end the jobs it has not run.
    final release = jobs?.hold();
    var list = initial;
    for (var round = 0; round <= maxFollowUpPasses; round++) {
      await _runPass(list);
      if (_stop || _disposed || moreUpdates == null || round == maxFollowUpPasses) break;
      final added = await _discoverMore();
      if (added.isEmpty || _stop || _disposed) break;
      for (final entry in added) {
        entries.add(entry);
      }
      _passTotal += added.length;
      notifyListeners();
      list = added;
    }
    jobs?.removeListener(_jobsChanged);
    _phase = UpdatePhase.ended;
    notifyListeners();
    release?.call();
  }

  /// Plans each item in turn and gives it to where it runs the moment its plan is there: what the host queues is queued, and what
  /// runs here is chained behind the local items before it, so that the next item is planned while the one before it works.
  Future<void> _runPass(List<UpdateEntry> list) async {
    final ends = <Future<void>>[];
    var local = Future<void>.value();
    var staged = 0;
    // A plan made before the person confirmed it is made again right before it runs, when so many were planned that the host may
    // have let the first ones go.
    final bigLocal = batchSize > 0 && list.where((each) => each.item != null && each.item!.queue == null).length > batchSize;
    for (final entry in list) {
      if (_stop || _disposed) {
        if (entry.status == UpdateStatus.pending) entry.status = UpdateStatus.notRun;
        await _stopJob(entry);
        continue;
      }
      if (entry.status == UpdateStatus.failed) continue;
      // The host keeps only so many plans of overlays at once: the ones planned wait until those before them have run.
      if (batchSize > 0 && staged >= batchSize) {
        await local;
        staged = 0;
      }
      entry.planning = true;
      notifyListeners();
      try {
        var tried = false;
        entry.jobId = await _whileLinked(() async {
          // After a link that ended mid-request the host may or may not have taken the plan: a new one decides, and the host
          // refuses one it has used.
          if (tried) entry.item = null;
          tried = true;
          entry.item ??= await entry.candidate.plan();
          final queue = entry.item!.queue;
          if (queue == null) return null;
          if (jobs == null) throw StateError('the host\'s jobs cannot be followed');
          return queue();
        });
        if (entry.jobId case final id?) _ending[id] = Completer<void>();
      } on Object catch (error) {
        entry.planning = false;
        entry.status = UpdateStatus.failed;
        entry.reason = hostWords(error);
        _passDone++;
        notifyListeners();
        continue;
      }
      entry.planning = false;
      entry.status = UpdateStatus.running;
      notifyListeners();
      if (entry.jobId != null) {
        _jobsChanged();
        ends.add(_follow(entry));
      } else {
        staged++;
        local = local.then((_) => _applyLocal(entry, replan: bigLocal && entry.confirmed));
        ends.add(local);
      }
    }
    await Future.wait(ends);
  }

  /// Waits for the host's job of [entry] to end, and takes how it ended.
  Future<void> _follow(UpdateEntry entry) async {
    try {
      await _ending[entry.jobId!]!.future;
      final job = entry.job;
      if (entry.lost) {
        // The host restarted and does not list the job any more: where the program is now says how it ended.
        final why = await _whileLinked(() async => await entry.item!.settle?.call() ?? (entry.item!.settle == null ? 'the host restarted before the update ended' : null));
        if (why != null) throw StateError(why);
        entry.status = UpdateStatus.done;
        return;
      }
      if (job?.state == 'failed') throw StateError(job?.error ?? 'it failed');
      entry.status = job?.state == 'cancelled' ? UpdateStatus.notRun : UpdateStatus.done;
    } on Object catch (error) {
      entry.status = UpdateStatus.failed;
      entry.reason = hostWords(error);
    } finally {
      _passDone++;
      notifyListeners();
    }
  }

  /// Runs the item the host does not queue, here. It never throws: what went wrong is the item's reason.
  Future<void> _applyLocal(UpdateEntry entry, {required bool replan}) async {
    if (_stop || _disposed) {
      entry.status = UpdateStatus.notRun;
      notifyListeners();
      return;
    }
    _saying = entry;
    notifyListeners();
    try {
      if (replan) {
        entry.planning = true;
        notifyListeners();
        try {
          final confirmed = entry.item;
          final fresh = await _whileLinked(entry.candidate.plan);
          if (confirmed != null && !_sameUpdate(confirmed, fresh)) {
            entry.planning = false;
            entry.status = UpdateStatus.failed;
            entry.reason = _changedReason(confirmed, fresh);
            return;
          }
          entry.item = fresh;
        } finally {
          entry.planning = false;
        }
      }
      await _runWithPlanRetry(entry);
      entry.status = UpdateStatus.done;
    } on Object catch (error) {
      entry.status = UpdateStatus.failed;
      entry.reason = hostWords(error);
    } finally {
      _saying = null;
      _passDone++;
      notifyListeners();
    }
  }

  Future<void> _runWithPlanRetry(UpdateEntry entry) async {
    final confirmed = entry.item!;
    try {
      await confirmed.run!(this);
    } on Object catch (error) {
      if (!_isPlanGone(error)) rethrow;
      final fresh = await _whileLinked(entry.candidate.plan);
      // What was confirmed is held to the version the person saw; a run that began at the press takes the newest.
      if (entry.confirmed && !_sameUpdate(confirmed, fresh)) throw StateError(_changedReason(confirmed, fresh));
      entry.item = fresh;
      await fresh.run!(this);
    }
  }

  Future<List<UpdateEntry>> _discoverMore() async {
    final ask = moreUpdates;
    if (ask == null) return const [];
    final List<UpdateCandidate> found;
    try {
      found = await ask();
    } on Object {
      return const [];
    }
    final blocked = <String>{
      for (final each in entries)
        if (each.status != UpdateStatus.done) each.candidate.id,
    };
    final doneTargets = <String, String?>{
      for (final each in entries)
        if (each.status == UpdateStatus.done) each.candidate.id: each.item?.to ?? each.candidate.to,
    };
    final added = <UpdateEntry>[];
    for (final candidate in found) {
      if (blocked.contains(candidate.id)) continue;
      if (doneTargets.containsKey(candidate.id)) {
        final prev = doneTargets[candidate.id];
        final next = candidate.to;
        if (next == null || prev == next) continue;
      }
      blocked.add(candidate.id);
      added.add(UpdateEntry(candidate));
    }
    return added;
  }

  /// Takes the host's rows into the entries: what each says, how far it is, and whether it has ended.
  void _jobsChanged() {
    final held = jobs;
    if (held == null || _disposed) return;
    var changed = false;
    for (final entry in entries) {
      final id = entry.jobId;
      if (id == null) continue;
      final job = held.job(id);
      if (job == null) {
        // A job this saw and the host's list no longer has: the host started again and did not keep it.
        if (entry.job != null && held.listed && _ending[id]?.isCompleted == false) {
          entry.lost = true;
          _ending[id]!.complete();
          changed = true;
        }
        continue;
      }
      if (!identical(entry.job, job)) {
        entry.job = job;
        entry.lines = job.lines;
        changed = true;
      }
      if (!job.active && _ending[id]?.isCompleted == false) {
        _ending[id]!.complete();
        changed = true;
      }
    }
    if (changed) notifyListeners();
  }

  /// Asks the host to drop or stop the job of [entry], if it has one that has not ended.
  Future<void> _stopJob(UpdateEntry entry) async {
    final id = entry.jobId;
    if (id == null || jobs == null) return;
    try {
      await jobs!.cancel(id);
    } on Object {
      // It ended first.
    }
  }

  /// Answers the question the job of [entry] waits at.
  Future<void> answer(UpdateEntry entry, Map<String, Object?> answer) async {
    final id = entry.jobId;
    if (id != null) await jobs?.answer(id, answer);
  }

  /// Said by the item being applied: one line of what it is doing.
  void say(String line) {
    _saying?.lines.add(line);
    notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    jobs?.removeListener(_jobsChanged);
    super.dispose();
  }
}
