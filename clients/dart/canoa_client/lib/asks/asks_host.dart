/// The `asks/*` control methods of a host, and what it pushes when an ask moves.
library;

import 'dart:async';

import '../control/control_client.dart';
import '../control/host_control.dart';
import 'ask.dart';

/// The asks of one `asks/list`, newest change first.
final class AskList {
  const AskList(this.asks, this.counts);

  final List<Ask> asks;
  final AskCounts counts;
}

/// The asks a host keeps, as one window reads and answers them. A change names the revision of the [Ask] it is given, and the host
/// refuses it when the ask has moved on since.
abstract interface class AsksHost {
  Future<AskList> list();
  Future<Ask> read(String id);
  Future<Ask> answer(Ask ask, {List<String> choices = const [], String? text});

  /// A follow-up question for the agent.
  Future<Ask> reply(Ask ask, String text);

  /// Puts an open ask off until [until], or takes the time away.
  Future<Ask> later(Ask ask, DateTime? until);

  /// Tells the agent to decide for itself.
  Future<Ask> dismiss(Ask ask, {String? text});
  Future<Ask> reopen(Ask ask);

  /// Sends again what may not have reached the agent.
  Future<Ask> sendAgain(Ask ask);

  /// Opens the ask's session if it is closed and hands it what waits. It answers once the agent has taken the turn.
  Future<Ask> continueNow(String id);

  /// What moved, after [subscribe].
  Stream<AskChange> get changes;

  /// Fires when changes were missed: the link to the host was made again, or the host says it dropped pushes.
  Stream<void> get reconnected;

  /// Asks the host to say what moves on the current link.
  Future<void> subscribe();

  void dispose();
}

/// [AsksHost] over the host's control channel.
final class ControlAsksHost implements AsksHost {
  ControlAsksHost(HostControl control) : _ready = (() => control.ready(wait: false)) {
    _links = control.reconnected.listen(_missed.add);
  }

  /// Borrows a control channel whose owner closes it.
  ControlAsksHost.connected(ControlClient client) : _ready = (() async => client);

  final Future<ControlClient> Function() _ready;
  final _missed = StreamController<void>.broadcast();
  StreamSubscription<void>? _links;
  bool _disposed = false;

  /// The host opens the session for up to a minute and waits for it to take the turn for up to two.
  static const continueWait = Duration(minutes: 4);

  final _changes = StreamController<AskChange>.broadcast();
  StreamSubscription<ControlPush>? _pushes;
  ControlClient? _heard;

  Future<ControlClient> _client() async {
    final client = await _ready();
    if (!_disposed && !identical(client, _heard)) {
      _heard = client;
      unawaited(_pushes?.cancel());
      _pushes = client.pushes.listen((push) {
        if (push.method != 'asks/changed') return;
        if (push.params case {'missed': true}) {
          if (!_missed.isClosed) _missed.add(null);
          return;
        }
        final change = AskChange.parse(push.params);
        if (change != null && !_changes.isClosed) _changes.add(change);
      });
    }
    return client;
  }

  @override
  Stream<AskChange> get changes => _changes.stream;

  @override
  Stream<void> get reconnected => _missed.stream;

  @override
  Future<void> subscribe() async {
    final client = await _client();
    await client.call('asks/watch');
  }

  @override
  Future<AskList> list() async {
    final answer = await (await _client()).call('asks/list');
    if (answer is! Map || answer['asks'] is! List) throw const FormatException('the host answered asks/list with something else');
    return AskList([for (final each in answer['asks'] as List) ?Ask.parse(each)], AskCounts.parse(answer['counts']));
  }

  Future<Ask> _one(String method, Map<String, Object?> params, [Duration? wait]) async {
    final answer = await (await _client()).call(method, params, null, wait);
    final ask = answer is Map ? Ask.parse(answer['ask']) : null;
    if (ask == null) throw FormatException('the host answered $method with something else');
    return ask;
  }

  Map<String, Object?> _at(Ask ask) => {'id': ask.id, 'revision': ask.revision};

  @override
  Future<Ask> read(String id) => _one('asks/read', {'id': id});

  @override
  Future<Ask> answer(Ask ask, {List<String> choices = const [], String? text}) =>
      _one('asks/answer', {..._at(ask), if (choices.isNotEmpty) 'choices': choices, 'text': ?text});

  @override
  Future<Ask> reply(Ask ask, String text) => _one('asks/reply', {..._at(ask), 'text': text});

  @override
  Future<Ask> later(Ask ask, DateTime? until) => _one('asks/later', {..._at(ask), 'until_ms': ?until?.millisecondsSinceEpoch});

  @override
  Future<Ask> dismiss(Ask ask, {String? text}) => _one('asks/dismiss', {..._at(ask), 'text': ?text});

  @override
  Future<Ask> reopen(Ask ask) => _one('asks/reopen', _at(ask));

  @override
  Future<Ask> sendAgain(Ask ask) => _one('asks/send_again', _at(ask));

  @override
  Future<Ask> continueNow(String id) => _one('asks/continue', {'id': id}, continueWait);

  @override
  void dispose() {
    _disposed = true;
    unawaited(_pushes?.cancel());
    unawaited(_links?.cancel());
    unawaited(_changes.close());
    unawaited(_missed.close());
  }
}
