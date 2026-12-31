import 'dart:async';

import 'package:flutter/foundation.dart';

import '../acp/link_secret.dart' show LinkSecretIdentity;
import '../desktop/control_client.dart';
import 'programs.dart' show ProgramAsk, ProgramRun;
import 'store_update_all.dart' show UpdateAllRun;

// The Store's jobs as the host keeps them: an install, update or removal the host carries out on its own, in a queue, whether or not
// the dialog that started it is open, or this app. The host is the one place that knows them all: this reads `store/jobs`, hears of
// every change on a link of its own, and asks the host to stop one. Nothing is kept here that the host does not say.

String? _text(Object? value) => value is String ? value : null;

Map<String, Object?> _map(Object? value) => value is Map
    ? {for (final MapEntry(:key, :value) in value.entries) '$key': value}
    : const {};

/// One job, as a row of `store/jobs` words it.
@immutable
final class StoreJob {
  const StoreJob({
    required this.id,
    required this.provider,
    required this.title,
    required this.action,
    required this.state,
    this.version,
    this.waitingFor,
    this.progress,
    this.fraction,
    this.lines = const [],
    this.result,
    this.error,
    this.question,
    this.revision = 0,
    this.created = 0,
    this.ended,
  });

  /// Counts the rows the host made: of two rows of one job, the one with the larger number is the later.
  final int revision;

  /// The host's name for it (`job-3`).
  final String id;

  /// The store whose program it installs, updates or removes, and that program's name for people.
  final String provider, title;

  /// `install`, `update` or `uninstall`.
  final String action;

  /// `queued`, `running`, `waiting` (at a question), `done`, `failed` or `cancelled`.
  final String state;

  /// What the job waits to be asked, while it waits.
  final ProgramAsk? question;

  /// The version it ends at.
  final String? version;

  /// The title of the job immediately ahead of this queued job.
  final String? waitingFor;

  /// What it is doing now, and how far along when the host says.
  final String? progress;
  final double? fraction;

  /// What the install said, the last of it.
  final List<String> lines;

  /// What `store/apply` answers when it succeeds, and the host's words when it did not.
  final Map<String, Object?>? result;
  final String? error;

  /// When the host made it, and when it ended, in milliseconds since the epoch.
  final int created;
  final int? ended;

  bool get queued => state == 'queued';
  bool get running => state == 'running';

  /// Whether it stopped at a question that only the person can answer.
  bool get waiting => state == 'waiting';

  /// Whether it has yet to end.
  bool get active => queued || running || waiting;

  static StoreJob? parse(Object? json) {
    final map = _map(json);
    final id = _text(map['id']), provider = _text(map['provider']);
    if (id == null || provider == null) return null;
    final progress = _map(map['progress']);
    return StoreJob(
      id: id,
      provider: provider,
      title: _text(map['title']) ?? _text(map['program']) ?? provider,
      action: _text(map['action']) ?? '',
      state: _text(map['state']) ?? 'queued',
      version: _text(map['version']),
      waitingFor: _text(map['waiting_for']),
      progress: _text(progress['text']),
      fraction: progress['fraction'] is num ? (progress['fraction'] as num).toDouble() : null,
      lines: [if (map['lines'] is List) for (final each in map['lines'] as List) ?_text(each)],
      result: map['result'] is Map ? _map(map['result']) : null,
      error: map['error'] is Map ? _text(_map(map['error'])['message']) : null,
      question: ProgramAsk.parse(map['question']),
      revision: map['revision'] is num ? (map['revision'] as num).toInt() : 0,
      created: map['created'] is num ? (map['created'] as num).toInt() : 0,
      ended: map['ended'] is num ? (map['ended'] as num).toInt() : null,
    );
  }
}

/// The host's jobs, kept in the order the host made them. It starts reading when [start] is called, hears every change after that,
/// and reads again when its link to the host ends and comes back, so what it shows is the host's, whichever client started a job.
/// Without [control] it tracks only a minimized Update all run locally.
class StoreJobs extends ChangeNotifier {
  StoreJobs({Future<ControlClient> Function()? open, Future<ControlClient> Function()? control, this.retryAfter = const Duration(seconds: 3)})
    : _open = open ?? control,
      _control = control,
      _ownsLink = open != null;

  /// The link kept for what the host says about the jobs, opened anew when [open] is given and otherwise shared via [control].
  final Future<ControlClient> Function()? _open;

  /// The shared link, for asking the host to stop one.
  final Future<ControlClient> Function()? _control;

  final bool _ownsLink;

  /// How long to wait before the link is made again after it ends.
  final Duration retryAfter;

  final _jobs = <String, StoreJob>{};
  final _runs = <String, ProgramRun>{};
  final _hidden = <String>{};
  final _notes = <String, List<String>>{};
  final _endedListeners = <void Function(StoreJob job)>[];
  ControlClient? _client;
  StreamSubscription<ControlPush>? _pushes;
  Timer? _retry;
  bool _started = false, _disposed = false, _denied = false, _listed = false;

  /// Every job the host keeps, oldest first, but those the person dismissed.
  List<StoreJob> get jobs => [for (final job in _all) if (!_hidden.contains(job.id)) job];

  List<StoreJob> get _all => _jobs.values.toList()..sort((a, b) => a.created.compareTo(b.created));

  /// The jobs that have not ended: those at a question first, then the running, then the queued in their order.
  List<StoreJob> get active => [
    for (final job in jobs) if (job.waiting) job,
    for (final job in jobs) if (job.running) job,
    for (final job in jobs) if (job.queued) job,
  ];

  /// The jobs that ended and were not dismissed, the newest first.
  List<StoreJob> get ended => [for (final job in jobs.reversed) if (!job.active) job];

  /// The Update all run its dialog was minimized from, which goes on while it is here and which the tasks panel opens again.
  UpdateAllRun? get minimizedUpdateAll => _minimized;
  UpdateAllRun? _minimized;

  /// Keeps [run] here while its dialog is minimized, so the tasks area can open it again; it leaves when the run ends and is closed.
  void minimizeUpdateAll(UpdateAllRun run) {
    if (identical(_minimized, run)) return;
    _minimized?.removeListener(notifyListeners);
    _minimized = run;
    run.addListener(notifyListeners);
    notifyListeners();
  }

  /// Lets go of the minimized run, once it is over.
  void releaseUpdateAll(UpdateAllRun run) {
    if (!identical(_minimized, run)) return;
    run.removeListener(notifyListeners);
    _minimized = null;
    notifyListeners();
  }

  int _holds = 0;
  final _idleListeners = <void Function()>[];

  /// Whether a job has yet to end, or something that queues them (an Update all run) is still working: what restarts the host waits
  /// for, since a restart ends the jobs it has not run.
  bool get busy => _holds > 0 || _jobs.values.any((job) => job.active);

  /// Says that more jobs may be queued until the returned function is called.
  void Function() hold() {
    _holds++;
    var released = false;
    return () {
      if (released) return;
      released = true;
      _holds--;
      _checkIdle();
    };
  }

  /// Runs [listener] each time the jobs go from busy to none left, which is when a restart the installs asked for may happen.
  void onIdle(void Function() listener) => _idleListeners.add(listener);

  void removeOnIdle(void Function() listener) => _idleListeners.remove(listener);

  void _checkIdle() {
    if (busy || _disposed) return;
    for (final listener in List.of(_idleListeners)) {
      listener();
    }
  }

  /// Whether the host's list has been read at least once.
  bool get listed => _listed;

  /// Whether the host refused to say (a key that may not install).
  bool get denied => _denied;

  StoreJob? job(String id) => _jobs[id];

  /// Starts reading and listening, once.
  void start() {
    if (_started || _disposed) return;
    _started = true;
    unawaited(_attach());
  }

  /// Runs [listener] when a job ends that no install of this app is following, which the host carried out on its own: whoever shows
  /// what it changed reads it again.
  void onEnded(void Function(StoreJob job) listener) => _endedListeners.add(listener);

  void removeOnEnded(void Function(StoreJob job) listener) => _endedListeners.remove(listener);

  /// Makes [run], an install this app follows on its own link, the one a job's dialog reopens, once the host says which job it is.
  void follow(ProgramRun run, String id) {
    _runs[id] = run;
    final job = _jobs[id];
    if (job != null) run.setState(job.state, waitingFor: job.waitingFor);
  }

  /// Keeps what a plan said of the job [id] that nobody had to answer, so the job's page still says it once the job is over.
  void keepNotes(String id, List<String> notes) {
    _notes[id] = List.of(notes);
    notifyListeners();
  }

  /// What the plan of the job [id] said, when this app made it.
  List<String> notes(String id) => _notes[id] ?? const [];

  /// The install of this app that is the job [id], while the job lasts: it holds the link a question is asked on.
  ProgramRun? runOf(String id) => _runs[id];

  /// Takes an ended job off the list this app shows. The host still has it, and a client that connects later lists it.
  void dismiss(String id) {
    _hidden.add(id);
    notifyListeners();
  }

  /// Takes every ended job off the list.
  void dismissEnded() {
    for (final job in _jobs.values) {
      if (!job.active) _hidden.add(job.id);
    }
    notifyListeners();
  }

  /// Asks the host to stop the job [id]: a queued one is dropped, a running one ends when its install does. Throws [ControlFailed].
  Future<void> cancel(String id) async {
    final control = _control ?? (throw StateError('the host is not connected'));
    final client = await control();
    final answer = _map(await client.call('store/job_cancel', {'id': id}));
    _take(StoreJob.parse(answer['job']));
  }

  /// Answers the question the job [id] waits at; it goes on. Throws [ControlFailed].
  Future<void> answer(String id, Map<String, Object?> answer) async {
    final control = _control ?? (throw StateError('the host is not connected'));
    final client = await control();
    final result = _map(await client.call('store/job_answer', {'id': id, 'answer': answer}));
    _take(StoreJob.parse(result['job']));
  }

  Future<LinkSecretIdentity?>? _secretsHeld;
  ControlClient? _secretsOf;

  /// What binds a question the host sealed to this app: the secret of the link this listens on, read once for that link.
  Future<LinkSecretIdentity?> secrets() async {
    final control = _control;
    final client = _client ?? (control == null ? null : await control());
    if (client == null) return null;
    if (!identical(_secretsOf, client)) {
      _secretsOf = client;
      _secretsHeld = client.linkSecrets();
    }
    return _secretsHeld!;
  }

  Future<void> _attach() async {
    final open = _open;
    if (_disposed || open == null) return;
    try {
      final client = await open();
      if (_disposed) {
        if (_ownsLink) unawaited(client.close());
        return;
      }
      _client = client;
      await _pushes?.cancel();
      _pushes = client.pushes.listen((push) {
        if (push.method == 'store/job') _take(StoreJob.parse(push.params['job']));
      });
      unawaited(client.ended.then((_) => _lost(client)));
      final answer = _map(await client.call('store/jobs', {'watch': true}));
      _denied = false;
      _replace([for (final each in answer['jobs'] is List ? answer['jobs'] as List : const []) ?StoreJob.parse(each)]);
    } on ControlFailed catch (failure) {
      // A key that may not install is not told of installs, and asking again changes nothing.
      if (failure.code == -32001) {
        _denied = true;
        notifyListeners();
        return;
      }
      _again();
    } on Object {
      _again();
    }
  }

  void _lost(ControlClient client) {
    if (!identical(_client, client)) return;
    _client = null;
    _again();
  }

  void _again() {
    if (_disposed || _retry != null) return;
    _retry = Timer(retryAfter, () {
      _retry = null;
      unawaited(_attach());
    });
  }

  /// What `store/jobs` listed: the host's whole list, so a job it no longer keeps leaves this one.
  void _replace(List<StoreJob> listed) {
    final before = Map.of(_jobs);
    _jobs.clear();
    for (final job in listed) {
      _jobs[job.id] = job;
    }
    // What ended before this app first looked changed nothing it is showing.
    for (final job in listed) {
      if (_listed) {
        _changed(before[job.id], job);
      } else {
        _runs[job.id]?.setState(job.state, waitingFor: job.waitingFor);
      }
    }
    _listed = true;
    _hidden.removeWhere((id) => !_jobs.containsKey(id));
    notifyListeners();
    _checkIdle();
  }

  void _take(StoreJob? job) {
    if (job == null) return;
    final before = _jobs[job.id];
    // An answer that reaches us after a later notification must not put the job back.
    if (before != null && job.revision < before.revision) return;
    _jobs[job.id] = job;
    _changed(before, job);
    notifyListeners();
    _checkIdle();
  }

  void _changed(StoreJob? before, StoreJob job) {
    _runs[job.id]?.setState(job.state, waitingFor: job.waitingFor);
    if (job.active || (before != null && !before.active)) return;
    // Ended now. An install this app follows reads what it changed itself; a job nobody here follows is told to whoever shows it.
    final run = _runs.remove(job.id);
    if (run != null) return;
    for (final listener in List.of(_endedListeners)) {
      listener(job);
    }
  }

  @override
  void dispose() {
    _disposed = true;
    _minimized?.removeListener(notifyListeners);
    _retry?.cancel();
    unawaited(_pushes?.cancel());
    if (_ownsLink) unawaited(_client?.close());
    super.dispose();
  }
}
