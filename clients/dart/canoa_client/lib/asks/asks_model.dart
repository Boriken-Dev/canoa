/// The asks of a host as one program shows them: read once, kept up to date by the host's pushes, and changed one at a time. What
/// the person is writing is kept here by ask, so every view of one ask holds the same words.
///
/// A change is never sent over one the person has not seen: an ask that moved since the person began to write, or that the host
/// refuses as moved on, is read again and said to be so ([AsksModel.problem]), and what was written stays.
library;

import 'dart:async';

import 'package:coqui_acp_chat/coqui_acp_chat.dart' show ChatNotifier;

import '../control/control_client.dart' show ControlFailed, LinkEnded, hostWords;
import '../control/host_control.dart' show HostControl;
import 'ask.dart';
import 'asks_host.dart';

/// The postponements offered from local time [now].
Map<String, DateTime> askLaterOffers(DateTime now) => {
  'hour': now.add(const Duration(hours: 1)),
  'tomorrow': DateTime(now.year, now.month, now.day + 1, 9),
  'week': DateTime(now.year, now.month, now.day + 7, 9),
};

/// What the person is writing about one ask.
final class AskDraft {
  /// The ids of the choices picked.
  final Set<String> choices = {};
  String text = '';

  /// Whether the form is open on an ask that is answered already, to change the answer.
  bool editing = false;

  /// The ask as it was when the person began.
  Ask? seen;

  /// Whether the choices picked were dropped because the agent offers others now.
  bool choicesChanged = false;

  bool get empty => choices.isEmpty && text.trim().isEmpty;
}

/// Why the last thing the person asked for about an ask did not happen.
final class AskProblem {
  const AskProblem({required this.moved, this.message});

  /// The ask changed since the person read it, so nothing was sent or the host refused it.
  final bool moved;

  /// The host's words, when it refused.
  final String? message;
}

final class AsksModel extends ChatNotifier {
  /// [_host] is closed with this model.
  AsksModel(this._host, {DateTime Function()? now}) : _now = now ?? DateTime.now;

  final AsksHost _host;
  final DateTime Function() _now;

  final _asks = <String, Ask>{};
  final _drafts = <String, AskDraft>{};
  final _busy = <String>{};
  final _continuing = <String>{};
  final _problems = <String, AskProblem>{};

  /// The revision each ask was last said to be at, while it is being read.
  final _wanted = <String, int>{};

  /// The same, said while a change of this window's was on its way.
  final _meanwhile = <String, int>{};
  List<Ask>? _sorted;
  StreamSubscription<AskChange>? _changes;
  StreamSubscription<void>? _again;
  Timer? _due;
  Timer? _watchRetry;
  int _watchAttempts = 0;
  Future<void>? _loading;
  bool _loaded = false;
  String? _error;

  /// Whether the asks have been read once.
  bool get loaded => _loaded;
  bool get loading => _loading != null;

  /// Why the asks could not be read, until they are.
  String? get error => _error;

  /// Whether there are asks to offer: false once the host has answered that it has no such method, being without the service.
  bool get offered => !_absent;
  bool _absent = false;

  DateTime get now => _now();

  /// Every ask, newest change first.
  List<Ask> get asks => _sorted ??= _asks.values.toList()..sort((a, b) => b.updated.compareTo(a.updated));

  Ask? operator [](String id) => _asks[id];

  /// The asks of [group], narrowed to a workspace or to a session. In [AskGroup.open], the ones put off come last.
  List<Ask> shown(AskGroup group, {String? workspace, String? session}) {
    final matching = [
      for (final ask in asks)
        if (ask.group == group && (workspace == null || ask.workspace == workspace) && (session == null || ask.session == session)) ask,
    ];
    if (group != AskGroup.open) return matching;
    final now = _now();
    return [...matching.where((ask) => !ask.later(now)), ...matching.where((ask) => ask.later(now))];
  }

  /// The workspaces any ask names.
  List<String> get workspaces => ({for (final ask in _asks.values) if (ask.workspace.isNotEmpty) ask.workspace}.toList())..sort();

  /// How many asks wait for the person now, of one session or of all.
  int dueCount([String? session]) {
    final now = _now();
    return _asks.values.where((ask) => ask.due(now) && (session == null || ask.session == session)).length;
  }

  bool has(String session) => _asks.values.any((ask) => ask.session == session);

  /// Begins to follow the host: subscribes to its pushes and reads the asks.
  Future<void> start() {
    _changes ??= _host.changes.listen(_moved);
    _again ??= _host.reconnected.listen((_) => unawaited(_missed()));
    return refresh();
  }

  /// Reads every ask again.
  Future<void> refresh() {
    if (_loading case final loading?) return loading;
    _watchRetry?.cancel();
    _watchAttempts = 0;
    return _refresh();
  }

  Future<void> _refresh() => _loading ??= _load().whenComplete(() {
    _loading = null;
    notifyListeners();
  });

  /// Reads the asks again, after the read under way if there is one: it may have listed before what was missed.
  Future<void> _missed() async {
    if (_loading case final under?) await under;
    if (!isDisposed) await refresh();
  }

  Future<void> _load() async {
    var retryWatch = false;
    try {
      // A host that gives this key no pushes still answers the list.
      try {
        await _host.subscribe();
        _watchAttempts = 0;
      } on Object catch (error) {
        // The panel's control bridge can stay open when the native host misses its hello.
        retryWatch = error is TimeoutException || error is LinkEnded || error is ControlFailed && error.code == -32000;
      }
      if (isDisposed) return;
      final list = await _host.list();
      if (isDisposed) return;
      for (final ask in list.asks) {
        _keep(ask);
      }
      _loaded = true;
      _error = null;
      _absent = false;
      _arm();
    } on Object catch (error) {
      // JSON-RPC's "method not found".
      if (error is ControlFailed && error.code == -32601) _absent = true;
      _error = hostWords(error);
    } finally {
      if (retryWatch && !_absent) _retryWatch();
    }
  }

  void _retryWatch() {
    if (isDisposed || _watchAttempts >= HostControl.retries) return;
    final delays = HostControl.retryAfter;
    final attempt = _watchAttempts++;
    _watchRetry = Timer(delays[attempt < delays.length ? attempt : delays.length - 1], () => unawaited(_refresh()));
  }

  void _moved(AskChange change) {
    final held = _asks[change.id];
    if (held != null && held.revision >= change.revision) return;
    // The push of this window's own change comes before its answer, which says what the ask became.
    if (_busy.contains(change.id)) {
      _meanwhile[change.id] = change.revision;
      return;
    }
    final reading = _wanted.containsKey(change.id);
    if (reading && _wanted[change.id]! >= change.revision) return;
    _wanted[change.id] = change.revision;
    if (!reading) unawaited(_read(change.id));
  }

  /// Reads the follow-ups of an ask that was read as part of a list, when a view shows it.
  void openThread(String id) {
    final ask = _asks[id];
    if (ask == null || ask.thread.length >= ask.threadCount || _wanted.containsKey(id)) return;
    _wanted[id] = ask.revision;
    unawaited(_read(id));
  }

  Future<void> _read(String id) async {
    try {
      // Read again while the host says it moved past what the last read gave.
      for (var asked = 0; asked != _wanted[id] && !isDisposed;) {
        asked = _wanted[id]!;
        final ask = await _host.read(id);
        if (isDisposed) return;
        _keep(ask);
        _arm();
        notifyListeners();
      }
    } on Object {
      // The next push or refresh reads it.
    } finally {
      _wanted.remove(id);
    }
  }

  void _keep(Ask ask) {
    final held = _asks[ask.id];
    if (held != null && held.revision > ask.revision) return;
    // A list leaves the follow-ups out: what was read of this revision stays.
    if (held != null && held.revision == ask.revision && held.thread.length > ask.thread.length) return;
    _asks[ask.id] = ask;
    _sorted = null;
    final draft = _drafts[ask.id];
    // Answered from elsewhere while the person was writing: the form stays open, so their words are not put out of sight.
    if (draft != null && !draft.empty && held != null && ask.state == AskState.answered && ask.answer?.at != held.answer?.at) draft.editing = true;
    final seen = draft?.seen;
    if (draft != null && seen != null && !_sameChoices(seen, ask) && draft.choices.isNotEmpty) {
      // A choice is named by its place, so a pick of the old list may name another of the new one.
      draft.choices.clear();
      draft.choicesChanged = true;
    }
  }

  static bool _sameChoices(Ask a, Ask b) {
    if (a.multiple != b.multiple || a.choices.length != b.choices.length) return false;
    for (var i = 0; i < a.choices.length; i++) {
      if (a.choices[i] != b.choices[i]) return false;
    }
    return true;
  }

  /// Whether what the person was answering is no longer what [now] is.
  static bool _changedSince(Ask seen, Ask now) =>
      seen.title != now.title ||
      seen.details != now.details ||
      seen.meanwhile != now.meanwhile ||
      !_sameChoices(seen, now) ||
      seen.state != now.state ||
      seen.answer?.at != now.answer?.at;

  /// Tells the listeners when an ask put off comes back.
  void _arm() {
    _due?.cancel();
    final now = _now();
    DateTime? next;
    for (final ask in _asks.values) {
      final at = ask.laterUntil;
      if (ask.later(now) && (next == null || at!.isBefore(next))) next = at;
    }
    if (next == null) return;
    _due = Timer(next.difference(now) + const Duration(milliseconds: 1), () {
      notifyListeners();
      _arm();
    });
  }

  AskDraft draft(String id) => _drafts.putIfAbsent(id, AskDraft.new);

  AskDraft _begin(String id) {
    final draft = this.draft(id);
    draft.seen ??= _asks[id];
    return draft;
  }

  void write(String id, String text) {
    _begin(id).text = text;
    notifyListeners();
  }

  /// Picks or unpicks a choice; an ask that takes one choice holds the last one picked.
  void pick(String id, String choice, {bool on = true}) {
    final ask = _asks[id];
    if (ask == null) return;
    final draft = _begin(id);
    draft.choicesChanged = false;
    if (!on) {
      draft.choices.remove(choice);
    } else {
      if (!ask.multiple) draft.choices.clear();
      draft.choices.add(choice);
    }
    notifyListeners();
  }

  /// Opens the form on an answered ask with the answer it has.
  void change(String id) {
    final ask = _asks[id];
    if (ask == null) return;
    final draft = this.draft(id);
    draft
      ..editing = true
      ..seen = ask
      ..text = ask.answer?.text ?? ''
      ..choicesChanged = false;
    draft.choices
      ..clear()
      ..addAll(ask.answer?.choices ?? const []);
    notifyListeners();
  }

  /// Closes the form opened by [change] and forgets what was written in it.
  void keep(String id) {
    _drafts.remove(id);
    _problems.remove(id);
    notifyListeners();
  }

  /// Whether a change of this ask is on its way, so another is not sent.
  bool busy(String id) => _busy.contains(id);

  /// Whether [continueNow] waits for this ask's agent.
  bool continuing(String id) => _continuing.contains(id);

  AskProblem? problem(String id) => _problems[id];

  /// Answers with what the draft holds.
  Future<bool> answer(String id) async {
    final draft = _drafts[id];
    final ask = _asks[id];
    if (draft == null || ask == null || draft.empty) return false;
    final seen = draft.seen;
    if (seen != null && _changedSince(seen, ask)) {
      // Said once; a second press answers the ask as it is shown now.
      draft.seen = ask;
      _problems[id] = const AskProblem(moved: true);
      notifyListeners();
      return false;
    }
    final text = draft.text.trim().isEmpty ? null : draft.text;
    return _send(id, (ask) => _host.answer(ask, choices: [for (final each in ask.choices) if (draft.choices.contains(each.id)) each.id], text: text));
  }

  /// Sends what is written as a question back to the agent.
  Future<bool> askBack(String id) async {
    final text = _drafts[id]?.text ?? '';
    if (text.trim().isEmpty) return false;
    return _send(id, (ask) => _host.reply(ask, text));
  }

  /// Tells the agent to decide for itself, with what is written as a word for it.
  Future<bool> decideYourself(String id) {
    final text = _drafts[id]?.text ?? '';
    return _send(id, (ask) => _host.dismiss(ask, text: text.trim().isEmpty ? null : text));
  }

  Future<bool> later(String id, DateTime? until) => _send(id, (ask) => _host.later(ask, until), keepDraft: true);

  Future<bool> reopen(String id) => _send(id, _host.reopen);

  Future<bool> sendAgain(String id) => _send(id, _host.sendAgain, keepDraft: true);

  /// Has the host open the ask's session and give it what waits. It returns when the agent has taken it.
  Future<bool> continueNow(String id) async {
    if (!_continuing.add(id)) return false;
    _problems.remove(id);
    notifyListeners();
    try {
      final ask = await _host.continueNow(id);
      if (!isDisposed) _keep(ask);
      return true;
    } on Object catch (error) {
      await _failed(id, _asks[id], error, compare: false);
      return false;
    } finally {
      _continuing.remove(id);
      notifyListeners();
    }
  }

  Future<bool> _send(String id, Future<Ask> Function(Ask) send, {bool keepDraft = false}) async {
    final ask = _asks[id];
    if (ask == null || !_busy.add(id)) return false;
    _problems.remove(id);
    notifyListeners();
    try {
      final now = await send(ask);
      if (isDisposed) return true;
      _keep(now);
      if (!keepDraft) _drafts.remove(id);
      _arm();
      return true;
    } on Object catch (error) {
      await _failed(id, ask, error);
      return false;
    } finally {
      _busy.remove(id);
      // Read only when the host moved past what the answer gave.
      if (_meanwhile.remove(id) case final revision? when !isDisposed) _moved(AskChange(id: id, revision: revision));
      notifyListeners();
    }
  }

  /// Reads the ask after a change that failed: the host may hold a newer one, or have done it before the link ended.
  Future<void> _failed(String id, Ask? sent, Object error, {bool compare = true}) async {
    Ask? now;
    try {
      now = await _host.read(id);
    } on Object {
      // What the host said stands.
    }
    if (isDisposed) return;
    if (now != null) _keep(now);
    final moved = compare && sent != null && now != null && now.revision != sent.revision;
    _problems[id] = AskProblem(moved: moved, message: hostWords(error));
    if (moved) _drafts[id]?.seen = _asks[id];
  }

  @override
  void dispose() {
    _due?.cancel();
    _watchRetry?.cancel();
    unawaited(_changes?.cancel());
    unawaited(_again?.cancel());
    _host.dispose();
    super.dispose();
  }
}
